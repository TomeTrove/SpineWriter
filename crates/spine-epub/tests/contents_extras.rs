//! Contents details the model does not keep itself are kept and written back: the NCX's
//! `<docAuthor>`, and navigation sections other than the contents, landmarks and page list.

use std::io::{Cursor, Read, Write};

use spine_epub::{import_epub_bytes, write_epub};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title></head><body><p>Text.</p></body></html>"#;

const OPF3: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:3</dc:identifier><dc:title>Tables</dc:title><dc:language>en</dc:language></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
</manifest>
<spine><itemref idref="one"/></spine>
</package>"#;

const NAV3: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/one.xhtml">One</a></li></ol></nav>
<nav epub:type="lot"><h2>List of tables</h2><ol><li><a href="text/one.xhtml#t1">Table 1</a></li></ol></nav>
</body></html>"#;

const OPF2: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:7</dc:identifier><dc:title>Old</dc:title><dc:language>en</dc:language></metadata>
<manifest>
<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
<item id="one" href="text/one.xhtml" media-type="application/xhtml+xml"/>
</manifest>
<spine toc="ncx"><itemref idref="one"/></spine>
</package>"#;

const NCX: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="urn:uuid:7"/></head>
<docTitle><text>Old</text></docTitle>
<docAuthor><text>A. Writer</text></docAuthor>
<navMap><navPoint id="n1" playOrder="1"><navLabel><text>One</text></navLabel><content src="text/one.xhtml"/></navPoint></navMap>
</ncx>"#;

fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn entry(epub: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
    let mut text = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
    text
}

#[test]
fn other_navigation_sections_are_kept_and_written_back() {
    let source = zip_of(&[
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", OPF3),
        ("OEBPS/nav.xhtml", NAV3),
        ("OEBPS/text/one.xhtml", CHAPTER),
    ]);
    let (project, _) = import_epub_bytes(&source).unwrap();
    let kept = project.metadata.package.nav_extra.clone();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(kept[0].contains("epub:type=\"lot\"") && kept[0].contains("href=\"text/one.xhtml#t1\""), "{kept:?}");

    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    let nav = entry(&saved, "OEBPS/nav.xhtml");
    assert!(nav.contains("epub:type=\"lot\""), "{nav}");
    assert!(nav.contains("epub:type=\"toc\""), "{nav}");

    let (again, _) = import_epub_bytes(&saved).unwrap();
    assert_eq!(again.metadata.package.nav_extra, kept);
}

#[test]
fn ncx_doc_author_is_kept_and_written_back() {
    let source = zip_of(&[
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", OPF2),
        ("OEBPS/toc.ncx", NCX),
        ("OEBPS/text/one.xhtml", CHAPTER),
    ]);
    let (project, _) = import_epub_bytes(&source).unwrap();
    assert_eq!(project.metadata.package.ncx_doc_author, ["<docAuthor><text>A. Writer</text></docAuthor>"]);

    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    let ncx = entry(&saved, "OEBPS/toc.ncx");
    assert!(ncx.contains("<docAuthor><text>A. Writer</text></docAuthor>"), "{ncx}");

    let (again, _) = import_epub_bytes(&saved).unwrap();
    assert_eq!(again.metadata.package.ncx_doc_author, project.metadata.package.ncx_doc_author);
}

#[test]
fn ncx_page_list_is_kept_and_written_back() {
    let ncx = NCX.replace("</navMap>", "</navMap><pageList><pageTarget value=\"1\" type=\"normal\" id=\"p1\"><navLabel><text>1</text></navLabel><content src=\"text/one.xhtml#p1\"/></pageTarget></pageList>");
    let source = zip_of(&[
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", OPF2),
        ("OEBPS/toc.ncx", &ncx),
        ("OEBPS/text/one.xhtml", CHAPTER),
    ]);
    let (project, _) = import_epub_bytes(&source).unwrap();
    let pages = &project.metadata.package.page_list;
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert_eq!(pages[0].label, "1");
    assert_eq!(pages[0].href, "text/one.xhtml#p1");

    let saved = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    let out = entry(&saved, "OEBPS/toc.ncx");
    assert!(out.contains("<pageTarget") && out.contains("text/one.xhtml#p1"), "{out}");
    let (again, _) = import_epub_bytes(&saved).unwrap();
    assert_eq!(again.metadata.package.page_list, *pages);
}

#[test]
fn read_aloud_references_follow_a_file_renamed_on_import() {
    // The chapter's name has a space, which the writer does not accept, so it is renamed.
    // The SMIL file names it by its encoded path, and must name the new one afterwards.
    let smil = r#"<?xml version="1.0" encoding="utf-8"?>
<smil xmlns="http://www.w3.org/ns/SMIL" version="3.0"><body><seq><par id="s1"><text src="../text/ch%201.xhtml#p1"/></par></seq></body></smil>"#;
    let opf = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="uid">urn:uuid:4</dc:identifier><dc:title>Read</dc:title><dc:language>en</dc:language></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="ch" href="text/ch%201.xhtml" media-type="application/xhtml+xml"/>
<item id="sm" href="media/ch.smil" media-type="application/smil+xml"/>
</manifest>
<spine><itemref idref="ch"/></spine>
</package>"#;
    let source = zip_of(&[
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", opf),
        ("OEBPS/nav.xhtml", NAV3),
        ("OEBPS/text/ch 1.xhtml", CHAPTER),
        ("OEBPS/media/ch.smil", smil),
    ]);
    let (project, _) = import_epub_bytes(&source).unwrap();
    let chapter = project.chapters[0].href.clone();
    assert_ne!(chapter, "text/ch 1.xhtml", "the chapter should have been renamed");
    let kept = project.assets.iter().find(|a| a.href.ends_with(".smil")).unwrap();
    let text = String::from_utf8(kept.bytes().unwrap().into_owned()).unwrap();
    assert!(text.contains("#p1"), "{text}");
    assert!(!text.contains("ch%201") && !text.contains("ch 1"), "the old name should be gone: {text}");
    let name = chapter.rsplit('/').next().unwrap();
    assert!(text.contains(name), "the SMIL should name {name}: {text}");
}

#[test]
fn contents_may_point_at_a_page_outside_the_spine() {
    // A non-spine XHTML page imports as a file, not a chapter; the contents may still link to it.
    let opf = OPF3.replace(
        "<item id=\"one\"",
        "<item id=\"extra\" href=\"text/extra.xhtml\" media-type=\"application/xhtml+xml\"/>\n<item id=\"one\"",
    );
    let nav = NAV3.replace("text/one.xhtml#t1", "text/extra.xhtml");
    let source = zip_of(&[
        ("META-INF/container.xml", CONTAINER),
        ("OEBPS/content.opf", &opf),
        ("OEBPS/nav.xhtml", &nav),
        ("OEBPS/text/one.xhtml", CHAPTER),
        ("OEBPS/text/extra.xhtml", CHAPTER),
    ]);
    let (project, _) = import_epub_bytes(&source).unwrap();
    let saved = write_epub(&project, Cursor::new(Vec::new())).expect("the book saves");
    let saved = saved.into_inner();
    let nav_out = entry(&saved, "OEBPS/nav.xhtml");
    assert!(nav_out.contains("text/extra.xhtml"), "{nav_out}");
}