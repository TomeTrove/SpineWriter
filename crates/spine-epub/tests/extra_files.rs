//! Files of the book the editor does not model (encryption declaration, unlisted files) are
//! kept and written back as they were.

use std::io::{Cursor, Read, Write};

use spine_epub::{apply_package_file, import_epub_bytes, write_epub, AssetData, ExtraFile};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:9</dc:identifier><dc:title>Fonts</dc:title><dc:language>en</dc:language><link rel="record" href="FONT_HREF"/></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="font" href="FONT_HREF" media-type="font/ttf"/>
</manifest>
<spine><itemref idref="one"/></spine>
</package>"#;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li></ol></nav>
</body></html>"#;

const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text.</p></body></html>"#;

/// An encryption declaration naming one font by path.
fn encryption(font: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="http://ns.adobe.com/pdf/enc#RC"/><enc:CipherData><enc:CipherReference URI="{font}"/></enc:CipherData></enc:EncryptedData>
</encryption>"#
    )
}

/// A book with the given font path in the manifest, and the given extra files.
fn book(font_href: &str, extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    book_with_chapter(font_href, CHAPTER, extra)
}

/// A book whose one chapter is `chapter`.
fn book_with_chapter(font_href: &str, chapter: &str, extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("META-INF/container.xml".into(), CONTAINER.as_bytes().to_vec()),
        ("OEBPS/content.opf".into(), OPF.replace("FONT_HREF", font_href).into_bytes()),
        ("OEBPS/nav.xhtml".into(), NAV.as_bytes().to_vec()),
        ("OEBPS/text/one.xhtml".into(), chapter.as_bytes().to_vec()),
        (format!("OEBPS/{font_href}"), vec![0x13, 0x37, 0xaa, 0x55, 1, 2, 3]),
    ];
    for (name, data) in extra {
        files.push(((*name).to_string(), data.clone()));
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The bytes of one entry of a saved book.
fn entry(epub: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(epub)).ok()?;
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[test]
fn encryption_declaration_and_unlisted_files_come_back_unchanged() {
    let enc = encryption("OEBPS/fonts/a.ttf").into_bytes();
    let source = book(
        "fonts/a.ttf",
        &[
            ("META-INF/encryption.xml", enc.clone()),
            ("META-INF/metadata.xml", b"<metadata/>".to_vec()),
            ("OEBPS/notes.txt", b"left over".to_vec()),
            ("META-INF/signatures.xml", b"<signatures/>".to_vec()),
        ],
    );
    let (project, report) = import_epub_bytes(&source).unwrap();

    let kept: Vec<&str> = project.metadata.package.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(kept, ["META-INF/encryption.xml", "META-INF/metadata.xml", "OEBPS/notes.txt"]);
    assert!(report.notes.iter().any(|n| n.contains("signatures.xml was left out")));

    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    assert_eq!(entry(&saved, "META-INF/encryption.xml").as_deref(), Some(enc.as_slice()));
    assert_eq!(entry(&saved, "META-INF/metadata.xml").as_deref(), Some(&b"<metadata/>"[..]));
    assert_eq!(entry(&saved, "OEBPS/notes.txt").as_deref(), Some(&b"left over"[..]));
    assert!(entry(&saved, "META-INF/signatures.xml").is_none());
    assert_eq!(entry(&saved, "OEBPS/fonts/a.ttf"), Some(vec![0x13, 0x37, 0xaa, 0x55, 1, 2, 3]));

    // Reopening the saved book keeps the same files.
    let (again, _) = import_epub_bytes(&saved).unwrap();
    assert_eq!(again.metadata.package.files, project.metadata.package.files);
}

#[test]
fn declaration_is_left_out_when_a_font_it_names_is_renamed() {
    // The font's name has a space, which the writer does not accept, so it is renamed. The
    // declaration would then name a file that is not there, so it is left out with a warning.
    let source = book(
        "fonts/a font.ttf",
        &[("META-INF/encryption.xml", encryption("OEBPS/fonts/a font.ttf").into_bytes())],
    );
    let (project, report) = import_epub_bytes(&source).unwrap();
    assert!(report.notes.iter().any(|n| n.starts_with("Renamed")), "the font should be renamed");
    assert!(report.warnings.iter().any(|w| w.contains("encryption.xml was left out")));
    assert!(project.metadata.package.files.is_empty());
}

#[test]
fn package_edits_keep_the_files() {
    let source = book(
        "fonts/a.ttf",
        &[("META-INF/metadata.xml", b"<metadata/>".to_vec())],
    );
    let (mut project, _) = import_epub_bytes(&source).unwrap();
    let edited = OPF.replace("FONT_HREF", "fonts/a.ttf").replace("<dc:title>Fonts</dc:title>", "<dc:title>Edited</dc:title>");
    apply_package_file(&mut project, "OEBPS/content.opf", &edited).unwrap();
    assert_eq!(project.metadata.title, "Edited");
    assert_eq!(project.metadata.package.files.len(), 1);
}

#[test]
fn a_chapter_that_does_not_parse_keeps_its_title_and_head() {
    // No <body>: the chapter cannot be read as a whole, so its body is kept as raw markup.
    let broken = r#"<html><head><title>Broken</title><style>p{}</style></head><p>x</p></html>"#;
    let source = book_with_chapter("fonts/a.ttf", broken, &[]);
    let (project, report) = import_epub_bytes(&source).unwrap();
    assert!(report.warnings.iter().any(|w| w.contains("not well-formed")), "{:?}", report.warnings);

    let chapter = project.chapters.iter().find(|c| c.href == "text/one.xhtml").unwrap();
    assert_eq!(chapter.document.title, "Broken");
    assert!(chapter.document.head_extra.contains("<style>p{}</style>"));

    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    let text = String::from_utf8(entry(&saved, "OEBPS/text/one.xhtml").unwrap()).unwrap();
    assert!(text.contains("<title>Broken</title>"), "{text}");
    assert!(text.contains("<style>p{}</style>"), "{text}");
}

#[test]
fn metadata_links_follow_renamed_files() {
    let (project, _) = import_epub_bytes(&book("fonts/a font.ttf", &[])).unwrap();
    let font = project.assets.iter().find(|a| a.href.starts_with("fonts/")).unwrap().href.clone();
    assert_ne!(font, "fonts/a font.ttf", "the font should have been renamed");
    let link = project.metadata.other.iter().find(|i| i.name == "link").unwrap();
    assert!(link.attrs.iter().any(|(k, v)| k == "href" && *v == font), "{:?}", link.attrs);
}

#[test]
fn a_file_cannot_be_written_outside_the_book() {
    let (mut project, _) = import_epub_bytes(&book("fonts/a.ttf", &[])).unwrap();
    project.metadata.package.files.push(ExtraFile {
        path: "../escape.txt".into(),
        data: AssetData::Memory(b"x".to_vec()),
    });
    assert!(write_epub(&project, Cursor::new(Vec::new())).is_err());
}
