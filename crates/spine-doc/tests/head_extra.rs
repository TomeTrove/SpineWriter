//! Elements of a chapter's head that the model does not keep are read and written back.

use spine_doc::{from_xhtml, head_of, to_xhtml};

const CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><head><meta charset="utf-8"/><title>One</title><meta http-equiv="X-UA-Compatible" content="IE=edge"/><style type="text/css">p { color: red; }</style><link rel="stylesheet" type="text/css" href="../styles/a.css"/></head><body><p>Text.</p></body></html>"#;

#[test]
fn head_elements_the_model_does_not_keep_are_read() {
    let doc = from_xhtml(CHAPTER).unwrap();
    assert_eq!(doc.title, "One");
    assert_eq!(doc.stylesheets, ["../styles/a.css"]);
    assert!(doc.head_extra.contains("http-equiv"), "{}", doc.head_extra);
    assert!(doc.head_extra.contains("<style type=\"text/css\">p { color: red; }</style>"), "{}", doc.head_extra);
    assert!(!doc.head_extra.contains("<title"), "{}", doc.head_extra);
    assert!(!doc.head_extra.contains("charset"), "{}", doc.head_extra);
    assert!(!doc.head_extra.contains("stylesheet"), "{}", doc.head_extra);
}

#[test]
fn head_extras_survive_a_save_after_the_title_changes() {
    let mut doc = from_xhtml(CHAPTER).unwrap();
    doc.title = "Renamed".into();
    let out = to_xhtml(&doc);
    assert!(out.contains("<title>Renamed</title>"), "{out}");
    assert!(out.contains("<style type=\"text/css\">p { color: red; }</style>"), "{out}");
    assert!(out.contains("http-equiv"), "{out}");
    let again = from_xhtml(&out).unwrap();
    assert_eq!(again.title, "Renamed");
    assert_eq!(again.head_extra, doc.head_extra);
}

#[test]
fn an_unchanged_head_is_written_as_it_was() {
    let doc = from_xhtml(CHAPTER).unwrap();
    let head = &CHAPTER[..CHAPTER.find("<body>").unwrap()];
    assert!(to_xhtml(&doc).starts_with(head), "the head should be written back as read");
}

#[test]
fn a_chapter_that_does_not_parse_keeps_its_head() {
    // No <body>: the chapter does not parse as a whole, but its head is still read.
    let broken = r#"<html><head><title>Two</title><style>p{}</style></head><p>x</p></html>"#;
    assert!(from_xhtml(broken).is_err());
    let head = head_of(broken).unwrap();
    assert_eq!(head.title, "Two");
    assert!(head.head_extra.contains("<style>p{}</style>"), "{}", head.head_extra);
    assert!(head.blocks.is_empty());
}
