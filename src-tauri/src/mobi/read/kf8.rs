//! Converts a KF8 book (AZW3). Its text holds the markup of the whole book in reading order, followed
//! by its style sheets. The flow table (FDST) says where each part starts and ends: the first part is
//! the markup, the others are style sheets. The contents index gives the chapter starts, and the
//! fragment index gives the `aid` of each piece so `kindle:pos` links can be resolved.

use super::indx;
use super::markup::{self, aid_from_selector, Pictures, Source};
use super::mobi6::contents_entries;
use super::pdb::{u32_at, Database, Header};
use super::{text_of, Book};

pub fn convert(db: &Database, header: &Header, book: &mut Book) -> Result<(), String> {
    let raw = text_of(db, header);
    let (markup_end, css) = flows(db, &raw);
    let text = String::from_utf8_lossy(&raw[..markup_end]).into_owned();

    let entries = contents_entries(db, header)?;
    let fragment_aids = match header.fragment_index {
        Some(index) => fragment_aids(db, index)?,
        None => Vec::new(),
    };
    let lang = if book.language.is_empty() { "en".to_string() } else { book.language.clone() };
    let source = Source {
        text: &text,
        page_breaks: entries.is_empty(),
        entries,
        fragment_aids,
        lang: &lang,
    };
    let mut pictures = Pictures::new(db, header);
    let built = markup::build(&source, &mut pictures);
    book.chapters = built.chapters;
    book.contents = built.contents;
    book.cover = header.exth.number(201).and_then(|n| pictures.name(n as usize + 1));
    book.pictures = pictures.take();
    book.stylesheet = (!css.trim().is_empty()).then_some(css);
    Ok(())
}

/// Where the markup ends and the style sheets are, from the flow table. Returns the end of the markup
/// and the style sheets joined. Without a flow table, the whole text is markup.
fn flows(db: &Database, raw: &[u8]) -> (usize, String) {
    let Some(fdst) = (0..db.len()).map(|i| db.record(i)).find(|r| r.starts_with(b"FDST")) else {
        return (raw.len(), String::new());
    };
    let count = u32_at(fdst, 8).unwrap_or(0) as usize;
    let mut ranges = Vec::new();
    for i in 0..count {
        let (Some(start), Some(end)) = (u32_at(fdst, 12 + 8 * i), u32_at(fdst, 16 + 8 * i)) else { break };
        ranges.push((start as usize, (end as usize).min(raw.len())));
    }
    let markup_end = match ranges.first() {
        Some(&(_, end)) if end > 0 => end,
        _ => raw.len(),
    };
    let mut css = String::new();
    for &(start, end) in ranges.iter().skip(1) {
        if let Some(part) = raw.get(start..end) {
            css.push_str(&String::from_utf8_lossy(part));
            css.push('\n');
        }
    }
    // Style sheets refer to the book's own resources by kindle: addresses, which an EPUB cannot follow.
    let css = css.replace("url(kindle:", "url(missing:");
    (markup_end, css)
}

/// The `aid` of each fragment, in fragment order (the number in a `kindle:pos` link indexes this list).
fn fragment_aids(db: &Database, index: usize) -> Result<Vec<String>, String> {
    let (header, entries) = indx::read_entries(db, index)?;
    let strings = indx::read_cncx(db, index + 1 + header.data_records, header.cncx_records);
    Ok(entries
        .iter()
        .map(|e| {
            e.value(2)
                .and_then(|offset| strings.get(&offset))
                .and_then(|selector| aid_from_selector(selector))
                .unwrap_or_default()
        })
        .collect())
}
