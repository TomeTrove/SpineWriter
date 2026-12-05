//! The document model every importer (docx, odt, rtf) fills in. The EPUB builder turns it into a book.

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub sup: bool,
    pub sub: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text { text: String, style: Style },
    Link { href: String, inlines: Vec<Inline> },
    Break,
    /// An image, by its index in `Doc::images`.
    Image(usize),
    /// A reference to a footnote, by its index in `Doc::notes`.
    NoteRef(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading { level: u8, inlines: Vec<Inline> },
    Paragraph { inlines: Vec<Inline>, align: Align },
    Quote { inlines: Vec<Inline> },
    /// Items with their nesting depth (0 for the top level).
    List { ordered: bool, items: Vec<(u8, Vec<Inline>)> },
    /// Rows of cells; each cell is a list of inlines.
    Table { rows: Vec<Vec<Vec<Inline>>> },
    /// A block of images or text pushed onto a new page.
    PageBreak,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// The file name in the book (for example "image1.png").
    pub name: String,
    pub media_type: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Note {
    pub paragraphs: Vec<Vec<Inline>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Doc {
    pub title: String,
    pub author: String,
    pub language: String,
    pub blocks: Vec<Block>,
    pub images: Vec<Image>,
    pub notes: Vec<Note>,
    /// Things the importer could not carry over, each named once with a count (for example "2 text boxes").
    pub skipped: Vec<String>,
}

impl Doc {
    /// The plain text of a list of inlines (used for headings and contents entries).
    pub fn plain(inlines: &[Inline]) -> String {
        let mut out = String::new();
        for inline in inlines {
            match inline {
                Inline::Text { text, .. } => out.push_str(text),
                Inline::Link { inlines, .. } => out.push_str(&Doc::plain(inlines)),
                Inline::Break => out.push(' '),
                _ => {}
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Counts skipped things as "2 text boxes": a note, given once with its count.
pub fn note_skipped(skipped: &mut Vec<String>, count: usize, what: &str) {
    if count == 0 {
        return;
    }
    let plural = if count == 1 { what.to_string() } else { format!("{what}s") };
    skipped.push(format!("{count} {plural}"));
}
