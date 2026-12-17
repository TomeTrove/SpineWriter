//! Conversion between [`Document`] and XHTML (the on-disk format of EPUB chapters).
//!
//! Writing is canonical. Reading is lossless: an element the model cannot
//! represent exactly (unknown markup, or structure it cannot hold) is stored as
//! [`Block::Raw`] with its original XML. Reading is also tolerant of the XHTML
//! found in real books: HTML entities such as `&nbsp;` and void elements written
//! without a slash (`<br>`) are accepted.

use crate::model::{attr, normalize_runs, Attrs, Block, Document, Marks, Run, ANCHOR_CHAR};
use quick_xml::escape::escape;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::borrow::Cow;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "XHTML parse error: {}", self.0)
    }
}

impl std::error::Error for ParseError {}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Serialises a document as a complete XHTML chapter file.
pub fn to_xhtml(doc: &Document) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n");
    out.push_str("<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"");
    out.push_str(&attrs_str(&doc.html_attrs));
    out.push_str(">\n<head>\n<meta charset=\"utf-8\"/>\n<title>");
    out.push_str(&escape(doc.title.as_str()));
    out.push_str("</title>\n");
    for href in &doc.stylesheets {
        out.push_str(&format!(
            "<link rel=\"stylesheet\" type=\"text/css\" href=\"{}\"/>\n",
            escape(href.as_str())
        ));
    }
    out.push_str("</head>\n<body");
    out.push_str(&attrs_str(&doc.body_attrs));
    out.push_str(">\n");
    write_blocks(&mut out, &doc.blocks);
    out.push_str("</body>\n</html>\n");
    out
}

#[derive(PartialEq, Clone, Copy)]
enum Group {
    None,
    List(bool),
    Quote,
}

fn group_of(block: &Block) -> Group {
    match block {
        Block::Quote { .. } => Group::Quote,
        Block::ListItem { ordered, .. } => Group::List(*ordered),
        _ => Group::None,
    }
}

fn open_group(out: &mut String, group: Group) {
    match group {
        Group::None => {}
        Group::List(true) => out.push_str("<ol>\n"),
        Group::List(false) => out.push_str("<ul>\n"),
        Group::Quote => out.push_str("<blockquote>\n"),
    }
}

fn close_group(out: &mut String, group: Group) {
    match group {
        Group::None => {}
        Group::List(true) => out.push_str("</ol>\n"),
        Group::List(false) => out.push_str("</ul>\n"),
        Group::Quote => out.push_str("</blockquote>\n"),
    }
}

fn write_blocks(out: &mut String, blocks: &[Block]) {
    let mut group = Group::None;
    for block in blocks {
        let wanted = group_of(block);
        if wanted != group {
            close_group(out, group);
            open_group(out, wanted);
            group = wanted;
        }
        match block {
            Block::Paragraph { runs, attrs } => {
                out.push_str(&format!("<p{}>", attrs_str(attrs)));
                write_runs(out, runs);
                out.push_str("</p>\n");
            }
            Block::Quote { runs, attrs } => {
                out.push_str(&format!("<p{}>", attrs_str(attrs)));
                write_runs(out, runs);
                out.push_str("</p>\n");
            }
            Block::Heading { level, runs, attrs } => {
                let l = (*level).clamp(1, 6);
                out.push_str(&format!("<h{l}{}>", attrs_str(attrs)));
                write_runs(out, runs);
                out.push_str(&format!("</h{l}>\n"));
            }
            Block::ListItem { runs, attrs, .. } => {
                out.push_str(&format!("<li{}>", attrs_str(attrs)));
                write_runs(out, runs);
                out.push_str("</li>\n");
            }
            Block::Cell { header, runs, attrs } => {
                let tag = if *header { "th" } else { "td" };
                out.push_str(&format!("<{tag}{}>", attrs_str(attrs)));
                write_runs(out, runs);
                out.push_str(&format!("</{tag}>\n"));
            }
            Block::Image { src, alt, attrs } => {
                out.push_str(&format!(
                    "<img src=\"{}\" alt=\"{}\"{}/>\n",
                    escape(src.as_str()),
                    escape(alt.as_str()),
                    attrs_str(attrs)
                ));
            }
            Block::HorizontalRule => out.push_str("<hr/>\n"),
            Block::CodeBlock(code) => {
                out.push_str(&format!("<pre><code>{}</code></pre>\n", escape(code.as_str())));
            }
            Block::GroupStart { tag, attrs } => {
                out.push_str(&format!("<{tag}{}>\n", attrs_str(attrs)));
            }
            Block::GroupEnd { tag } => out.push_str(&format!("</{tag}>\n")),
            Block::Raw(xml) => {
                out.push_str(xml);
                out.push('\n');
            }
        }
    }
    close_group(out, group);
}

fn write_runs(out: &mut String, runs: &[Run]) {
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        let m = &run.marks;
        if let (Some(attrs), true) = (&m.anchor, run.text == ANCHOR_CHAR.to_string()) {
            out.push_str(&format!("<a{}></a>", attrs_str(attrs)));
            continue;
        }
        let mut closers: Vec<&str> = Vec::new();
        if let Some(href) = &m.link {
            out.push_str(&format!(
                "<a href=\"{}\"{}>",
                escape(href.as_str()),
                attrs_str(&m.link_attrs)
            ));
            closers.push("</a>");
        }
        if let Some(attrs) = &m.span {
            out.push_str(&format!("<span{}>", attrs_str(attrs)));
            closers.push("</span>");
        }
        if let Some(attrs) = &m.anchor {
            out.push_str(&format!("<a{}>", attrs_str(attrs)));
            closers.push("</a>");
        }
        if m.bold {
            out.push_str("<strong>");
            closers.push("</strong>");
        }
        if m.italic {
            out.push_str("<em>");
            closers.push("</em>");
        }
        if m.underline {
            out.push_str("<u>");
            closers.push("</u>");
        }
        if m.code {
            out.push_str("<code>");
            closers.push("</code>");
        }
        if m.sup {
            out.push_str("<sup>");
            closers.push("</sup>");
        }
        if m.sub {
            out.push_str("<sub>");
            closers.push("</sub>");
        }
        for (i, line) in run.text.split('\n').enumerate() {
            if i > 0 {
                out.push_str("<br/>");
            }
            out.push_str(&escape(line));
        }
        for closer in closers.iter().rev() {
            out.push_str(closer);
        }
    }
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// Parses an XHTML chapter into a [`Document`].
pub fn from_xhtml(xml: &str) -> Result<Document, ParseError> {
    let toks = tokenize(xml)?;

    let title = toks
        .windows(2)
        .find_map(|w| match (&w[0], &w[1]) {
            (Tok::Open(n, _), Tok::Text(t)) if n == "title" => Some(t.trim().to_string()),
            _ => None,
        })
        .unwrap_or_default();

    let body = toks
        .iter()
        .position(|t| matches!(t, Tok::Open(n, _) if n == "body"))
        .ok_or_else(|| ParseError("no <body> element".into()))?;

    let html_attrs = toks
        .iter()
        .find_map(|t| match t {
            Tok::Open(n, a) if n == "html" => Some(a),
            _ => None,
        })
        .map(|a| {
            a.iter()
                .filter(|(k, _)| k != "xmlns" && k != "xmlns:epub")
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let body_attrs = match &toks[body] {
        Tok::Open(_, a) => a.clone(),
        _ => Vec::new(),
    };

    let stylesheets = toks[..body]
        .iter()
        .filter_map(|t| match t {
            Tok::Empty(n, a) | Tok::Open(n, a)
                if n == "link"
                    && attr(a, "rel").map_or(false, |r| r.split_whitespace().any(|w| w == "stylesheet")) =>
            {
                attr(a, "href").map(str::to_string)
            }
            _ => None,
        })
        .collect();

    let mut parser = Parser {
        toks,
        pos: body + 1,
        lossy: false,
    };
    let blocks = parser.blocks_until("body")?;
    Ok(Document {
        title,
        html_attrs,
        body_attrs,
        stylesheets,
        blocks,
    })
}

type RawAttrs = Vec<(String, String)>;

#[derive(Debug, Clone)]
enum Tok {
    Open(String, RawAttrs),
    Close(String),
    Empty(String, RawAttrs),
    Text(String),
}

/// Elements that are usually written with content but may be self-closed (`<p/>`).
/// They are read as an open and a close tag, so they become empty blocks or runs.
const EXPANDED: [&str; 12] = ["p", "h1", "h2", "h3", "h4", "h5", "h6", "li", "td", "th", "tr", "a"];

/// Elements that never have content. HTML writes them without a slash.
const VOID: [&str; 14] = [
    "br", "hr", "img", "meta", "link", "input", "col", "wbr", "area", "base", "param", "source",
    "track", "embed",
];

fn err(e: impl fmt::Display) -> ParseError {
    ParseError(e.to_string())
}

fn name_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn attrs_of(e: &BytesStart<'_>) -> Result<RawAttrs, ParseError> {
    let mut attrs = Vec::new();
    for attr in e.attributes() {
        let attr = attr.map_err(err)?;
        let key = name_of(attr.key.as_ref());
        let value = attr.unescape_value().map_err(err)?.into_owned();
        attrs.push((key, value));
    }
    Ok(attrs)
}

fn tokenize(xml: &str) -> Result<Vec<Tok>, ParseError> {
    let xml = fix_entities(xml);
    let mut reader = Reader::from_str(&xml);
    // Real books often close elements sloppily; the structure is recovered below.
    reader.config_mut().check_end_names = false;
    let mut toks = Vec::new();
    loop {
        let event = reader.read_event().map_err(err)?;
        let tok = match event {
            Event::Eof => break,
            Event::Start(e) => {
                let name = name_of(e.name().as_ref());
                let attrs = attrs_of(&e)?;
                if VOID.contains(&name.as_str()) {
                    Tok::Empty(name, attrs)
                } else {
                    Tok::Open(name, attrs)
                }
            }
            Event::Empty(e) => {
                let name = name_of(e.name().as_ref());
                let attrs = attrs_of(&e)?;
                if EXPANDED.contains(&name.as_str()) {
                    toks.push(Tok::Open(name.clone(), attrs));
                    Tok::Close(name)
                } else {
                    Tok::Empty(name, attrs)
                }
            }
            Event::End(e) => Tok::Close(name_of(e.name().as_ref())),
            Event::Text(t) => Tok::Text(t.unescape().map_err(err)?.into_owned()),
            Event::CData(c) => Tok::Text(String::from_utf8_lossy(&c).into_owned()),
            _ => continue, // declarations, comments, processing instructions
        };
        toks.push(tok);
    }
    Ok(toks)
}

/// Rewrites HTML named entities (`&nbsp;`, `&mdash;`, ...) as numeric references,
/// which XML accepts. Unknown names and bare ampersands become `&amp;`, so the
/// text is kept rather than rejected.
fn fix_entities(xml: &str) -> Cow<'_, str> {
    if !xml.contains('&') {
        return Cow::Borrowed(xml);
    }
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
            .map(|e| e + 1)
            .unwrap_or(rest.len());
        let name = &rest[1..end];
        let terminated = rest[end..].starts_with(';');
        if terminated && !name.is_empty() {
            match name {
                "amp" | "lt" | "gt" | "quot" | "apos" => {
                    out.push_str(&rest[..=end]);
                }
                _ if name.starts_with('#') => out.push_str(&rest[..=end]),
                _ => match html_entity(name) {
                    Some(code) => out.push_str(&format!("&#{code};")),
                    None => out.push_str(&format!("&amp;{name};")),
                },
            }
            rest = &rest[end + 1..];
        } else {
            out.push_str("&amp;");
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Code points of the HTML named entities for ISO-8859-1 (`&nbsp;` = 160 ... `&yuml;` = 255).
const LATIN1: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro", "para",
    "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest", "Agrave",
    "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute", "Ecirc",
    "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute", "Ocirc",
    "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute", "THORN",
    "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil", "egrave",
    "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde", "ograve",
    "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc", "uuml",
    "yacute", "thorn", "yuml",
];

/// Named entities outside ISO-8859-1 that appear in real books.
const OTHER: &[(&str, u32)] = &[
    ("OElig", 338), ("oelig", 339), ("Scaron", 352), ("scaron", 353), ("Yuml", 376),
    ("fnof", 402), ("circ", 710), ("tilde", 732), ("ensp", 8194), ("emsp", 8195),
    ("thinsp", 8201), ("zwnj", 8204), ("zwj", 8205), ("lrm", 8206), ("rlm", 8207),
    ("ndash", 8211), ("mdash", 8212), ("lsquo", 8216), ("rsquo", 8217), ("sbquo", 8218),
    ("ldquo", 8220), ("rdquo", 8221), ("bdquo", 8222), ("dagger", 8224), ("Dagger", 8225),
    ("bull", 8226), ("hellip", 8230), ("permil", 8240), ("prime", 8242), ("Prime", 8243),
    ("lsaquo", 8249), ("rsaquo", 8250), ("euro", 8364), ("trade", 8482), ("larr", 8592),
    ("uarr", 8593), ("rarr", 8594), ("darr", 8595), ("harr", 8596), ("spades", 9824),
    ("clubs", 9827), ("hearts", 9829), ("diams", 9830),
];

fn html_entity(name: &str) -> Option<u32> {
    if let Some(i) = LATIN1.iter().position(|n| *n == name) {
        return Some(160 + i as u32);
    }
    OTHER.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    /// Set when the element being parsed contains something the model cannot
    /// represent; the enclosing block is then kept as `Raw` instead.
    lossy: bool,
}

impl Parser {
    fn next(&mut self) -> Option<Tok> {
        let tok = self.toks.get(self.pos).cloned();
        self.pos += 1;
        tok
    }

    /// Parses block content up to and including `</stop>`.
    /// An empty `stop` means "until end of input".
    fn blocks_until(&mut self, stop: &str) -> Result<Vec<Block>, ParseError> {
        let mut out = Vec::new();
        while let Some(tok) = self.next() {
            match tok {
                Tok::Close(name) if name == stop => return Ok(out),
                Tok::Close(_) => {}
                Tok::Text(t) => {
                    let t = t.trim();
                    if !t.is_empty() {
                        out.push(Block::Paragraph {
                            runs: vec![Run::plain(t)],
                            attrs: Vec::new(),
                        });
                    }
                }
                Tok::Empty(name, attrs) => match name.as_str() {
                    "br" if attrs.is_empty() => {}
                    "hr" if attrs.is_empty() => out.push(Block::HorizontalRule),
                    "img" if attr(&attrs, "src").is_some() => {
                        let src = attr(&attrs, "src").unwrap_or_default().to_string();
                        let alt = attr(&attrs, "alt").unwrap_or_default().to_string();
                        let rest = attrs
                            .iter()
                            .filter(|(k, _)| k != "src" && k != "alt")
                            .cloned()
                            .collect();
                        out.push(Block::Image { src, alt, attrs: rest });
                    }
                    _ => out.push(Block::Raw(empty_tag(&name, &attrs))),
                },
                Tok::Open(name, attrs) => {
                    let blocks = self.block_element(&name, &attrs)?;
                    out.extend(blocks);
                }
            }
        }
        if stop.is_empty() {
            Ok(out)
        } else {
            Err(unclosed(stop))
        }
    }

    /// Called just after an opening tag was consumed.
    fn block_element(&mut self, name: &str, attrs: &RawAttrs) -> Result<Vec<Block>, ParseError> {
        let start = self.pos;
        let outer = std::mem::replace(&mut self.lossy, false);
        let structured = self.structured_block(name, attrs)?;
        let lossy = std::mem::replace(&mut self.lossy, outer);
        match structured {
            Some(blocks) if !lossy => Ok(blocks),
            _ => {
                self.pos = start;
                Ok(vec![Block::Raw(self.raw_element(name, attrs)?)])
            }
        }
    }

    /// Returns `None` (consuming nothing) for elements the model does not know.
    fn structured_block(&mut self, name: &str, attrs: &RawAttrs) -> Result<Option<Vec<Block>>, ParseError> {
        let blocks = match name {
            "p" => vec![Block::Paragraph {
                runs: self.inline_until("p", Marks::default())?,
                attrs: attrs.clone(),
            }],
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name.as_bytes()[1] - b'0';
                vec![Block::Heading {
                    level,
                    runs: self.inline_until(name, Marks::default())?,
                    attrs: attrs.clone(),
                }]
            }
            "blockquote" if attrs.is_empty() => self.quote()?,
            "blockquote" => self.group(name, attrs)?,
            // A plain div has no meaning of its own, so its contents are flattened.
            "div" if attrs.is_empty() => self.blocks_until("div")?,
            "div" | "section" | "article" | "aside" | "figure" => self.group(name, attrs)?,
            "ul" | "ol" if attrs.is_empty() => self.list(name)?,
            "pre" if attrs.is_empty() => vec![self.code_block()?],
            "table" => self.table(attrs)?,
            _ => return Ok(None),
        };
        Ok(Some(blocks))
    }

    /// A container whose content stays editable: `<tag attrs>` blocks `</tag>`.
    fn group(&mut self, tag: &str, attrs: &RawAttrs) -> Result<Vec<Block>, ParseError> {
        let inner = self.blocks_until(tag)?;
        let mut out = Vec::with_capacity(inner.len() + 2);
        out.push(Block::GroupStart {
            tag: tag.to_string(),
            attrs: attrs.clone(),
        });
        out.extend(inner);
        out.push(Block::GroupEnd { tag: tag.to_string() });
        Ok(out)
    }

    fn quote(&mut self) -> Result<Vec<Block>, ParseError> {
        let mut out = Vec::new();
        loop {
            match self.next().ok_or_else(|| unclosed("blockquote"))? {
                Tok::Close(n) if n == "blockquote" => break,
                Tok::Open(n, a) if n == "p" => {
                    out.push(Block::Quote {
                        runs: self.inline_until("p", Marks::default())?,
                        attrs: a,
                    });
                }
                Tok::Text(t) if t.trim().is_empty() => {}
                _ => self.lossy = true,
            }
        }
        if out.is_empty() {
            self.lossy = true; // an empty quote would vanish on export
        }
        Ok(out)
    }

    fn list(&mut self, tag: &str) -> Result<Vec<Block>, ParseError> {
        let mut out = Vec::new();
        loop {
            match self.next().ok_or_else(|| unclosed(tag))? {
                Tok::Open(n, a) if n == "li" => {
                    let runs = self.inline_until("li", Marks::default())?;
                    out.push(Block::ListItem {
                        ordered: tag == "ol",
                        runs,
                        attrs: a,
                    });
                }
                Tok::Close(n) if n == tag => break,
                Tok::Text(t) if t.trim().is_empty() => {}
                _ => self.lossy = true,
            }
        }
        if out.is_empty() {
            self.lossy = true; // an empty list would vanish on export
        }
        Ok(out)
    }

    /// A table, flattened into groups: `table` holds rows, or `thead`/`tbody`/`tfoot`
    /// sections of rows, and each row holds cells. Captions, column groups, row spans,
    /// and anything else a cell cannot hold make the whole table lossy (kept as raw).
    fn table(&mut self, attrs: &RawAttrs) -> Result<Vec<Block>, ParseError> {
        let mut out = vec![Block::GroupStart {
            tag: "table".into(),
            attrs: attrs.clone(),
        }];
        let mut cells = 0usize;
        loop {
            match self.next().ok_or_else(|| unclosed("table"))? {
                Tok::Close(n) if n == "table" => break,
                Tok::Text(t) if t.trim().is_empty() => {}
                Tok::Open(n, a) if a.is_empty() && matches!(n.as_str(), "thead" | "tbody" | "tfoot") => {
                    out.push(Block::GroupStart { tag: n.clone(), attrs: Vec::new() });
                    loop {
                        match self.next().ok_or_else(|| unclosed(&n))? {
                            Tok::Close(end) if end == n => break,
                            Tok::Text(t) if t.trim().is_empty() => {}
                            Tok::Open(r, ra) if r == "tr" => self.row(&ra, &mut out, &mut cells)?,
                            _ => self.lossy = true,
                        }
                    }
                    out.push(Block::GroupEnd { tag: n });
                }
                Tok::Open(n, ra) if n == "tr" => self.row(&ra, &mut out, &mut cells)?,
                _ => self.lossy = true,
            }
        }
        if cells == 0 {
            self.lossy = true; // an empty table would vanish on export
        }
        out.push(Block::GroupEnd { tag: "table".into() });
        Ok(out)
    }

    /// One row: its cells, up to `</tr>`. A row span makes the table lossy.
    fn row(&mut self, attrs: &RawAttrs, out: &mut Vec<Block>, cells: &mut usize) -> Result<(), ParseError> {
        out.push(Block::GroupStart {
            tag: "tr".into(),
            attrs: attrs.clone(),
        });
        loop {
            match self.next().ok_or_else(|| unclosed("tr"))? {
                Tok::Close(n) if n == "tr" => break,
                Tok::Text(t) if t.trim().is_empty() => {}
                Tok::Open(n, a) if n == "td" || n == "th" => {
                    if a.iter().any(|(k, _)| k == "rowspan") {
                        self.lossy = true;
                    }
                    let runs = self.inline_until(&n, Marks::default())?;
                    out.push(Block::Cell {
                        header: n == "th",
                        runs,
                        attrs: a,
                    });
                    *cells += 1;
                }
                _ => self.lossy = true,
            }
        }
        out.push(Block::GroupEnd { tag: "tr".into() });
        Ok(())
    }

    fn code_block(&mut self) -> Result<Block, ParseError> {
        let mut code = String::new();
        loop {
            match self.next().ok_or_else(|| unclosed("pre"))? {
                Tok::Close(n) if n == "pre" => break,
                Tok::Close(n) if n == "code" => {}
                Tok::Open(n, a) if n == "code" && a.is_empty() => {}
                Tok::Text(t) => code.push_str(&t),
                _ => self.lossy = true,
            }
        }
        Ok(Block::CodeBlock(code))
    }

    /// Parses inline content up to and including `</stop>`.
    fn inline_until(&mut self, stop: &str, marks: Marks) -> Result<Vec<Run>, ParseError> {
        let mut runs = Vec::new();
        loop {
            match self.next().ok_or_else(|| unclosed(stop))? {
                Tok::Text(t) => runs.push(Run::with_marks(t, marks.clone())),
                Tok::Empty(n, _) if n == "br" => runs.push(Run::with_marks("\n", marks.clone())),
                Tok::Empty(..) => self.lossy = true,
                Tok::Open(n, a) => {
                    let (child, known) = apply_mark(marks.clone(), &n, &a);
                    if !known {
                        self.lossy = true;
                    }
                    let inner = self.inline_until(&n, child.clone())?;
                    if n == "a" && inner.is_empty() {
                        if child.anchor.is_some() {
                            runs.push(Run::with_marks(ANCHOR_CHAR.to_string(), child));
                        } else {
                            self.lossy = true; // an empty link would vanish on export
                        }
                    } else {
                        runs.extend(inner);
                    }
                }
                Tok::Close(n) if n == stop => break,
                Tok::Close(_) => {}
            }
        }
        Ok(normalize_runs(runs))
    }

    /// Consumes an element (whose opening tag was already consumed) and returns
    /// its XML exactly as it appeared, re-serialised.
    fn raw_element(&mut self, name: &str, attrs: &RawAttrs) -> Result<String, ParseError> {
        let mut out = open_tag(name, attrs);
        let mut depth = 1usize;
        while let Some(tok) = self.next() {
            match tok {
                Tok::Open(n, a) => {
                    depth += 1;
                    out.push_str(&open_tag(&n, &a));
                }
                Tok::Close(n) => {
                    depth -= 1;
                    out.push_str(&format!("</{n}>"));
                    if depth == 0 {
                        return Ok(out);
                    }
                }
                Tok::Empty(n, a) => out.push_str(&empty_tag(&n, &a)),
                Tok::Text(t) => out.push_str(&escape(t.as_str())),
            }
        }
        Err(unclosed(name))
    }
}

/// Applies an inline element to `marks`. Returns `false` if the element is not
/// fully represented by the resulting marks (unknown tag, or an attribute on an
/// element that cannot carry one).
fn apply_mark(mut m: Marks, name: &str, attrs: &RawAttrs) -> (Marks, bool) {
    let plain = attrs.is_empty();
    let known = match name {
        "strong" | "b" if plain => {
            m.bold = true;
            true
        }
        "em" | "i" if plain => {
            m.italic = true;
            true
        }
        "u" if plain => {
            m.underline = true;
            true
        }
        "code" if plain => {
            m.code = true;
            true
        }
        "sup" if plain => {
            m.sup = true;
            true
        }
        "sub" if plain => {
            m.sub = true;
            true
        }
        // A plain span changes nothing; a span with attributes keeps them on the run.
        "span" if plain => true,
        "span" if m.span.is_none() => {
            m.span = Some(attrs.clone());
            true
        }
        "a" if m.link.is_none() && m.anchor.is_none() => match attr(attrs, "href") {
            Some(href) => {
                m.link = Some(href.to_string());
                m.link_attrs = attrs.iter().filter(|(k, _)| k != "href").cloned().collect();
                true
            }
            None => {
                m.anchor = Some(attrs.clone());
                true
            }
        },
        _ => false,
    };
    (m, known)
}

fn unclosed(name: &str) -> ParseError {
    ParseError(format!("missing </{name}>"))
}

/// Serialises attributes as ` name="value"` pairs, with values escaped.
fn attrs_str(attrs: &Attrs) -> String {
    attrs
        .iter()
        .map(|(k, v)| format!(" {k}=\"{}\"", escape(v.as_str())))
        .collect()
}

fn open_tag(name: &str, attrs: &RawAttrs) -> String {
    format!("<{name}{}>", attrs_str(&attrs.clone()))
}

fn empty_tag(name: &str, attrs: &RawAttrs) -> String {
    format!("<{name}{}/>", attrs_str(&attrs.clone()))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn italic(text: &str) -> Run {
        Run::with_marks(
            text,
            Marks {
                italic: true,
                ..Default::default()
            },
        )
    }

    fn bold(text: &str) -> Run {
        Run::with_marks(
            text,
            Marks {
                bold: true,
                ..Default::default()
            },
        )
    }

    fn para(runs: Vec<Run>) -> Block {
        Block::Paragraph {
            runs,
            attrs: Vec::new(),
        }
    }

    fn sample() -> Document {
        Document {
            title: "Chapter 1 & friends".into(),
            blocks: vec![
                Block::Heading {
                    level: 1,
                    runs: vec![Run::plain("The <Start>")],
                    attrs: Vec::new(),
                },
                para(vec![
                    Run::plain("Plain, "),
                    bold("bold"),
                    Run::plain(" and "),
                    Run::with_marks(
                        "both",
                        Marks {
                            bold: true,
                            italic: true,
                            ..Default::default()
                        },
                    ),
                    Run::plain(" with "),
                    Run::with_marks(
                        "a link",
                        Marks {
                            link: Some("https://example.com/?a=1&b=2".into()),
                            ..Default::default()
                        },
                    ),
                    Run::plain(" and a break\nhere \"quoted\""),
                ]),
                Block::Quote {
                    runs: vec![Run::plain("Quoted text")],
                    attrs: Vec::new(),
                },
                Block::Quote {
                    runs: vec![Run::plain("Second quoted paragraph")],
                    attrs: Vec::new(),
                },
                Block::ListItem {
                    ordered: false,
                    runs: vec![Run::plain("one")],
                    attrs: Vec::new(),
                },
                Block::ListItem {
                    ordered: false,
                    runs: vec![Run::plain("two")],
                    attrs: Vec::new(),
                },
                Block::ListItem {
                    ordered: true,
                    runs: vec![Run::plain("first")],
                    attrs: Vec::new(),
                },
                Block::Image {
                    src: "images/cover.jpg".into(),
                    alt: "Cover".into(),
                    attrs: Vec::new(),
                },
                Block::HorizontalRule,
                Block::CodeBlock("if a < b {\n  println!(\"&\");\n}".into()),
                Block::Raw("<svg><circle r=\"1\"/></svg>".into()),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn round_trip_preserves_model() {
        let doc = sample();
        let xml = to_xhtml(&doc);
        assert_eq!(from_xhtml(&xml).unwrap(), doc);
    }

    #[test]
    fn serialisation_is_stable() {
        let xml = to_xhtml(&sample());
        assert_eq!(to_xhtml(&from_xhtml(&xml).unwrap()), xml);
    }

    #[test]
    fn consecutive_items_share_one_list() {
        let xml = to_xhtml(&sample());
        assert_eq!(xml.matches("<ul>").count(), 1);
        assert_eq!(xml.matches("<ol>").count(), 1);
        assert_eq!(xml.matches("<blockquote>").count(), 1);
    }

    #[test]
    fn foreign_markup_is_kept_raw() {
        let xml = r#"<?xml version="1.0"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>Ch 2</title></head>
<body>
  <svg><rect width="1"/></svg>
  <div><p>Inside div</p></div>
</body></html>"#;
        let doc = from_xhtml(xml).unwrap();
        assert_eq!(doc.title, "Ch 2");
        assert!(matches!(doc.blocks[0], Block::Raw(ref r) if r.starts_with("<svg>")));
        assert_eq!(doc.blocks[1], para(vec![Run::plain("Inside div")]));
    }

    #[test]
    fn unsupported_inline_makes_paragraph_raw() {
        let xml = r#"<html><head><title>t</title></head><body>
<p>Hello <em>there</em></p>
<p>Keep <font color="red">this</font></p>
</body></html>"#;
        let doc = from_xhtml(xml).unwrap();
        assert_eq!(doc.blocks[0], para(vec![Run::plain("Hello "), italic("there")]));
        match &doc.blocks[1] {
            Block::Raw(raw) => assert_eq!(raw, "<p>Keep <font color=\"red\">this</font></p>"),
            other => panic!("expected raw paragraph, got {other:?}"),
        }
    }

    #[test]
    fn nested_list_is_kept_raw() {
        let xml = "<html><head><title>t</title></head><body><ul><li>a<ul><li>b</li></ul></li></ul></body></html>";
        let doc = from_xhtml(xml).unwrap();
        assert!(matches!(doc.blocks[0], Block::Raw(_)));
        assert_eq!(from_xhtml(&to_xhtml(&doc)).unwrap(), doc);
    }

    #[test]
    fn missing_body_is_an_error() {
        assert!(from_xhtml("<html><head/></html>").is_err());
    }

    #[test]
    fn attributes_survive_round_trip() {
        let xml = r#"<html xmlns="http://www.w3.org/1999/xhtml" xml:lang="fr" lang="fr">
<head><title>Attrs</title><link rel="stylesheet" type="text/css" href="../styles/book.css"/></head>
<body class="chapter" epub:type="bodymatter" xmlns:epub="http://www.idpf.org/2007/ops">
<h2 id="intro" class="title">Intro</h2>
<p class="lead">Hello <span class="small">world</span> and <a href="x.html" class="ref">a link</a>.</p>
<ul><li id="i1">item</li></ul>
<img src="../images/a.png" alt="A" class="fig"/>
</body></html>"#;
        let doc = from_xhtml(xml).unwrap();
        assert_eq!(doc.stylesheets, vec!["../styles/book.css".to_string()]);
        assert_eq!(attr(&doc.html_attrs, "xml:lang"), Some("fr"));
        assert_eq!(attr(&doc.body_attrs, "class"), Some("chapter"));
        assert!(matches!(&doc.blocks[0],
            Block::Heading { attrs, .. } if attr(attrs, "class") == Some("title")));
        match &doc.blocks[1] {
            Block::Paragraph { runs, attrs } => {
                assert_eq!(attr(attrs, "class"), Some("lead"));
                let span = runs.iter().find(|r| r.text == "world").unwrap();
                assert_eq!(span.marks.span.as_ref().and_then(|a| attr(a, "class")), Some("small"));
                let link = runs.iter().find(|r| r.text == "a link").unwrap();
                assert_eq!(link.marks.link.as_deref(), Some("x.html"));
                assert_eq!(attr(&link.marks.link_attrs, "class"), Some("ref"));
            }
            other => panic!("expected paragraph, got {other:?}"),
        }
        assert!(matches!(&doc.blocks[3],
            Block::Image { attrs, .. } if attr(attrs, "class") == Some("fig")));
        let again = from_xhtml(&to_xhtml(&doc)).unwrap();
        assert_eq!(again, doc);
    }

    #[test]
    fn containers_become_editable_groups() {
        let xml = r#"<html><head><title>g</title></head><body>
<section epub:type="chapter" id="c1" xmlns:epub="http://www.idpf.org/2007/ops">
  <h1>Title</h1><p>Body</p>
</section>
<div class="note"><p>Note</p></div>
</body></html>"#;
        let doc = from_xhtml(xml).unwrap();
        assert!(matches!(&doc.blocks[0], Block::GroupStart { tag, .. } if tag == "section"));
        assert!(matches!(&doc.blocks[1], Block::Heading { .. }));
        assert!(matches!(&doc.blocks[3], Block::GroupEnd { tag } if tag == "section"));
        assert!(matches!(&doc.blocks[4], Block::GroupStart { tag, .. } if tag == "div"));
        assert_eq!(from_xhtml(&to_xhtml(&doc)).unwrap(), doc);
    }

    #[test]
    fn html_entities_and_void_tags_are_accepted() {
        let xml = "<html><head><title>T&mdash;t</title></head><body>\
<p>One&nbsp;two&nbsp;&mdash; caf&eacute; &copy; 2020 a &amp; b<br>next</p>\
<p>Tom & Jerry &unknown; end</p></body></html>";
        let doc = from_xhtml(xml).unwrap();
        assert_eq!(doc.title, "T\u{2014}t");
        let text: String = match &doc.blocks[0] {
            Block::Paragraph { runs, .. } => runs.iter().map(|r| r.text.as_str()).collect(),
            other => panic!("expected paragraph, got {other:?}"),
        };
        assert_eq!(text, "One\u{a0}two\u{a0}\u{2014} caf\u{e9} \u{a9} 2020 a & b\nnext");
        let text2: String = match &doc.blocks[1] {
            Block::Paragraph { runs, .. } => runs.iter().map(|r| r.text.as_str()).collect(),
            other => panic!("expected paragraph, got {other:?}"),
        };
        assert_eq!(text2, "Tom & Jerry &unknown; end");
    }

    #[test]
    fn self_closed_blocks_are_empty_blocks() {
        let xml = "<html><head><title>t</title></head><body><p/><h2/><ul><li/></ul></body></html>";
        let doc = from_xhtml(xml).unwrap();
        assert_eq!(doc.blocks[0], para(vec![]));
        assert!(matches!(&doc.blocks[1], Block::Heading { level: 2, runs, .. } if runs.is_empty()));
        assert!(matches!(&doc.blocks[2], Block::ListItem { runs, .. } if runs.is_empty()));
        let out = to_xhtml(&doc);
        assert!(out.contains("<p></p>"));
        assert!(!out.contains("<p/>"));
        assert_eq!(from_xhtml(&out).unwrap(), doc);
    }

    #[test]
    fn anchors_are_marks_and_empty_anchors_are_placeholders() {
        let xml = r#"<html><head><title>t</title></head><body>
<p>See<a id="p5"/> here, <a id="n1" class="x">this</a> and <a href="a.html">that</a>.</p>
</body></html>"#;
        let doc = from_xhtml(xml).unwrap();
        let runs = match &doc.blocks[0] {
            Block::Paragraph { runs, .. } => runs.clone(),
            other => panic!("expected paragraph, got {other:?}"),
        };
        let placeholder = runs.iter().find(|r| r.text == ANCHOR_CHAR.to_string()).expect("placeholder run");
        assert_eq!(attr(placeholder.marks.anchor.as_ref().unwrap(), "id"), Some("p5"));
        let anchored = runs.iter().find(|r| r.text == "this").unwrap();
        assert_eq!(attr(anchored.marks.anchor.as_ref().unwrap(), "class"), Some("x"));
        assert_eq!(runs.iter().find(|r| r.text == "that").unwrap().marks.link.as_deref(), Some("a.html"));
        let out = to_xhtml(&doc);
        assert!(out.contains("<a id=\"p5\"></a>"));
        assert!(out.contains("<a id=\"n1\" class=\"x\">this</a>"));
        assert!(!out.contains(ANCHOR_CHAR));
        assert_eq!(from_xhtml(&out).unwrap(), doc);
    }

    #[test]
    fn simple_tables_become_cells() {
        let xml = r#"<html><head><title>t</title></head><body>
<table class="grid"><thead><tr><th>A</th><th colspan="2">B</th></tr></thead>
<tr><td>1</td><td/><td>x <em>y</em></td></tr></table>
</body></html>"#;
        let doc = from_xhtml(xml).unwrap();
        assert!(matches!(&doc.blocks[0], Block::GroupStart { tag, .. } if tag == "table"));
        assert!(matches!(&doc.blocks[1], Block::GroupStart { tag, .. } if tag == "thead"));
        let cells = doc.blocks.iter().filter(|b| matches!(b, Block::Cell { .. })).count();
        assert_eq!(cells, 5);
        assert!(!doc.blocks.iter().any(|b| matches!(b, Block::Raw(_))));
        let out = to_xhtml(&doc);
        assert!(out.contains("<table class=\"grid\">"));
        assert!(out.contains("<th colspan=\"2\">B</th>"));
        assert!(out.contains("<td></td>"));
        assert_eq!(from_xhtml(&out).unwrap(), doc);
    }

    #[test]
    fn tables_the_cells_cannot_hold_stay_raw() {
        for table in [
            "<table><tr><td rowspan=\"2\">a</td></tr></table>",
            "<table><caption>c</caption><tr><td>a</td></tr></table>",
            "<table><tr><td><p>block</p></td></tr></table>",
            "<table></table>",
        ] {
            let xml = format!("<html><head><title>t</title></head><body>{table}</body></html>");
            let doc = from_xhtml(&xml).unwrap();
            assert!(matches!(doc.blocks[0], Block::Raw(_)), "{table}");
            assert_eq!(from_xhtml(&to_xhtml(&doc)).unwrap(), doc, "{table}");
        }
    }
}
