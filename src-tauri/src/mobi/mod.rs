//! Writes the open book as a MOBI file, the format Kindle reads, with the writer built in so no other
//! program is needed. The book is written as it is now, unsaved edits included. The file is MOBI 6
//! (a PalmDOC wrapper): it keeps the text, the structure, the character styles, the pictures, the
//! contents and the metadata. Style sheets, fixed layout, audio and video are not in it.

mod html;
mod images;
pub mod palmdoc;
pub mod read;
mod writer;

use std::collections::HashSet;
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;

use crate::epub::{parse_metadata, resolve};
use crate::export_txt::{html_to_text, read_package};
use html::Markup;
use images::Images;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// What was written, for the message the app shows.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Summary {
    pub chapters: usize,
    pub images: usize,
    /// Things the format cannot hold, in words the user can read.
    pub skipped: Vec<String>,
    pub bytes: usize,
}

/// Writes the book at `opf_path` to `dest`. `read_text` and `read_bytes` give the current contents of
/// a file in the book by its current name.
pub fn export(
    opf_path: &str,
    read_text: &dyn Fn(&str) -> Result<String, String>,
    read_bytes: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    dest: &Path,
) -> Result<Summary, String> {
    let opf = read_text(opf_path)?;
    let package = read_package(&opf, opf_path)?;
    let meta = parse_metadata(&opf)?;
    if package.documents.is_empty() {
        return Err("The book has no text to export.".to_string());
    }
    let mut documents = Vec::new();
    for name in &package.documents {
        documents.push((name.clone(), read_text(name)?));
    }
    let mut known = HashSet::new();
    for (name, xhtml) in &documents {
        html::keys_of(name, xhtml, &mut known)?;
    }

    let mut images = Images::default();
    let cover = cover_name(&opf, opf_path)?;
    let mut markup = Markup::new(&known, &mut images, read_bytes);

    // The cover is the first picture, so it is picture 1 and the cover record.
    let cover_number = cover.and_then(|name| markup.picture(&name));
    if let Some(number) = cover_number {
        markup.raw(&format!("<p align=\"center\"><img recindex=\"{number:05}\"/></p>"));
        markup.raw("<mbp:pagebreak/>");
    }

    let title = if meta.title.trim().is_empty() { package.title.clone() } else { meta.title.clone() };
    let title = if title.trim().is_empty() { "Untitled".to_string() } else { title };
    markup.raw("<h1>");
    markup.text(&title);
    markup.raw("</h1>");
    let author = if meta.creators.is_empty() { package.author.clone() } else { meta.creators.join(", ") };
    if !author.is_empty() {
        markup.raw("<p>");
        markup.text(&author);
        markup.raw("</p>");
    }
    markup.raw("<mbp:pagebreak/>");

    let titles: Vec<String> = documents.iter().enumerate().map(|(i, (_, xhtml))| chapter_title(xhtml, i)).collect();
    markup.raw("<h1>");
    markup.text("Contents");
    markup.raw("</h1>");
    for ((name, _), chapter) in documents.iter().zip(&titles) {
        markup.raw("<p>");
        markup.link_open(name);
        markup.text(chapter);
        markup.raw("</a></p>");
    }
    markup.raw("<mbp:pagebreak/>");

    for (name, xhtml) in &documents {
        markup.add_document(name, xhtml)?;
    }
    let text = markup.finish();

    let book = writer::Book {
        title,
        authors: meta.creators.clone(),
        language: meta.language.clone(),
        publisher: meta.publisher.clone(),
        description: meta.description.clone(),
        date: meta.date.clone(),
        isbn: meta.isbn.clone(),
        subjects: meta.subjects.iter().map(|s| s.label.clone()).collect(),
        text,
        has_cover: cover_number.is_some(),
        images: std::mem::take(&mut images.records),
    };
    let bytes = writer::write(&book)?;
    std::fs::write(dest, &bytes).map_err(err)?;

    let skipped = if images.skipped.is_empty() {
        Vec::new()
    } else {
        let count = images.skipped.len();
        vec![format!(
            "{count} picture{} MOBI cannot show (only JPEG, GIF, PNG and WebP are kept)",
            if count == 1 { "" } else { "s" }
        )]
    };
    Ok(Summary { chapters: documents.len(), images: book.images.len(), skipped, bytes: bytes.len() })
}

/// A chapter's contents entry: its first heading, else its document title, else the first line of its text.
fn chapter_title(xhtml: &str, number: usize) -> String {
    let title = element_text(xhtml, is_heading)
        .or_else(|| element_text(xhtml, |name| name == "title"))
        .or_else(|| {
            let text = html_to_text(xhtml).unwrap_or_default();
            text.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_string)
        });
    match title {
        Some(title) => title.chars().take(120).collect(),
        None => format!("Section {}", number + 1),
    }
}

/// The text of the first element whose name matches `wanted` and that has any text.
fn element_text(xhtml: &str, wanted: fn(&str) -> bool) -> Option<String> {
    let mut reader = Reader::from_str(xhtml);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match reader.read_event().ok()? {
            Event::Eof => return None,
            Event::Start(e) if wanted(e.local_name().as_ref()) => {
                inside = true;
                text.clear();
            }
            Event::End(e) if inside && wanted(e.local_name().as_ref()) => {
                let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !collapsed.is_empty() {
                    return Some(collapsed);
                }
                inside = false;
            }
            Event::Text(t) if inside => {
                let raw = t.into_inner();
                text.push_str(&quick_xml::escape::unescape(&raw).ok()?);
            }
            _ => {}
        }
    }
}

fn is_heading(name: &str) -> bool {
    matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// The cover picture named by the package: the image marked "cover-image", or the one a
/// `<meta name="cover">` points at.
fn cover_name(opf: &str, opf_path: &str) -> Result<Option<String>, String> {
    let dir = opf_path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let base = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let mut reader = Reader::from_str(opf);
    // id, href, media type, properties
    let mut items: Vec<(String, String, String, String)> = Vec::new();
    let mut meta_cover: Option<String> = None;
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                let attr = |key: &str| {
                    e.attributes()
                        .flatten()
                        .find(|a| a.key.as_ref() == key)
                        .and_then(|a| a.unescape_value().ok())
                        .map(|v| v.into_owned())
                        .unwrap_or_default()
                };
                match e.local_name().as_ref() {
                    "item" => items.push((attr("id"), attr("href"), attr("media-type"), attr("properties"))),
                    "meta" if attr("name") == "cover" => meta_cover = Some(attr("content")),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    let is_image = |media: &str| media.starts_with("image/");
    let marked = items
        .iter()
        .find(|(_, _, media, props)| is_image(media) && props.split_whitespace().any(|p| p == "cover-image"));
    let chosen = marked.or_else(|| {
        meta_cover
            .as_ref()
            .and_then(|id| items.iter().find(|(item_id, _, media, _)| item_id == id && is_image(media)))
    });
    Ok(chosen.map(|(_, href, _, _)| resolve(&base, href)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mobi::palmdoc::decompress;
    use std::collections::HashMap;

    const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="id">urn:test</dc:identifier>
    <dc:title>Lantern Keeper</dc:title>
    <dc:creator>A. Writer</dc:creator>
    <dc:language>en</dc:language>
  </metadata>
  <manifest>
    <item id="cover" href="images/cover.png" media-type="image/png" properties="cover-image"/>
    <item id="c1" href="text/one.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="text/two.xhtml" media-type="application/xhtml+xml"/>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
  </manifest>
  <spine><itemref idref="c1"/><itemref idref="c2"/></spine>
</package>"#;

    const ONE: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body>
  <h1>One</h1><p>Read <a href="two.xhtml#sec">on to the second part</a>.</p>
  <p><img src="../images/cover.png" alt="The cover"/></p></body></html>"#;

    const TWO: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body>
  <h2 id="sec">Second</h2><p>Tom &amp; Jerry.</p></body></html>"#;

    fn png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(12, 12, image::Rgba([200, 30, 30, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    /// The decompressed markup of a MOBI file, and its picture records.
    fn read_back(file: &[u8]) -> (String, Vec<Vec<u8>>) {
        let records = writer::read_records(file);
        let text_records = u16::from_be_bytes([records[0][8], records[0][9]]) as usize;
        let mut text = Vec::new();
        for record in &records[1..=text_records] {
            text.extend(decompress(record));
        }
        let pictures = records[text_records + 1..records.len() - 3].to_vec();
        (String::from_utf8(text).unwrap(), pictures)
    }

    fn position_after(text: &str, marker: &str) -> usize {
        let start = text.find(marker).unwrap() + marker.len();
        text[start..start + 10].parse().unwrap()
    }

    #[test]
    fn the_book_is_written_with_cover_contents_chapters_and_working_links() {
        let mut texts = HashMap::new();
        texts.insert("OEBPS/content.opf".to_string(), OPF.to_string());
        texts.insert("OEBPS/text/one.xhtml".to_string(), ONE.to_string());
        texts.insert("OEBPS/text/two.xhtml".to_string(), TWO.to_string());
        let mut binaries = HashMap::new();
        binaries.insert("OEBPS/images/cover.png".to_string(), png());

        let read_text = |name: &str| texts.get(name).cloned().ok_or_else(|| format!("missing {name}"));
        let read_bytes = |name: &str| binaries.get(name).cloned().ok_or_else(|| format!("missing {name}"));
        let dest = std::env::temp_dir().join(format!("spinewriter-mobi-test-{}.mobi", std::process::id()));
        let summary = export("OEBPS/content.opf", &read_text, &read_bytes, &dest).unwrap();
        let file = std::fs::read(&dest).unwrap();
        let _ = std::fs::remove_file(&dest);

        assert_eq!(summary.chapters, 2);
        assert_eq!(summary.images, 1);
        assert!(summary.skipped.is_empty());
        assert_eq!(summary.bytes, file.len());

        let (text, pictures) = read_back(&file);
        assert!(text.starts_with("<p align=\"center\"><img recindex=\"00001\"/></p><mbp:pagebreak/>"), "{}", &text[..80]);
        assert!(text.contains("<h1>Lantern Keeper</h1>"));
        assert!(text.contains("<p>A. Writer</p>"));
        assert!(text.contains("<h1>Contents</h1>"));
        assert!(text.contains("<img recindex=\"00001\"/>"), "the chapter's cover image is picture 1");
        assert_eq!(&pictures[0][0..3], &[0xFF, 0xD8, 0xFF], "the cover is stored as a JPEG");

        // The contents entry for chapter one points at its start, and chapter one's link points at
        // the element with the id "sec" in chapter two.
        let contents_target = position_after(&text, "<a filepos=\"");
        assert!(text[contents_target..].starts_with("<mbp:pagebreak/>"));
        assert!(text[contents_target..].contains("<h1>One</h1>"));
        let link_target = position_after(&text, "Read <a filepos=\"");
        assert!(text[link_target..].starts_with("<h2>Second</h2>"), "{}", &text[link_target..link_target + 30]);
        assert!(text.contains("Tom &amp; Jerry."));

        // The file the exporter writes reads back through the Kindle reader, with its text intact.
        let book = super::read::read(&file).unwrap();
        assert!(book.chapters.iter().any(|c| c.xhtml.contains("Tom &amp; Jerry.")));
        assert_eq!(book.title, "Lantern Keeper");
    }

    /// Exports a real book. Run with `MOBI_SAMPLE=<path to .epub> MOBI_OUT=<file> cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn exports_a_real_book() {
        let sample = std::env::var("MOBI_SAMPLE").expect("set MOBI_SAMPLE");
        let out = std::env::var("MOBI_OUT").expect("set MOBI_OUT");
        let book = crate::epub::open(Path::new(&sample)).unwrap();
        let read_text = |name: &str| crate::epub::read_text(Path::new(&sample), name);
        let read_bytes = |name: &str| crate::epub::read_bytes(Path::new(&sample), name);
        let summary = export(&book.opf_path, &read_text, &read_bytes, Path::new(&out)).unwrap();
        println!("SUMMARY {summary:?}");
        let (text, pictures) = read_back(&std::fs::read(&out).unwrap());
        println!("TEXT CHARS {} PICTURES {}", text.len(), pictures.len());
        println!("START {}", &text[..text.len().min(400)]);
    }
}
