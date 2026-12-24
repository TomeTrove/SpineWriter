//! In-memory rich-text model for one EPUB chapter (or any XHTML body).
//!
//! The model covers the subset of XHTML an editor produces. Attributes such as
//! `class`, `id` and `lang` are kept on the element they belong to, so a book
//! imported from another tool keeps its styling hooks. Anything the model cannot
//! represent exactly is kept as [`Block::Raw`] markup, so importing never loses data.

use std::fmt;
use std::sync::Arc;

/// Element attributes in document order. Names keep their XML spelling (`xml:lang`).
pub type Attrs = Vec<(String, String)>;

/// The value of attribute `key`, if present.
pub fn attr<'a>(attrs: &'a Attrs, key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Sets attribute `key`, replacing an existing value in place.
pub fn set_attr(attrs: &mut Attrs, key: &str, value: impl Into<String>) {
    let value = value.into();
    match attrs.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => attrs.push((key.to_string(), value)),
    }
}

/// A copy of `attrs` without `id`. Used when a block is split, so the two halves
/// do not share an identifier.
pub fn without_id(attrs: &Attrs) -> Attrs {
    attrs.iter().filter(|(k, _)| k != "id").cloned().collect()
}

/// A chapter: a title (used for `<title>`), the root and body attributes, its own
/// stylesheets, and its block content.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    pub title: String,
    /// Attributes of `<html>` other than the namespace declarations the writer adds
    /// (for example `xml:lang`, `epub:prefix`).
    pub html_attrs: Attrs,
    /// Attributes of `<body>` (for example `epub:type`, `class`).
    pub body_attrs: Attrs,
    /// `href`s of `<link rel="stylesheet">` elements in the chapter's `<head>`.
    pub stylesheets: Vec<String>,
    /// Elements of the `<head>` the model does not keep (for example `<meta http-equiv>`,
    /// `<style>`, `<script>`), as written, one after another. The title, the charset and the
    /// stylesheet links are written from the fields above instead.
    pub head_extra: String,
    pub blocks: Vec<Block>,
    /// The text this chapter was read from (empty for a new chapter). The writer uses it to
    /// write back the parts that have not changed; see [`Source`].
    pub source: Source,
}

/// The XHTML a chapter was read from, in pieces, so that parts the editor did not change are
/// written back as they were: indentation, line breaks and comments included.
///
/// Each piece pairs the writer's text for one unit of the document with the original text of
/// that unit. A piece is used only while its unit still has the same text. Equality ignores
/// the source: it is a cache, not content.
#[derive(Clone, Default)]
pub struct Source(pub Arc<Vec<SourcePiece>>);

/// One unit of a chapter as it was read.
#[derive(Debug, PartialEq)]
pub struct SourcePiece {
    /// What the writer produces for this unit.
    pub canon: String,
    /// The unit's original text, with the whitespace that preceded it.
    pub orig: String,
}

impl Source {
    /// The first piece at or after `from` whose writer text is `canon`.
    pub fn find(&self, canon: &str, from: usize) -> Option<usize> {
        (from..self.0.len()).find(|&j| self.0[j].canon == canon)
    }
}

impl PartialEq for Source {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Source({} pieces)", self.0.len())
    }
}

/// Block-level content. Text-bearing blocks hold [`Run`]s; the others are atomic.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// A `<p>`. `attrs` are its attributes, such as `class`.
    Paragraph { runs: Vec<Run>, attrs: Attrs },
    /// `level` is 1..=6.
    Heading { level: u8, runs: Vec<Run>, attrs: Attrs },
    /// One paragraph of a block quote. Consecutive quotes share one `<blockquote>`.
    Quote { runs: Vec<Run>, attrs: Attrs },
    /// One list item. Consecutive items with the same `ordered` flag share one list.
    ListItem { ordered: bool, runs: Vec<Run>, attrs: Attrs },
    Image { src: String, alt: String, attrs: Attrs },
    /// One table cell (`td`, or `th` when `header`). Cells sit inside the groups a
    /// table is flattened into (see [`Block::GroupStart`]).
    Cell { header: bool, runs: Vec<Run>, attrs: Attrs },
    HorizontalRule,
    CodeBlock(String),
    /// Opens a container element that holds editable blocks (`div`, `section`,
    /// `article`, `aside`, `figure`, or a `blockquote` with attributes). Its content
    /// follows as ordinary blocks, closed by a matching [`Block::GroupEnd`].
    GroupStart { tag: String, attrs: Attrs },
    GroupEnd { tag: String },
    /// Markup this model does not represent, kept verbatim as XML.
    Raw(String),
}

impl Block {
    /// A paragraph with no attributes.
    pub fn para(runs: Vec<Run>) -> Block {
        Block::Paragraph {
            runs,
            attrs: Vec::new(),
        }
    }

    /// A block-quote paragraph with no attributes.
    pub fn quote(runs: Vec<Run>) -> Block {
        Block::Quote {
            runs,
            attrs: Vec::new(),
        }
    }
}

/// A span of text sharing one set of marks. A `'\n'` inside `text` is a line break.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Run {
    pub text: String,
    pub marks: Marks,
}

/// Inline formatting applied to a run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub code: bool,
    pub sup: bool,
    pub sub: bool,
    pub link: Option<String>,
    /// Attributes of the `<a>` element other than `href`.
    pub link_attrs: Attrs,
    /// Attributes of a `<span>` wrapping the run. A plain span (no attributes)
    /// carries no mark and is dropped.
    pub span: Option<Attrs>,
    /// Attributes of an `<a>` without `href`, which marks a place in the text (an
    /// anchor). An empty anchor is a single [`ANCHOR_CHAR`] placeholder run.
    pub anchor: Option<Attrs>,
}

/// Stands in for an empty anchor (`<a id="x"/>`), so the anchor has a place in the
/// text. It is never written out as text.
pub const ANCHOR_CHAR: char = '\u{200B}';

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Run {
            text: text.into(),
            marks: Marks::default(),
        }
    }

    pub fn with_marks(text: impl Into<String>, marks: Marks) -> Self {
        Run {
            text: text.into(),
            marks,
        }
    }
}

/// Drops empty runs and merges neighbours that have identical marks.
pub fn normalize_runs(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::with_capacity(runs.len());
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.marks == run.marks => last.text.push_str(&run.text),
            _ => out.push(run),
        }
    }
    out
}
