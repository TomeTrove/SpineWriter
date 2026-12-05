//! Reads an RTF file: paragraphs, bold, italic, underline, strikethrough, super and subscript, headings
//! (from the stylesheet's outline levels), alignment, tables, pictures (PNG and JPEG), footnotes, and the
//! title and author from the document information. Characters are read as Windows-1252 unless a
//! `\u` Unicode escape gives them directly; other code pages are read as Latin-1.

use std::collections::HashMap;
use std::path::Path;

use super::model::*;

const NOT_RTF: &str = "This file is not an RTF document, or it is damaged.";

/// What a group is for, when it is not ordinary text.
#[derive(Clone, Copy, PartialEq)]
enum Dest {
    Body,
    /// Skipped entirely (fonts, colours, headers, and anything else we do not read).
    Skip,
    Stylesheet,
    Info,
    Title,
    Author,
    Picture,
    Footnote,
}

#[derive(Clone)]
struct Group {
    style: Style,
    dest: Dest,
    /// Bytes to skip after a \u escape (the fallback character count).
    uc: usize,
    /// For a picture group: "png" or "jpeg".
    picture: Option<&'static str>,
    /// For a stylesheet entry: the style number being defined.
    style_number: Option<u32>,
}

pub(crate) fn cp1252(byte: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x008D, 0x017D, 0x008F,
        0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
    ];
    if (0x80..=0x9F).contains(&byte) {
        char::from_u32(HIGH[(byte - 0x80) as usize] as u32).unwrap_or('?')
    } else {
        byte as char
    }
}

fn hex_bytes(text: &str) -> Vec<u8> {
    let digits: Vec<u8> = text.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    digits
        .chunks(2)
        .filter(|c| c.len() == 2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap_or("0"), 16).unwrap_or(0))
        .collect()
}

#[derive(Default)]
struct Reader {
    groups: Vec<Group>,
    /// Outline levels of stylesheet entries, by style number.
    outline: HashMap<u32, u8>,
    /// The style number of the current paragraph (\s), and its heading level if it has one.
    para_style: Option<u32>,
    para: Vec<Inline>,
    run: String,
    run_style: Style,
    align: Align,
    in_table: bool,
    row: Vec<Vec<Inline>>,
    table_rows: Vec<Vec<Vec<Inline>>>,
    title: String,
    author: String,
    pict_hex: String,
    notes: Vec<Note>,
    note_para: Vec<Inline>,
    /// Pictures, by the order they were read.
    images: Vec<Image>,
    skipped_pictures: usize,
    /// Fallback characters still to skip after a \u escape.
    pending_skip: usize,
    doc: Doc,
}

impl Reader {
    fn group(&self) -> &Group {
        self.groups.last().expect("the document group is always open")
    }

    fn group_mut(&mut self) -> &mut Group {
        self.groups.last_mut().expect("the document group is always open")
    }

    fn flush_run(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let text = std::mem::take(&mut self.run);
        let style = self.run_style;
        let target = if self.group().dest == Dest::Footnote { &mut self.note_para } else { &mut self.para };
        target.push(Inline::Text { text, style });
    }

    fn set_style(&mut self, change: impl FnOnce(&mut Style)) {
        self.flush_run();
        let g = self.group_mut();
        change(&mut g.style);
        self.run_style = self.group().style;
    }

    fn push_text(&mut self, ch: char) {
        match self.group().dest {
            Dest::Title => self.title.push(ch),
            Dest::Author => self.author.push(ch),
            Dest::Picture => self.pict_hex.push(ch),
            Dest::Body | Dest::Footnote => {
                if self.run_style != self.group().style {
                    self.flush_run();
                    self.run_style = self.group().style;
                }
                self.run.push(ch);
            }
            Dest::Skip | Dest::Stylesheet | Dest::Info => {}
        }
    }

    fn end_paragraph(&mut self) {
        self.flush_run();
        let inlines = trim(std::mem::take(&mut self.para));
        if self.group().dest == Dest::Footnote {
            return;
        }
        if self.in_table {
            // Paragraph text inside a cell is kept for the cell.
            if !inlines.is_empty() {
                let cell = self.row.last_mut();
                match cell {
                    Some(cell) => cell.extend(inlines),
                    None => self.row.push(inlines),
                }
            }
            return;
        }
        self.flush_table();
        if inlines.is_empty() {
            return;
        }
        let level = self.para_style.and_then(|n| self.outline.get(&n).copied());
        match level {
            Some(level) => self.doc.blocks.push(Block::Heading { level, inlines }),
            None => self.doc.blocks.push(Block::Paragraph { inlines, align: self.align }),
        }
    }

    fn flush_table(&mut self) {
        if !self.table_rows.is_empty() {
            let rows = std::mem::take(&mut self.table_rows);
            self.doc.blocks.push(Block::Table { rows });
        }
    }

    fn control(&mut self, word: &str, param: Option<i64>) {
        // The destinations that change how the group's text is read.
        match word {
            "fonttbl" | "colortbl" | "header" | "footer" | "headerl" | "headerr" | "footerl" | "footerr" | "pgdsctbl" | "listtable" | "listoverridetable" | "rsidtbl" | "generator" | "filetbl" | "xmlnstbl" => {
                self.group_mut().dest = Dest::Skip;
            }
            "stylesheet" => self.group_mut().dest = Dest::Stylesheet,
            "info" => self.group_mut().dest = Dest::Info,
            "title" if self.group().dest == Dest::Info => self.group_mut().dest = Dest::Title,
            "author" if self.group().dest == Dest::Info => self.group_mut().dest = Dest::Author,
            "pict" => {
                self.group_mut().dest = Dest::Picture;
                self.pict_hex.clear();
            }
            "pngblip" => {
                if self.group().dest == Dest::Picture {
                    self.group_mut().picture = Some("png");
                }
            }
            "jpegblip" | "jpgblip" => {
                if self.group().dest == Dest::Picture {
                    self.group_mut().picture = Some("jpeg");
                }
            }
            "footnote" => {
                self.flush_run();
                self.group_mut().dest = Dest::Footnote;
                self.note_para.clear();
            }
            "s" => {
                if self.group().dest == Dest::Stylesheet {
                    self.group_mut().style_number = param.map(|p| p as u32);
                } else {
                    self.para_style = param.map(|p| p as u32);
                }
            }
            "outlinelevel" => {
                if self.group().dest == Dest::Stylesheet {
                    if let (Some(n), Some(p)) = (self.group().style_number, param) {
                        self.outline.insert(n, (p.clamp(0, 5) + 1) as u8);
                    }
                }
            }
            "pard" => {
                self.end_paragraph_if_text();
                self.align = Align::Left;
                self.para_style = None;
                self.in_table = false;
            }
            "par" => self.end_paragraph(),
            "line" => {
                self.flush_run();
                self.para.push(Inline::Break);
            }
            "intbl" => self.in_table = true,
            "trowd" => {
                self.in_table = true;
                self.row.clear();
            }
            "cell" => {
                self.flush_run();
                let cell = trim(std::mem::take(&mut self.para));
                self.row.push(cell);
            }
            "row" => {
                self.flush_run();
                let row = std::mem::take(&mut self.row);
                if !row.is_empty() {
                    self.table_rows.push(row);
                }
                self.in_table = true;
            }
            "tab" => self.push_text('\t'),
            "qc" => self.align = Align::Center,
            "qr" => self.align = Align::Right,
            "qj" => self.align = Align::Justify,
            "ql" => self.align = Align::Left,
            "b" => self.set_style(|s| s.bold = param != Some(0)),
            "i" => self.set_style(|s| s.italic = param != Some(0)),
            "ul" => self.set_style(|s| s.underline = param != Some(0)),
            "ulnone" => self.set_style(|s| s.underline = false),
            "strike" => self.set_style(|s| s.strike = param != Some(0)),
            "super" => self.set_style(|s| {
                s.sup = true;
                s.sub = false;
            }),
            "sub" => self.set_style(|s| {
                s.sub = true;
                s.sup = false;
            }),
            "nosupersub" => self.set_style(|s| {
                s.sup = false;
                s.sub = false;
            }),
            "plain" => self.set_style(|s| *s = Style::default()),
            "uc" => {
                if let Some(p) = param {
                    self.group_mut().uc = p.max(0) as usize;
                }
            }
            "u" => {
                if let Some(p) = param {
                    let code = if p < 0 { (p + 65536) as u32 } else { p as u32 };
                    if let Some(ch) = char::from_u32(code) {
                        self.push_text(ch);
                    }
                    // Skip the fallback characters that follow (the \uc count).
                    let skip = self.group().uc;
                    self.pending_skip = skip;
                }
            }
            "emdash" => self.push_text('\u{2014}'),
            "endash" => self.push_text('\u{2013}'),
            "lquote" => self.push_text('\u{2018}'),
            "rquote" => self.push_text('\u{2019}'),
            "ldblquote" => self.push_text('\u{201C}'),
            "rdblquote" => self.push_text('\u{201D}'),
            "bullet" => self.push_text('\u{2022}'),
            "enspace" | "emspace" => self.push_text(' '),
            _ => {}
        }
    }

    fn end_paragraph_if_text(&mut self) {
        if !self.para.is_empty() {
            self.end_paragraph();
        }
    }

    fn close_group(&mut self) {
        if self.groups.len() <= 1 {
            return;
        }
        let closing = self.groups.pop().expect("checked above");
        match closing.dest {
            Dest::Picture => {
                let bytes = hex_bytes(&self.pict_hex);
                self.pict_hex.clear();
                match closing.picture {
                    Some(kind) if !bytes.is_empty() => {
                        self.images.push(Image {
                            name: format!("image{:03}.{}", self.images.len() + 1, if kind == "png" { "png" } else { "jpg" }),
                            media_type: if kind == "png" { "image/png".into() } else { "image/jpeg".into() },
                            data: bytes,
                        });
                        let index = self.images.len() - 1;
                        self.flush_run();
                        self.para.push(Inline::Image(index));
                    }
                    _ => self.skipped_pictures += 1,
                }
            }
            Dest::Footnote => {
                self.flush_run();
                let note = Note { paragraphs: vec![trim(std::mem::take(&mut self.note_para))] };
                self.notes.push(note);
                let index = self.notes.len() - 1;
                self.para.push(Inline::NoteRef(index));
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

/// Reads an RTF file from disk.
pub fn read(path: &Path) -> Result<Doc, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    read_bytes(&bytes)
}

/// Reads an RTF file from its bytes.
pub fn read_bytes(bytes: &[u8]) -> Result<Doc, String> {
    if !bytes.starts_with(b"{\\rtf") {
        return Err(NOT_RTF.to_string());
    }
    let mut r = Reader { groups: vec![Group { style: Style::default(), dest: Dest::Body, uc: 1, picture: None, style_number: None }], ..Default::default() };
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if r.pending_skip > 0 {
            // The fallback characters of a \u escape are not shown. An escape such as \'hh is one character.
            if b == b'\\' && bytes.get(i + 1) == Some(&b'\'') {
                r.pending_skip -= 1;
                i += 4;
                continue;
            }
            if b == b'\\' || b == b'{' || b == b'}' {
                r.pending_skip = 0;
            } else {
                r.pending_skip -= 1;
                i += 1;
                continue;
            }
        }
        match b {
            b'{' => {
                let inherited = r.group().clone();
                r.groups.push(inherited);
                i += 1;
            }
            b'}' => {
                r.flush_run();
                r.close_group();
                i += 1;
            }
            b'\\' => {
                i += 1;
                let Some(&next) = bytes.get(i) else { break };
                match next {
                    b'\\' | b'{' | b'}' => {
                        r.push_text(next as char);
                        i += 1;
                    }
                    b'\'' => {
                        let hex = bytes.get(i + 1..i + 3).unwrap_or(&[]);
                        let value = std::str::from_utf8(hex).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(b'?');
                        r.push_text(cp1252(value));
                        i += 3;
                    }
                    b'*' => {
                        // An ignorable destination: unknown ones are skipped with their group.
                        i += 1;
                        let mut name = String::new();
                        while i < bytes.len() && bytes[i] == b' ' {
                            i += 1;
                        }
                        if bytes.get(i) == Some(&b'\\') {
                            i += 1;
                            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                                name.push(bytes[i] as char);
                                i += 1;
                            }
                        }
                        if !matches!(name.as_str(), "footnote" | "pntext" | "pn") {
                            r.group_mut().dest = Dest::Skip;
                        }
                    }
                    b'\n' | b'\r' => {
                        i += 1;
                        // A line break written in the file is a space in the text.
                        r.push_text(' ');
                    }
                    c if c.is_ascii_alphabetic() => {
                        let start = i;
                        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                            i += 1;
                        }
                        let word = std::str::from_utf8(&bytes[start..i]).unwrap_or("").to_string();
                        let mut param: Option<i64> = None;
                        let neg = bytes.get(i) == Some(&b'-');
                        let digits_start = if neg { i + 1 } else { i };
                        let mut j = digits_start;
                        while j < bytes.len() && bytes[j].is_ascii_digit() {
                            j += 1;
                        }
                        if j > digits_start {
                            let n: i64 = std::str::from_utf8(&bytes[digits_start..j]).unwrap_or("0").parse().unwrap_or(0);
                            param = Some(if neg { -n } else { n });
                            i = j;
                        }
                        // A single space after a control word is part of the word, not text.
                        if bytes.get(i) == Some(&b' ') {
                            i += 1;
                        }
                        r.control(&word, param);
                    }
                    _ => {
                        // A control symbol such as \~ or \-: a non-breaking space or hyphen.
                        if next == b'~' {
                            r.push_text('\u{a0}');
                        } else if next == b'_' {
                            r.push_text('-');
                        }
                        i += 1;
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                r.push_text(cp1252(b));
                i += 1;
            }
        }
    }
    r.flush_run();
    r.end_paragraph();
    r.flush_table();

    let mut doc = std::mem::take(&mut r.doc);
    doc.title = r.title.trim().to_string();
    doc.author = r.author.trim().to_string();
    doc.images = r.images;
    doc.notes = r.notes;
    if r.skipped_pictures > 0 {
        super::model::note_skipped(&mut doc.skipped, r.skipped_pictures, "picture");
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r"{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0 Times;}}{\info{\title Old Tale}{\author Cara Scribe}}
{\stylesheet{\s1 \outlinelevel0 heading 1;}{\s2 \outlinelevel1 heading 2;}}
\pard\s1 Chapter One\par
\pard Some {\b bold} and {\i italic} and {\ul under}.{\super 2}\par
\pard\qc Centred \'e9t\'e9\par
\pard Smart \u8220?quotes\u8221? and a dash\emdash here.\par
\pard\s2 A section\par
\pard Pict next{\pict\pngblip 89504e470d0a1a0a}\par
\pard Note here{\footnote A footnote text.}\par
\trowd\intbl A1\cell B1\cell\row
\trowd\intbl A2\cell B2\cell\row
\pard After the table.\par
}";

    fn parse(text: &str) -> Doc {
        read_bytes(text.as_bytes()).unwrap()
    }

    #[test]
    fn headings_come_from_the_stylesheet_and_title_and_author_from_info() {
        let doc = parse(SAMPLE);
        assert_eq!(doc.title, "Old Tale");
        assert_eq!(doc.author, "Cara Scribe");
        assert!(matches!(&doc.blocks[0], Block::Heading { level: 1, inlines } if Doc::plain(inlines) == "Chapter One"));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Heading { level: 2, inlines } if Doc::plain(inlines) == "A section")));
    }

    #[test]
    fn styles_and_alignment_come_through() {
        let doc = parse(SAMPLE);
        let para = doc.blocks.iter().find(|b| matches!(b, Block::Paragraph { inlines, .. } if Doc::plain(inlines).starts_with("Some"))).unwrap();
        let Block::Paragraph { inlines, .. } = para else { unreachable!() };
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "bold" && style.bold)));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "italic" && style.italic)));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Text { text, style } if text == "2" && style.sup)));
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::Paragraph { align: Align::Center, inlines } if Doc::plain(inlines).starts_with("Centred é"))));
    }

    #[test]
    fn unicode_escapes_and_symbols_are_read() {
        let doc = parse(SAMPLE);
        let para = doc.blocks.iter().find(|b| matches!(b, Block::Paragraph { inlines, .. } if Doc::plain(inlines).starts_with("Smart"))).unwrap();
        let Block::Paragraph { inlines, .. } = para else { unreachable!() };
        assert_eq!(Doc::plain(inlines), "Smart “quotes” and a dash—here.");
    }

    #[test]
    fn tables_hold_their_cells() {
        let doc = parse(SAMPLE);
        let rows = doc.blocks.iter().find_map(|b| match b {
            Block::Table { rows } => Some(rows),
            _ => None,
        });
        let rows = rows.expect("a table");
        assert_eq!(rows.len(), 2);
        assert_eq!(Doc::plain(&rows[0][1]), "B1");
    }

    #[test]
    fn a_picture_is_kept_and_a_footnote_is_linked() {
        let doc = parse(SAMPLE);
        assert_eq!(doc.images.len(), 1);
        assert_eq!(doc.images[0].media_type, "image/png");
        assert_eq!(doc.notes.len(), 1);
        assert_eq!(Doc::plain(&doc.notes[0].paragraphs[0]), "A footnote text.");
    }

    #[test]
    fn a_file_that_is_not_rtf_is_reported_clearly() {
        assert!(read_bytes(b"plain text").unwrap_err().contains("not an RTF"));
    }
}

