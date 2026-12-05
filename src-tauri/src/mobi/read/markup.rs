//! Builds the chapters of a Kindle book from its markup. The text is cut at the chapter starts (from
//! the contents index, or at page breaks), each chapter is written as XHTML with balanced elements,
//! pictures and links are rewritten to the book's own files, and every position a link points at is
//! given an anchor. MOBI 6 and KF8 both use this; KF8 adds its own link and picture forms.

use std::collections::{BTreeSet, HashMap};

use super::pdb::{Database, Header};
use super::xhtml::{self, Token, Writer};
use super::{picture_type, Chapter, Picture};

/// Tags whose content is not shown at all.
const HIDDEN: &[&str] = &["head", "style", "script", "guide", "title", "object"];

/// The pictures of the book, read from their records as they are first used. Picture number `n`
/// (from 1) is the record `first + n - 1`.
pub struct Pictures<'a, 'b> {
    db: &'a Database<'b>,
    first: Option<usize>,
    done: HashMap<usize, Option<String>>,
    out: Vec<Picture>,
}

impl<'a, 'b> Pictures<'a, 'b> {
    pub fn new(db: &'a Database<'b>, header: &Header) -> Self {
        Pictures { db, first: header.first_image, done: HashMap::new(), out: Vec::new() }
    }

    /// The name of picture number `n`, or None when it is not a picture MOBI can show.
    pub fn name(&mut self, n: usize) -> Option<String> {
        if let Some(known) = self.done.get(&n) {
            return known.clone();
        }
        let result = self.first.and_then(|first| {
            let record = first + n.checked_sub(1)?;
            let bytes = self.db.record(record);
            let (ext, media_type) = picture_type(bytes)?;
            let name = format!("img{n:05}.{ext}");
            self.out.push(Picture { name: name.clone(), media_type, data: bytes.to_vec() });
            Some(name)
        });
        self.done.insert(n, result.clone());
        result
    }

    pub fn take(self) -> Vec<Picture> {
        self.out
    }
}

/// What the builder reads from the book.
pub struct Source<'a> {
    pub text: &'a str,
    /// Chapter starts from the contents index: byte offset and label.
    pub entries: Vec<(usize, String)>,
    /// When there is no contents index, cut at page breaks instead.
    pub page_breaks: bool,
    /// KF8 only: the `aid` of each fragment, by fragment number (for `kindle:pos` links).
    pub fragment_aids: Vec<String>,
    pub lang: &'a str,
}

/// The chapters and their contents entries (chapter index and label).
pub struct Built {
    pub chapters: Vec<Chapter>,
    pub contents: Vec<(usize, String)>,
}

/// A number written in Kindle's base-32 digits ("0" to "9", then "A" to "V").
pub fn base32(s: &str) -> Option<usize> {
    if s.is_empty() {
        return None;
    }
    let mut value = 0usize;
    for c in s.chars() {
        let digit = match c {
            '0'..='9' => c as usize - '0' as usize,
            'A'..='V' => c as usize - 'A' as usize + 10,
            'a'..='v' => c as usize - 'a' as usize + 10,
            _ => return None,
        };
        value = value.checked_mul(32)?.checked_add(digit)?;
    }
    Some(value)
}

/// The `aid` in a fragment's selector, such as `P-//*[@aid='UGI0']`.
pub fn aid_from_selector(selector: &str) -> Option<String> {
    let start = selector.find("aid='")? + 5;
    let end = selector[start..].find('\'')? + start;
    Some(selector[start..end].to_string())
}

fn value_of<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// The target of a `kindle:pos:fid:XXXX:off:YYYY` link, as the element's `aid`.
fn kindle_pos_aid(href: &str, fragment_aids: &[String]) -> Option<String> {
    let rest = href.strip_prefix("kindle:pos:fid:")?;
    let fid = rest.split(':').next()?;
    let index = base32(fid)?;
    fragment_aids.get(index).filter(|a| !a.is_empty()).cloned()
}

pub fn build(src: &Source, pictures: &mut Pictures) -> Built {
    let text = src.text;
    let tokens = xhtml::tokenize(text);

    let snap = |p: usize| snap_to_tag(&tokens, p);
    let mut starts: BTreeSet<usize> = BTreeSet::new();
    starts.insert(0);
    let mut labels: HashMap<usize, String> = HashMap::new();
    for (offset, label) in &src.entries {
        let p = snap(*offset);
        starts.insert(p);
        labels.entry(p).or_insert_with(|| label.clone());
    }
    if src.entries.is_empty() && src.page_breaks {
        for t in &tokens {
            if let Token::Open { start, name, .. } = t {
                if name == "mbp:pagebreak" {
                    starts.insert(*start);
                }
            }
        }
    }
    let starts: Vec<usize> = starts.into_iter().collect();
    let chapter_of = |p: usize| starts.partition_point(|&s| s <= p).saturating_sub(1);

    // Link targets: every filepos value (MOBI 6), which gets an anchor where it falls.
    let mut targets: BTreeSet<usize> = BTreeSet::new();
    // Every element with an aid (KF8), and the chapter it is in.
    let mut aid_chapter: HashMap<String, usize> = HashMap::new();
    for t in &tokens {
        if let Token::Open { attrs, start, .. } = t {
            if let Some(v) = value_of(attrs, "filepos") {
                if let Ok(n) = v.trim().parse::<usize>() {
                    targets.insert(snap(n));
                }
            }
            if let Some(aid) = value_of(attrs, "aid") {
                aid_chapter.entry(aid.to_string()).or_insert(chapter_of(*start));
            }
        }
    }
    let mut cuts: BTreeSet<usize> = starts.iter().copied().collect();
    cuts.extend(targets.iter().copied());
    let cuts: Vec<usize> = cuts.into_iter().filter(|&c| text.is_char_boundary(c)).collect();

    let links = Links { aid_chapter: &aid_chapter, fragment_aids: &src.fragment_aids };
    let mut writer = Writer::default();
    let mut current = 0usize;
    let mut bodies: Vec<String> = Vec::new();
    let mut skip: Vec<String> = Vec::new();
    let mut next_cut = 0usize;

    for token in &tokens {
        let (s, e) = (token.start(), token.end());
        match token {
            Token::Text { .. } => {
                let mut at = s;
                while next_cut < cuts.len() && cuts[next_cut] < e {
                    let c = cuts[next_cut];
                    next_cut += 1;
                    if c < at {
                        continue;
                    }
                    if c > at {
                        emit_text(&mut writer, &skip, &text[at..c]);
                        at = c;
                    }
                    boundary(c, &targets, &chapter_of, &mut current, &mut writer, &mut bodies);
                }
                if at < e {
                    emit_text(&mut writer, &skip, &text[at..e]);
                }
            }
            _ => {
                while next_cut < cuts.len() && cuts[next_cut] <= s {
                    let c = cuts[next_cut];
                    next_cut += 1;
                    boundary(c, &targets, &chapter_of, &mut current, &mut writer, &mut bodies);
                }
                handle_tag(token, &mut writer, &mut skip, pictures, &chapter_of, &links);
            }
        }
    }
    while next_cut < cuts.len() {
        let c = cuts[next_cut];
        next_cut += 1;
        boundary(c, &targets, &chapter_of, &mut current, &mut writer, &mut bodies);
    }
    bodies.push(std::mem::take(&mut writer).finish());
    bodies.truncate(starts.len().max(1));
    while bodies.len() < starts.len() {
        bodies.push(String::new());
    }

    let mut chapters = Vec::new();
    let mut contents = Vec::new();
    for (index, body) in bodies.into_iter().enumerate() {
        let start = starts[index];
        let label = labels.get(&start).filter(|l| !l.trim().is_empty()).cloned();
        let title = label.clone().unwrap_or_else(|| {
            if index == 0 && start == 0 { "Front matter".to_string() } else { format!("Section {}", index + 1) }
        });
        if let Some(label) = label {
            contents.push((index, label));
        }
        let xhtml = xhtml::document(src.lang, &title, &body);
        chapters.push(Chapter { title, xhtml });
    }
    Built { chapters, contents }
}

/// The places links resolve through, for KF8's `kindle:pos` links.
struct Links<'a> {
    aid_chapter: &'a HashMap<String, usize>,
    fragment_aids: &'a [String],
}

impl Links<'_> {
    /// The chapter file and anchor of a `kindle:pos` link.
    fn kindle(&self, href: &str) -> Option<String> {
        let aid = kindle_pos_aid(href, self.fragment_aids)?;
        let chapter = *self.aid_chapter.get(&aid)?;
        Some(format!("ch{:03}.xhtml#aid-{aid}", chapter + 1))
    }
}

/// A cut point: moves the writer to the chapter that starts there and anchors the position when a link
/// points at it.
fn boundary(
    c: usize,
    targets: &BTreeSet<usize>,
    chapter_of: &dyn Fn(usize) -> usize,
    current: &mut usize,
    writer: &mut Writer,
    bodies: &mut Vec<String>,
) {
    let chapter = chapter_of(c);
    if chapter != *current {
        let finished = std::mem::take(writer);
        bodies.push(finished.finish());
        *current = chapter;
    }
    if targets.contains(&c) {
        writer.raw(&format!("<span id=\"fpos{c}\"></span>"));
    }
}

/// The position of a cut: a tag's start when the position is inside a tag.
fn snap_to_tag(tokens: &[Token], p: usize) -> usize {
    let idx = tokens.partition_point(|t| t.start() <= p);
    if idx == 0 {
        return 0;
    }
    let t = &tokens[idx - 1];
    match t {
        Token::Text { .. } => p,
        _ if p > t.start() && p < t.end() => t.start(),
        _ => p,
    }
}

fn emit_text(writer: &mut Writer, skip: &[String], raw: &str) {
    if !skip.is_empty() {
        return;
    }
    let decoded = xhtml::decode(raw);
    let collapsed: String = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return;
    }
    if decoded.starts_with(char::is_whitespace) {
        writer.text(" ");
    }
    writer.text(&collapsed);
    if decoded.ends_with(char::is_whitespace) {
        writer.text(" ");
    }
}

/// Maps a Kindle element to the XHTML element that shows it. None drops the tag but keeps its content.
fn xhtml_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "p" => "p",
        "div" | "pre" | "center" => "div",
        "h1" => "h1",
        "h2" => "h2",
        "h3" => "h3",
        "h4" => "h4",
        "h5" => "h5",
        "h6" => "h6",
        "blockquote" => "blockquote",
        "ul" => "ul",
        "ol" => "ol",
        "li" => "li",
        "table" => "table",
        "tr" => "tr",
        "td" | "th" => "td",
        "b" | "strong" => "b",
        "i" | "em" => "i",
        "u" => "u",
        "sub" => "sub",
        "sup" => "sup",
        "span" | "small" | "big" | "tt" | "code" => "span",
        "a" => "a",
        "br" => "br",
        "hr" => "hr",
        "img" | "image" => "img",
        _ => return None,
    })
}

/// The picture number of a `kindle:embed:XXXX` reference (KF8), by its base-32 number.
fn kindle_embed(value: &str) -> Option<usize> {
    let rest = value.strip_prefix("kindle:embed:")?;
    base32(rest.split('?').next()?)
}

/// The KF8 or MOBI 6 picture a tag shows, by its number. The number comes from `recindex` (MOBI 6) or
/// `src`/`href` (KF8).
fn picture_of(attrs: &[(String, String)], pictures: &mut Pictures) -> Option<String> {
    if let Some(n) = value_of(attrs, "recindex").and_then(|v| v.trim().parse::<usize>().ok()) {
        return pictures.name(n);
    }
    let reference = value_of(attrs, "src").or_else(|| attrs.iter().find(|(k, _)| k == "href" || k.ends_with(":href")).map(|(_, v)| v.as_str()))?;
    kindle_embed(reference).and_then(|n| pictures.name(n))
}

fn handle_tag(
    token: &Token,
    writer: &mut Writer,
    skip: &mut Vec<String>,
    pictures: &mut Pictures,
    chapter_of: &dyn Fn(usize) -> usize,
    links: &Links,
) {
    match token {
        Token::Open { name, attrs, empty, .. } => {
            // A void element (such as <meta> written without "/") has no content, so it never hides anything.
            let empty = *empty || xhtml::is_void(name);
            if !skip.is_empty() || HIDDEN.contains(&name.as_str()) {
                if !empty {
                    skip.push(name.clone());
                }
                return;
            }
            // KF8 chapter starts and other aids: the element is not shown, so its anchor is kept.
            if name == "body" {
                if let Some(aid) = value_of(attrs, "aid") {
                    writer.raw(&format!("<span id=\"aid-{}\"></span>", xhtml::escape(aid)));
                }
                return;
            }
            if name.starts_with("mbp:") || name == "html" {
                return;
            }
            let Some(mapped) = xhtml_name(name) else { return };
            match mapped {
                "img" => {
                    if let Some(picture) = picture_of(attrs, pictures) {
                        writer.open("img", &format!(" src=\"../images/{}\" alt=\"\"", xhtml::escape(&picture)), true);
                    }
                }
                "a" => {
                    let filepos = value_of(attrs, "filepos").and_then(|v| v.trim().parse::<usize>().ok());
                    let href = value_of(attrs, "href").unwrap_or("");
                    let target = match filepos {
                        Some(n) => Some(format!("ch{:03}.xhtml#fpos{n}", chapter_of(n) + 1)),
                        None if href.starts_with("kindle:pos:") => links.kindle(href),
                        None if href.starts_with("http://") || href.starts_with("https://") || href.starts_with("mailto:") => Some(href.to_string()),
                        None => None,
                    };
                    let attr = target.map(|t| format!(" href=\"{}\"", xhtml::escape(&t))).unwrap_or_default();
                    writer.open("a", &attr, empty);
                }
                _ => {
                    let mut attr = String::new();
                    if let Some(align) = value_of(attrs, "align") {
                        let align = align.to_ascii_lowercase();
                        if matches!(align.as_str(), "left" | "right" | "center" | "justify") {
                            let value = if name == "center" { "center" } else { align.as_str() };
                            attr.push_str(&format!(" style=\"text-align: {value}\""));
                        }
                    } else if name == "center" {
                        attr.push_str(" style=\"text-align: center\"");
                    }
                    if let Some(aid) = value_of(attrs, "aid") {
                        attr.push_str(&format!(" id=\"aid-{}\"", xhtml::escape(aid)));
                    }
                    writer.open(mapped, &attr, empty);
                }
            }
        }
        Token::Close { name, .. } => {
            if let Some(top) = skip.last() {
                if top == name {
                    skip.pop();
                }
                return;
            }
            if let Some(mapped) = xhtml_name(name) {
                if mapped != "img" {
                    writer.close(mapped);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_digits_run_from_zero_to_v() {
        assert_eq!(base32("0001"), Some(1));
        assert_eq!(base32("000E"), Some(14));
        assert_eq!(base32("0010"), Some(32));
        assert_eq!(base32("0Z"), None);
    }

    #[test]
    fn the_aid_is_read_from_a_fragment_selector() {
        assert_eq!(aid_from_selector("P-//*[@aid='UGI0']").as_deref(), Some("UGI0"));
        assert_eq!(aid_from_selector("nothing"), None);
    }

    #[test]
    fn a_kindle_position_link_resolves_to_the_chapter_of_its_fragment() {
        let fragments = vec!["zero".to_string(), "CCNA4".to_string()];
        assert_eq!(kindle_pos_aid("kindle:pos:fid:0001:off:0000000000", &fragments).as_deref(), Some("CCNA4"));
        assert_eq!(kindle_pos_aid("kindle:pos:fid:0009:off:0", &fragments), None);
    }
}
