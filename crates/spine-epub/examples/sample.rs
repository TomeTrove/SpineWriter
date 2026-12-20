//! Writes a small sample book, for checking the export with a reader or epubcheck.
//!
//! cargo run -p spine-epub --example sample -- <output.epub>

use spine_doc::{Block, Document, Marks, Run};
use spine_epub::{export_epub, Asset, AssetData, Chapter, Metadata, Project};
use std::path::PathBuf;

const COVER_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="900" viewBox="0 0 600 900">
  <rect width="600" height="900" fill="#1e3a5f"/>
  <text x="300" y="450" font-family="serif" font-size="56" fill="#f5f1e8" text-anchor="middle">The Sample Book</text>
</svg>"##;

const BOOK_CSS: &str = "body { font-family: serif; line-height: 1.5; }\nh1 { margin-top: 2em; }\n";

fn italic(text: &str) -> Run {
    Run::with_marks(
        text,
        Marks {
            italic: true,
            ..Default::default()
        },
    )
}

fn bold(text: &str) -> Run {
    Run::with_marks(
        text,
        Marks {
            bold: true,
            ..Default::default()
        },
    )
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("sample.epub"));

    let chapter_one = Chapter {
        href: "text/chapter-1.xhtml".into(),
        linear: true,
        document: Document {
            title: "Chapter One".into(),
            blocks: vec![
                Block::Heading {
                    attrs: Vec::new(),
                    level: 1,
                    runs: vec![Run::plain("Chapter One")],
                },
                Block::para(vec![
                    Run::plain("It was a "),
                    italic("very"),
                    Run::plain(" quiet morning & nobody had "),
                    bold("noticed"),
                    Run::plain(" yet."),
                ]),
                Block::quote(vec![Run::plain("Every journey begins with a single line.")]),
                Block::ListItem {
                    attrs: Vec::new(),
                    ordered: false,
                    runs: vec![Run::plain("Outline")],
                },
                Block::ListItem {
                    attrs: Vec::new(),
                    ordered: false,
                    runs: vec![Run::plain("Draft")],
                },
            ],
            ..Default::default()
        },
    };

    let chapter_two = Chapter {
        href: "text/chapter-2.xhtml".into(),
        linear: true,
        document: Document {
            title: "Chapter Two".into(),
            blocks: vec![
                Block::Heading {
                    attrs: Vec::new(),
                    level: 1,
                    runs: vec![Run::plain("Chapter Two")],
                },
                Block::Image {
                    attrs: Vec::new(),
                    src: "../images/cover.svg".into(),
                    alt: "Cover art".into(),
                },
                Block::para(vec![Run::plain("Line one."), Run::plain("\nLine two.")]),
                Block::CodeBlock("fn main() {\n    println!(\"<hello>\");\n}".into()),
                Block::HorizontalRule,
                Block::Raw("<p class=\"note\">A passage kept as raw markup.</p>".into()),
            ],
            ..Default::default()
        },
    };

    let project = Project {
        metadata: Metadata {
            title: "The Sample Book".into(),
            authors: vec!["Sample Author".into()],
            language: "en".into(),
            identifier: Some("urn:uuid:6f1d2a3e-0000-4000-8000-000000000001".into()),
            publisher: Some("SpineWriter".into()),
            description: Some("A small book exercising the EPUB exporter.".into()),
            date: Some("2026".into()),
            ..Default::default()
        },
        chapters: vec![chapter_one, chapter_two],
        assets: vec![
            Asset {
                href: "images/cover.svg".into(),
                media_type: None,
                data: AssetData::Memory(COVER_SVG.as_bytes().to_vec()),
                spine: None,
            },
            Asset {
                href: "styles/book.css".into(),
                media_type: None,
                data: AssetData::Memory(BOOK_CSS.as_bytes().to_vec()),
                spine: None,
            },
        ],
        cover: Some("images/cover.svg".into()),
        stylesheets: vec!["styles/book.css".into()],
        toc: Vec::new(),
    };

    export_epub(&project, &out).expect("export failed");
    println!("wrote {}", out.display());
}
