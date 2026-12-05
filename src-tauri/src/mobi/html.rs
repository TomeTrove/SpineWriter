//! Chapter XHTML to MOBI 6 markup. MOBI 6 has no style sheets, so only the structure and the few
//! character styles it supports are kept. An internal link stores the byte position of its target in
//! the finished text (`filepos`). Those positions are written by `Markup::finish`, once every
//! chapter is in place.

use std::collections::{HashMap, HashSet};

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::images::Images;
use crate::epub::resolve;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Elements whose text is never shown.
const HIDDEN: &[&str] = &["head", "style", "script", "title", "desc", "nav", "rt", "template"];

/// Records every name and every "name#id" in one document, so links can be checked before writing.
pub fn keys_of(name: &str, xhtml: &str, known: &mut HashSet<String>) -> Result<(), String> {
    known.insert(name.to_string());
    let mut reader = Reader::from_str(xhtml);
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                for attribute in e.attributes().flatten() {
                    if attribute.key.as_ref() == "id" {
                        if let Ok(value) = attribute.unescape_value() {
                            known.insert(format!("{name}#{value}"));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

struct Frame {
    close: &'static str,
    hidden: bool,
    block: bool,
}

/// Block-level tags start a new line of text, so white space after them is dropped.
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "blockquote" | "ul" | "ol" | "li" | "table" | "tr" | "td" | "br" | "hr"
    )
}

/// The markup of the whole book, built one document at a time.
pub struct Markup<'a> {
    out: Vec<u8>,
    links: Vec<(usize, String)>,
    anchors: HashMap<String, usize>,
    known: &'a HashSet<String>,
    images: &'a mut Images,
    read: &'a dyn Fn(&str) -> Result<Vec<u8>, String>,
    name: String,
    base: String,
    frames: Vec<Frame>,
    hidden: usize,
    after_space: bool,
}

impl<'a> Markup<'a> {
    pub fn new(known: &'a HashSet<String>, images: &'a mut Images, read: &'a dyn Fn(&str) -> Result<Vec<u8>, String>) -> Self {
        Markup {
            out: Vec::new(),
            links: Vec::new(),
            anchors: HashMap::new(),
            known,
            images,
            read,
            name: String::new(),
            base: String::new(),
            frames: Vec::new(),
            hidden: 0,
            after_space: true,
        }
    }

    /// Writes markup the caller built (tags only; text goes through `text`). An inline tag does not
    /// change how white space in the following text is handled.
    pub fn raw(&mut self, markup: &str) {
        self.out.extend_from_slice(markup.as_bytes());
    }

    /// Writes a block-level tag: the text after it starts a new line, so leading white space is dropped.
    pub fn block(&mut self, markup: &str) {
        self.out.extend_from_slice(markup.as_bytes());
        self.after_space = true;
    }

    /// Writes plain text, escaped. Runs of white space become one space.
    pub fn text(&mut self, text: &str) {
        for c in text.chars() {
            if c.is_whitespace() {
                if !self.after_space {
                    self.out.push(b' ');
                    self.after_space = true;
                }
            } else {
                match c {
                    '&' => self.out.extend_from_slice(b"&amp;"),
                    '<' => self.out.extend_from_slice(b"&lt;"),
                    '>' => self.out.extend_from_slice(b"&gt;"),
                    _ => {
                        let mut buf = [0u8; 4];
                        self.out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                    }
                }
                self.after_space = false;
            }
        }
    }

    /// Opens a link to `target` (a document name, or a document name and "#id"). The caller writes the
    /// link text and then `</a>`.
    pub fn link_open(&mut self, target: &str) {
        self.raw("<a filepos=\"");
        self.links.push((self.out.len(), target.to_string()));
        self.raw("0000000000\">");
    }

    /// The picture number of a file in the book, for a cover or other picture the caller places itself.
    pub fn picture(&mut self, name: &str) -> Option<u32> {
        let read = self.read;
        self.images.index_for(name, read)
    }

    /// Converts one chapter and appends it. Its start is a valid link target.
    pub fn add_document(&mut self, name: &str, xhtml: &str) -> Result<(), String> {
        self.name = name.to_string();
        self.base = match name.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/"),
            None => String::new(),
        };
        self.frames.clear();
        self.hidden = 0;
        self.anchor(name);
        self.block("<mbp:pagebreak/>");
        let mut reader = Reader::from_str(xhtml);
        loop {
            match reader.read_event().map_err(err)? {
                Event::Eof => break,
                Event::Start(e) => self.start(&e, false),
                Event::Empty(e) => self.start(&e, true),
                Event::End(_) => self.end(),
                Event::Text(t) => {
                    if self.hidden == 0 {
                        let raw = t.into_inner();
                        let text = quick_xml::escape::unescape(&raw).map_err(err)?;
                        self.text(&text);
                    }
                }
                Event::GeneralRef(r) => {
                    if self.hidden == 0 {
                        let entity = format!("&{};", r.xml10_content());
                        let text = quick_xml::escape::unescape(&entity).map_err(err)?;
                        self.text(&text);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Writes every link's position and returns the finished text. A target that was never placed
    /// (inside hidden content, for example) points to the start of its document.
    pub fn finish(mut self) -> Vec<u8> {
        for (at, target) in std::mem::take(&mut self.links) {
            let document = target.split('#').next().unwrap_or("");
            let position = self
                .anchors
                .get(&target)
                .or_else(|| self.anchors.get(document))
                .copied()
                .unwrap_or(0);
            let digits = format!("{position:010}");
            self.out[at..at + 10].copy_from_slice(digits.as_bytes());
        }
        self.out
    }

    fn anchor(&mut self, key: &str) {
        let at = self.out.len();
        self.anchors.entry(key.to_string()).or_insert(at);
    }

    fn start(&mut self, e: &BytesStart, empty: bool) {
        let name = e.local_name().as_ref().to_string();
        let attributes: Vec<(String, String)> = e
            .attributes()
            .flatten()
            .map(|a| {
                let key = a.key.local_name().as_ref().to_string();
                let value = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
                (key, value)
            })
            .collect();
        let attr = |key: &str| attributes.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());

        if let Some(id) = attr("id") {
            let key = format!("{}#{id}", self.name);
            self.anchor(&key);
        }
        if self.hidden > 0 || HIDDEN.contains(&name.as_str()) {
            if !empty {
                self.hidden += 1;
                self.frames.push(Frame { close: "", hidden: true, block: false });
            }
            return;
        }
        match name.as_str() {
            "br" => self.block("<br/>"),
            "hr" => self.block("<hr/>"),
            "img" => self.picture_in_text(attr("src"), attr("alt")),
            "image" => self.picture_in_text(attr("href"), None),
            _ => {}
        }
        if empty {
            return;
        }

        let (open, close): (&'static str, &'static str) = match name.as_str() {
            "h1" => ("<h1>", "</h1>"),
            "h2" => ("<h2>", "</h2>"),
            "h3" => ("<h3>", "</h3>"),
            "h4" => ("<h4>", "</h4>"),
            "h5" => ("<h5>", "</h5>"),
            "h6" => ("<h6>", "</h6>"),
            "p" => ("<p>", "</p>"),
            "blockquote" => ("<blockquote>", "</blockquote>"),
            "ul" => ("<ul>", "</ul>"),
            "ol" => ("<ol>", "</ol>"),
            "li" => ("<li>", "</li>"),
            "table" => ("<table>", "</table>"),
            "tr" => ("<tr>", "</tr>"),
            "td" | "th" => ("<td>", "</td>"),
            "b" | "strong" => ("<b>", "</b>"),
            "i" | "em" | "cite" | "dfn" | "var" => ("<i>", "</i>"),
            "u" | "ins" => ("<u>", "</u>"),
            "sup" => ("<sup>", "</sup>"),
            "sub" => ("<sub>", "</sub>"),
            _ => ("", ""),
        };

        let mut close = close;
        if name == "a" {
            if let Some(href) = attr("href") {
                if !href.is_empty() && !is_external(href) {
                    let target = self.target(href);
                    if self.known.contains(&target) {
                        self.link_open(&target);
                        close = "</a>";
                    }
                }
            }
        }
        let block = is_block(&name);
        if !open.is_empty() {
            if block { self.block(open) } else { self.raw(open) }
        }
        self.frames.push(Frame { close, hidden: false, block });
    }

    fn end(&mut self) {
        let Some(frame) = self.frames.pop() else { return };
        if frame.hidden {
            self.hidden -= 1;
            return;
        }
        if !frame.close.is_empty() {
            if frame.block { self.block(frame.close) } else { self.raw(frame.close) }
        }
    }

    fn picture_in_text(&mut self, src: Option<&str>, alt: Option<&str>) {
        if let Some(src) = src {
            let name = resolve(&self.base, src);
            if let Some(number) = self.picture(&name) {
                self.raw(&format!("<img recindex=\"{number:05}\"/>"));
                return;
            }
        }
        if let Some(alt) = alt.map(str::trim).filter(|a| !a.is_empty()) {
            self.text(&format!("[Image: {alt}]"));
        }
    }

    /// The book key a link points to: a document name, with "#id" when it has one.
    fn target(&self, href: &str) -> String {
        let (path, fragment) = href.split_once('#').unwrap_or((href, ""));
        let document = if path.is_empty() { self.name.clone() } else { resolve(&self.base, path) };
        if fragment.is_empty() { document } else { format!("{document}#{fragment}") }
    }
}

/// True for web, mail and other links that leave the book.
fn is_external(href: &str) -> bool {
    match href.find(':') {
        Some(colon) => {
            let scheme = &href[..colon];
            !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_images(_: &str) -> Result<Vec<u8>, String> {
        Err("none".to_string())
    }

    fn known_for(docs: &[(&str, &str)]) -> HashSet<String> {
        let mut known = HashSet::new();
        for (name, xhtml) in docs {
            keys_of(name, xhtml, &mut known).unwrap();
        }
        known
    }

    #[test]
    fn structure_is_kept_and_css_and_head_are_dropped() {
        let doc = "<html><head><title>T</title><style>p{color:red}</style></head><body><h1>One</h1><p>Tom &amp; <b>Jerry</b> <i>ran</i>.</p><ul><li>a</li><li>b</li></ul></body></html>";
        let known = known_for(&[("text/c.xhtml", doc)]);
        let mut images = Images::default();
        let mut markup = Markup::new(&known, &mut images, &no_images);
        markup.add_document("text/c.xhtml", doc).unwrap();
        let text = String::from_utf8(markup.finish()).unwrap();
        assert_eq!(
            text,
            "<mbp:pagebreak/><h1>One</h1><p>Tom &amp; <b>Jerry</b> <i>ran</i>.</p><ul><li>a</li><li>b</li></ul>"
        );
    }

    #[test]
    fn internal_links_point_at_their_target_and_external_links_are_text() {
        let one = "<html><body><p><a href=\"two.xhtml#sec\">go</a> <a href=\"https://example.com\">web</a></p></body></html>";
        let two = "<html><body><h2 id=\"sec\">Second</h2></body></html>";
        let known = known_for(&[("text/one.xhtml", one), ("text/two.xhtml", two)]);
        let read = |_: &str| -> Result<Vec<u8>, String> { Err("none".to_string()) };
        let mut images = Images::default();
        let mut markup = Markup::new(&known, &mut images, &read);
        markup.add_document("text/one.xhtml", one).unwrap();
        markup.add_document("text/two.xhtml", two).unwrap();
        let bytes = markup.finish();
        let text = String::from_utf8(bytes).unwrap();
        let start = text.find("<a filepos=\"").unwrap() + "<a filepos=\"".len();
        let position: usize = text[start..start + 10].parse().unwrap();
        assert!(text[position..].starts_with("<h2>Second</h2>"), "{}", &text[position..position + 20]);
        assert!(!text.contains("web</a>"), "an external link is not a filepos link");
        assert!(text.contains("web</p>"), "the external link's text is kept");
    }

    #[test]
    fn a_link_to_a_missing_target_is_plain_text() {
        let one = "<html><body><p><a href=\"gone.xhtml\">lost</a></p></body></html>";
        let known = known_for(&[("text/one.xhtml", one)]);
        let mut images = Images::default();
        let mut markup = Markup::new(&known, &mut images, &no_images);
        markup.add_document("text/one.xhtml", one).unwrap();
        let text = String::from_utf8(markup.finish()).unwrap();
        assert!(!text.contains("filepos"));
        assert!(text.contains("lost"));
    }

    #[test]
    fn whitespace_runs_collapse_and_entities_stay_escaped() {
        let doc = "<html><body><p>  a \n\n  b &lt;c&gt; &#233;  </p></body></html>";
        let known = known_for(&[("c.xhtml", doc)]);
        let mut images = Images::default();
        let mut markup = Markup::new(&known, &mut images, &no_images);
        markup.add_document("c.xhtml", doc).unwrap();
        let text = String::from_utf8(markup.finish()).unwrap();
        assert!(text.contains("<p>a b &lt;c&gt; é </p>") || text.contains("<p>a b &lt;c&gt; é</p>"), "{text}");
    }
}
