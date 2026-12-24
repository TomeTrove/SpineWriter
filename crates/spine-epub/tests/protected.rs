//! A DRM-protected book is refused before anything is read. A book whose only encryption is
//! font obfuscation still opens.

use std::io::{Cursor, Write};

use spine_epub::{import_epub_bytes, EpubError};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:9</dc:identifier><dc:title>Protected</dc:title><dc:language>en</dc:language></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="font" href="fonts/a.ttf" media-type="font/ttf"/>
</manifest>
<spine><itemref idref="one"/></spine>
</package>"#;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li></ol></nav>
</body></html>"#;

const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text.</p></body></html>"#;

/// An encryption declaration naming the font with the given algorithm.
fn encryption(algorithm: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:enc="http://www.w3.org/2001/04/xmlenc#">
<enc:EncryptedData><enc:EncryptionMethod Algorithm="{algorithm}"/><enc:CipherData><enc:CipherReference URI="OEBPS/fonts/a.ttf"/></enc:CipherData></enc:EncryptedData>
</encryption>"#
    )
}

/// A book with a font, plus the given extra META-INF files.
fn book(extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        ("META-INF/container.xml".into(), CONTAINER.as_bytes().to_vec()),
        ("OEBPS/content.opf".into(), OPF.as_bytes().to_vec()),
        ("OEBPS/nav.xhtml".into(), NAV.as_bytes().to_vec()),
        ("OEBPS/text/one.xhtml".into(), CHAPTER.as_bytes().to_vec()),
        ("OEBPS/fonts/a.ttf".into(), vec![0x13, 0x37, 0xaa, 0x55, 1, 2, 3]),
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

fn refusal(result: Result<(spine_epub::Project, spine_epub::ImportReport), EpubError>) -> String {
    match result {
        Err(EpubError::Unsupported(msg)) => msg,
        Err(other) => panic!("expected a refusal, got {other}"),
        Ok(_) => panic!("a protected book was opened"),
    }
}

#[test]
fn drm_encryption_is_refused() {
    let aes = "http://www.w3.org/2001/04/xmlenc#aes128-cbc";
    let epub = book(&[("META-INF/encryption.xml", encryption(aes).into_bytes())]);
    let msg = refusal(import_epub_bytes(&epub));
    assert!(msg.contains("DRM"), "{msg}");
    assert!(msg.contains(aes), "{msg}");
}

#[test]
fn rights_xml_is_refused() {
    let epub = book(&[("META-INF/rights.xml", b"<rights/>".to_vec())]);
    let msg = refusal(import_epub_bytes(&epub));
    assert!(msg.contains("rights.xml"), "{msg}");
}

#[test]
fn adobe_font_obfuscation_still_opens() {
    let epub = book(&[(
        "META-INF/encryption.xml",
        encryption("http://ns.adobe.com/pdf/enc#RC").into_bytes(),
    )]);
    assert!(import_epub_bytes(&epub).is_ok());
}

#[test]
fn idpf_font_obfuscation_still_opens() {
    let epub = book(&[(
        "META-INF/encryption.xml",
        encryption("http://www.idpf.org/2008/embedding").into_bytes(),
    )]);
    assert!(import_epub_bytes(&epub).is_ok());
}
