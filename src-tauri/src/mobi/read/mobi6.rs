//! Converts a MOBI 6 book: the contents index gives the chapter starts, the text is built into chapters
//! by the shared builder (`markup`), and the cover is the picture EXTH 201 names.

use super::indx;
use super::markup::{self, Pictures, Source};
use super::pdb::{Database, Header};
use super::{text_of, Book};
use crate::import::rtf::cp1252;

pub fn convert(db: &Database, header: &Header, book: &mut Book) -> Result<(), String> {
    let raw = text_of(db, header);
    let text: String = if header.encoding == 1252 {
        raw.iter().map(|&b| cp1252(b)).collect()
    } else {
        String::from_utf8_lossy(&raw).into_owned()
    };

    let entries = contents_entries(db, header)?;
    let lang = if book.language.is_empty() { "en".to_string() } else { book.language.clone() };
    let source = Source {
        text: &text,
        page_breaks: entries.is_empty(),
        entries,
        fragment_aids: Vec::new(),
        lang: &lang,
    };
    let mut pictures = Pictures::new(db, header);
    let built = markup::build(&source, &mut pictures);
    book.chapters = built.chapters;
    book.contents = built.contents;
    // EXTH 201 holds the cover's number counted from the first picture (so 0 is picture 1).
    book.cover = header.exth.number(201).and_then(|n| pictures.name(n as usize + 1));
    book.pictures = pictures.take();
    Ok(())
}

/// The contents index: each entry's byte offset in the text, and its label.
pub fn contents_entries(db: &Database, header: &Header) -> Result<Vec<(usize, String)>, String> {
    let mut entries = Vec::new();
    if let Some(ncx) = header.ncx_index {
        let (index, items) = indx::read_entries(db, ncx)?;
        let strings = indx::read_cncx(db, ncx + 1 + index.data_records, index.cncx_records);
        for item in items {
            let Some(offset) = item.value(1) else { continue };
            let label = item.value(3).and_then(|o| strings.get(&o)).cloned().unwrap_or_default();
            entries.push((offset as usize, label));
        }
        entries.sort_by_key(|e| e.0);
    }
    Ok(entries)
}
