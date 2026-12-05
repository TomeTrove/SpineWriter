//! Exports the book as one plain text file: the title and author, then every chapter in reading
//! order. The text is read through `read`, which gives the current text of a file by its current
//! name, so unsaved edits are included.

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::epub::resolve;

const SEP_CELL: char = '\u{1}';
const PRE_OPEN: char = '\u{2}';
const PRE_CLOSE: char = '\u{3}';
/// One level of list indentation (two spaces once the text is tidied).
const INDENT: &str = "\u{4}";

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(Clone, Copy)]
enum List {
    Bullet,
    Number(u32),
}

/// The text of one XHTML chapter, as plain text.
pub fn html_to_text(xhtml: &str) -> Result<String, String> {
    let mut reader = Reader::from_str(xhtml);
    let mut out = String::new();
    let mut lists: Vec<List> = Vec::new();
    let mut skip = 0usize;
    let mut pre = 0usize;
    let mut cells_in_row = 0usize;

    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name().as_ref().to_string();
                match name.as_str() {
                    "head" | "style" | "script" | "title" | "nav" => skip += 1,
                    _ if skip > 0 => {}
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "blockquote" | "section" | "article" | "figure" | "figcaption" | "hr" => {
                        ensure_blank(&mut out);
                        if name == "hr" {
                            out.push_str("***");
                            ensure_blank(&mut out);
                        }
                    }
                    "ul" => {
                        lists.push(List::Bullet);
                        ensure_newline(&mut out);
                    }
                    "ol" => {
                        lists.push(List::Number(0));
                        ensure_newline(&mut out);
                    }
                    "li" => {
                        ensure_newline(&mut out);
                        let depth = lists.len().max(1);
                        out.push_str(&INDENT.repeat(depth - 1));
                        match lists.last_mut() {
                            Some(List::Number(n)) => {
                                *n += 1;
                                out.push_str(&format!("{n}. "));
                            }
                            _ => out.push_str("- "),
                        }
                    }
                    "br" => out.push('\n'),
                    "tr" => {
                        ensure_newline(&mut out);
                        cells_in_row = 0;
                    }
                    "td" | "th" => {
                        if cells_in_row > 0 {
                            out.push(SEP_CELL);
                        }
                        cells_in_row += 1;
                    }
                    "pre" => {
                        ensure_blank(&mut out);
                        pre += 1;
                        out.push(PRE_OPEN);
                    }
                    "img" => {
                        let alt = e
                            .attributes()
                            .flatten()
                            .find(|a| a.key.as_ref() == "alt")
                            .map(|a| a.unescape_value().map(|v| v.into_owned()).unwrap_or_default())
                            .unwrap_or_default();
                        let alt = alt.trim();
                        if !alt.is_empty() && skip == 0 {
                            out.push_str(&format!("[Image: {alt}]"));
                        }
                    }
                    _ => {}
                }
            }
            Event::End(e) => {
                let name = e.local_name().as_ref().to_string();
                match name.as_str() {
                    "head" | "style" | "script" | "title" | "nav" => skip = skip.saturating_sub(1),
                    _ if skip > 0 => {}
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div" | "blockquote" | "section" | "article" | "figure" | "figcaption" => {
                        ensure_blank(&mut out);
                    }
                    "ul" | "ol" => {
                        lists.pop();
                        ensure_blank(&mut out);
                    }
                    "li" => ensure_newline(&mut out),
                    "tr" => ensure_newline(&mut out),
                    "table" => ensure_blank(&mut out),
                    "pre" => {
                        pre = pre.saturating_sub(1);
                        out.push(PRE_CLOSE);
                        ensure_blank(&mut out);
                    }
                    _ => {}
                }
            }
            Event::Text(t) => {
                if skip > 0 {
                    continue;
                }
                let raw = t.clone().into_inner();
                let text = quick_xml::escape::unescape(&raw).map_err(err)?;
                push_text(&mut out, &text, pre > 0);
            }
            Event::GeneralRef(r) => {
                if skip > 0 {
                    continue;
                }
                // The reference name comes without its "&" and ";", so the entity is resolved as text.
                let entity = format!("&{};", r.xml10_content());
                let text = quick_xml::escape::unescape(&entity).map_err(err)?;
                push_text(&mut out, &text, pre > 0);
            }
            _ => {}
        }
    }
    Ok(tidy(&out))
}

fn ensure_newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn ensure_blank(out: &mut String) {
    ensure_newline(out);
    if !out.is_empty() && !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn push_text(out: &mut String, text: &str, in_pre: bool) {
    if in_pre {
        out.push_str(text);
    } else {
        // Line breaks and tabs inside a paragraph read as spaces, as they do in a web page.
        let flat: String = text
            .chars()
            .map(|c| match c {
                '\u{a0}' | '\n' | '\r' | '\t' => ' ',
                other => other,
            })
            .collect();
        out.push_str(&flat);
    }
}

/// Cleans the collected text: spaces are collapsed outside preformatted blocks, no line starts or
/// ends with a space, runs of blank lines become one, and the markers are turned into their output.
fn tidy(raw: &str) -> String {
    let mut out = String::new();
    let mut in_pre = false;
    let mut last_space = false;
    for c in raw.chars() {
        match c {
            PRE_OPEN => in_pre = true,
            PRE_CLOSE => in_pre = false,
            SEP_CELL => out.push('\t'),
            '\u{4}' => out.push_str("  "),
            '\r' => {}
            _ if in_pre => out.push(c),
            ' ' | '\t' => {
                if !last_space && !out.ends_with('\n') && !out.is_empty() {
                    out.push(' ');
                }
                last_space = true;
                continue;
            }
            '\n' => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push('\n');
            }
            _ => out.push(c),
        }
        last_space = false;
    }
    let mut collapsed = String::new();
    let mut blank = 0;
    for line in out.split('\n') {
        let line = line.trim_end_matches(' ');
        if line.trim().is_empty() && !line.contains('\t') {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        collapsed.push_str(line);
        collapsed.push('\n');
    }
    collapsed.trim_matches('\n').to_string()
}

/// The package file's title, author and reading order (as current file names), read from the OPF text.
pub struct Package {
    pub title: String,
    pub author: String,
    pub documents: Vec<String>,
}

pub fn read_package(opf: &str, opf_path: &str) -> Result<Package, String> {
    let mut reader = Reader::from_str(opf);
    reader.config_mut().trim_text(true);
    let dir = opf_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let base = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let mut title = String::new();
    let mut author = String::new();
    let mut manifest: Vec<(String, String, String)> = Vec::new(); // id, href, media type + properties
    let mut spine: Vec<String> = Vec::new();

    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) if e.local_name().as_ref() == "title" && title.is_empty() => {
                let raw = reader.read_text(e.name()).map_err(err)?.into_inner();
                title = quick_xml::escape::unescape(&raw).map_err(err)?.trim().to_string();
            }
            Event::Start(e) if e.local_name().as_ref() == "creator" && author.is_empty() => {
                let raw = reader.read_text(e.name()).map_err(err)?.into_inner();
                author = quick_xml::escape::unescape(&raw).map_err(err)?.trim().to_string();
            }
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name().as_ref().to_string();
                let attr = |key: &str| -> String {
                    e.attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == key)
                        .map(|a| a.unescape_value().map(|v| v.into_owned()).unwrap_or_default())
                        .unwrap_or_default()
                };
                match name.as_str() {
                    "item" => {
                        let props = attr("properties");
                        manifest.push((attr("id"), attr("href"), format!("{}|{}", attr("media-type"), props)));
                    }
                    "itemref" => {
                        if attr("linear") != "no" {
                            spine.push(attr("idref"));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    let mut documents = Vec::new();
    for idref in &spine {
        let Some((_, href, media)) = manifest.iter().find(|(id, _, _)| id == idref) else {
            continue;
        };
        let (media_type, props) = media.split_once('|').unwrap_or((media.as_str(), ""));
        let is_text = media_type == "application/xhtml+xml" || media_type == "text/html";
        if !is_text || props.split_whitespace().any(|p| p == "nav") {
            continue;
        }
        documents.push(resolve(&base, href));
    }
    Ok(Package { title, author, documents })
}

/// The whole book as text. `read` gives the current text of a file by its current name.
pub fn export_text(opf_path: &str, read: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let package = read_package(&read(opf_path)?, opf_path)?;
    let mut out = String::new();
    if !package.title.is_empty() {
        out.push_str(&package.title);
        out.push('\n');
    }
    if !package.author.is_empty() {
        out.push_str(&package.author);
        out.push('\n');
    }
    if !out.is_empty() {
        out.push('\n');
    }
    for (index, path) in package.documents.iter().enumerate() {
        let text = html_to_text(&read(path)?)?;
        if text.is_empty() {
            continue;
        }
        if index > 0 || !out.is_empty() {
            if !out.ends_with("\n\n") {
                out.push('\n');
            }
        }
        out.push_str(&text);
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn headings_and_paragraphs_are_separated_by_blank_lines() {
        let text = html_to_text("<html><body><h1>One</h1><p>First   line\n  here.</p><p>Second.</p></body></html>").unwrap();
        assert_eq!(text, "One\n\nFirst line here.\n\nSecond.");
    }

    #[test]
    fn entities_are_decoded_and_head_is_left_out() {
        let text = html_to_text(
            "<html><head><title>Hidden</title><style>p{}</style></head><body><p>Tom &amp; Jerry &lt;3 caf&#233;</p></body></html>",
        )
        .unwrap();
        assert_eq!(text, "Tom & Jerry <3 café");
    }

    #[test]
    fn lists_are_bulleted_or_numbered_and_nested() {
        let text = html_to_text(
            "<html><body><ol><li>Eggs</li><li>Milk<ul><li>Whole</li></ul></li></ol></body></html>",
        )
        .unwrap();
        assert_eq!(text, "1. Eggs\n2. Milk\n  - Whole");
    }

    #[test]
    fn tables_use_tabs_between_cells_and_newlines_between_rows() {
        let text = html_to_text("<html><body><table><tr><td>A</td><td>B</td></tr><tr><td>C</td><td>D</td></tr></table></body></html>").unwrap();
        assert_eq!(text, "A\tB\nC\tD");
    }

    #[test]
    fn preformatted_text_keeps_its_lines_and_images_show_their_alt_text() {
        let text = html_to_text(
            "<html><body><p>See:</p><pre>  x = 1\n    y = 2</pre><p>Here <img src=\"a.png\" alt=\"A lighthouse\"/> is it.</p></body></html>",
        )
        .unwrap();
        assert!(text.contains("  x = 1\n    y = 2"), "{text:?}");
        assert!(text.contains("Here [Image: A lighthouse] is it."), "{text:?}");
    }

    #[test]
    fn the_book_is_one_text_in_reading_order_with_title_and_author() {
        let opf = r#"<package xmlns="http://www.idpf.org/2007/opf" xmlns:dc="http://purl.org/dc/elements/1.1/">
          <metadata><dc:title>The Book</dc:title><dc:creator>An Author</dc:creator></metadata>
          <manifest>
            <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
            <item id="c2" href="text/two.xhtml" media-type="application/xhtml+xml"/>
            <item id="c1" href="text/one.xhtml" media-type="application/xhtml+xml"/>
          </manifest>
          <spine><itemref idref="c1"/><itemref idref="c2"/></spine>
        </package>"#;
        let mut files: HashMap<&str, &str> = HashMap::new();
        files.insert("OEBPS/content.opf", opf);
        files.insert("OEBPS/text/one.xhtml", "<html><body><h1>One</h1><p>Alpha.</p></body></html>");
        files.insert("OEBPS/text/two.xhtml", "<html><body><h1>Two</h1><p>Beta.</p></body></html>");
        let read = |name: &str| files.get(name).map(|s| s.to_string()).ok_or_else(|| format!("no {name}"));
        let text = export_text("OEBPS/content.opf", &read).unwrap();
        assert_eq!(text, "The Book\nAn Author\n\nOne\n\nAlpha.\n\nTwo\n\nBeta.\n");
    }
}
