//! Package details that import keeps and export writes back, checked on a small book.

use std::io::{Cursor, Write};

use spine_epub::{apply_package_file, import_epub_bytes, package_file, PageTarget};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const OPF: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" xmlns:opf="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid" xml:lang="en">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="uid">urn:uuid:1</dc:identifier>
<dc:identifier id="alt">isbn:2</dc:identifier>
<dc:title>Main</dc:title>
<dc:title>Subtitle</dc:title>
<dc:creator id="c1" opf:role="aut" opf:file-as="Writer, A">A. Writer</dc:creator>
<dc:language>en</dc:language>
<meta refines="#gone" property="x:y">lost</meta>
</metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
<item id="two" href="text/two.xhtml" media-type="application/xhtml+xml"/>
</manifest>
<spine><itemref idref="one"/><itemref idref="two"/></spine>
<guide><reference type="cover" title="Cover" href="text/one.xhtml"/><reference type="text" title="Start" href="text/two.xhtml"/></guide>
<bindings><mediaType media-type="application/x-dictionary" handler="two"/></bindings>
</package>"##;

const NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li><li><a href="text/two.xhtml">Two</a></li></ol></nav>
<nav epub:type="page-list"><ol><li><a href="text/one.xhtml#p1">1</a></li></ol></nav>
</body></html>"#;

fn chapter(title: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title></head><body><h1 id="p1">{title}</h1><p>Text.</p></body></html>"#
    )
}

fn sample_epub() -> Vec<u8> {
    epub_with(OPF, NAV, &[])
}

/// The sample book with the given package, nav and extra binary files.
fn epub_with(opf: &str, nav: &str, extra: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let files: Vec<(&str, Vec<u8>)> = [
        ("META-INF/container.xml", CONTAINER.as_bytes().to_vec()),
        ("OEBPS/content.opf", opf.as_bytes().to_vec()),
        ("OEBPS/nav.xhtml", nav.as_bytes().to_vec()),
        ("OEBPS/text/one.xhtml", chapter("One").into_bytes()),
        ("OEBPS/text/two.xhtml", chapter("Two").into_bytes()),
    ]
    .into_iter()
    .chain(extra.iter().map(|(name, data)| (*name, data.clone())))
    .collect();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(&data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn package_details_are_read_and_written_back() {
    let (project, _) = import_epub_bytes(&sample_epub()).unwrap();
    let pkg = &project.metadata.package;

    assert_eq!(pkg.identifier_id.as_deref(), Some("uid"));
    assert!(project.metadata.other.iter().any(|m| m.name == "dc:title" && m.text == "Subtitle"));
    assert!(project.metadata.other.iter().any(|m| m.name == "dc:identifier" && m.text == "isbn:2"));
    let kinds: Vec<&str> = pkg.landmarks.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(kinds, ["cover", "bodymatter"]);
    assert_eq!(pkg.landmarks[1].href, "text/two.xhtml");
    assert_eq!(
        pkg.page_list,
        vec![PageTarget { label: "1".into(), href: "text/one.xhtml#p1".into() }]
    );
    assert!(pkg.namespaces.iter().any(|(p, _)| p == "opf"));
    assert!(pkg.bindings.as_deref().unwrap().contains(r#"handler="text/two.xhtml""#));

    let opf = package_file(&project, "OEBPS/content.opf").unwrap();
    assert!(opf.contains(r#"unique-identifier="uid""#), "{opf}");
    assert!(opf.contains(r#"<dc:identifier id="uid">urn:uuid:1</dc:identifier>"#), "{opf}");
    assert!(opf.contains(r#"<dc:identifier id="alt">isbn:2</dc:identifier>"#), "{opf}");
    assert!(opf.contains(r#"<dc:creator id="c1" opf:role="aut" opf:file-as="Writer, A">A. Writer</dc:creator>"#), "{opf}");
    assert!(opf.contains("xmlns:opf=\"http://www.idpf.org/2007/opf\""), "{opf}");
    assert!(opf.contains("<dc:title>Subtitle</dc:title>"), "{opf}");
    assert!(opf.contains(r#"<reference type="text" title="Start" href="text/two.xhtml"/>"#), "{opf}");
    assert!(opf.contains(r#"<reference type="cover" title="Cover" href="text/one.xhtml"/>"#), "{opf}");
    assert!(opf.contains(r#"handler="chapter-2""#), "the handler names the file's current id: {opf}");
    assert!(!opf.contains("gone"), "a refines to an id the package does not have is left out: {opf}");

    let nav = package_file(&project, "OEBPS/nav.xhtml").unwrap();
    assert!(nav.contains(r#"epub:type="landmarks""#) && nav.contains(r#"epub:type="cover""#), "{nav}");
    assert!(nav.contains(r#"epub:type="page-list""#), "{nav}");
}

#[test]
fn unchanged_package_text_keeps_the_package_details() {
    let (mut project, _) = import_epub_bytes(&sample_epub()).unwrap();
    let before = project.metadata.package.clone();
    let opf = package_file(&project, "OEBPS/content.opf").unwrap();
    apply_package_file(&mut project, "OEBPS/content.opf", &opf).unwrap();
    assert_eq!(project.metadata.package, before);
}

#[test]
fn attributes_are_dropped_when_the_creator_count_changes() {
    let (mut project, _) = import_epub_bytes(&sample_epub()).unwrap();
    project.metadata.authors.push("B. Other".into());
    let opf = package_file(&project, "OEBPS/content.opf").unwrap();
    assert!(!opf.contains("opf:role"), "{opf}");
    assert!(opf.contains("<dc:creator>A. Writer</dc:creator>"), "{opf}");
}

#[test]
fn contents_can_point_at_the_other_files_of_the_book() {
    let nav = NAV.replace(
        "<li><a href=\"text/two.xhtml\">Two</a></li>",
        "<li><a href=\"text/two.xhtml\">Two</a></li><li><a href=\"images/p.png\">Picture</a></li>",
    );
    let opf = OPF.replace(
        "</manifest>",
        "<item id=\"pic\" href=\"images/p.png\" media-type=\"image/png\"/></manifest>",
    );
    let bytes = epub_with(&opf, &nav, &[("OEBPS/images/p.png", vec![0x89, b'P', b'N', b'G'])]);
    let (project, _) = import_epub_bytes(&bytes).unwrap();
    let labels: Vec<&str> = project.toc.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["One", "Two", "Picture"]);
    assert_eq!(project.toc[2].href, "images/p.png");
}

#[test]
fn a_kept_attribute_prefix_must_be_declared_to_export() {
    let (mut project, _) = import_epub_bytes(&sample_epub()).unwrap();
    // The package declares opf, so opf:role exports; an undeclared prefix does not.
    let path = std::env::temp_dir().join("spine-undeclared-prefix-check.epub");
    spine_epub::export_epub(&project, &path).expect("the declared prefixes export");
    project.metadata.other.push(spine_epub::MetaItem {
        name: "meta".into(),
        attrs: vec![("foo:bar".into(), "x".into())],
        text: "y".into(),
        refines: None,
    });
    let err = spine_epub::export_epub(&project, &path).unwrap_err();
    assert!(err.to_string().contains("does not declare"), "{err}");
}
