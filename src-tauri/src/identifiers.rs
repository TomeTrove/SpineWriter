//! The ISBN of a book, kept as a second `dc:identifier` beside the package identifier (the one the
//! Identifier field shows). EPUB 3 marks it with an `identifier-type` refinement from the ONIX code
//! list 5: "15" for ISBN-13 and "02" for ISBN-10. The value is written as `urn:isbn:` and digits.

use std::collections::HashSet;

use quick_xml::events::Event;
use quick_xml::{Reader, Writer};

use crate::epub::{attr, dc_prefix};
use crate::people::{insert_before_metadata_close, items, Item};

/// The package identifier, and the ISBN (empty when the book has none).
#[derive(Debug, Default, PartialEq)]
pub struct Identifiers {
    pub book_id: String,
    pub isbn: String,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Whether an `identifier-type` value names an ISBN: the ONIX codes, or the word itself.
fn is_isbn_type(value: &str) -> bool {
    matches!(value.trim(), "15" | "02" | "ISBN")
}

/// Strips the `urn:isbn:` prefix and any hyphens and spaces, and upper-cases the check digit.
pub fn normalize(text: &str) -> String {
    let t = text.trim();
    let t = if t.to_ascii_lowercase().starts_with("urn:isbn:") { &t[9..] } else { t };
    t.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Whether a normalized ISBN has a valid length and check digit (ISBN-10 or ISBN-13).
pub fn is_valid_isbn(isbn: &str) -> bool {
    let digits: Vec<char> = isbn.chars().collect();
    match digits.len() {
        13 if digits.iter().all(|c| c.is_ascii_digit()) => {
            let sum: u32 = digits
                .iter()
                .enumerate()
                .map(|(i, c)| c.to_digit(10).unwrap() * if i % 2 == 0 { 1 } else { 3 })
                .sum();
            sum % 10 == 0
        }
        10 if digits[..9].iter().all(|c| c.is_ascii_digit()) && (digits[9].is_ascii_digit() || digits[9] == 'X') => {
            let sum: u32 = digits
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let v = if *c == 'X' { 10 } else { c.to_digit(10).unwrap() };
                    v * (10 - i as u32)
                })
                .sum();
            sum % 11 == 0
        }
        _ => false,
    }
}

/// The MARC/ONIX code for a normalized ISBN: "15" for 13 digits, "02" for 10.
fn type_code(isbn: &str) -> &'static str {
    if isbn.len() == 13 {
        "15"
    } else {
        "02"
    }
}

/// Whether an identifier is the ISBN: its value says so, or it has an ISBN `identifier-type`.
fn is_isbn_element(text: &str, id: Option<&str>, isbn_ids: &HashSet<String>) -> bool {
    text.trim().to_ascii_lowercase().starts_with("urn:isbn:") || id.is_some_and(|id| isbn_ids.contains(id))
}

/// The ids of the identifiers that have an ISBN `identifier-type`.
fn isbn_type_ids(all: &[Item]) -> HashSet<String> {
    all.iter()
        .filter(|i| i.is_meta("identifier-type") && is_isbn_type(&i.text))
        .filter_map(|i| i.get("refines").and_then(|r| r.strip_prefix('#')).map(str::to_string))
        .collect()
}

pub fn read(opf: &str) -> Result<Identifiers, String> {
    let all = items(opf)?;
    let isbn_ids = isbn_type_ids(&all);
    let mut out = Identifiers::default();
    for item in all.iter().filter(|i| i.name == "identifier") {
        if is_isbn_element(&item.text, item.get("id"), &isbn_ids) {
            if out.isbn.is_empty() {
                out.isbn = normalize(&item.text);
            }
        } else if out.book_id.is_empty() {
            out.book_id = item.text.trim().to_string();
        }
    }
    Ok(out)
}

/// Writes the ISBN (normalized) into the package file, replacing any ISBN it had. An empty `isbn`
/// removes the ISBN. Everything else is kept.
pub fn write(opf: &str, isbn: &str) -> Result<String, String> {
    let all = items(opf)?;
    let isbn_ids = isbn_type_ids(&all);

    let mut reader = Reader::from_str(opf);
    let mut events: Vec<Event<'static>> = Vec::new();
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }

    // Pass 1: the identifier elements that are the ISBN, by the index of their start tag.
    let mut drop_at = vec![false; events.len()];
    let mut dropped_ids: HashSet<String> = HashSet::new();
    let mut in_meta = false;
    let mut depth = 0usize;
    let mut open: Option<(usize, Option<String>, String)> = None;
    for (i, ev) in events.iter().enumerate() {
        match ev {
            Event::Start(e) if !in_meta => in_meta = e.local_name().as_ref() == "metadata",
            Event::End(e) if in_meta && depth == 0 && e.local_name().as_ref() == "metadata" => break,
            Event::Start(e) if in_meta => {
                if depth == 0 && e.local_name().as_ref() == "identifier" {
                    open = Some((i, attr(e, "id")?, String::new()));
                }
                depth += 1;
            }
            Event::Text(t) if in_meta && depth == 1 => {
                if let Some((_, _, text)) = open.as_mut() {
                    let raw = t.clone().into_inner();
                    text.push_str(&quick_xml::escape::unescape(&raw).map_err(err)?);
                }
            }
            Event::End(_) if in_meta => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some((start, id, text)) = open.take() {
                        if is_isbn_element(&text, id.as_deref(), &isbn_ids) {
                            drop_at[start] = true;
                            if let Some(id) = id {
                                dropped_ids.insert(id);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // Pass 2: copy the file, leaving out those identifiers and the metas that describe them.
    let mut out: Vec<Event<'static>> = Vec::with_capacity(events.len());
    let mut skip = 0usize;
    for (i, ev) in events.into_iter().enumerate() {
        if skip > 0 {
            match ev {
                Event::Start(_) => skip += 1,
                Event::End(_) => skip -= 1,
                _ => {}
            }
            continue;
        }
        if let Event::Start(e) | Event::Empty(e) = &ev {
            let is_start = matches!(ev, Event::Start(_));
            let drop_it = drop_at[i]
                || (e.local_name().as_ref() == "meta"
                    && attr(e, "property")?.as_deref() == Some("identifier-type")
                    && attr(e, "refines")?
                        .and_then(|r| r.strip_prefix('#').map(str::to_string))
                        .is_some_and(|id| dropped_ids.contains(&id)));
            if drop_it {
                if is_start {
                    skip = 1;
                }
                continue;
            }
        }
        out.push(ev);
    }

    let prefix = dc_prefix(&out);
    let mut writer = Writer::new(Vec::new());
    for ev in out {
        writer.write_event(ev).map_err(err)?;
    }
    let text = String::from_utf8(writer.into_inner()).map_err(err)?;

    let isbn = normalize(isbn);
    if isbn.is_empty() {
        return Ok(text);
    }
    let snippet = format!(
        "\n    <{prefix}:identifier id=\"sw-isbn\">urn:isbn:{isbn}</{prefix}:identifier>\n    <meta refines=\"#sw-isbn\" property=\"identifier-type\" scheme=\"onix:codelist5\">{}</meta>",
        type_code(&isbn)
    );
    Ok(insert_before_metadata_close(&text, &snippet))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPF: &str = r#"<package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">urn:uuid:1234</dc:identifier>
    <dc:title>Book</dc:title>
  </metadata></package>"#;

    #[test]
    fn checksums_accept_real_isbns_and_refuse_typos() {
        assert!(is_valid_isbn("9780306406157"));
        assert!(!is_valid_isbn("9780306406158"));
        assert!(is_valid_isbn("0306406152"));
        assert!(is_valid_isbn("080442957X"));
        assert!(!is_valid_isbn("0306406153"));
        assert!(!is_valid_isbn("12345"));
    }

    #[test]
    fn normalize_drops_hyphens_spaces_and_the_urn_prefix() {
        assert_eq!(normalize("978-0-306-40615-7"), "9780306406157");
        assert_eq!(normalize(" urn:isbn:080442957x "), "080442957X");
    }

    #[test]
    fn the_isbn_is_written_beside_the_package_identifier_and_read_back() {
        let written = write(OPF, "9780306406157").unwrap();
        assert!(written.contains("urn:isbn:9780306406157"));
        assert!(written.contains(r#"property="identifier-type""#));
        let back = read(&written).unwrap();
        assert_eq!(back, Identifiers { book_id: "urn:uuid:1234".into(), isbn: "9780306406157".into() });
    }

    #[test]
    fn writing_a_new_isbn_replaces_the_old_one() {
        let first = write(OPF, "9780306406157").unwrap();
        let second = write(&first, "0306406152").unwrap();
        assert_eq!(second.matches("urn:isbn:").count(), 1);
        assert_eq!(read(&second).unwrap().isbn, "0306406152");
        assert!(second.contains(r#">02</meta>"#));
    }

    #[test]
    fn an_empty_isbn_removes_the_identifier_and_keeps_the_book_id() {
        let with = write(OPF, "9780306406157").unwrap();
        let without = write(&with, "").unwrap();
        assert!(!without.contains("isbn"));
        assert!(!without.contains("identifier-type"));
        assert_eq!(read(&without).unwrap().book_id, "urn:uuid:1234");
    }
}
