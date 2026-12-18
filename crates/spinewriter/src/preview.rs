//! What the reader shows for a file the editor has active. Chapters are shown as
//! pages already; other files are converted here when they are pages (Markdown,
//! HTML), drawn as images (PNG, SVG, ...), or shown as raw text (CSS, plain text,
//! and anything else the reader cannot draw).

use pulldown_cmark::{html, Options, Parser};
use spine_doc::{from_xhtml, Document};

/// How a file is drawn in the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// Markdown, converted to a page.
    Markdown,
    /// HTML or XHTML, read as a page.
    Html,
    /// A raster image.
    Image,
    /// An SVG drawing.
    Svg,
    /// Anything else, as plain text.
    Raw,
}

/// The way a file is drawn, by its extension (case ignored).
pub fn shows(path: &str) -> Shows {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" => Shows::Markdown,
        "html" | "htm" | "xhtml" => Shows::Html,
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Shows::Image,
        "svg" => Shows::Svg,
        _ => Shows::Raw,
    }
}

/// What the reader shows for the editor's active tab.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// A chapter of the book, by href.
    Chapter(String),
    /// A Markdown or HTML page. `base` is the file's place in the book, relative to
    /// `OEBPS/`, so the images it names resolve.
    Page { name: String, base: String, text: String, markdown: bool },
    /// An image of the book, by href.
    Image { name: String, href: String },
    /// An SVG drawing, as source text.
    Svg { name: String, text: String },
    /// Plain text.
    Raw { name: String, text: String },
}

/// Converts Markdown to a page. `None` if the result cannot be read as a page.
pub fn markdown_to_document(text: &str) -> Option<Document> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(text, options));
    page_from_body(&body)
}

/// Reads HTML or XHTML as a page. `None` if it is not well-formed.
pub fn html_to_document(text: &str) -> Option<Document> {
    from_xhtml(text).ok()
}

fn page_from_body(body: &str) -> Option<Document> {
    from_xhtml(&format!("<html><head><title></title></head><body>{body}</body></html>")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use spine_doc::Block;

    #[test]
    fn extensions_choose_how_a_file_is_drawn() {
        assert_eq!(shows("OEBPS/notes.md"), Shows::Markdown);
        assert_eq!(shows("a/B.MARKDOWN"), Shows::Markdown);
        assert_eq!(shows("text/c.xhtml"), Shows::Html);
        assert_eq!(shows("page.HTM"), Shows::Html);
        assert_eq!(shows("images/a.PNG"), Shows::Image);
        assert_eq!(shows("images/cover.svg"), Shows::Svg);
        assert_eq!(shows("styles/book.css"), Shows::Raw);
        assert_eq!(shows("readme.txt"), Shows::Raw);
        assert_eq!(shows("noext"), Shows::Raw);
    }

    #[test]
    fn markdown_becomes_headings_paragraphs_and_lists() {
        let doc = markdown_to_document("# Title\n\nA paragraph.\n\n- one\n- two\n").unwrap();
        let kinds: Vec<&str> = doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Heading { .. } => Some("heading"),
                Block::Paragraph { .. } => Some("paragraph"),
                Block::ListItem { .. } => Some("item"),
                _ => None,
            })
            .collect();
        assert_eq!(kinds, ["heading", "paragraph", "item", "item"]);
    }

    #[test]
    fn markdown_tables_are_kept() {
        let doc = markdown_to_document("| a | b |\n|---|---|\n| 1 | 2 |\n").unwrap();
        assert!(doc.blocks.iter().any(|b| matches!(b, Block::GroupStart { tag, .. } if tag == "table")));
    }

    #[test]
    fn html_that_is_not_well_formed_is_not_a_page() {
        assert!(html_to_document("<p>a</div>").is_none());
        assert!(html_to_document("<html><head><title>t</title></head><body><p>ok</p></body></html>").is_some());
    }
}
