//! Reads Kindle files (MOBI 6, and AZW3/KF8) and turns them into a book: chapters of XHTML, pictures,
//! the contents and the metadata. The result is written as an EPUB by `open_doc`.

pub mod indx;
pub mod kf8;
pub mod markup;
pub mod mobi6;
pub mod pdb;
pub mod xhtml;

use super::palmdoc;
use pdb::{Database, Exth, Header};

/// A chapter of the converted book: its title (for the contents) and its XHTML.
pub struct Chapter {
    pub title: String,
    pub xhtml: String,
}

/// A picture of the converted book, stored under `images/<name>`.
pub struct Picture {
    pub name: String,
    pub media_type: &'static str,
    pub data: Vec<u8>,
}

/// What a Kindle file holds once read: the chapters, pictures and metadata of the EPUB it becomes.
#[derive(Default)]
pub struct Book {
    pub title: String,
    pub authors: Vec<String>,
    pub language: String,
    pub publisher: String,
    pub description: String,
    pub isbn: String,
    pub date: String,
    pub subjects: Vec<String>,
    pub chapters: Vec<Chapter>,
    pub pictures: Vec<Picture>,
    /// The picture used as the cover, by its name in `pictures`.
    pub cover: Option<String>,
    /// Contents entries: the chapter each one opens (its index in `chapters`) and its label.
    pub contents: Vec<(usize, String)>,
    /// Things the book holds that cannot be carried over, in words the user can read.
    pub skipped: Vec<String>,
    /// The book's own style sheet (KF8 keeps its CSS), when it has one.
    pub stylesheet: Option<String>,
}

/// The text of a Kindle file as the bytes the records hold, with each record's trailing data removed
/// and decompressed.
pub fn text_of(db: &Database, header: &Header) -> Vec<u8> {
    let mut text = Vec::new();
    let last = header.text_records.min(db.len().saturating_sub(1));
    for i in 1..=last {
        let record = pdb::strip_trailing(db.record(i), header.extra_flags);
        if header.compression == 2 {
            text.extend(palmdoc::decompress(record));
        } else {
            text.extend_from_slice(record);
        }
    }
    text
}

/// The picture type of image bytes, from their first bytes. None for anything MOBI does not show.
pub fn picture_type(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(("png", "image/png"))
    } else if bytes.starts_with(b"GIF8") {
        Some(("gif", "image/gif"))
    } else if bytes.len() >= 12 && bytes[0..4] == *b"RIFF" && bytes[8..12] == *b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

/// The metadata fields of the book, from the EXTH block and the full name.
pub fn metadata(exth: &Exth, full_name: &str, book: &mut Book) {
    book.title = exth.first(503).map(str::to_string).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| full_name.to_string());
    book.authors = exth.all(100);
    book.publisher = exth.first(101).unwrap_or_default().to_string();
    book.description = exth.first(103).unwrap_or_default().to_string();
    book.isbn = exth.first(104).unwrap_or_default().to_string();
    book.subjects = exth.all(105);
    book.date = exth.first(106).unwrap_or_default().to_string();
    book.language = exth.first(524).unwrap_or("en").to_string();
}

/// Reads a Kindle file's bytes into a book. A dual-format file (MOBI 6 followed by its KF8 part) is read
/// from its KF8 part, which is the newer and more complete of the two.
pub fn read(data: &[u8]) -> Result<Book, String> {
    let whole = Database::parse(data)?;
    let mut db = whole;
    let mut header = pdb::header(db.record(0))?;
    if header.mobi_version < 8 {
        if let Some(boundary) = header.exth.number(121).map(|n| n as usize).filter(|&n| n > 0 && n < db.len()) {
            let kf8 = db.from_record(boundary);
            let kf8_header = pdb::header(kf8.record(0))?;
            if kf8_header.mobi_version >= 8 {
                db = kf8;
                header = kf8_header;
            }
        }
    }
    let mut book = Book::default();
    metadata(&header.exth, &header.full_name, &mut book);
    if header.mobi_version >= 8 {
        kf8::convert(&db, &header, &mut book)?;
    } else {
        mobi6::convert(&db, &header, &mut book)?;
    }
    Ok(book)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sample file in the repository root, or the path in KINDLE_SAMPLE. None when it is not there.
    fn sample(name: &str) -> Option<Vec<u8>> {
        let path = std::env::var("KINDLE_SAMPLE").ok().unwrap_or_else(|| format!("{}/../{name}", env!("CARGO_MANIFEST_DIR")));
        std::fs::read(path).ok()
    }

    /// Every internal href points at a file in the book and at an id that file has.
    fn assert_links_resolve(book: &Book) {
        let files: Vec<String> = book.chapters.iter().enumerate().map(|(i, _)| format!("ch{:03}.xhtml", i + 1)).collect();
        for (i, chapter) in book.chapters.iter().enumerate() {
            for href in chapter.xhtml.split("href=\"").skip(1).filter_map(|s| s.split('"').next()) {
                if href.starts_with("http") || href.starts_with("mailto") || href.starts_with("../") {
                    continue;
                }
                let (file, anchor) = href.split_once('#').unwrap_or((href, ""));
                let target = if file.is_empty() { i } else {
                    match files.iter().position(|f| f == file) {
                        Some(t) => t,
                        None => panic!("chapter {} links to missing file {href}", i + 1),
                    }
                };
                if !anchor.is_empty() {
                    let needle = format!("id=\"{anchor}\"");
                    let span = format!("id=\"{anchor}\"");
                    assert!(
                        book.chapters[target].xhtml.contains(&needle) || book.chapters[target].xhtml.contains(&span),
                        "chapter {} links to a missing anchor {href}",
                        i + 1
                    );
                }
            }
        }
    }

    #[test]
    fn picture_types_are_recognised_from_their_bytes() {
        assert_eq!(picture_type(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap().0, "jpg");
        assert_eq!(picture_type(b"GIF89a....").unwrap().0, "gif");
        assert!(picture_type(b"<svg></svg>").is_none());
    }

    #[test]
    fn the_alice_mobi_sample_reads_as_a_book_with_chapters_and_contents() {
        let Some(data) = sample("Alices Adventures in Wonderland.mobi") else {
            println!("skipped: the sample MOBI is not in the repository root");
            return;
        };
        let book = read(&data).unwrap();
        assert_eq!(book.title, "Alice's Adventures in Wonderland");
        assert_eq!(book.contents.len(), 12);
        assert_eq!(book.contents[0].1, "I. Down the Rabbit-Hole");
        assert_eq!(book.chapters.len(), 13, "front matter, then twelve chapters");
        assert!(!book.pictures.is_empty());
        assert_links_resolve(&book);
    }

    #[test]
    fn the_alice_azw3_sample_reads_as_a_book_with_chapters_and_contents() {
        let Some(data) = sample("Alices Adventures in Wonderland.azw3") else {
            println!("skipped: the sample AZW3 is not in the repository root");
            return;
        };
        let book = read(&data).unwrap();
        assert_eq!(book.title, "Alice's Adventures in Wonderland");
        assert_eq!(book.contents.len(), 12);
        assert_eq!(book.contents[0].1, "I. Down the Rabbit-Hole");
        assert!(book.stylesheet.as_deref().unwrap_or("").contains('{'), "the book's style sheet is kept");
        assert!(!book.pictures.is_empty());
        assert!(book.chapters.iter().all(|c| !c.xhtml.contains("kindle:")), "no kindle: address is left in the output");
        assert_links_resolve(&book);
    }

    /// The words a chapter shows: its text with the markup removed.
    fn visible_words(xhtml: &str) -> usize {
        let body = xhtml.split("<body").nth(1).unwrap_or("");
        let mut text = String::new();
        let mut in_tag = false;
        for c in body.chars() {
            match c {
                '<' => in_tag = true,
                '>' => {
                    in_tag = false;
                    text.push(' ');
                }
                _ if !in_tag => text.push(c),
                _ => {}
            }
        }
        text.split_whitespace().count()
    }

    #[test]
    fn the_mobi_and_azw3_samples_hold_the_same_words() {
        let (Some(mobi), Some(azw3)) = (sample("Alices Adventures in Wonderland.mobi"), sample("Alices Adventures in Wonderland.azw3")) else {
            println!("skipped: both Alice samples are needed");
            return;
        };
        let words = |book: &Book| -> usize { book.chapters.iter().map(|c| visible_words(&c.xhtml)).sum() };
        let (a, b) = (words(&read(&mobi).unwrap()), words(&read(&azw3).unwrap()));
        assert!(a > 20_000, "the book has its words ({a})");
        let difference = (a as f64 - b as f64).abs() / a as f64;
        assert!(difference < 0.05, "MOBI has {a} words, AZW3 has {b}");
    }

    /// Writes the converted chapters to the folder in KINDLE_DUMP, for reading by hand.
    #[test]
    #[ignore]
    fn dump_chapters() {
        let name = std::env::var("KINDLE_NAME").unwrap_or_else(|_| "Alices Adventures in Wonderland.azw3".to_string());
        let data = sample(&name).expect("sample");
        let book = read(&data).unwrap();
        let dir = std::env::var("KINDLE_DUMP").expect("set KINDLE_DUMP");
        std::fs::create_dir_all(&dir).unwrap();
        for (i, c) in book.chapters.iter().enumerate() {
            std::fs::write(format!("{dir}/ch{:03}.xhtml", i + 1), &c.xhtml).unwrap();
        }
        println!("CHAPTERS {} PICTURES {} COVER {:?}", book.chapters.len(), book.pictures.len(), book.cover);
    }
}
