//! The book being edited: metadata, chapters in reading order, and binary assets.

use spine_doc::Document;

#[derive(Debug, Clone, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub authors: Vec<String>,
    /// BCP 47 language tag, e.g. `en`.
    pub language: String,
    /// Stable unique identifier, e.g. `urn:uuid:…`. A random one is generated
    /// at export time when this is `None`, so set it once and keep it.
    pub identifier: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    /// `YYYY`, `YYYY-MM-DD`, or a full ISO 8601 timestamp.
    pub date: Option<String>,
    pub rights: Option<String>,
    pub subjects: Vec<String>,
    /// Dublin Core elements this editor does not model (e.g. `dc:source`),
    /// kept as `(element name, text)` so importing a book loses nothing.
    pub extra: Vec<(String, String)>,
}

impl Default for Metadata {
    fn default() -> Self {
        Metadata {
            title: String::new(),
            authors: Vec::new(),
            language: "en".into(),
            identifier: None,
            publisher: None,
            description: None,
            date: None,
            rights: None,
            subjects: Vec::new(),
            extra: Vec::new(),
        }
    }
}

/// One entry of the table of contents. Entries nest; `href` may carry a
/// `#fragment` that points inside a chapter. An empty `href` makes a section:
/// a heading with no target of its own that groups the entries under it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TocEntry {
    pub label: String,
    pub href: String,
    pub children: Vec<TocEntry>,
}

/// One XHTML content file. `href` is relative to the package's `OEBPS/` folder,
/// e.g. `text/chapter-1.xhtml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub href: String,
    pub document: Document,
    /// `false` for spine items marked `linear="no"` (auxiliary content such as
    /// footnote pages that readers may skip).
    pub linear: bool,
}

impl Chapter {
    pub fn new(href: impl Into<String>, document: Document) -> Self {
        Chapter { href: href.into(), document, linear: true }
    }
}

/// Any non-XHTML file shipped in the book: image, stylesheet, font, ...
/// `href` is relative to `OEBPS/`, e.g. `images/cover.jpg`.
///
/// Links inside chapters are relative to the chapter's own folder, so a chapter
/// in `text/` refers to `images/cover.jpg` as `../images/cover.jpg`.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub href: String,
    pub data: Vec<u8>,
    /// Media type to declare in the manifest. `None` guesses from the extension.
    pub media_type: Option<String>,
}

impl Asset {
    pub fn new(href: impl Into<String>, data: Vec<u8>) -> Self {
        Asset { href: href.into(), data, media_type: None }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    pub metadata: Metadata,
    /// Chapters in reading (spine) order.
    pub chapters: Vec<Chapter>,
    pub assets: Vec<Asset>,
    /// `href` of the asset used as the cover image.
    pub cover: Option<String>,
    /// `href`s of CSS assets linked from every chapter.
    pub stylesheets: Vec<String>,
    /// Table of contents as the book defines it. Empty means "one entry per
    /// chapter", generated from headings at export time.
    pub toc: Vec<TocEntry>,
}
