//! Subjects of a book (`dc:subject`), with the scheme and code that EPUB 3 §5.5.3.2.5 lets each
//! one carry: `<meta refines="#id" property="authority">` names the scheme, and
//! `<meta refines="#id" property="term">` gives the code within it. A term is only written with
//! an authority, as the spec requires. Other elements of the package file are left as they are.

use std::collections::HashSet;

use quick_xml::events::{BytesText, Event};
use quick_xml::{Reader, XmlVersion};
use serde::{Deserialize, Serialize};

use crate::epub::{attr, dc_prefix, xml_escape};
use crate::people::{insert_before_metadata_close, items, Item};

/// One subject. `authority` and `term` are empty when the subject has no scheme.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Subject {
    pub label: String,
    #[serde(default)]
    pub authority: String,
    #[serde(default)]
    pub term: String,
}

/// Whitespace runs become one space, and the ends are trimmed.
fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Subject {
    /// The subject as it is written: collapsed, and with the term dropped when there is no scheme.
    /// None when there is no heading.
    pub fn cleaned(&self) -> Option<Subject> {
        let label = collapse(&self.label);
        if label.is_empty() {
            return None;
        }
        let authority = collapse(&self.authority);
        let term = if authority.is_empty() { String::new() } else { collapse(&self.term) };
        Some(Subject { label, authority, term })
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// The text of the refinement `property` that refines the element with this id, if any.
fn refinement(items: &[Item], id: &str, property: &str) -> String {
    let target = format!("#{id}");
    items
        .iter()
        .find(|i| i.is_meta(property) && i.get("refines") == Some(target.as_str()))
        .map(|i| collapse(&i.text))
        .unwrap_or_default()
}

/// Reads the subjects of a package file, in document order.
pub fn read(opf: &str) -> Result<Vec<Subject>, String> {
    let items = items(opf)?;
    let mut subjects = Vec::new();
    for item in items.iter().filter(|i| i.name == "subject") {
        let label = collapse(&item.text);
        if label.is_empty() {
            continue;
        }
        let (authority, term) = match item.get("id") {
            Some(id) => (refinement(&items, id, "authority"), refinement(&items, id, "term")),
            None => (String::new(), String::new()),
        };
        // A term without a scheme means nothing, so it is not kept.
        let term = if authority.is_empty() { String::new() } else { term };
        subjects.push(Subject { label, authority, term });
    }
    Ok(subjects)
}

/// Whether the package file is EPUB 3 (or has no version, which is read as 3). EPUB 2 has no
/// refinements, so only the labels are written for it.
fn is_epub3(opf: &str) -> Result<bool, String> {
    let mut reader = Reader::from_str(opf);
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => return Ok(true),
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == "package" => {
                let version = attr(&e, "version")?.unwrap_or_default();
                return Ok(!version.starts_with('2'));
            }
            _ => {}
        }
    }
}

fn refinement_xml(id: &str, property: &str, value: &str) -> String {
    format!(
        "<meta refines=\"#{id}\" property=\"{property}\">{}</meta>",
        xml_escape(value)
    )
}

/// Writes `subjects` into the package file. The subject elements the file has are replaced, in
/// place: the first one's position takes the new list. Each subject keeps the id and other
/// attributes (such as `xml:lang`) of the existing element at the same position. Refinements of
/// the replaced subjects are removed; everything else in the file is kept.
pub fn write(opf: &str, subjects: &[Subject]) -> Result<String, String> {
    let epub3 = is_epub3(opf)?;
    let wanted: Vec<Subject> = subjects.iter().filter_map(Subject::cleaned).collect();

    let mut reader = Reader::from_str(opf);
    let mut events: Vec<Event<'static>> = Vec::new();
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }

    // The existing subjects, in order: their id, and their other attributes.
    let mut old: Vec<(Option<String>, Vec<(String, String)>)> = Vec::new();
    let mut managed: HashSet<String> = HashSet::new();
    for ev in &events {
        if let Event::Start(e) | Event::Empty(e) = ev {
            if e.local_name().as_ref() != "subject" {
                continue;
            }
            let mut id = None;
            let mut others = Vec::new();
            for a in e.attributes() {
                let a = a.map_err(err)?;
                let key = a.key.as_ref().to_string();
                let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(err)?.into_owned();
                if key == "id" {
                    managed.insert(value.clone());
                    id = Some(value);
                } else {
                    others.push((key, value));
                }
            }
            old.push((id, others));
        }
    }

    // Ids for the new subjects: the existing ones where there are any, else fresh ones that the
    // file does not already use.
    let mut ids: Vec<String> = Vec::new();
    let mut next = 1;
    for i in 0..wanted.len() {
        let reused = old.get(i).and_then(|(id, _)| id.clone());
        let id = match reused {
            Some(id) => id,
            None => loop {
                let candidate = format!("sw-subject-{next}");
                next += 1;
                if !opf.contains(&format!("\"{candidate}\"")) && !ids.contains(&candidate) {
                    break candidate;
                }
            },
        };
        ids.push(id);
    }

    let prefix = dc_prefix(&events);
    let blocks: Vec<String> = wanted
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut open = format!("<{prefix}:subject");
            if epub3 {
                open.push_str(&format!(" id=\"{}\"", xml_escape(&ids[i])));
            }
            if let Some((_, others)) = old.get(i) {
                for (key, value) in others {
                    open.push_str(&format!(" {key}=\"{}\"", xml_escape(value)));
                }
            }
            let mut parts = vec![format!("{open}>{}</{prefix}:subject>", xml_escape(&s.label))];
            if epub3 && !s.authority.is_empty() {
                parts.push(refinement_xml(&ids[i], "authority", &s.authority));
                if !s.term.is_empty() {
                    parts.push(refinement_xml(&ids[i], "term", &s.term));
                }
            }
            parts.join("\n    ")
        })
        .collect();
    // Placed where the first old subject was: its indentation is already in front of it.
    let inline = blocks.join("\n    ");
    // Appended before </metadata> when there was no old subject to put them in place of.
    let appended: String = blocks.iter().map(|b| format!("\n    {b}")).collect();

    let mut out: Vec<Event<'static>> = Vec::with_capacity(events.len());
    let mut skip = 0usize;
    let mut placed = false;
    for ev in events {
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
            let local = e.local_name();
            let drop_it = if local.as_ref() == "subject" {
                true
            } else if local.as_ref() == "meta" {
                let property = attr(e, "property")?.unwrap_or_default();
                let refines = attr(e, "refines")?.unwrap_or_default();
                let refined = refines.strip_prefix('#').unwrap_or("");
                (property == "authority" || property == "term") && managed.contains(refined)
            } else {
                false
            };
            if drop_it {
                if local.as_ref() == "subject" && !placed && !inline.is_empty() {
                    out.push(Event::Text(BytesText::from_escaped(inline.clone())));
                    placed = true;
                }
                if is_start {
                    skip = 1;
                }
                continue;
            }
        }
        out.push(ev);
    }

    let mut writer = quick_xml::Writer::new(Vec::new());
    for ev in out {
        writer.write_event(ev).map_err(err)?;
    }
    let text = String::from_utf8(writer.into_inner()).map_err(err)?;
    if placed {
        Ok(text)
    } else {
        Ok(insert_before_metadata_close(&text, &appended))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Book</dc:title>
"##;

    fn opf(body: &str) -> String {
        format!("{HEAD}{body}  </metadata>\n</package>\n")
    }

    fn subject(label: &str, authority: &str, term: &str) -> Subject {
        Subject { label: label.into(), authority: authority.into(), term: term.into() }
    }

    #[test]
    fn spec_example_28_is_read_and_written_back_the_same() {
        let book = opf(
            r##"    <dc:subject id="subject01">FICTION / Occult &amp; Supernatural</dc:subject>
    <meta refines="#subject01" property="authority">BISAC</meta>
    <meta refines="#subject01" property="term">FIC024000</meta>
"##,
        );
        let read_back = read(&book).unwrap();
        assert_eq!(read_back, vec![subject("FICTION / Occult & Supernatural", "BISAC", "FIC024000")]);

        let written = write(&book, &read_back).unwrap();
        assert!(written.contains(r##"<meta refines="#subject01" property="authority">BISAC</meta>"##));
        assert!(written.contains(r##"<meta refines="#subject01" property="term">FIC024000</meta>"##));
        assert_eq!(read(&written).unwrap(), read_back);
    }

    #[test]
    fn spec_example_29_url_scheme_is_kept() {
        let book = opf(
            r##"    <dc:subject id="sbj01">Number Theory</dc:subject>
    <meta refines="#sbj01" property="authority">http://www.ams.org/msc/msc2010.html</meta>
    <meta refines="#sbj01" property="term">11</meta>
"##,
        );
        let read_back = read(&book).unwrap();
        assert_eq!(read_back[0].authority, "http://www.ams.org/msc/msc2010.html");
        assert_eq!(read(&write(&book, &read_back).unwrap()).unwrap(), read_back);
    }

    #[test]
    fn a_term_without_a_scheme_is_not_written() {
        let written = write(&opf(""), &[subject("Poetry", "", "P1")]).unwrap();
        assert!(!written.contains("property=\"term\""));
        assert_eq!(read(&written).unwrap(), vec![subject("Poetry", "", "")]);
    }

    #[test]
    fn existing_id_and_language_are_kept_on_the_same_subject() {
        let book = opf("    <dc:subject id=\"s1\" xml:lang=\"en\">Old</dc:subject>\n");
        let written = write(&book, &[subject("New", "", "")]).unwrap();
        assert!(written.contains(r##"<dc:subject id="s1" xml:lang="en">New</dc:subject>"##), "{written}");
        assert!(!written.contains("Old"));
    }

    #[test]
    fn refinements_of_removed_subjects_are_removed() {
        let book = opf(
            r##"    <dc:subject id="s1">Gone</dc:subject>
    <meta refines="#s1" property="authority">BISAC</meta>
"##,
        );
        let written = write(&book, &[]).unwrap();
        assert!(!written.contains("Gone"));
        assert!(!written.contains("authority"));
    }

    #[test]
    fn unrelated_refinements_are_left_alone() {
        let book = opf(
            r##"    <dc:creator id="creator1">Ada</dc:creator>
    <meta refines="#creator1" property="role" scheme="marc:relators">aut</meta>
    <dc:subject id="s1">Old</dc:subject>
"##,
        );
        let written = write(&book, &[subject("New", "", "")]).unwrap();
        assert!(written.contains(r##"<meta refines="#creator1" property="role" scheme="marc:relators">aut</meta>"##));
    }

    #[test]
    fn epub2_is_written_as_labels_only() {
        let book = r##"<package xmlns="http://www.idpf.org/2007/opf" version="2.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Book</dc:title></metadata></package>"##;
        let written = write(book, &[subject("Poetry", "BISAC", "P1")]).unwrap();
        assert!(written.contains("<dc:subject>Poetry</dc:subject>"), "{written}");
        assert!(!written.contains("refines"));
        assert_eq!(read(&written).unwrap(), vec![subject("Poetry", "", "")]);
    }

    #[test]
    fn ampersands_in_labels_round_trip() {
        let written = write(&opf(""), &[subject("Art & Design", "", "")]).unwrap();
        assert!(written.contains("Art &amp; Design"));
        assert_eq!(read(&written).unwrap(), vec![subject("Art & Design", "", "")]);
    }
}
