//! Obfuscated fonts are unscrambled on import, so the saved book has plain, usable fonts and
//! no declaration for them. A font that cannot be unscrambled is kept as it was.

use std::io::{Cursor, Read, Write};

use sha1::{Digest, Sha1};
use spine_epub::{import_epub_bytes, write_epub};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const UUID: &str = "urn:uuid:05a91afd-aa64-4a92-9f38-b401521203fc";
const ADOBE: &str = "http://ns.adobe.com/pdf/enc#RC";
const IDPF: &str = "http://www.idpf.org/2008/embedding";

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li></ol></nav>
</body></html>"#;

const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text.</p></body></html>"#;

fn opf(id: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">{id}</dc:identifier><dc:title>Fonts</dc:title><dc:language>en</dc:language></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="font" href="fonts/a.ttf" media-type="font/ttf"/>
</manifest>
<spine><itemref idref="one"/></spine>
</package>"#
    )
}

fn encryption(algorithm: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="{algorithm}"/><enc:CipherData><enc:CipherReference URI="OEBPS/fonts/a.ttf"/></enc:CipherData></enc:EncryptedData>
</encryption>"#
    )
}

/// The plain font: a TrueType signature and some bytes.
fn plain_font() -> Vec<u8> {
    let mut font = b"\x00\x01\x00\x00".to_vec();
    font.extend((0..3000u32).map(|i| (i.wrapping_mul(7) % 251) as u8));
    font
}

/// The font as an obfuscating publisher stores it.
fn scrambled(algorithm: &str, id: &str, plain: &[u8]) -> Vec<u8> {
    let (key, span): (Vec<u8>, usize) = if algorithm == ADOBE {
        let hex: String = id.trim_start_matches("urn:uuid:").chars().filter(|c| *c != '-').collect();
        ((0..16).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect(), 1024)
    } else {
        (Sha1::digest(id.as_bytes()).to_vec(), 1040)
    };
    let mut out = plain.to_vec();
    for (i, byte) in out.iter_mut().take(span).enumerate() {
        *byte ^= key[i % key.len()];
    }
    out
}

/// A book whose one font is `font`, with `declaration` as its `encryption.xml` (if any).
fn book(id: &str, font: Vec<u8>, declaration: Option<String>) -> Vec<u8> {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        ("META-INF/container.xml".into(), CONTAINER.as_bytes().to_vec()),
        ("OEBPS/content.opf".into(), opf(id).into_bytes()),
        ("OEBPS/nav.xhtml".into(), NAV.as_bytes().to_vec()),
        ("OEBPS/text/one.xhtml".into(), CHAPTER.as_bytes().to_vec()),
        ("OEBPS/fonts/a.ttf".into(), font),
    ];
    if let Some(xml) = declaration {
        files.push(("META-INF/encryption.xml".into(), xml.into_bytes()));
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The bytes of one entry of a saved book, if it has one.
fn entry(epub: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(epub)).ok()?;
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[test]
fn adobe_font_is_unlocked_and_its_declaration_dropped() {
    let plain = plain_font();
    let epub = book(UUID, scrambled(ADOBE, UUID, &plain), Some(encryption(ADOBE)));
    let (project, report) = import_epub_bytes(&epub).unwrap();

    let font = project.assets.iter().find(|a| a.href == "fonts/a.ttf").unwrap();
    assert_eq!(font.bytes().unwrap().as_ref(), plain.as_slice());
    assert!(report.notes.iter().any(|n| n.contains("1 obfuscated font(s) were unlocked")), "{:?}", report.notes);

    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    assert_eq!(entry(&saved, "OEBPS/fonts/a.ttf").unwrap(), plain);
    assert!(entry(&saved, "META-INF/encryption.xml").is_none());
}

#[test]
fn idpf_font_is_unlocked() {
    let id = "urn:isbn:978-0-00-000000-0";
    let plain = plain_font();
    let epub = book(id, scrambled(IDPF, id, &plain), Some(encryption(IDPF)));
    let (project, _) = import_epub_bytes(&epub).unwrap();
    let font = project.assets.iter().find(|a| a.href == "fonts/a.ttf").unwrap();
    assert_eq!(font.bytes().unwrap().as_ref(), plain.as_slice());
}

#[test]
fn editing_the_identifier_later_leaves_the_font_working() {
    let plain = plain_font();
    let epub = book(UUID, scrambled(ADOBE, UUID, &plain), Some(encryption(ADOBE)));
    let (mut project, _) = import_epub_bytes(&epub).unwrap();
    project.metadata.identifier = Some("urn:uuid:00000000-0000-4000-8000-000000000000".into());
    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    assert_eq!(entry(&saved, "OEBPS/fonts/a.ttf").unwrap(), plain);
}

#[test]
fn a_font_that_does_not_unscramble_keeps_its_declaration() {
    // Scrambled with a different identifier than the book's: the result is not a font.
    let other = "urn:uuid:00000000-0000-4000-8000-000000000000";
    let bytes = scrambled(ADOBE, other, &plain_font());
    let epub = book(UUID, bytes.clone(), Some(encryption(ADOBE)));
    let (project, report) = import_epub_bytes(&epub).unwrap();

    let font = project.assets.iter().find(|a| a.href == "fonts/a.ttf").unwrap();
    assert_eq!(font.bytes().unwrap().as_ref(), bytes.as_slice());
    assert!(!report.notes.iter().any(|n| n.contains("unlocked")));
    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    assert!(entry(&saved, "META-INF/encryption.xml").is_some());
}
