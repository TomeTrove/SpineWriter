//! Conversion between [`Document`] and XHTML (the on-disk format of EPUB chapters).
//!
//! Writing is canonical. Reading is lossless: an element the model cannot
//! represent exactly (unknown markup, or structure it cannot hold) is stored as
//! [`Block::Raw`] with its original XML. Reading is also tolerant of the XHTML
//! found in real books: HTML entities such as `&nbsp;` and void elements written
//! without a slash (`<br>`) are accepted.

use crate::model::{attr, normalize_runs, Attrs, Block, Document, Marks, Run, Source, SourcePiece, ANCHOR_CHAR};
use quick_xml::escape::escape;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::borrow::Cow;
use std::sync::Arc;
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

/// Serialises a document as a complete XHTML chapter file. Text the chapter was read from
/// is written back as it was, except where the document has changed; see [`Source`].
pub fn to_xhtml(doc: &Document) -> String {
    // The first source piece at or after the cursor with the unit's text. The pieces are
    // indexed once, so a unit that has no match (a new block) does not rescan the source.
    let mut index: std::collections::HashMap<&str, Vec<usize>> = std::collections::HashMap::new();
    for (j, piece) in doc.source.0.iter().enumerate() {
        index.entry(piece.canon.as_str()).or_default().push(j);
    }
    let mut out = String::new();
    let mut cursor = 0;
    for (i, canon) in unit_canons(doc).iter().enumerate() {
        let found = index.get(canon.as_str()).and_then(|at| {
            let k = at.partition_point(|&j| j < cursor);
            at.get(k).copied()
        });
        match found {
            Some(j) => {
                out.push_str(&doc.source.0[j].orig);
                cursor = j + 1;
            }
            None => {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(canon);
            }
        }
    }
    out
}

/// The closing tags of a chapter, written after its last block.
const TAIL: &str = "</body>\n</html>\n";

/// The units of a document in order: the head, each block with any list or quote tags
/// around it, and the tail. Each unit is written on its own line, except the head.
fn unit_canons(doc: &Document) -> Vec<String> {
    let mut units = vec![head_canon(doc)];
    let mut group = Group::None;
    for block in &doc.blocks {
        let wanted = group_of(block);
        if wanted != group {
            if group != Group::None {
                units.push(close_group_str(group).to_string());
            }
            if wanted != Group::None {
                units.push(open_group_str(wanted).to_string());
            }
            group = wanted;
        }
        units.push(block_canon(block));
    }
    if group != Group::None {
        units.push(close_group_str(group).to_string());
    }
    units.push(TAIL.to_string());
    units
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

fn open_group_str(group: Group) -> &'static str {
    match group {
        Group::None => "",
        Group::List(true) => "<ol>",
        Group::List(false) => "<ul>",
        Group::Quote => "<blockquote>",
    }
}

fn close_group_str(group: Group) -> &'static str {
    match group {
        Group::None => "",
        Group::List(true) => "</ol>",
        Group::List(false) => "</ul>",
        Group::Quote => "</blockquote>",
    }
}

/// The head of the chapter: everything before the first block, ending at `<body>`.
fn head_canon(doc: &Document) -> String {
    let mut head = String::new();
    head.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n");
    head.push_str("<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"");
    head.push_str(&attrs_str(&doc.html_attrs));
    head.push_str(">\n<head>\n<meta charset=\"utf-8\"/>\n<title>");
    head.push_str(&escape(doc.title.as_str()));
    head.push_str("</title>\n");
    for href in &doc.stylesheets {
        head.push_str(&format!(
            "<link rel=\"stylesheet\" type=\"text/css\" href=\"{}\"/>\n",
            escape(href.as_str())
        ));
    }
    if !doc.head_extra.is_empty() {
        head.push_str(&doc.head_extra);
        head.push('\n');
    }
    head.push_str("</head>\n<body");
    head.push_str(&attrs_str(&doc.body_attrs));
    head.push('>');
    head
}

/// The text of one block, without the newline that the writer puts after it.
fn block_canon(block: &Block) -> String {
    match block {
        Block::Paragraph { runs, attrs } | Block::Quote { runs, attrs } => {
            format!("<p{}>{}</p>", attrs_str(attrs), runs_str(runs))
        }
        Block::Heading { level, runs, attrs } => {
            let l = (*level).clamp(1, 6);
            format!("<h{l}{}>{}</h{l}>", attrs_str(attrs), runs_str(runs))
        }
        Block::ListItem { runs, attrs, .. } => format!("<li{}>{}</li>", attrs_str(attrs), runs_str(runs)),
        Block::Cell { header, runs, attrs } => {
            let tag = if *header { "th" } else { "td" };
            format!("<{tag}{}>{}</{tag}>", attrs_str(attrs), runs_str(runs))
        }
        Block::Image { src, alt, attrs } => format!(
            "<img src=\"{}\" alt=\"{}\"{}/>",
            escape(src.as_str()),
            escape(alt.as_str()),
            attrs_str(attrs)
        ),
        Block::HorizontalRule => "<hr/>".to_string(),
        Block::CodeBlock(code) => format!("<pre><code>{}</code></pre>", escape(code.as_str())),
        Block::GroupStart { tag, attrs } => format!("<{tag}{}>", attrs_str(attrs)),
        Block::GroupEnd { tag } => format!("</{tag}>"),
        Block::Raw(xml) => xml.clone(),
    }
}

fn runs_str(runs: &[Run]) -> String {
    let mut out = String::new();
    write_runs(&mut out, runs);
    out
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
    let (toks, spans) = tokenize(xml)?;

    let body = toks
        .iter()
        .position(|t| matches!(t, Tok::Open(n, _) if n == "body"))
        .ok_or_else(|| ParseError("no <body> element".into()))?;
    let Document {
        title,
        html_attrs,
        body_attrs,
        stylesheets,
        head_extra,
        ..
    } = head_fields(&toks, &spans, xml, body);

    let head_end = spans[body].1;
    let recording = (fix_entities(xml).as_ref() == xml && well_formed(xml)).then(|| Recording {
        src: xml.to_string(),
        head_end,
        spans,
        cursor: head_end,
        pieces: Vec::new(),
    });
    let mut parser = Parser {
        toks,
        pos: body + 1,
        lossy: false,
        after_space: false,
        rec: recording,
    };
    let blocks = parser.blocks_until("body")?;
    let rec = parser.rec.take();
    let mut doc = Document {
        title,
        html_attrs,
        body_attrs,
        stylesheets,
        head_extra,
        blocks,
        source: Source::default(),
    };
    if let Some(rec) = rec {
        doc.source = rec.finish(&doc);
    }
    Ok(doc)
}

/// The head of a chapter that does not parse as a whole: its title, stylesheets, attributes and
/// the head elements the model does not keep. Its blocks are left empty.
pub fn head_of(xml: &str) -> Option<Document> {
    let (toks, spans) = tokenize(xml).ok()?;
    let body = toks
        .iter()
        .position(|t| matches!(t, Tok::Open(n, _) if n == "body"))
        .unwrap_or(toks.len());
    Some(head_fields(&toks, &spans, xml, body))
}

/// The parts of a chapter's head the model keeps, read from its tokens. `body` is the index of
/// the `<body>` token, or the number of tokens if there is none.
fn head_fields(toks: &[Tok], spans: &[(usize, usize)], xml: &str, body: usize) -> Document {
    let title = toks
        .windows(2)
        .find_map(|w| match (&w[0], &w[1]) {
            (Tok::Open(n, _), Tok::Text(t)) if n == "title" => Some(t.trim().to_string()),
            _ => None,
        })
        .unwrap_or_default();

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

    let body_attrs = match toks.get(body) {
        Some(Tok::Open(_, a)) => a.clone(),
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

    Document {
        title,
        html_attrs,
        body_attrs,
        stylesheets,
        head_extra: head_extra(xml, toks, spans, body),
        blocks: Vec::new(),
        source: Source::default(),
    }
}

/// The elements of the head the model does not keep, as written, one after another. The title,
/// the charset and the stylesheet links are written from the model, so they are left out.
fn head_extra(xml: &str, toks: &[Tok], spans: &[(usize, usize)], body: usize) -> String {
    let Some(head) = toks[..body].iter().position(|t| matches!(t, Tok::Open(n, _) if n == "head")) else {
        return String::new();
    };
    // Each element directly inside the head, as its first and last token.
    let mut elements: Vec<(usize, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut first = 0usize;
    for i in head + 1..body {
        match &toks[i] {
            Tok::Open(..) => {
                if depth == 0 {
                    first = i;
                }
                depth += 1;
            }
            Tok::Empty(..) if depth == 0 => elements.push((i, i)),
            Tok::Close(_) if depth == 0 => break,
            Tok::Close(_) => {
                depth -= 1;
                if depth == 0 {
                    elements.push((first, i));
                }
            }
            _ => {}
        }
    }
    elements
        .into_iter()
        .filter(|&(a, _)| {
            let (name, attrs) = match &toks[a] {
                Tok::Open(n, at) | Tok::Empty(n, at) => (n.as_str(), at),
                _ => return true,
            };
            let charset = name == "meta" && attr(attrs, "charset").is_some();
            let sheet = name == "link"
                && attr(attrs, "rel").map_or(false, |r| r.split_whitespace().any(|w| w == "stylesheet"));
            !(name == "title" || charset || sheet)
        })
        .map(|(a, b)| xml[spans[a].0..spans[b].1].to_string())
        .collect::<Vec<_>>()
        .join("\n")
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

/// Splits the chapter into tokens, with the byte range each token covers in `xml`.
fn tokenize(xml: &str) -> Result<(Vec<Tok>, Vec<(usize, usize)>), ParseError> {
    let xml = fix_entities(xml);
    let mut reader = Reader::from_str(&xml);
    // Real books often close elements sloppily; the structure is recovered below.
    reader.config_mut().check_end_names = false;
    let mut toks = Vec::new();
    let mut spans = Vec::new();
    // Events cover the input in order, so each one starts where the previous one ended.
    let mut start = 0usize;
    loop {
        let event = reader.read_event().map_err(err)?;
        let end = reader.buffer_position() as usize;
        let span = (start, end);
        start = end;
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
                    spans.push(span);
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
        spans.push(span);
    }
    Ok((toks, spans))
}

/// Whether `text` holds only whitespace and comments, which can be kept as they are.
fn is_filler(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return true;
        }
        let Some(after) = rest.strip_prefix("<!--") else {
            return false;
        };
        let Some(end) = after.find("-->") else {
            return false;
        };
        rest = &after[end + 3..];
    }
}

/// Whether the chapter is strictly well formed and has no void tag written without a slash.
/// Only such a chapter has its text kept as source.
fn well_formed(xml: &str) -> bool {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    let mut depth = 0usize;
    loop {
        match reader.read_event() {
            Err(_) => return false,
            Ok(Event::Eof) => return depth == 0,
            Ok(Event::Start(e)) => {
                if VOID.contains(&name_of(e.name().as_ref()).as_str()) {
                    return false;
                }
                depth += 1;
            }
            Ok(Event::End(_)) => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Ok(_) => {}
        }
    }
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
    /// Whether the last character of inline text was whitespace (or the block start).
    after_space: bool,
    /// The source being noted, for a well-formed chapter. See [`Recording`].
    rec: Option<Recording>,
}

/// What the parser notes while it reads a well-formed chapter, so the chapter's text can be
/// kept as [`Source`]. Units are noted in source order.
struct Recording {
    src: String,
    /// Where the `<body>` tag ends: everything before it is the head.
    head_end: usize,
    /// The byte range of each token in `src`.
    spans: Vec<(usize, usize)>,
    /// Source text up to here has been noted.
    cursor: usize,
    pieces: Vec<SourcePiece>,
}

impl Recording {
    fn finish(self, doc: &Document) -> Source {
        let mut pieces = Vec::with_capacity(self.pieces.len() + 2);
        pieces.push(SourcePiece {
            canon: head_canon(doc),
            orig: self.src[..self.head_end].to_string(),
        });
        pieces.extend(self.pieces);
        // The tail is kept only if nothing but whitespace, comments and the closing tags is left.
        let rest = self.src.get(self.cursor..).unwrap_or("");
        let closing = rest.replace("</body>", "").replace("</html>", "");
        let orig = if is_filler(&closing) { rest.to_string() } else { TAIL.to_string() };
        pieces.push(SourcePiece {
            canon: TAIL.to_string(),
            orig,
        });
        Source(Arc::new(pieces))
    }
}

impl Parser {
    /// Notes that tokens `first..=last` were read as one unit whose writer text is `canon`.
    /// The source before the unit is kept with it when it holds only whitespace and comments;
    /// other text, such as tags the model does not keep, is left out.
    fn record(&mut self, first: usize, last: usize, canon: String) {
        let Some(rec) = self.rec.as_mut() else {
            return;
        };
        let (Some(&(start, _)), Some(&(_, end))) = (rec.spans.get(first), rec.spans.get(last)) else {
            return;
        };
        let (Some(gap), Some(text)) = (rec.src.get(rec.cursor..start), rec.src.get(start..end)) else {
            return;
        };
        let orig = if is_filler(gap) { format!("{gap}{text}") } else { text.to_string() };
        rec.pieces.push(SourcePiece { canon, orig });
        rec.cursor = end;
    }

    /// Notes that `block`, which starts at token `at` and ends at the token just read, was read
    /// as it stands.
    fn record_block(&mut self, at: usize, block: &Block) {
        let close = self.pos - 1;
        self.record(at, close, block_canon(block));
    }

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
                    // Text outside any block is shown as a paragraph; it is not kept as source.
                    let t = t.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
                    if !t.is_empty() {
                        out.push(Block::Paragraph {
                            runs: vec![Run::plain(t)],
                            attrs: Vec::new(),
                        });
                    }
                }
                Tok::Empty(name, attrs) => {
                    let at = self.pos - 1;
                    let block = match name.as_str() {
                        "br" if attrs.is_empty() => None,
                        "hr" if attrs.is_empty() => Some(Block::HorizontalRule),
                        "img" if attr(&attrs, "src").is_some() => {
                            let src = attr(&attrs, "src").unwrap_or_default().to_string();
                            let alt = attr(&attrs, "alt").unwrap_or_default().to_string();
                            let rest = attrs
                                .iter()
                                .filter(|(k, _)| k != "src" && k != "alt")
                                .cloned()
                                .collect();
                            Some(Block::Image { src, alt, attrs: rest })
                        }
                        _ => Some(Block::Raw(empty_tag(&name, &attrs))),
                    };
                    if let Some(block) = block {
                        self.record_block(at, &block);
                        out.push(block);
                    }
                }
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
        let saved = self.rec.as_ref().map(|r| (r.pieces.len(), r.cursor));
        let structured = self.structured_block(name, attrs)?;
        let lossy = std::mem::replace(&mut self.lossy, outer);
        match structured {
            Some(blocks) if !lossy => Ok(blocks),
            _ => {
                // Kept as raw markup instead: forget what was noted for its parts.
                if let (Some(rec), Some((count, cursor))) = (self.rec.as_mut(), saved) {
                    rec.pieces.truncate(count);
                    rec.cursor = cursor;
                }
                self.pos = start;
                let block = Block::Raw(self.raw_element(name, attrs)?);
                self.record_block(start - 1, &block);
                Ok(vec![block])
            }
        }
    }

    /// Returns `None` (consuming nothing) for elements the model does not know.
    fn structured_block(&mut self, name: &str, attrs: &RawAttrs) -> Result<Option<Vec<Block>>, ParseError> {
        let open = self.pos - 1;
        let blocks = match name {
            "p" => {
                let block = Block::Paragraph {
                    runs: self.inline_until("p", Marks::default())?,
                    attrs: attrs.clone(),
                };
                self.record_block(open, &block);
                vec![block]
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name.as_bytes()[1] - b'0';
                let block = Block::Heading {
                    level,
                    runs: self.inline_until(name, Marks::default())?,
                    attrs: attrs.clone(),
                };
                self.record_block(open, &block);
                vec![block]
            }
            "blockquote" if attrs.is_empty() => self.quote()?,
            "blockquote" => self.group(name, attrs)?,
            // A plain div has no meaning of its own, so its contents are flattened.
            "div" if attrs.is_empty() => self.blocks_until("div")?,
            "div" | "section" | "article" | "aside" | "figure" => self.group(name, attrs)?,
            "ul" | "ol" if attrs.is_empty() => self.list(name)?,
            "pre" if attrs.is_empty() => {
                let block = self.code_block()?;
                self.record_block(open, &block);
                vec![block]
            }
            "table" => self.table(attrs)?,
            _ => return Ok(None),
        };
        Ok(Some(blocks))
    }

    /// A container whose content stays editable: `<tag attrs>` blocks `</tag>`.
    fn group(&mut self, tag: &str, attrs: &RawAttrs) -> Result<Vec<Block>, ParseError> {
        let open = self.pos - 1;
        let start = Block::GroupStart {
            tag: tag.to_string(),
            attrs: attrs.clone(),
        };
        self.record_block(open, &start);
        let inner = self.blocks_until(tag)?;
        let close = self.pos - 1;
        let end = Block::GroupEnd { tag: tag.to_string() };
        self.record_block(close, &end);
        let mut out = Vec::with_capacity(inner.len() + 2);
        out.push(start);
        out.extend(inner);
        out.push(end);
        Ok(out)
    }

    fn quote(&mut self) -> Result<Vec<Block>, ParseError> {
        let open = self.pos - 1;
        self.record(open, open, "<blockquote>".to_string());
        let mut out = Vec::new();
        loop {
            match self.next().ok_or_else(|| unclosed("blockquote"))? {
                Tok::Close(n) if n == "blockquote" => {
                    let close = self.pos - 1;
                    self.record(close, close, "</blockquote>".to_string());
                    break;
                }
                Tok::Open(n, a) if n == "p" => {
                    let at = self.pos - 1;
                    let block = Block::Quote {
                        runs: self.inline_until("p", Marks::default())?,
                        attrs: a,
                    };
                    self.record_block(at, &block);
                    out.push(block);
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
        let open = self.pos - 1;
        let open_text = if tag == "ol" { "<ol>" } else { "<ul>" };
        self.record(open, open, open_text.to_string());
        let mut out = Vec::new();
        loop {
            match self.next().ok_or_else(|| unclosed(tag))? {
                Tok::Open(n, a) if n == "li" => {
                    let at = self.pos - 1;
                    let runs = self.inline_until("li", Marks::default())?;
                    let block = Block::ListItem {
                        ordered: tag == "ol",
                        runs,
                        attrs: a,
                    };
                    self.record_block(at, &block);
                    out.push(block);
                }
                Tok::Close(n) if n == tag => {
                    let close = self.pos - 1;
                    let close_text = if tag == "ol" { "</ol>" } else { "</ul>" };
                    self.record(close, close, close_text.to_string());
                    break;
                }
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
        let open = self.pos - 1;
        let start = Block::GroupStart {
            tag: "table".into(),
            attrs: attrs.clone(),
        };
        self.record_block(open, &start);
        let mut out = vec![start];
        let mut cells = 0usize;
        loop {
            match self.next().ok_or_else(|| unclosed("table"))? {
                Tok::Close(n) if n == "table" => {
                    let close = self.pos - 1;
                    let end = Block::GroupEnd { tag: "table".into() };
                    self.record_block(close, &end);
                    out.push(end);
                    break;
                }
                Tok::Text(t) if t.trim().is_empty() => {}
                Tok::Open(n, a) if a.is_empty() && matches!(n.as_str(), "thead" | "tbody" | "tfoot") => {
                    let section = self.pos - 1;
                    let start = Block::GroupStart {
                        tag: n.clone(),
                        attrs: Vec::new(),
                    };
                    self.record_block(section, &start);
                    out.push(start);
                    loop {
                        match self.next().ok_or_else(|| unclosed(&n))? {
                            Tok::Close(closing) if closing == n => {
                                let close = self.pos - 1;
                                let end = Block::GroupEnd { tag: n.clone() };
                                self.record_block(close, &end);
                                out.push(end);
                                break;
                            }
                            Tok::Text(t) if t.trim().is_empty() => {}
                            Tok::Open(r, ra) if r == "tr" => self.row(&ra, &mut out, &mut cells)?,
                            _ => self.lossy = true,
                        }
                    }
                }
                Tok::Open(n, ra) if n == "tr" => self.row(&ra, &mut out, &mut cells)?,
                _ => self.lossy = true,
            }
        }
        if cells == 0 {
            self.lossy = true; // an empty table would vanish on export
        }
        Ok(out)
    }

    /// One row: its cells, up to `</tr>`. A row span makes the table lossy.
    fn row(&mut self, attrs: &RawAttrs, out: &mut Vec<Block>, cells: &mut usize) -> Result<(), ParseError> {
        let open = self.pos - 1;
        let start = Block::GroupStart {
            tag: "tr".into(),
            attrs: attrs.clone(),
        };
        self.record_block(open, &start);
        out.push(start);
        loop {
            match self.next().ok_or_else(|| unclosed("tr"))? {
                Tok::Close(n) if n == "tr" => {
                    let close = self.pos - 1;
                    let end = Block::GroupEnd { tag: "tr".into() };
                    self.record_block(close, &end);
                    out.push(end);
                    break;
                }
                Tok::Text(t) if t.trim().is_empty() => {}
                Tok::Open(n, a) if n == "td" || n == "th" => {
                    if a.iter().any(|(k, _)| k == "rowspan") {
                        self.lossy = true;
                    }
                    let at = self.pos - 1;
                    let runs = self.inline_until(&n, Marks::default())?;
                    let cell = Block::Cell {
                        header: n == "th",
                        runs,
                        attrs: a,
                    };
                    self.record_block(at, &cell);
                    out.push(cell);
                    *cells += 1;
                }
                _ => self.lossy = true,
            }
        }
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

    /// Parses the inline content of a block up to and including `</stop>`. Source
    /// formatting is collapsed the way a browser shows it: runs of whitespace become
    /// one space, and leading or trailing spaces of the block are dropped. Only a
    /// `<br>` produces a line break in the model.
    fn inline_until(&mut self, stop: &str, marks: Marks) -> Result<Vec<Run>, ParseError> {
        self.after_space = true;
        let mut runs = self.inline_content(stop, marks)?;
        if let Some(last) = runs.last_mut() {
            if last.text.ends_with(' ') {
                last.text.pop();
            }
        }
        runs.retain(|r| !r.text.is_empty());
        Ok(runs)
    }

    /// Appends `text` with whitespace collapsed; see [`Parser::inline_until`].
    fn collapse(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if c.is_ascii_whitespace() {
                if !self.after_space {
                    out.push(' ');
                    self.after_space = true;
                }
            } else {
                out.push(c);
                self.after_space = false;
            }
        }
        out
    }

    /// The recursive part of [`Parser::inline_until`], used for nested elements too.
    fn inline_content(&mut self, stop: &str, marks: Marks) -> Result<Vec<Run>, ParseError> {
        let mut runs = Vec::new();
        loop {
            match self.next().ok_or_else(|| unclosed(stop))? {
                Tok::Text(t) => {
                    let text = self.collapse(&t);
                    if !text.is_empty() {
                        runs.push(Run::with_marks(text, marks.clone()));
                    }
                }
                Tok::Empty(n, _) if n == "br" => {
                    runs.push(Run::with_marks("\n", marks.clone()));
                    self.after_space = true;
                }
                Tok::Empty(..) => self.lossy = true,
                Tok::Open(n, a) => {
                    let (child, known) = apply_mark(marks.clone(), &n, &a);
                    if !known {
                        self.lossy = true;
                    }
                    let inner = self.inline_content(&n, child.clone())?;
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

    /// The document without the text it was read from, so tests see the writer's own output.
    fn without_source(doc: &Document) -> Document {
        Document {
            source: Source::default(),
            ..doc.clone()
        }
    }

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
        let out = to_xhtml(&without_source(&doc));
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
        let out = to_xhtml(&without_source(&doc));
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
        let out = to_xhtml(&without_source(&doc));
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

#[cfg(test)]
mod source_tests {
    use super::*;

    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\n<head>\n<meta charset=\"utf-8\"/>\n<title>T</title>\n</head>\n<body>";

    fn chapter(body: &str) -> String {
        format!("{HEAD}{body}\n</body>\n</html>\n")
    }

    const BODY: &str = "\n<h1>Chapter</h1>\n<!-- a note -->\n<p class='lead'>Intro &amp; more</p>\n<ul>\n    <li>One</li>\n    <li><a href=\"x.xhtml\">Two</a></li>\n</ul>\n<blockquote>\n<p>Quoted</p>\n</blockquote>\n<table>\n<thead>\n<tr><th>A</th><th>B</th></tr>\n</thead>\n<tbody>\n<tr><td colspan=\"2\">C</td></tr>\n</tbody>\n</table>\n<pre><code>x &lt; y</code></pre>\n<hr/>";

    #[test]
    fn an_unchanged_chapter_is_written_back_exactly() {
        let src = chapter(BODY);
        let doc = from_xhtml(&src).unwrap();
        assert_eq!(to_xhtml(&doc), src);
    }

    #[test]
    fn a_new_block_leaves_the_text_of_the_others_as_it_was() {
        let src = chapter(BODY);
        let mut doc = from_xhtml(&src).unwrap();
        doc.blocks.insert(1, Block::para(vec![Run::plain("Added")]));
        let out = to_xhtml(&doc);
        assert!(out.contains("<ul>\n    <li>One</li>\n    <li><a href=\"x.xhtml\">Two</a></li>\n</ul>"), "{out}");
        assert!(out.contains("<pre><code>x &lt; y</code></pre>"), "{out}");
        assert!(out.contains("<p>Added</p>"), "{out}");
        assert_eq!(from_xhtml(&out).unwrap().blocks.len(), doc.blocks.len());
    }

    #[test]
    fn formatting_around_a_list_item_is_not_read_as_a_line_break() {
        let src = chapter("\n<ul>\n<li>\n        <a href=\"x\">Turkey</a>\n</li>\n</ul>");
        let doc = from_xhtml(&src).unwrap();
        let Block::ListItem { runs, .. } = &doc.blocks[0] else {
            panic!("expected a list item, got {:?}", doc.blocks[0]);
        };
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "Turkey");
        assert_eq!(to_xhtml(&doc), src);

        let mut edited = doc.clone();
        if let Block::ListItem { runs, .. } = &mut edited.blocks[0] {
            runs[0].text = "Turkiye".into();
        }
        let out = to_xhtml(&edited);
        assert!(out.contains("<li><a href=\"x\">Turkiye</a></li>"), "{out}");
        assert!(!out.contains("<br"), "{out}");
    }

    #[test]
    fn source_whitespace_collapses_like_a_browser() {
        let doc = from_xhtml(&chapter(
            "\n<p>one\n   two\n</p>\n<p>a<br/>\n   b</p>\n<p><em>a</em> <strong>b</strong></p>",
        ))
        .unwrap();
        let text = |i: usize| -> String {
            match &doc.blocks[i] {
                Block::Paragraph { runs, .. } => runs.iter().map(|r| r.text.as_str()).collect(),
                other => panic!("expected a paragraph, got {other:?}"),
            }
        };
        assert_eq!(text(0), "one two");
        assert_eq!(text(1), "a\nb");
        assert_eq!(text(2), "a b");
    }

    #[test]
    fn an_edited_block_is_rewritten_and_its_neighbours_are_kept() {
        let src = chapter("\n<p>First</p>\n    <p>Second</p>\n<p>Third</p>");
        let mut doc = from_xhtml(&src).unwrap();
        if let Block::Paragraph { runs, .. } = &mut doc.blocks[1] {
            runs[0].text = "Changed".into();
        }
        assert_eq!(
            to_xhtml(&doc),
            chapter("\n<p>First</p>\n<p>Changed</p>\n<p>Third</p>")
        );
    }

    #[test]
    fn a_sloppy_chapter_is_not_kept_as_source() {
        let doc = from_xhtml(&chapter("<p>a<br>b</p>")).unwrap();
        assert!(doc.source.0.is_empty());
        assert!(to_xhtml(&doc).contains("<p>a<br/>b</p>"));
    }
}
