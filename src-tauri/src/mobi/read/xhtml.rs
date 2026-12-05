//! Kindle markup to XHTML. Kindle text is loose HTML: tags are not always closed, attributes are not
//! always quoted, and entities are not always terminated. This module reads it tolerantly and writes
//! well-formed XHTML, keeping every element balanced.

/// One piece of the markup, with its byte range in the source text.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Text { start: usize, end: usize },
    Open { start: usize, end: usize, name: String, attrs: Vec<(String, String)>, empty: bool },
    Close { start: usize, end: usize, name: String },
    /// A comment, declaration or processing instruction. Not shown.
    Other { start: usize, end: usize },
}

impl Token {
    pub fn start(&self) -> usize {
        match self {
            Token::Text { start, .. } | Token::Open { start, .. } | Token::Close { start, .. } | Token::Other { start, .. } => *start,
        }
    }

    pub fn end(&self) -> usize {
        match self {
            Token::Text { end, .. } | Token::Open { end, .. } | Token::Close { end, .. } | Token::Other { end, .. } => *end,
        }
    }
}

/// Splits markup into tokens covering the whole text, in order.
pub fn tokenize(text: &str) -> Vec<Token> {
    let b = text.as_bytes();
    let n = b.len();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    while i < n {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        // A tag, comment or declaration starts here. Anything that does not parse stays as text.
        let Some((token, next)) = tag_at(text, i) else {
            i += 1;
            continue;
        };
        if text_start < i {
            tokens.push(Token::Text { start: text_start, end: i });
        }
        tokens.push(token);
        i = next;
        text_start = next;
    }
    if text_start < n {
        tokens.push(Token::Text { start: text_start, end: n });
    }
    tokens
}

fn tag_at(text: &str, start: usize) -> Option<(Token, usize)> {
    let b = text.as_bytes();
    if text[start..].starts_with("<!--") {
        let end = text[start + 4..].find("-->").map(|p| start + 4 + p + 3).unwrap_or(text.len());
        return Some((Token::Other { start, end }, end));
    }
    if b.get(start + 1) == Some(&b'!') || b.get(start + 1) == Some(&b'?') {
        let end = text[start..].find('>').map(|p| start + p + 1).unwrap_or(text.len());
        return Some((Token::Other { start, end }, end));
    }
    let closing = b.get(start + 1) == Some(&b'/');
    let mut i = start + if closing { 2 } else { 1 };
    let name_start = i;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    if i == name_start || !b[name_start].is_ascii_alphabetic() {
        return None;
    }
    let name = text[name_start..i].to_ascii_lowercase();
    if closing {
        let end = text[i..].find('>').map(|p| i + p + 1)?;
        return Some((Token::Close { start, end, name }, end));
    }
    let mut attrs = Vec::new();
    let mut empty = false;
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i) {
            None => return None,
            Some(b'>') => {
                i += 1;
                break;
            }
            Some(b'/') => {
                empty = true;
                i += 1;
            }
            Some(_) => {
                let attr_start = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'>' && b[i] != b'/' {
                    i += 1;
                }
                if i == attr_start {
                    i += 1;
                    continue;
                }
                let key = text[attr_start..i].to_ascii_lowercase();
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                let mut value = String::new();
                if b.get(i) == Some(&b'=') {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    match b.get(i) {
                        Some(&q) if q == b'"' || q == b'\'' => {
                            let value_start = i + 1;
                            let close = text[value_start..].find(q as char).map(|p| value_start + p)?;
                            value = text[value_start..close].to_string();
                            i = close + 1;
                        }
                        _ => {
                            let value_start = i;
                            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                                i += 1;
                            }
                            value = text[value_start..i].to_string();
                        }
                    }
                }
                attrs.push((key, decode(&value)));
            }
        }
    }
    Some((Token::Open { start, end: i, name, attrs, empty }, i))
}

/// Decodes the entities of a text or attribute value. An unknown entity is kept as written.
pub fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(semi) = rest.find(';').filter(|&p| p <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => name.strip_prefix('#').and_then(|num| {
                let code = match num.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => num.parse().ok(),
                };
                code.and_then(char::from_u32)
            }),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A complete XHTML document for one chapter, linked to the book's style sheet.
pub fn document(lang: &str, title: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xml:lang=\"{lang}\" lang=\"{lang}\">\n<head><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"../style.css\"/></head>\n<body>{body}</body>\n</html>\n",
        escape(title)
    )
}

/// Escapes text for XHTML.
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Elements that have no content, written as `<name/>`.
pub fn is_void(name: &str) -> bool {
    matches!(name, "br" | "hr" | "img" | "meta" | "link" | "input" | "col" | "area" | "base" | "wbr")
}

/// Elements that end the paragraph before them when one is open.
fn closes_paragraph(name: &str) -> bool {
    matches!(
        name,
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "div" | "blockquote" | "ul" | "ol" | "li" | "table" | "section" | "article"
    )
}

/// Writes XHTML with every element balanced. A closing tag closes the elements opened after its
/// element too; a closing tag with nothing open to match is ignored.
#[derive(Default)]
pub struct Writer {
    pub out: String,
    stack: Vec<String>,
}

impl Writer {
    /// Opens an element with already-escaped attributes, or writes it at once when it is void.
    pub fn open(&mut self, name: &str, attrs: &str, empty: bool) {
        if is_void(name) || empty {
            self.out.push_str(&format!("<{name}{attrs}/>"));
            return;
        }
        if closes_paragraph(name) && self.stack.last().map(String::as_str) == Some("p") {
            self.close_top();
        }
        self.out.push_str(&format!("<{name}{attrs}>"));
        self.stack.push(name.to_string());
    }

    /// Closes the element named `name` and anything opened after it. Does nothing when none is open.
    pub fn close(&mut self, name: &str) {
        if !self.stack.iter().any(|n| n == name) {
            return;
        }
        while let Some(top) = self.stack.last().cloned() {
            self.close_top();
            if top == name {
                break;
            }
        }
    }

    pub fn text(&mut self, s: &str) {
        self.out.push_str(&escape(s));
    }

    pub fn raw(&mut self, s: &str) {
        self.out.push_str(s);
    }

    /// Closes every element still open.
    pub fn finish(mut self) -> String {
        while !self.stack.is_empty() {
            self.close_top();
        }
        self.out
    }

    fn close_top(&mut self) {
        if let Some(name) = self.stack.pop() {
            self.out.push_str(&format!("</{name}>"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_attributes_and_text_are_tokenized_in_order() {
        let tokens = tokenize("<p align=center>Hi <b>there</b><br/></p>");
        assert!(matches!(&tokens[0], Token::Open { name, attrs, .. } if name == "p" && attrs == &[("align".to_string(), "center".to_string())]));
        assert!(matches!(&tokens[1], Token::Text { start: 16, end: 19 }));
        assert!(matches!(&tokens[4], Token::Close { name, .. } if name == "b"));
        assert!(matches!(&tokens[5], Token::Open { name, empty: true, .. } if name == "br"));
    }

    #[test]
    fn entities_are_decoded_and_unknown_ones_kept() {
        assert_eq!(decode("a &amp; b &#233; &#xE9; &bogus; &"), "a & b é é &bogus; &");
    }

    #[test]
    fn unclosed_elements_are_closed_and_stray_closers_ignored() {
        let mut w = Writer::default();
        w.open("p", "", false);
        w.text("one");
        w.open("p", "", false);
        w.open("i", "", false);
        w.text("two");
        w.close("p");
        w.close("span");
        w.text(" end");
        assert_eq!(w.finish(), "<p>one</p><p><i>two</i></p> end");
    }
}
