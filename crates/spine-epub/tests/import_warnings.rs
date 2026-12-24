//! Import says so when the book has content the editor does not keep as it was: a second
//! package document, `<links>` in the container, and a spine item listed twice.

use std::io::{Cursor, Write};

use spine_epub::import_epub_bytes;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li></ol></nav>
</body></html>"#;

const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text.</p></body></html>"#;

const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:9</dc:identifier><dc:title>Warnings</dc:title><dc:language>en</dc:language></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
</manifest>
<spine>SPINE</spine>
</package>"#;

fn container(rootfiles: &[&str], links: bool) -> String {
    let rootfile: String = rootfiles
        .iter()
        .map(|p| format!(r#"<rootfile full-path="{p}" media-type="application/oebps-package+xml"/>"#))
        .collect();
    let links = if links { r#"<links><link href="x" rel="y"/></links>"# } else { "" };
    format!(
        r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles>{rootfile}</rootfiles>{links}</container>"#
    )
}

/// A book with the given container and spine. `OEBPS/alt.opf` is a second package document.
fn book(container_xml: &str, spine: &str) -> Vec<u8> {
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("mimetype", b"application/epub+zip".to_vec()),
        ("META-INF/container.xml", container_xml.as_bytes().to_vec()),
        ("OEBPS/content.opf", OPF.replace("SPINE", spine).into_bytes()),
        ("OEBPS/alt.opf", b"<package/>".to_vec()),
        ("OEBPS/nav.xhtml", NAV.as_bytes().to_vec()),
        ("OEBPS/text/one.xhtml", CHAPTER.as_bytes().to_vec()),
    ];
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn warnings(epub: &[u8]) -> Vec<String> {
    import_epub_bytes(epub).unwrap().1.warnings
}

#[test]
fn a_second_package_document_is_reported() {
    let epub = book(&container(&["OEBPS/content.opf", "OEBPS/alt.opf"], false), r#"<itemref idref="one"/>"#);
    let w = warnings(&epub);
    assert!(w.iter().any(|m| m.contains("lists 2 package documents")), "{w:?}");
}

#[test]
fn container_links_are_reported() {
    let epub = book(&container(&["OEBPS/content.opf"], true), r#"<itemref idref="one"/>"#);
    let w = warnings(&epub);
    assert!(w.iter().any(|m| m.contains("<links>")), "{w:?}");
}

#[test]
fn a_repeated_spine_item_is_reported() {
    let epub = book(
        &container(&["OEBPS/content.opf"], false),
        r#"<itemref idref="one"/><itemref idref="one"/>"#,
    );
    let w = warnings(&epub);
    assert!(w.iter().any(|m| m.contains("listed more than once")), "{w:?}");
}

#[test]
fn a_plain_book_has_none_of_these_warnings() {
    let epub = book(&container(&["OEBPS/content.opf"], false), r#"<itemref idref="one"/>"#);
    let w = warnings(&epub);
    assert!(!w.iter().any(|m| m.contains("package documents") || m.contains("<links>") || m.contains("more than once")), "{w:?}");
}
