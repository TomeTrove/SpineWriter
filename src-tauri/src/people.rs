//! Contributors with a role (narrators, translators, illustrators, editors, and any other MARC
//! relator) and the series of a book. They live in the package file as `dc:contributor` elements
//! with a `role` refinement, and as `meta` elements, which the Dublin Core fields in `epub.rs` do
//! not cover.
//!
//! Only the elements this module manages are replaced when a book is written. Contributors with
//! no role (and every other element) are left as they are.

use std::collections::HashSet;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer, XmlVersion};
use serde::{Deserialize, Serialize};

use crate::epub::{attr, dc_prefix, xml_escape};

/// A person with a role: `role` is a MARC relator code such as "nrt".
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Contributor {
    pub name: String,
    pub role: String,
}

/// A collection the book belongs to, other than its series. `kind` is its `collection-type`
/// (the spec's "set" or "series"; empty when not given) and `position` its place in it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub name: String,
    pub kind: String,
    pub position: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct People {
    pub series: String,
    /// The position in the series, as text (for example "2" or "1.5").
    pub series_index: String,
    pub contributors: Vec<Contributor>,
    pub collections: Vec<Collection>,
}

/// The text of the refinement `property` of the element with this id, or empty when there is none.
fn refinement_text(items: &[Item], id: &str, property: &str) -> String {
    let target = format!("#{id}");
    items
        .iter()
        .find(|i| i.is_meta(property) && i.get("refines") == Some(target.as_str()))
        .map(|i| i.text.trim().to_string())
        .unwrap_or_default()
}

/// One direct child of `<metadata>`: its local name, attributes, and text. The text is not
/// trimmed, so callers trim it (or collapse it) themselves.
pub(crate) struct Item {
    pub(crate) name: String,
    attrs: Vec<(String, String)>,
    pub(crate) text: String,
}

impl Item {
    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub(crate) fn is_meta(&self, property: &str) -> bool {
        self.name == "meta" && self.get("property") == Some(property)
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// The direct children of `<metadata>` in document order.
pub(crate) fn items(opf: &str) -> Result<Vec<Item>, String> {
    let mut reader = Reader::from_str(opf);
    // Text is kept whole: with trimming on, the spaces around an entity such as `&amp;` are lost.
    reader.config_mut().trim_text(false);

    let mut out = Vec::new();
    let mut in_meta = false;
    let mut depth = 0usize;
    let mut open: Option<Item> = None;
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) => {
                if !in_meta {
                    in_meta = e.local_name().as_ref() == "metadata";
                    continue;
                }
                if depth == 0 {
                    open = Some(item(&e)?);
                }
                depth += 1;
            }
            Event::Empty(e) if in_meta && depth == 0 => out.push(item(&e)?),
            Event::Text(t) if in_meta && depth == 1 => {
                if let Some(current) = open.as_mut() {
                    let raw = t.into_inner();
                    let text = quick_xml::escape::unescape(&raw).map_err(err)?;
                    current.text.push_str(&text);
                }
            }
            // Entities such as `&amp;` arrive as their own events.
            Event::GeneralRef(r) if in_meta && depth == 1 => {
                if let Some(current) = open.as_mut() {
                    let entity = format!("&{};", r.xml10_content());
                    let text = quick_xml::escape::unescape(&entity).map_err(err)?;
                    current.text.push_str(&text);
                }
            }
            Event::End(e) if in_meta => {
                if depth == 0 && e.local_name().as_ref() == "metadata" {
                    break;
                }
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some(finished) = open.take() {
                        out.push(finished);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn item(e: &BytesStart) -> Result<Item, String> {
    let mut attrs = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(err)?;
        let key = a.key.local_name().as_ref().to_string();
        let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(err)?.into_owned();
        attrs.push((key, value));
    }
    Ok(Item {
        name: e.local_name().as_ref().to_string(),
        attrs,
        text: String::new(),
    })
}

/// The role code (for example "nrt") recorded for the element with this id, if any.
fn role_of<'a>(items: &'a [Item], id: &str) -> Option<&'a str> {
    let target = format!("#{id}");
    items
        .iter()
        .find(|i| i.is_meta("role") && i.get("refines") == Some(target.as_str()))
        .map(|i| i.text.trim())
}

/// Reads the contributors with a role and the series of a package file.
pub fn read(opf: &str) -> Result<People, String> {
    let items = items(opf)?;
    let mut people = People::default();

    for i in items.iter().filter(|i| i.name == "contributor") {
        let Some(id) = i.get("id") else { continue };
        let name = i.text.trim().to_string();
        if let Some(role) = role_of(&items, id).filter(|r| !r.is_empty()) {
            people.contributors.push(Contributor { name, role: role.to_string() });
        }
    }

    // The first collection of kind series (or with no kind) is the book's series. Every other
    // collection is listed as a collection.
    let found: Vec<&Item> = items.iter().filter(|i| i.is_meta("belongs-to-collection")).collect();
    let mut series_found = false;
    for item in &found {
        let name = item.text.trim().to_string();
        let id = item.get("id").unwrap_or("");
        let kind = refinement_text(&items, id, "collection-type");
        let position = refinement_text(&items, id, "group-position");
        if !series_found && (kind.is_empty() || kind == "series") {
            series_found = true;
            people.series = name;
            people.series_index = position;
        } else {
            people.collections.push(Collection { name, kind, position });
        }
    }
    if found.is_empty() {
        // Calibre's convention, for books that only have that.
        let calibre = |name: &str| {
            items
                .iter()
                .find(|i| i.name == "meta" && i.get("name") == Some(name))
                .and_then(|i| i.get("content"))
                .unwrap_or("")
                .trim()
                .to_string()
        };
        people.series = calibre("calibre:series");
        people.series_index = calibre("calibre:series_index");
    }
    Ok(people)
}

/// Whether a `meta` or `contributor` element is one this module replaces when a book is written.
fn is_managed(e: &BytesStart, managed: &HashSet<String>, collections: &HashSet<String>) -> Result<bool, String> {
    let local = e.local_name();
    let name = local.as_ref();
    if name == "contributor" {
        return Ok(attr(e, "id")?.is_some_and(|id| managed.contains(&id)));
    }
    if name != "meta" {
        return Ok(false);
    }
    let refines = attr(e, "refines")?.unwrap_or_default();
    let refined = refines.strip_prefix('#').unwrap_or("");
    match attr(e, "property")?.as_deref() {
        Some("role") => Ok(managed.contains(refined)),
        Some("belongs-to-collection") => Ok(attr(e, "id")?.is_some_and(|id| collections.contains(&id))),
        Some("collection-type") | Some("group-position") => Ok(collections.contains(refined)),
        _ => Ok(matches!(
            attr(e, "name")?.as_deref(),
            Some("calibre:series") | Some("calibre:series_index")
        )),
    }
}

/// Writes `people` into the package file. The contributors with a role and the series it replaces
/// are removed first; everything else in the file is kept.
pub fn write(opf: &str, people: &People) -> Result<String, String> {
    let before = items(opf)?;

    // The contributors that carry a role, and the series collections.
    let managed: HashSet<String> = before
        .iter()
        .filter(|i| i.name == "contributor")
        .filter_map(|i| i.get("id").map(|id| (id, role_of(&before, id))))
        .filter(|(_, role)| role.is_some_and(|r| !r.is_empty()))
        .map(|(id, _)| id.to_string())
        .collect();
    let collections: HashSet<String> = before
        .iter()
        .filter(|i| i.is_meta("belongs-to-collection"))
        .filter_map(|i| i.get("id").map(str::to_string))
        .collect();

    // Copy the file's events, leaving out the managed elements.
    let mut reader = Reader::from_str(opf);
    let mut events: Vec<Event<'static>> = Vec::new();
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }
    let prefix = dc_prefix(&events);

    let mut out: Vec<Event<'static>> = Vec::with_capacity(events.len());
    let mut skip = 0usize;
    for ev in events {
        if skip > 0 {
            match ev {
                Event::Start(_) => skip += 1,
                Event::End(_) => skip -= 1,
                _ => {}
            }
            continue;
        }
        let (is_start, drop) = match &ev {
            Event::Start(e) => (true, is_managed(e, &managed, &collections)?),
            Event::Empty(e) => (false, is_managed(e, &managed, &collections)?),
            _ => (false, false),
        };
        if drop {
            if is_start {
                skip = 1;
            }
            continue;
        }
        out.push(ev);
    }

    let mut writer = Writer::new(Vec::new());
    for ev in out {
        writer.write_event(ev).map_err(err)?;
    }
    let text = String::from_utf8(writer.into_inner()).map_err(err)?;
    let snippet = snippet(people, &prefix);
    Ok(insert_before_metadata_close(&text, &snippet))
}

/// The XML for the people and series, to go at the end of `<metadata>`.
fn snippet(people: &People, prefix: &str) -> String {
    let mut xml = String::new();
    let contributors = people
        .contributors
        .iter()
        .map(|c| (c.name.trim(), c.role.trim()))
        .filter(|(name, role)| !name.is_empty() && !role.is_empty());
    for (n, (name, role)) in contributors.enumerate() {
        let id = format!("sw-contributor-{}", n + 1);
        xml.push_str(&format!(
            "\n    <{prefix}:contributor id=\"{id}\">{}</{prefix}:contributor>",
            xml_escape(name)
        ));
        xml.push_str(&format!(
            "\n    <meta refines=\"#{id}\" property=\"role\" scheme=\"marc:relators\">{}</meta>",
            xml_escape(role)
        ));
    }
    let series = people.series.trim();
    if !series.is_empty() {
        xml.push_str(&format!(
            "\n    <meta property=\"belongs-to-collection\" id=\"sw-series\">{}</meta>",
            xml_escape(series)
        ));
        xml.push_str("\n    <meta refines=\"#sw-series\" property=\"collection-type\">series</meta>");
        let index = people.series_index.trim();
        if !index.is_empty() {
            xml.push_str(&format!(
                "\n    <meta refines=\"#sw-series\" property=\"group-position\">{}</meta>",
                xml_escape(index)
            ));
            xml.push_str(&format!(
                "\n    <meta name=\"calibre:series_index\" content=\"{}\"/>",
                xml_escape(index)
            ));
        }
        xml.push_str(&format!("\n    <meta name=\"calibre:series\" content=\"{}\"/>", xml_escape(series)));
    }
    for (n, c) in people.collections.iter().enumerate() {
        let name = c.name.trim();
        if name.is_empty() {
            continue;
        }
        let id = format!("sw-collection-{}", n + 1);
        xml.push_str(&format!(
            "\n    <meta property=\"belongs-to-collection\" id=\"{id}\">{}</meta>",
            xml_escape(name)
        ));
        let kind = c.kind.trim();
        if !kind.is_empty() {
            xml.push_str(&format!(
                "\n    <meta refines=\"#{id}\" property=\"collection-type\">{}</meta>",
                xml_escape(kind)
            ));
        }
        let position = c.position.trim();
        if !position.is_empty() {
            xml.push_str(&format!(
                "\n    <meta refines=\"#{id}\" property=\"group-position\">{}</meta>",
                xml_escape(position)
            ));
        }
    }
    xml
}

/// Puts `snippet` in front of the whitespace and `</...metadata>` closing tag, so the
/// indentation of the file is kept. Returns the text unchanged when there is no snippet.
pub(crate) fn insert_before_metadata_close(text: &str, snippet: &str) -> String {
    if snippet.is_empty() {
        return text.to_string();
    }
    let Some(tag) = text.rfind("metadata>") else { return text.to_string() };
    let Some(open) = text[..tag].rfind("</") else { return text.to_string() };
    let mut at = open;
    while at > 0 && text.as_bytes()[at - 1].is_ascii_whitespace() {
        at -= 1;
    }
    format!("{}{}{}", &text[..at], snippet, &text[at..])
}
