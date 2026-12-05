//! Reads an OpenDocument text (.odt): headings by outline level, paragraphs and their alignment, bold,
//! italic, underline, strikethrough and super/subscript from the automatic styles, links, lists, tables,
//! pictures, footnotes and the title and author from meta.xml.

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use zip::ZipArchive;

use super::model::*;

const NOT_AN_ODT: &str = "This file is not an OpenDocument text (.odt), or it is damaged.";

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// The value of an attribute by its qualified name, such as "text:outline-level".
fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

/// A named style: its text formatting, and its paragraph alignment.
#[derive(Default, Clone, Copy)]
struct StyleInfo {
    style: Style,
    align: Option<Align>,
}

#[derive(Default)]
struct Para {
    heading: Option<u8>,
    align: Align,
    inlines: Vec<Inline>,
}

#[derive(Default)]
struct Parser {
    /// Automatic and named styles by name.
    styles: HashMap<String, StyleInfo>,
    /// Picture file names in the zip, to their bytes.
    pictures: HashMap<String, Vec<u8>>,
    doc: Doc,
    para: Option<Para>,
    /// Stack of open span styles (text:span).
    spans: Vec<Style>,
    links: Vec<(String, Vec<Inline>)>,
    /// Open lists: (depth, ordered, items so far).
    lists: Vec<(bool, Vec<(u8, Vec<Inline>)>)>,
    table: Option<Vec<Vec<Vec<Inline>>>>,
    row: Option<Vec<Vec<Inline>>>,
    cell: Option<Vec<Inline>>,
    /// Footnote body paragraphs, while inside a note.
    note: Option<Vec<Vec<Inline>>>,
    /// The paragraph that holds a note, set aside while the note is read.
    outer: Vec<Option<Para>>,
    note_bodies: Vec<Vec<Vec<Inline>>>,
    image_index: HashMap<String, usize>,
    skipped_frames: usize,
    /// Set inside a text:frame or draw:frame that has no picture we can read.
    in_frame: usize,
    /// Set inside a style:style of the current name, so its properties are read.
    current_style: Option<String>,
    current_style_align: Option<Align>,
    current_style_format: Style,
}

fn text_style(e: &BytesStart, style: &mut Style) {
    match attr(e, "fo:font-weight").as_deref() {
        Some("bold") => style.bold = true,
        _ => {}
    }
    match attr(e, "fo:font-style").as_deref() {
        Some("italic") | Some("oblique") => style.italic = true,
        _ => {}
    }
    if matches!(attr(e, "style:text-underline-style").as_deref(), Some(v) if v != "none") {
        style.underline = true;
    }
    if matches!(attr(e, "style:text-line-through-style").as_deref(), Some(v) if v != "none") {
        style.strike = true;
    }
    if let Some(position) = attr(e, "style:text-position") {
        if position.starts_with("super") {
            style.sup = true;
        } else if position.starts_with("sub") {
            style.sub = true;
        }
    }
}

impl Parser {
    fn current_style_style(&self) -> Style {
        self.spans.iter().fold(Style::default(), |mut acc, s| {
            acc.bold |= s.bold;
            acc.italic |= s.italic;
            acc.underline |= s.underline;
            acc.strike |= s.strike;
            acc.sup |= s.sup;
            acc.sub |= s.sub;
            acc
        })
    }

    fn push_inline(&mut self, inline: Inline) {
        if let Some((_, inlines)) = self.links.last_mut() {
            inlines.push(inline);
        } else if let Some(para) = self.para.as_mut() {
            para.inlines.push(inline);
        }
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() || self.in_frame > 0 {
            return;
        }
        let style = self.current_style_style();
        self.push_inline(Inline::Text { text: text.to_string(), style });
    }

    fn start_paragraph(&mut self, heading: Option<u8>, style_name: Option<&str>) {
        let style = style_name.and_then(|n| self.styles.get(n)).copied().unwrap_or_default();
        self.para = Some(Para {
            heading,
            align: style.align.unwrap_or_default(),
            inlines: Vec::new(),
        });
    }

    fn end_paragraph(&mut self) {
        let Some(para) = self.para.take() else { return };
        let inlines = trim(para.inlines);
        // A paragraph of a footnote body goes to the note.
        if let Some(note) = self.note.as_mut() {
            if !inlines.is_empty() {
                note.push(inlines);
            }
            return;
        }
        // A paragraph inside a table cell joins the cell, with a line break between paragraphs.
        if let Some(cell) = self.cell.as_mut() {
            if !inlines.is_empty() {
                if !cell.is_empty() {
                    cell.push(Inline::Break);
                }
                cell.extend(inlines);
            }
            return;
        }
        if inlines.is_empty() {
            return;
        }
        // A paragraph inside a list item is an item of the innermost list.
        if para.heading.is_none() && !self.lists.is_empty() {
            let depth = (self.lists.len() - 1) as u8;
            if let Some((_, items)) = self.lists.last_mut() {
                items.push((depth, inlines));
            }
            return;
        }
        match para.heading {
            Some(level) => self.doc.blocks.push(Block::Heading { level, inlines }),
            None => self.doc.blocks.push(Block::Paragraph { inlines, align: para.align }),
        }
    }

    fn flush_lists(&mut self) {
        while let Some((ordered, items)) = self.lists.pop() {
            if !items.is_empty() {
                if self.lists.is_empty() {
                    self.doc.blocks.push(Block::List { ordered, items });
                } else if let Some((_, parent)) = self.lists.last_mut() {
                    parent.extend(items);
                }
            }
        }
    }

    fn picture(&mut self, href: &str) {
        let name = href.trim_start_matches("./").to_string();
        let index = match self.image_index.get(&name) {
            Some(i) => *i,
            None => {
                let Some(data) = self.pictures.get(&name).cloned() else {
                    self.skipped_frames += 1;
                    return;
                };
                let media_type = match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "gif" => "image/gif",
                    "webp" => "image/webp",
                    "svg" => "image/svg+xml",
                    _ => {
                        self.skipped_frames += 1;
                        return;
                    }
                };
                let file = format!("image{:03}.{}", self.doc.images.len() + 1, name.rsplit('.').next().unwrap_or("bin"));
                self.doc.images.push(Image { name: file, media_type: media_type.into(), data });
                let index = self.doc.images.len() - 1;
                self.image_index.insert(name, index);
                index
            }
        };
        self.push_inline(Inline::Image(index));
    }

    fn start(&mut self, name: &str, e: &BytesStart, empty: bool) {
        match name {
            "style:style" => {
                let style_name = attr(e, "style:name").unwrap_or_default();
                self.current_style = Some(style_name);
                self.current_style_align = None;
                self.current_style_format = Style::default();
            }
            "style:text-properties" => {
                if self.current_style.is_some() {
                    let mut s = self.current_style_format;
                    text_style(e, &mut s);
                    self.current_style_format = s;
                }
            }
            "style:paragraph-properties" => {
                if self.current_style.is_some() {
                    self.current_style_align = match attr(e, "fo:text-align").as_deref() {
                        Some("center") => Some(Align::Center),
                        Some("end") | Some("right") => Some(Align::Right),
                        Some("justify") => Some(Align::Justify),
                        Some("start") | Some("left") => Some(Align::Left),
                        _ => self.current_style_align,
                    };
                }
            }
            "text:h" => {
                let level = attr(e, "text:outline-level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 6);
                let style = attr(e, "text:style-name");
                if !empty {
                    self.start_paragraph(Some(level), style.as_deref());
                }
            }
            "text:p" => {
                let style = attr(e, "text:style-name");
                if !empty {
                    self.start_paragraph(None, style.as_deref());
                }
            }
            "text:span" => {
                let style_name = attr(e, "text:style-name").unwrap_or_default();
                let style = self.styles.get(&style_name).map(|s| s.style).unwrap_or_default();
                if !empty {
                    self.spans.push(style);
                }
            }
            "text:tab" => self.text("\t"),
            "text:line-break" => self.push_inline(Inline::Break),
            "text:s" => {
                let count = attr(e, "text:c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                self.text(&" ".repeat(count));
            }
            "text:a" => {
                let href = attr(e, "xlink:href").unwrap_or_default();
                if !empty {
                    self.links.push((href, Vec::new()));
                }
            }
            "text:list" => {
                let ordered = attr(e, "text:style-name").map(|s| s.contains("Numbering") || s.starts_with("N")).unwrap_or(false);
                self.lists.push((ordered, Vec::new()));
            }
            "text:list-item" => {}
            "table:table" => {
                if self.table.is_none() {
                    self.flush_lists();
                    self.table = Some(Vec::new());
                }
            }
            "table:table-row" => self.row = Some(Vec::new()),
            "table:table-cell" => {
                if !empty {
                    self.cell = Some(Vec::new());
                } else if let Some(row) = self.row.as_mut() {
                    row.push(Vec::new());
                }
            }
            "draw:frame" | "text:frame" => {
                if !empty {
                    self.in_frame += 1;
                }
            }
            "draw:image" => {
                if let Some(href) = attr(e, "xlink:href") {
                    self.picture(&href);
                }
            }
            "text:note" => {
                // The outer paragraph is set aside while the note's own paragraphs are read.
                self.outer.push(self.para.take());
                self.note = Some(Vec::new());
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        match name {
            "style:style" => {
                if let Some(style_name) = self.current_style.take() {
                    self.styles.insert(
                        style_name,
                        StyleInfo { style: self.current_style_format, align: self.current_style_align },
                    );
                }
            }
            "text:h" | "text:p" => self.end_paragraph(),
            "text:span" => {
                self.spans.pop();
            }
            "text:a" => {
                if let Some((href, inlines)) = self.links.pop() {
                    self.push_inline(Inline::Link { href, inlines });
                }
            }
            "text:list" => {
                if let Some((ordered, items)) = self.lists.pop() {
                    if items.is_empty() {
                        return;
                    }
                    // Nested items already carry their depth; they join the list that holds this one.
                    if let Some((_, parent)) = self.lists.last_mut() {
                        parent.extend(items);
                    } else {
                        self.doc.blocks.push(Block::List { ordered, items });
                    }
                }
            }
            "table:table-cell" => {
                let cell = self.cell.take().unwrap_or_default();
                if let Some(row) = self.row.as_mut() {
                    row.push(cell);
                }
            }
            "table:table-row" => {
                if let (Some(table), Some(row)) = (self.table.as_mut(), self.row.take()) {
                    table.push(row);
                }
            }
            "table:table" => {
                if let Some(rows) = self.table.take() {
                    if !rows.is_empty() {
                        self.doc.blocks.push(Block::Table { rows });
                    }
                }
            }
            "draw:frame" | "text:frame" => {
                self.in_frame = self.in_frame.saturating_sub(1);
            }
            "text:note" => {
                let paragraphs = self.note.take().unwrap_or_default();
                self.note_bodies.push(paragraphs);
                let index = self.note_bodies.len() - 1;
                self.para = self.outer.pop().flatten();
                self.push_inline(Inline::NoteRef(index));
            }
            _ => {}
        }
    }
}

/// Removes the spaces at the start and end of a paragraph's text.
fn trim(mut inlines: Vec<Inline>) -> Vec<Inline> {
    if let Some(Inline::Text { text, .. }) = inlines.first_mut() {
        *text = text.trim_start().to_string();
    }
    if let Some(Inline::Text { text, .. }) = inlines.last_mut() {
        *text = text.trim_end().to_string();
    }
    inlines.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
    inlines
}

/// Reads an .odt file from disk.
pub fn read(path: &Path) -> Result<Doc, String> {
    let bytes = std::fs::read(path).map_err(err)?;
    read_bytes(&bytes)
}

/// Reads an .odt file from its bytes.
pub fn read_bytes(bytes: &[u8]) -> Result<Doc, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| NOT_AN_ODT.to_string())?;
    read_archive(&mut zip)
}

fn part<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<String> {
    let mut file = zip.by_name(name).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

fn read_archive<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<Doc, String> {
    let content = part(zip, "content.xml").ok_or_else(|| NOT_AN_ODT.to_string())?;
    let mut parser = Parser::default();

    let names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|name| name.into_owned()))
        .filter(|n| n.starts_with("Pictures/"))
        .collect();
    for name in names {
        if let Ok(mut file) = zip.by_name(&name) {
            let mut data = Vec::new();
            if file.read_to_end(&mut data).is_ok() {
                parser.pictures.insert(name, data);
            }
        }
    }

    // Styles can be declared in both the common and the automatic sections; both are read.
    let mut reader = Reader::from_str(&content);
    reader.config_mut().trim_text(false);
    let mut in_body = false;
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                let name = e.name().as_ref().to_string();
                if name == "office:body" {
                    in_body = true;
                }
                if !in_body {
                    match name.as_str() {
                        "style:style" => {
                            let style_name = attr(&e, "style:name").unwrap_or_default();
                            parser.current_style = Some(style_name);
                            parser.current_style_align = None;
                            parser.current_style_format = Style::default();
                        }
                        "style:text-properties" => {
                            if parser.current_style.is_some() {
                                let mut s = parser.current_style_format;
                                text_style(&e, &mut s);
                                parser.current_style_format = s;
                            }
                        }
                        "style:paragraph-properties" => {
                            if parser.current_style.is_some() {
                                parser.current_style_align = match attr(&e, "fo:text-align").as_deref() {
                                    Some("center") => Some(Align::Center),
                                    Some("end") | Some("right") => Some(Align::Right),
                                    Some("justify") => Some(Align::Justify),
                                    _ => parser.current_style_align,
                                };
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::End(e) => {
                let name = e.name().as_ref().to_string();
                if name == "style:style" && !in_body {
                    parser.end("style:style");
                }
                if name == "office:body" {
                    in_body = false;
                }
            }
            _ => {}
        }
    }
    drop(reader);

    // The body, in document order.
    let mut reader = Reader::from_str(&content);
    reader.config_mut().trim_text(false);
    let mut in_body = false;
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) => {
                let name = e.name().as_ref().to_string();
                if name == "office:body" {
                    in_body = true;
                }
                if in_body {
                    parser.start(&name, &e, false);
                }
            }
            Event::Empty(e) => {
                let name = e.name().as_ref().to_string();
                if in_body {
                    parser.start(&name, &e, true);
                    if name == "text:p" || name == "text:h" {
                        parser.end(&name);
                    }
                }
            }
            Event::End(e) => {
                let name = e.name().as_ref().to_string();
                if in_body {
                    parser.end(&name);
                }
                if name == "office:body" {
                    in_body = false;
                }
            }
            Event::Text(t) => {
                if in_body {
                    let raw = t.clone().into_inner();
                    let text = quick_xml::escape::unescape(&raw).map_err(err)?;
                    if !text.trim().is_empty() || parser.para.is_some() {
                        parser.text(&text);
                    }
                }
            }
            Event::GeneralRef(r) => {
                if in_body {
                    let entity = format!("&{};", r.xml10_content());
                    let text = quick_xml::escape::unescape(&entity).map_err(err)?;
                    parser.text(&text);
                }
            }
            _ => {}
        }
    }
    parser.flush_lists();

    let mut doc = std::mem::take(&mut parser.doc);
    doc.notes = parser.note_bodies.into_iter().map(|paragraphs| Note { paragraphs }).collect();
    let (title, author, language) = meta(zip);
    doc.title = title;
    doc.author = author;
    doc.language = language;
    super::model::note_skipped(&mut doc.skipped, parser.skipped_frames, "picture");
    Ok(doc)
}

/// The title, author and language from meta.xml.
fn meta<R: Read + Seek>(zip: &mut ZipArchive<R>) -> (String, String, String) {
    let Some(xml) = part(zip, "meta.xml") else {
        return Default::default();
    };
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(true);
    let (mut title, mut author, mut language) = (String::new(), String::new(), String::new());
    loop {
        match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => {
                let name = e.name().as_ref().to_string();
                if matches!(name.as_str(), "dc:title" | "dc:creator" | "dc:language") {
                    if let Ok(text) = reader.read_text(e.name()) {
                        let value = quick_xml::escape::unescape(&text.into_inner()).map(|v| v.trim().to_string()).unwrap_or_default();
                        match name.as_str() {
                            "dc:title" if title.is_empty() => title = value,
                            "dc:creator" if author.is_empty() => author = value,
                            "dc:language" if language.is_empty() => language = value,
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (title, author, language)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn odt(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = SimpleFileOptions::default();
            for (name, text) in parts {
                zip.start_file(*name, options).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        out.into_inner()
    }

    const CONTENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
  xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
  xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
  xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
  xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
  xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0"
  xmlns:xlink="http://www.w3.org/1999/xlink">
  <office:automatic-styles>
    <style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
    <style:style style:name="T2" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
    <style:style style:name="P1" style:family="paragraph"><style:paragraph-properties fo:text-align="center"/></style:style>
  </office:automatic-styles>
  <office:body><office:text>
    <text:h text:outline-level="1">Opening</text:h>
    <text:p><text:span text:style-name="T1">Bold</text:span> and <text:span text:style-name="T2">italic</text:span>.<text:note text:id="ftn1"><text:note-citation>1</text:note-citation><text:note-body><text:p>A footnote.</text:p></text:note-body></text:note></text:p>
    <text:p text:style-name="P1">Centred line</text:p>
    <text:list><text:list-item><text:p>Pear</text:p></text:list-item><text:list-item><text:p>Plum</text:p></text:list-item></text:list>
    <text:p>See <text:a xlink:href="https://example.com/">the site</text:a>.</text:p>
    <table:table><table:table-row><table:table-cell><text:p>A</text:p></table:table-cell><table:table-cell><text:p>B</text:p></table:table-cell></table:table-row></table:table>
    <text:p><draw:frame><draw:image xlink:href="Pictures/pic1.png"/></draw:frame></text:p>
  </office:text></office:body>
</office:document-content>"#;

    const META: &str = r#"<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/">
      <office:meta><dc:title>An ODT Book</dc:title><dc:creator>Ben Writer</dc:creator><dc:language>de</dc:language></office:meta></office:document-meta>"#;

    fn sample() -> Vec<u8> {
        odt(&[("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", CONTENT), ("meta.xml", META), ("Pictures/pic1.png", "\u{89}PNG\r\n\u{1a}\n")])
    }

    #[test]
    fn headings_paragraphs_and_alignment_are_read() {
        let doc = read_bytes(&sample()).unwrap();
        assert_eq!(doc.title, "An ODT Book");
        assert_eq!(doc.author, "Ben Writer");
        assert_eq!(doc.language, "de");
        assert!(matches!(&doc.blocks[0], Block::Heading { level: 1, inlines } if Doc::plain(inlines) == "Opening"));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Paragraph { align: Align::Center, inlines } if Doc::plain(inlines) == "Centred line")));
    }

    #[test]
    fn styled_spans_keep_their_formatting() {
        let doc = read_bytes(&sample()).unwrap();
        let Block::Paragraph { inlines, .. } = &doc.blocks[1] else { panic!("paragraph") };
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "Bold" && style.bold)));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "italic" && style.italic)));
    }

    #[test]
    fn lists_links_tables_pictures_and_footnotes_come_through() {
        let doc = read_bytes(&sample()).unwrap();
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::List { items, .. } if items.len() == 2)));
        let Block::Paragraph { inlines, .. } = doc.blocks.iter().find(|b| matches!(b, Block::Paragraph { inlines, .. } if Doc::plain(inlines).starts_with("See"))).unwrap() else { unreachable!() };
        assert!(inlines.iter().any(|i| matches!(i, Inline::Link { href, .. } if href == "https://example.com/")));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Table { rows } if rows.len() == 1 && rows[0].len() == 2)));
        assert_eq!(doc.images.len(), 1);
        assert_eq!(doc.notes.len(), 1);
        assert_eq!(Doc::plain(&doc.notes[0].paragraphs[0]), "A footnote.");
    }

    #[test]
    fn a_file_that_is_not_an_odt_is_reported_clearly() {
        assert!(read_bytes(b"not an odt").unwrap_err().contains("OpenDocument"));
    }
}
