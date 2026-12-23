//! Generated package files: the text shown for them round-trips back into the model.

use spine_doc::{Block, Document, Run};
use spine_epub::{apply_package_file, package_file, Asset, Chapter, Metadata, Project, TocEntry};

fn chapter(href: &str, heading: &str) -> Chapter {
    Chapter::new(
        href,
        Document {
            title: String::new(),
            blocks: vec![Block::Heading {
                level: 1,
                runs: vec![Run::plain(heading)],
                attrs: Vec::new(),
            }],
            ..Default::default()
        },
    )
}

fn project() -> Project {
    Project {
        metadata: Metadata {
            title: "Sample".into(),
            authors: vec!["A. Writer".into()],
            identifier: Some("urn:uuid:1234".into()),
            subjects: vec!["Fiction".into()],
            ..Default::default()
        },
        chapters: vec![
            chapter("text/one.xhtml", "One"),
            chapter("text/two.xhtml", "Two"),
        ],
        assets: vec![Asset::new("styles/book.css", b"p { margin: 0; }".to_vec())],
        cover: None,
        stylesheets: vec!["styles/book.css".into()],
        toc: Vec::new(),
    }
}

#[test]
fn generated_files_are_available_by_zip_path() {
    let p = project();
    assert!(package_file(&p, "OEBPS/content.opf").unwrap().contains("<dc:title>Sample</dc:title>"));
    assert!(package_file(&p, "OEBPS/nav.xhtml").unwrap().contains("epub:type=\"toc\""));
    assert!(package_file(&p, "OEBPS/toc.ncx").unwrap().contains("<ncx"));
    assert!(package_file(&p, "META-INF/container.xml").unwrap().contains("OEBPS/content.opf"));
    assert_eq!(package_file(&p, "mimetype").unwrap(), "application/epub+zip");
    // Chapters and unknown files are not generated files.
    assert!(package_file(&p, "OEBPS/text/one.xhtml").is_none());
    assert!(package_file(&p, "OEBPS/styles/book.css").is_none());
}

#[test]
fn unchanged_opf_text_leaves_the_model_alone() {
    let mut p = project();
    let before = p.clone();
    let text = package_file(&p, "OEBPS/content.opf").unwrap();
    apply_package_file(&mut p, "OEBPS/content.opf", &text).unwrap();
    assert_eq!(p.metadata.title, before.metadata.title);
    assert_eq!(p.metadata.authors, before.metadata.authors);
    assert_eq!(p.metadata.subjects, before.metadata.subjects);
    assert_eq!(p.metadata.identifier, before.metadata.identifier);
    let hrefs: Vec<_> = p.chapters.iter().map(|c| c.href.as_str()).collect();
    assert_eq!(hrefs, ["text/one.xhtml", "text/two.xhtml"]);
}

#[test]
fn edited_opf_updates_metadata_and_spine_order() {
    let mut p = project();
    let text = package_file(&p, "OEBPS/content.opf").unwrap();
    let edited = text
        .replace("<dc:title>Sample</dc:title>", "<dc:title>Renamed</dc:title>")
        .replace("<dc:subject>Fiction</dc:subject>", "<dc:subject>Essays</dc:subject>")
        .replace(
            "<itemref idref=\"chapter-1\"/>",
            "<itemref idref=\"chapter-2\"/>",
        );
    apply_package_file(&mut p, "OEBPS/content.opf", &edited).unwrap();
    assert_eq!(p.metadata.title, "Renamed");
    assert_eq!(p.metadata.subjects, ["Essays"]);
    let hrefs: Vec<_> = p.chapters.iter().map(|c| c.href.as_str()).collect();
    assert_eq!(hrefs, ["text/two.xhtml", "text/one.xhtml"]);
}

#[test]
fn opf_without_title_is_rejected_and_model_unchanged() {
    let mut p = project();
    let before = p.clone();
    let text = package_file(&p, "OEBPS/content.opf")
        .unwrap()
        .replace("<dc:title>Sample</dc:title>", "");
    assert!(apply_package_file(&mut p, "OEBPS/content.opf", &text).is_err());
    assert_eq!(p, before);
}

#[test]
fn malformed_xml_is_rejected() {
    let mut p = project();
    let before = p.clone();
    assert!(apply_package_file(&mut p, "OEBPS/nav.xhtml", "<html><nav></html>").is_err());
    assert_eq!(p, before);
}

#[test]
fn edited_nav_updates_the_toc_and_drops_unknown_targets() {
    let mut p = project();
    let nav = "<?xml version=\"1.0\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\
<body><nav epub:type=\"toc\"><ol>\
<li><a href=\"text/two.xhtml\">Second first</a></li>\
<li><a href=\"text/missing.xhtml\">Not in the book</a></li>\
</ol></nav></body></html>";
    apply_package_file(&mut p, "OEBPS/nav.xhtml", nav).unwrap();
    assert_eq!(
        p.toc,
        vec![TocEntry {
            label: "Second first".into(),
            href: "text/two.xhtml".into(),
            children: Vec::new(),
        }]
    );
}

#[test]
fn mimetype_and_container_are_checked() {
    let mut p = project();
    assert!(apply_package_file(&mut p, "mimetype", "application/epub+zip").is_ok());
    assert!(apply_package_file(&mut p, "mimetype", "text/plain").is_err());
    let container = package_file(&p, "META-INF/container.xml").unwrap();
    assert!(apply_package_file(&mut p, "META-INF/container.xml", &container).is_ok());
    let moved = container.replace("OEBPS/content.opf", "content.opf");
    assert!(apply_package_file(&mut p, "META-INF/container.xml", &moved).is_err());
}

#[test]
fn non_generated_paths_are_refused() {
    let mut p = project();
    assert!(apply_package_file(&mut p, "OEBPS/text/one.xhtml", "<x/>").is_err());
}

#[test]
fn opf_edits_keep_package_structure_that_the_form_does_not_show() {
    let mut p = project();
    p.metadata.package.page_direction = Some("rtl".into());
    p.metadata.package.spine_properties = vec![("text/one.xhtml".into(), "page-spread-left".into())];
    let before = p.metadata.package.clone();
    let text = package_file(&p, "OEBPS/content.opf").unwrap();
    assert!(text.contains("page-progression-direction=\"rtl\""), "{text}");

    // Unchanged text leaves the structure alone.
    apply_package_file(&mut p, "OEBPS/content.opf", &text).unwrap();
    assert_eq!(p.metadata.package, before);

    // An edited direction is read back into the model.
    let edited = text.replace("page-progression-direction=\"rtl\"", "page-progression-direction=\"ltr\"");
    apply_package_file(&mut p, "OEBPS/content.opf", &edited).unwrap();
    assert_eq!(p.metadata.package.page_direction.as_deref(), Some("ltr"));
    assert_eq!(p.metadata.package.spine_properties, before.spine_properties);
}
