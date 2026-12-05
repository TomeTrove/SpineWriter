//! Reads a Word document (.docx): paragraphs and their styles (headings, quotes), bold, italic,
//! underline, strikethrough, super and subscript, links, bulleted and numbered lists, tables,
//! footnotes, pictures and the document's title and author. Tracked insertions are kept and tracked
//! deletions dropped. Text boxes, equations and charts are left out and counted in `Doc::skipped`.

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use zip::ZipArchive;

use super::model::*;

const NOT_A_DOCX: &str = "This file is not a Word document (.docx), or it is damaged or password-protected.";

#[derive(Default, Clone, Copy)]
struct StyleInfo {
    level: Option<u8>,
    quote: bool,
}

#[derive(Default)]
struct Para {
    style: String,
    num_id: Option<String>,
    ilvl: u8,
    align: Align,
    page_break: bool,
    inlines: Vec<Inline>,
}

#[derive(Default)]
struct Run {
    style: Style,
    text: String,
}

/// The state of the reader while it walks one part of the document.
#[derive(Default)]
struct Parser {
    styles: HashMap<String, StyleInfo>,
    /// numId to abstractNumId.
    nums: HashMap<String, String>,
    /// (abstractNumId, level) to whether the list is numbered.
    formats: HashMap<(String, u8), bool>,
    /// Relationship id to (target, external).
    rels: HashMap<String, (String, bool)>,
    /// Zip name to the bytes of each picture in word/media.
    media: HashMap<String, Vec<u8>>,
    /// Footnote id to its paragraphs, read from footnotes.xml.
    footnote_texts: HashMap<String, Vec<Vec<Inline>>>,
    note_index: HashMap<String, usize>,
    image_index: HashMap<String, usize>,

    doc: Doc,
    /// The document's language, from the default run properties in styles.xml.
    language: String,
    para: Option<Para>,
    run: Option<Run>,
    in_text: bool,
    in_field: usize,
    links: Vec<(String, Vec<Inline>)>,
    list: Option<(bool, Vec<(u8, Vec<Inline>)>)>,
    table: Option<Vec<Vec<Vec<Inline>>>>,
    row: Option<Vec<Vec<Inline>>>,
    cell: Option<Vec<Inline>>,
    in_note: Option<String>,
    /// Inside text boxes and equations: their text is not part of the book.
    skip: usize,
    /// Inside a tracked deletion.
    deleted: usize,
    text_boxes: usize,
    equations: usize,
    charts: usize,
    pictures_left_out: usize,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// The value of an attribute by its name, with or without a prefix ("w:val" or "val").
fn attr(e: &BytesStart, local: &str) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        let key = a.key.as_ref();
        (key == local || key.ends_with(&format!(":{local}"))).then(|| a.unescape_value().ok().map(|v| v.into_owned())).flatten()
    })
}

/// The value of a toggle such as <w:b/> or <w:b w:val="0"/>: on unless it says so.
fn toggle_on(e: &BytesStart) -> bool {
    !matches!(attr(e, "val").as_deref(), Some("0") | Some("false") | Some("off") | Some("none"))
}

fn mime_for(name: &str) -> Option<&'static str> {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

impl Parser {
    fn push_inline(&mut self, inline: Inline) {
        if let Some((_, inlines)) = self.links.last_mut() {
            inlines.push(inline);
        } else if let Some(para) = self.para.as_mut() {
            para.inlines.push(inline);
        }
    }

    fn flush_run(&mut self) {
        if let Some(run) = self.run.take() {
            if !run.text.is_empty() && self.skip == 0 {
                self.push_inline(Inline::Text { text: run.text, style: run.style });
            }
        }
    }

    fn flush_list(&mut self) {
        if let Some((ordered, items)) = self.list.take() {
            if !items.is_empty() {
                self.doc.blocks.push(Block::List { ordered, items });
            }
        }
    }

    fn image(&mut self, rel_id: &str) {
        let Some((target, external)) = self.rels.get(rel_id).cloned() else {
            return;
        };
        if external || self.skip > 0 {
            return;
        }
        let zip_name = format!("word/{target}");
        let index = match self.image_index.get(&zip_name) {
            Some(i) => *i,
            None => {
                let Some(data) = self.media.get(&zip_name).cloned() else { return };
                let Some(media_type) = mime_for(&target) else {
                    self.pictures_left_out += 1;
                    return;
                };
                let name = format!("image{:03}.{}", self.doc.images.len() + 1, target.rsplit('.').next().unwrap_or("bin"));
                self.doc.images.push(Image { name, media_type: media_type.into(), data });
                let index = self.doc.images.len() - 1;
                self.image_index.insert(zip_name, index);
                index
            }
        };
        self.push_inline(Inline::Image(index));
    }

    fn note(&mut self, id: &str) {
        if self.skip > 0 {
            return;
        }
        let index = match self.note_index.get(id) {
            Some(i) => *i,
            None => {
                let paragraphs = self.footnote_texts.get(id).cloned().unwrap_or_default();
                self.doc.notes.push(Note { paragraphs });
                let index = self.doc.notes.len() - 1;
                self.note_index.insert(id.to_string(), index);
                index
            }
        };
        self.push_inline(Inline::NoteRef(index));
    }

    fn start(&mut self, name: &str, e: &BytesStart) {
        match name {
            "p" => {
                self.para = Some(Para::default());
            }
            "pStyle" => {
                if let Some(para) = self.para.as_mut() {
                    para.style = attr(e, "val").unwrap_or_default();
                }
            }
            "numId" => {
                if let (Some(para), Some(val)) = (self.para.as_mut(), attr(e, "val")) {
                    para.num_id = Some(val);
                }
            }
            "ilvl" => {
                if let (Some(para), Some(val)) = (self.para.as_mut(), attr(e, "val")) {
                    para.ilvl = val.parse().unwrap_or(0);
                }
            }
            "jc" => {
                if let (Some(para), Some(val)) = (self.para.as_mut(), attr(e, "val")) {
                    para.align = match val.as_str() {
                        "center" => Align::Center,
                        "right" | "end" => Align::Right,
                        "both" | "distribute" => Align::Justify,
                        _ => Align::Left,
                    };
                }
            }
            "r" => {
                self.run = Some(Run::default());
            }
            "b" | "bCs" => {
                if let Some(run) = self.run.as_mut() {
                    run.style.bold = toggle_on(e);
                }
            }
            "i" | "iCs" => {
                if let Some(run) = self.run.as_mut() {
                    run.style.italic = toggle_on(e);
                }
            }
            "u" => {
                if let Some(run) = self.run.as_mut() {
                    run.style.underline = attr(e, "val").map(|v| v != "none").unwrap_or(true);
                }
            }
            "strike" | "dstrike" => {
                if let Some(run) = self.run.as_mut() {
                    run.style.strike = toggle_on(e);
                }
            }
            "vertAlign" => {
                if let Some(run) = self.run.as_mut() {
                    match attr(e, "val").as_deref() {
                        Some("superscript") => run.style.sup = true,
                        Some("subscript") => run.style.sub = true,
                        _ => {}
                    }
                }
            }
            "t" => {
                self.in_text = true;
            }
            "tab" => {
                if let Some(run) = self.run.as_mut() {
                    run.text.push('\t');
                }
            }
            "br" => {
                if attr(e, "type").as_deref() == Some("page") {
                    if let Some(para) = self.para.as_mut() {
                        para.page_break = true;
                    }
                } else {
                    self.flush_run();
                    self.push_inline(Inline::Break);
                }
            }
            "instrText" => self.in_field += 1,
            "footnoteReference" => {
                if let Some(id) = attr(e, "id") {
                    self.flush_run();
                    self.note(&id);
                }
            }
            "blip" => {
                if let Some(id) = attr(e, "embed") {
                    self.flush_run();
                    self.image(&id);
                }
            }
            "hyperlink" => {
                self.flush_run();
                let href = match attr(e, "id") {
                    Some(rid) => match self.rels.get(&rid) {
                        Some((target, _)) => target.clone(),
                        None => String::new(),
                    },
                    None => attr(e, "anchor").map(|a| format!("#{a}")).unwrap_or_default(),
                };
                self.links.push((href, Vec::new()));
            }
            "tbl" => {
                if self.table.is_none() {
                    self.flush_list();
                    self.table = Some(Vec::new());
                }
            }
            "tr" => self.row = Some(Vec::new()),
            "tc" => self.cell = Some(Vec::new()),
            "ins" => {}
            "del" => self.deleted += 1,
            "txbxContent" => {
                self.skip += 1;
                self.text_boxes += 1;
            }
            "oMath" | "oMathPara" => {
                self.skip += 1;
                self.equations += 1;
            }
            "chart" => self.charts += 1,
            "footnote" => {
                self.in_note = attr(e, "id");
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        match name {
            "t" => self.in_text = false,
            "instrText" => self.in_field = self.in_field.saturating_sub(1),
            "r" => self.flush_run(),
            "del" => self.deleted = self.deleted.saturating_sub(1),
            "hyperlink" => {
                self.flush_run();
                if let Some((href, inlines)) = self.links.pop() {
                    self.push_inline(Inline::Link { href, inlines });
                }
            }
            "txbxContent" | "oMath" | "oMathPara" => self.skip = self.skip.saturating_sub(1),
            "p" => self.end_paragraph(),
            "tc" => {
                let cell = self.cell.take().unwrap_or_default();
                if let Some(row) = self.row.as_mut() {
                    row.push(cell);
                }
            }
            "tr" => {
                if let (Some(table), Some(row)) = (self.table.as_mut(), self.row.take()) {
                    table.push(row);
                }
            }
            "tbl" => {
                if let Some(rows) = self.table.take() {
                    if !rows.is_empty() {
                        self.doc.blocks.push(Block::Table { rows });
                    }
                }
            }
            "footnote" => self.in_note = None,
            _ => {}
        }
    }

    fn text(&mut self, text: &str) {
        if !self.in_text || self.in_field > 0 || self.deleted > 0 || self.skip > 0 {
            return;
        }
        if let Some(run) = self.run.as_mut() {
            run.text.push_str(text);
        }
    }

    fn end_paragraph(&mut self) {
        self.flush_run();
        let Some(para) = self.para.take() else { return };
        if self.skip > 0 {
            return;
        }
        if let Some(id) = self.in_note.clone() {
            let inlines = trim_inlines(para.inlines);
            if !inlines.is_empty() {
                self.footnote_texts.entry(id).or_default().push(inlines);
            }
            return;
        }
        if let Some(cell) = self.cell.as_mut() {
            let inlines = trim_inlines(para.inlines);
            if !inlines.is_empty() {
                if !cell.is_empty() {
                    cell.push(Inline::Break);
                }
                cell.extend(inlines);
            }
            return;
        }

        let style = self.styles.get(&para.style).copied().unwrap_or_default();
        let numbered = para.num_id.as_ref().and_then(|num| self.nums.get(num).cloned()).map(|abs| {
            self.formats.get(&(abs, para.ilvl)).copied().unwrap_or(false)
        });
        let inlines = trim_inlines(para.inlines);
        if let Some(ordered) = numbered {
            if !inlines.is_empty() {
                match self.list.as_mut() {
                    Some((o, items)) if *o == ordered => items.push((para.ilvl, inlines)),
                    _ => {
                        self.flush_list();
                        self.list = Some((ordered, vec![(para.ilvl, inlines)]));
                    }
                }
            }
        } else {
            self.flush_list();
            if !inlines.is_empty() {
                if let Some(level) = style.level {
                    self.doc.blocks.push(Block::Heading { level, inlines });
                } else if style.quote {
                    self.doc.blocks.push(Block::Quote { inlines });
                } else {
                    self.doc.blocks.push(Block::Paragraph { inlines, align: para.align });
                }
            }
        }
        if para.page_break {
            self.flush_list();
            self.doc.blocks.push(Block::PageBreak);
        }
    }

    /// Walks one XML part, calling the handlers for each element and text.
    fn walk(&mut self, xml: &str) -> Result<(), String> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(false);
        loop {
            match reader.read_event().map_err(err)? {
                Event::Eof => break,
                Event::Start(e) => {
                    let name = e.local_name().as_ref().to_string();
                    self.start(&name, &e);
                }
                Event::Empty(e) => {
                    let name = e.local_name().as_ref().to_string();
                    self.start(&name, &e);
                    if name == "p" {
                        self.end("p");
                    }
                }
                Event::End(e) => {
                    let name = e.local_name().as_ref().to_string();
                    self.end(&name);
                }
                Event::Text(t) => {
                    let raw = t.clone().into_inner();
                    let text = quick_xml::escape::unescape(&raw).map_err(err)?;
                    self.text(&text);
                }
                Event::GeneralRef(r) => {
                    let entity = format!("&{};", r.xml10_content());
                    let text = quick_xml::escape::unescape(&entity).map_err(err)?;
                    self.text(&text);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Removes the spaces at the start and end of a paragraph's text, and drops empty text.
fn trim_inlines(mut inlines: Vec<Inline>) -> Vec<Inline> {
    if let Some(Inline::Text { text, .. }) = inlines.first_mut() {
        *text = text.trim_start().to_string();
    }
    if let Some(Inline::Text { text, .. }) = inlines.last_mut() {
        *text = text.trim_end().to_string();
    }
    inlines.retain(|i| !matches!(i, Inline::Text { text, .. } if text.is_empty()));
    inlines
}

/// Reads a .docx file from disk.
pub fn read(path: &Path) -> Result<Doc, String> {
    let bytes = std::fs::read(path).map_err(err)?;
    read_bytes(&bytes)
}

/// Reads a .docx file from its bytes.
pub fn read_bytes(bytes: &[u8]) -> Result<Doc, String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| NOT_A_DOCX.to_string())?;
    read_archive(&mut zip)
}

fn part<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<String> {
    let mut file = zip.by_name(name).ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}

fn read_archive<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<Doc, String> {
    let document = part(zip, "word/document.xml").ok_or_else(|| NOT_A_DOCX.to_string())?;
    let mut parser = Parser::default();

    if let Some(styles) = part(zip, "word/styles.xml") {
        read_styles(&styles, &mut parser)?;
    }
    if let Some(numbering) = part(zip, "word/numbering.xml") {
        read_numbering(&numbering, &mut parser)?;
    }
    if let Some(rels) = part(zip, "word/_rels/document.xml.rels") {
        read_rels(&rels, &mut parser)?;
    }
    let media_names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|name| name.into_owned()))
        .filter(|n| n.starts_with("word/media/"))
        .collect();
    for name in media_names {
        if let Ok(mut file) = zip.by_name(&name) {
            let mut data = Vec::new();
            if file.read_to_end(&mut data).is_ok() {
                parser.media.insert(name, data);
            }
        }
    }

    // Footnotes are read first, so a reference can be given its text.
    if let Some(footnotes) = part(zip, "word/footnotes.xml") {
        parser.walk(&footnotes)?;
        parser.doc = Doc::default();
    }
    parser.para = None;
    parser.walk(&document)?;
    parser.flush_list();

    let mut doc = std::mem::take(&mut parser.doc);
    let (title, author) = core_properties(zip);
    doc.title = title;
    doc.author = author;
    doc.language = parser.language.clone();

    note_skipped(&mut doc.skipped, parser.text_boxes, "text box");
    note_skipped(&mut doc.skipped, parser.equations, "equation");
    note_skipped(&mut doc.skipped, parser.charts, "chart");
    note_skipped(&mut doc.skipped, parser.pictures_left_out, "picture");
    Ok(doc)
}

fn read_styles(xml: &str, parser: &mut Parser) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut current: Option<(String, StyleInfo)> = None;
    let mut name = String::new();
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                let local = e.local_name().as_ref().to_string();
                match local.as_str() {
                    "style" => {
                        let id = attr(&e, "styleId").unwrap_or_default();
                        current = Some((id, StyleInfo::default()));
                        name.clear();
                    }
                    "name" => {
                        if current.is_some() {
                            name = attr(&e, "val").unwrap_or_default().to_ascii_lowercase();
                        }
                    }
                    "outlineLvl" => {
                        if let (Some((_, info)), Some(val)) = (current.as_mut(), attr(&e, "val")) {
                            if let Ok(n) = val.parse::<u8>() {
                                if n < 9 {
                                    info.level = Some(n + 1);
                                }
                            }
                        }
                    }
                    "lang" => {
                        if parser.language.is_empty() {
                            if let Some(val) = attr(&e, "val") {
                                parser.language = val;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::End(e) if e.local_name().as_ref() == "style" => {
                if let Some((id, mut info)) = current.take() {
                    if let Some(n) = name.strip_prefix("heading ").and_then(|n| n.trim().parse::<u8>().ok()) {
                        info.level = Some(n.clamp(1, 6));
                    } else if name == "title" {
                        info.level = Some(1);
                    }
                    info.quote = name.contains("quote");
                    parser.styles.insert(id, info);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn read_numbering(xml: &str, parser: &mut Parser) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut abstract_id: Option<String> = None;
    let mut level: Option<u8> = None;
    let mut num_id: Option<String> = None;
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                "abstractNum" => abstract_id = attr(&e, "abstractNumId"),
                "lvl" => level = attr(&e, "ilvl").and_then(|v| v.parse().ok()),
                "numFmt" => {
                    if let (Some(abs), Some(lvl)) = (abstract_id.clone(), level) {
                        let ordered = !matches!(attr(&e, "val").as_deref(), Some("bullet") | Some("none"));
                        parser.formats.insert((abs, lvl), ordered);
                    }
                }
                "num" => num_id = attr(&e, "numId"),
                "abstractNumId" => {
                    if let (Some(num), Some(abs)) = (num_id.clone(), attr(&e, "val")) {
                        parser.nums.insert(num, abs);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    Ok(())
}

fn read_rels(xml: &str, parser: &mut Parser) -> Result<(), String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "Relationship" => {
                if let Some(id) = attr(&e, "Id") {
                    let target = attr(&e, "Target").unwrap_or_default();
                    let external = attr(&e, "TargetMode").as_deref() == Some("External");
                    parser.rels.insert(id, (target, external));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The title and author from docProps/core.xml, when there is one.
fn core_properties<R: Read + Seek>(zip: &mut ZipArchive<R>) -> (String, String) {
    let Some(xml) = part(zip, "docProps/core.xml") else {
        return (String::new(), String::new());
    };
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(true);
    let (mut title, mut author) = (String::new(), String::new());
    loop {
        match reader.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => {
                let local = e.local_name().as_ref().to_string();
                if local == "title" || local == "creator" {
                    if let Ok(text) = reader.read_text(e.name()) {
                        let value = quick_xml::escape::unescape(&text.into_inner()).map(|v| v.trim().to_string()).unwrap_or_default();
                        if local == "title" && title.is_empty() {
                            title = value;
                        } else if local == "creator" && author.is_empty() {
                            author = value;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    (title, author)
}

/// Counts skipped things into the list the user sees, for example "2 text boxes".
fn note_skipped(skipped: &mut Vec<String>, count: usize, what: &str) {
    super::model::note_skipped(skipped, count, what);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    /// Builds a .docx in memory from named parts.
    fn docx(parts: &[(&str, &str)]) -> Vec<u8> {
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

    const STYLES: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:docDefaults><w:rPrDefault><w:rPr><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault></w:docDefaults>
      <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
      <w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style>
      <w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/></w:style>
      <w:style w:type="paragraph" w:styleId="Chapter"><w:name w:val="Chapter Title"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
    </w:styles>"#;

    const NUMBERING: &str = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum>
      <w:abstractNum w:abstractNumId="1"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl></w:abstractNum>
      <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
      <w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>
    </w:numbering>"#;

    const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
      <Relationship Id="rIdLink" Type="hyperlink" Target="https://example.com/page" TargetMode="External"/>
      <Relationship Id="rIdPic" Type="image" Target="media/image1.png"/>
    </Relationships>"#;

    const CORE: &str = r#"<cp:coreProperties xmlns:cp="x" xmlns:dc="http://purl.org/dc/elements/1.1/">
      <dc:title>The Test Book</dc:title><dc:creator>Ann Writer</dc:creator></cp:coreProperties>"#;

    const FOOTNOTES: &str = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:footnote w:id="-1"><w:p><w:r><w:t>separator</w:t></w:r></w:p></w:footnote>
      <w:footnote w:id="1"><w:p><w:r><w:t>A note about it.</w:t></w:r></w:p></w:footnote>
    </w:footnotes>"#;

    fn document(body: &str) -> String {
        format!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
            <w:body>{body}</w:body></w:document>"#
        )
    }

    fn sample() -> Vec<u8> {
        let body = r#"
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter One</w:t></w:r></w:p>
          <w:p><w:r><w:t xml:space="preserve">Some </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t> and italic</w:t></w:r><w:r><w:t>.</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>2</w:t></w:r></w:p>
          <w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:hyperlink r:id="rIdLink"><w:r><w:t>a link</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> here</w:t></w:r></w:p>
          <w:p><w:pPr><w:pStyle w:val="Quote"/></w:pPr><w:r><w:t>Quoted words.</w:t></w:r></w:p>
          <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Apples</w:t></w:r></w:p>
          <w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Green</w:t></w:r></w:p>
          <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>First step</w:t></w:r></w:p>
          <w:p><w:r><w:t>Tracked </w:t></w:r><w:ins w:id="1"><w:r><w:t>inserted</w:t></w:r></w:ins><w:del w:id="2"><w:r><w:delText>removed</w:delText></w:r></w:del><w:r><w:t> end.</w:t></w:r></w:p>
          <w:p><w:r><w:t>Look</w:t></w:r><w:r><w:drawing><a:blip r:embed="rIdPic"/></w:drawing></w:r><w:r><w:t>.</w:t></w:r></w:p>
          <w:p><w:r><w:t>Check this</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>
          <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr>
                 <w:tr><w:tc><w:p><w:r><w:t>A2</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
          <w:p><w:r><w:t>Boxed</w:t></w:r><w:r><w:drawing><wp:inline xmlns:wp="x"><a:graphic><a:graphicData><wps:txbx xmlns:wps="y"><w:txbxContent><w:p><w:r><w:t>hidden box text</w:t></w:r></w:p></w:txbxContent></wps:txbx></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
        "#;
        docx(&[
            ("word/document.xml", &document(body)),
            ("word/styles.xml", STYLES),
            ("word/numbering.xml", NUMBERING),
            ("word/_rels/document.xml.rels", RELS),
            ("word/media/image1.png", "\u{89}PNG\r\n\u{1a}\n0000"),
            ("word/footnotes.xml", FOOTNOTES),
            ("docProps/core.xml", CORE),
        ])
    }

    #[test]
    fn headings_quotes_and_paragraphs_come_through_with_their_styles() {
        let doc = read_bytes(&sample()).unwrap();
        assert_eq!(doc.title, "The Test Book");
        assert_eq!(doc.author, "Ann Writer");
        assert_eq!(doc.language, "en-GB");
        assert!(matches!(&doc.blocks[0], Block::Heading { level: 1, inlines } if Doc::plain(inlines) == "Chapter One"));
        assert!(matches!(&doc.blocks[2], Block::Paragraph { align: Align::Center, .. }));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Quote { inlines } if Doc::plain(inlines) == "Quoted words.")));
    }

    #[test]
    fn bold_italic_and_superscript_runs_keep_their_style() {
        let doc = read_bytes(&sample()).unwrap();
        let Block::Paragraph { inlines, .. } = &doc.blocks[1] else { panic!("second block is a paragraph") };
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "bold" && style.bold)));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == " and italic" && style.italic)));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "2" && style.sup)));
    }

    #[test]
    fn hyperlinks_point_at_their_target() {
        let doc = read_bytes(&sample()).unwrap();
        let Block::Paragraph { inlines, .. } = &doc.blocks[2] else { panic!("third block is a paragraph") };
        assert!(inlines.iter().any(|i| matches!(i, Inline::Link { href, .. } if href == "https://example.com/page")));
    }

    #[test]
    fn bulleted_and_numbered_lists_nest_and_separate() {
        let doc = read_bytes(&sample()).unwrap();
        let lists: Vec<&Block> = doc.blocks.iter().filter(|b| matches!(b, Block::List { .. })).collect();
        assert_eq!(lists.len(), 2, "a bulleted list and a numbered list");
        let Block::List { ordered, items } = lists[0] else { unreachable!() };
        assert!(!ordered);
        assert_eq!(items.iter().map(|(d, _)| *d).collect::<Vec<_>>(), vec![0, 1]);
        let Block::List { ordered, .. } = lists[1] else { unreachable!() };
        assert!(ordered);
    }

    #[test]
    fn tracked_insertions_are_kept_and_deletions_are_dropped() {
        let doc = read_bytes(&sample()).unwrap();
        let text = doc.blocks.iter().find_map(|b| match b {
            Block::Paragraph { inlines, .. } if Doc::plain(inlines).starts_with("Tracked") => Some(Doc::plain(inlines)),
            _ => None,
        });
        assert_eq!(text.as_deref(), Some("Tracked inserted end."));
    }

    #[test]
    fn tables_hold_their_cells() {
        let doc = read_bytes(&sample()).unwrap();
        let rows = doc.blocks.iter().find_map(|b| match b {
            Block::Table { rows } => Some(rows),
            _ => None,
        });
        let rows = rows.expect("a table");
        assert_eq!(rows.len(), 2);
        assert_eq!(Doc::plain(&rows[1][1]), "B2");
    }

    #[test]
    fn pictures_are_kept_and_footnotes_are_linked() {
        let doc = read_bytes(&sample()).unwrap();
        assert_eq!(doc.images.len(), 1);
        assert_eq!(doc.images[0].media_type, "image/png");
        assert_eq!(doc.notes.len(), 1);
        assert_eq!(Doc::plain(&doc.notes[0].paragraphs[0]), "A note about it.");
    }

    #[test]
    fn text_boxes_and_equations_are_skipped_and_reported() {
        let doc = read_bytes(&sample()).unwrap();
        let everything: String = doc.blocks.iter().map(|b| format!("{b:?}")).collect();
        assert!(!everything.contains("hidden box text"));
        assert!(doc.skipped.iter().any(|s| s == "1 text box"), "{:?}", doc.skipped);
    }

    #[test]
    fn a_file_that_is_not_a_zip_is_reported_clearly() {
        let err = read_bytes(b"this is not a word document").unwrap_err();
        assert!(err.contains("not a Word document"), "{err}");
    }
}
