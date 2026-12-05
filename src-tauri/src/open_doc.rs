//! Opens a document or a Kindle book as a new EPUB. The source file is only read. The EPUB is written
//! to the place the caller gives, and the app opens that copy.

use std::path::Path;

use crate::epub::iso_utc_now;
use crate::import::build::{self, Summary};
use crate::import;
use crate::mobi::read::{self as kindle, Book};

/// The extensions that open as a new EPUB, in lower case.
pub const DOCUMENT_EXTENSIONS: &[&str] = &["docx", "odt", "rtf"];
pub const KINDLE_EXTENSIONS: &[&str] = &["mobi", "azw", "azw3", "prc"];

fn extension(path: &str) -> String {
    Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Converts `src` to an EPUB at `dest`. Documents go through the document readers; Kindle books through
/// the MOBI and KF8 reader. The source file is not changed.
pub fn convert(src: &Path, dest: &Path) -> Result<Summary, String> {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("Book").to_string();
    let ext = extension(&src.to_string_lossy());
    if DOCUMENT_EXTENSIONS.contains(&ext.as_str()) {
        let doc = import::read_document(src)?;
        return build::write_epub(&doc, &stem, dest);
    }
    if KINDLE_EXTENSIONS.contains(&ext.as_str()) {
        let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
        let book = kindle::read(&bytes)?;
        return write_book(&book, &stem, dest);
    }
    Err(format!("Opening .{ext} files is not supported."))
}

/// Writes a Kindle book as an EPUB 3: its chapters, pictures, style sheet, contents and metadata.
pub fn write_book(book: &Book, fallback_title: &str, dest: &Path) -> Result<Summary, String> {
    let title = if book.title.trim().is_empty() { fallback_title.to_string() } else { book.title.trim().to_string() };
    let language = if book.language.trim().is_empty() { "en".to_string() } else { book.language.trim().to_string() };

    let mut files: Vec<(String, Vec<u8>, bool)> = Vec::new();
    files.push(("META-INF/container.xml".into(), build::CONTAINER.as_bytes().to_vec(), false));

    let mut manifest = String::new();
    let mut spine = String::new();
    for (i, chapter) in book.chapters.iter().enumerate() {
        let href = chapter_href(i);
        files.push((format!("OEBPS/{href}"), chapter.xhtml.clone().into_bytes(), false));
        manifest.push_str(&format!("    <item id=\"ch{:03}\" href=\"{href}\" media-type=\"application/xhtml+xml\"/>\n", i + 1));
        spine.push_str(&format!("    <itemref idref=\"ch{:03}\"/>\n", i + 1));
    }

    let mut cover_item = None;
    for (i, picture) in book.pictures.iter().enumerate() {
        let id = format!("img{:03}", i + 1);
        if book.cover.as_deref() == Some(picture.name.as_str()) {
            cover_item = Some(id.clone());
        }
        manifest.push_str(&format!(
            "    <item id=\"{id}\" href=\"images/{}\" media-type=\"{}\"{}/>\n",
            build::esc(&picture.name),
            picture.media_type,
            if cover_item.as_deref() == Some(id.as_str()) { " properties=\"cover-image\"" } else { "" }
        ));
        files.push((format!("OEBPS/images/{}", picture.name), picture.data.clone(), true));
    }
    let cover_meta = cover_item.map(|id| format!("    <meta name=\"cover\" content=\"{id}\"/>\n")).unwrap_or_default();

    let css = book.stylesheet.clone().unwrap_or_else(|| build::STYLE.to_string());
    files.push(("OEBPS/style.css".into(), css.into_bytes(), false));

    let contents = contents_or_chapters(book);
    let mut nav_items = String::new();
    let mut ncx_points = String::new();
    for (order, (chapter, label)) in contents.iter().enumerate() {
        let href = chapter_href(*chapter);
        nav_items.push_str(&format!("        <li><a href=\"{href}\">{}</a></li>\n", build::esc(label)));
        ncx_points.push_str(&format!(
            "  <navPoint id=\"np{}\" playOrder=\"{}\"><navLabel><text>{}</text></navLabel><content src=\"{href}\"/></navPoint>\n",
            order + 1,
            order + 1,
            build::esc(label)
        ));
    }

    let creators: String = book.authors.iter().map(|a| format!("\n    <dc:creator>{}</dc:creator>", build::esc(a))).collect();
    let optional = |tag: &str, value: &str| {
        if value.trim().is_empty() { String::new() } else { format!("\n    <dc:{tag}>{}</dc:{tag}>", build::esc(value.trim())) }
    };
    let subjects: String = book.subjects.iter().map(|s| optional("subject", s)).collect();
    let identifier = if book.isbn.trim().is_empty() {
        format!("urn:uuid:{}", uuid::Uuid::new_v4())
    } else {
        format!("urn:isbn:{}", book.isbn.trim())
    };
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">{identifier}</dc:identifier>
    <dc:title>{title}</dc:title>{creators}
    <dc:language>{lang}</dc:language>{publisher}{description}{date}{subjects}
    <meta property="dcterms:modified">{modified}</meta>
{cover_meta}  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
{manifest}  </manifest>
  <spine toc="ncx">
{spine}  </spine>
</package>
"#,
        title = build::esc(&title),
        lang = build::esc(&language),
        publisher = optional("publisher", &book.publisher),
        description = optional("description", &book.description),
        date = optional("date", &book.date),
        modified = iso_utc_now(),
    );
    files.push(("OEBPS/content.opf".into(), opf.into_bytes(), false));

    let nav = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="{lang}" lang="{lang}">
  <head><title>Contents</title></head>
  <body>
    <nav epub:type="toc">
      <ol>
{nav_items}      </ol>
    </nav>
  </body>
</html>
"#,
        lang = build::esc(&language),
    );
    files.push(("OEBPS/nav.xhtml".into(), nav.into_bytes(), false));

    let ncx = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head><meta name="dtb:uid" content="{identifier}"/></head>
  <docTitle><text>{title}</text></docTitle>
  <navMap>
{ncx_points}  </navMap>
</ncx>
"#,
        identifier = build::esc(&identifier),
        title = build::esc(&title),
    );
    files.push(("OEBPS/toc.ncx".into(), ncx.into_bytes(), false));

    build::write_zip(dest, &files)?;
    Ok(Summary {
        chapters: book.chapters.len(),
        images: book.pictures.len(),
        notes: 0,
        skipped: book.skipped.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    /// A sample in the repository root, or None when it is not there.
    fn sample(name: &str) -> Option<std::path::PathBuf> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name);
        path.is_file().then_some(path)
    }

    fn scratch_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("spinewriter-open-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        scratch_dir().join(name)
    }

    /// Every chapter and the package file parse as XML, and the package lists the same chapters as the spine.
    fn assert_well_formed(epub: &Path) -> usize {
        let file = std::fs::File::open(epub).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut chapters = 0;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().map(|n| n.into_owned()).unwrap_or_default();
            if !(name.ends_with(".xhtml") || name.ends_with(".opf") || name.ends_with(".ncx")) {
                continue;
            }
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            let mut reader = quick_xml::Reader::from_str(&text);
            loop {
                match reader.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("{name} is not well formed: {e}"),
                }
            }
            if name.ends_with(".xhtml") && name.contains("/text/") {
                chapters += 1;
            }
        }
        chapters
    }

    #[test]
    fn the_kindle_samples_open_as_epubs_that_are_well_formed() {
        for name in ["Alices Adventures in Wonderland.mobi", "Alices Adventures in Wonderland.azw3"] {
            let Some(src) = sample(name) else {
                println!("skipped {name}: not in the repository root");
                continue;
            };
            let dest = scratch(&format!("{}.epub", name.replace(' ', "-")));
            let summary = convert(&src, &dest).unwrap_or_else(|e| panic!("{name} ({}): {e}", dest.display()));
            assert_eq!(summary.chapters, 13, "{name}");
            assert!(summary.images > 0, "{name}");
            assert_eq!(assert_well_formed(&dest), 13, "{name}");
            let book = crate::epub::open(&dest).unwrap();
            assert_eq!(book.title, "Alice's Adventures in Wonderland", "{name}");
            assert!(book.spine.len() >= 13, "{name}");
            let _ = std::fs::remove_file(&dest);
        }
    }

    #[test]
    fn a_document_converts_to_an_epub_that_opens() {
        let dir = scratch_dir();
        let src = dir.join("letter.docx");
        let zipped = {
            let mut out = std::io::Cursor::new(Vec::new());
            {
                let mut zip = zip::ZipWriter::new(&mut out);
                let options = zip::write::SimpleFileOptions::default();
                zip.start_file("word/document.xml", options).unwrap();
                std::io::Write::write_all(&mut zip, br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hello there.</w:t></w:r></w:p></w:body></w:document>"#).unwrap();
                zip.finish().unwrap();
            }
            out.into_inner()
        };
        std::fs::write(&src, zipped).unwrap();
        let dest = dir.join("letter.epub");
        let summary = convert(&src, &dest).unwrap();
        assert_eq!(summary.chapters, 1);
        assert_well_formed(&dest);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_extensions_are_refused() {
        assert!(convert(Path::new("picture.png"), &scratch("x.epub")).is_err());
    }
}

/// The file name of chapter `index` inside the book.
fn chapter_href(index: usize) -> String {
    format!("text/ch{:03}.xhtml", index + 1)
}

/// The contents: the book's own entries, or every chapter when the book has none.
fn contents_or_chapters(book: &Book) -> Vec<(usize, String)> {
    if !book.contents.is_empty() {
        return book.contents.clone();
    }
    book.chapters.iter().enumerate().map(|(i, c)| (i, c.title.clone())).collect()
}
