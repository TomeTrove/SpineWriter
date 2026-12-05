//! Turns an imported document into a new EPUB 3 book. Chapters start at the document's top heading
//! level, the contents list holds the chapters with their next-level headings, and notes are printed
//! at the end of the chapter that refers to them.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::model::*;

pub(crate) const CONTAINER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>
"#;

pub(crate) const STYLE: &str = "body { font-family: serif; line-height: 1.5; margin: 5%; }
h1 { text-align: center; margin: 1.5em 0 1em; }
p { text-indent: 1.2em; margin: 0 0 0.6em; }
p.first, h1 + p, h2 + p, h3 + p { text-indent: 0; }
blockquote { margin: 1em 2em; font-style: italic; }
table { border-collapse: collapse; margin: 1em 0; }
td, th { border: 1px solid #999; padding: 0.3em 0.5em; vertical-align: top; }
.center { text-align: center; text-indent: 0; }
.right { text-align: right; text-indent: 0; }
.justify { text-align: justify; }
.image { text-align: center; text-indent: 0; }
.image img { max-width: 100%; height: auto; }
aside.note { font-size: 0.9em; margin: 0.3em 0; text-indent: 0; }
";

pub fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The outcome of a build: how much went into the book, and what was left out.
#[derive(Debug, Default, serde::Serialize)]
pub struct Summary {
    pub chapters: usize,
    pub images: usize,
    pub notes: usize,
    pub skipped: Vec<String>,
}

struct Chapter {
    title: String,
    blocks: Vec<Block>,
}

/// Splits the document into chapters at its top heading level. Text before the first heading becomes
/// the first chapter; a document with no headings is one chapter.
fn split(doc: &Doc, fallback: &str) -> Vec<Chapter> {
    let top = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min();
    let mut chapters: Vec<Chapter> = Vec::new();
    for block in &doc.blocks {
        let starts = matches!((block, top), (Block::Heading { level, .. }, Some(t)) if *level == t);
        if starts {
            let title = match block {
                Block::Heading { inlines, .. } => Doc::plain(inlines),
                _ => String::new(),
            };
            chapters.push(Chapter { title, blocks: vec![block.clone()] });
        } else if let Some(last) = chapters.last_mut() {
            last.blocks.push(block.clone());
        } else {
            chapters.push(Chapter { title: fallback.to_string(), blocks: vec![block.clone()] });
        }
    }
    for chapter in &mut chapters {
        if chapter.title.trim().is_empty() {
            chapter.title = fallback.to_string();
        }
    }
    chapters.retain(|c| !c.blocks.is_empty());
    chapters
}

/// Writes the inlines as XHTML. Notes referred to are collected in `notes_used`, in order.
fn inlines_xhtml(inlines: &[Inline], out: &mut String, notes_used: &mut Vec<usize>, images: &[Image]) {
    for inline in inlines {
        match inline {
            Inline::Text { text, style } => {
                if text.is_empty() {
                    continue;
                }
                let mut open = Vec::new();
                if style.bold {
                    open.push(("strong", ""));
                }
                if style.italic {
                    open.push(("em", ""));
                }
                if style.underline {
                    open.push(("span", " style=\"text-decoration: underline\""));
                }
                if style.strike {
                    open.push(("s", ""));
                }
                if style.sup {
                    open.push(("sup", ""));
                }
                if style.sub {
                    open.push(("sub", ""));
                }
                for (tag, attrs) in &open {
                    out.push_str(&format!("<{tag}{attrs}>"));
                }
                out.push_str(&esc(text));
                for (tag, _) in open.iter().rev() {
                    out.push_str(&format!("</{tag}>"));
                }
            }
            Inline::Link { href, inlines } => {
                out.push_str(&format!("<a href=\"{}\">", esc(href)));
                inlines_xhtml(inlines, out, notes_used, images);
                out.push_str("</a>");
            }
            Inline::Break => out.push_str("<br/>"),
            Inline::Image(index) => {
                out.push_str(&format!("<img src=\"../images/{}\" alt=\"\"/>", esc(&images.get(*index).map(|i| i.name.clone()).unwrap_or_default())));
            }
            Inline::NoteRef(index) => {
                let number = *index + 1;
                if !notes_used.contains(index) {
                    notes_used.push(*index);
                }
                out.push_str(&format!(
                    "<a id=\"noteref-{number}\" href=\"#note-{number}\"><sup>{number}</sup></a>"
                ));
            }
        }
    }
}


/// The XHTML of one chapter. Headings at the chapter level are h1; deeper ones keep their level.
/// `sub_ids` gives the id of each next-level heading, in order, for the contents list.
fn chapter_xhtml(chapter: &Chapter, top: u8, doc: &Doc, sub_ids: &[String], lang: &str) -> String {
    let mut body = String::new();
    let mut notes_used = Vec::new();
    let mut sub = 0usize;
    let mut open_list: Vec<(u8, bool)> = Vec::new(); // (depth, ordered)

    let close_lists = |body: &mut String, open_list: &mut Vec<(u8, bool)>| {
        while let Some((_, ordered)) = open_list.pop() {
            body.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
        }
    };

    for block in &chapter.blocks {
        match block {
            Block::List { .. } => {}
            _ => close_lists(&mut body, &mut open_list),
        }
        match block {
            Block::Heading { level, inlines } => {
                let mut inner = String::new();
                inlines_xhtml(inlines, &mut inner, &mut notes_used, &doc.images);
                let shifted = if *level <= top { 1 } else { (*level - top + 1).min(6) };
                let id = if *level == top + 1 {
                    let id = sub_ids.get(sub).cloned();
                    sub += 1;
                    id
                } else {
                    None
                };
                let attr = id.map(|i| format!(" id=\"{i}\"")).unwrap_or_default();
                body.push_str(&format!("<h{shifted}{attr}>{inner}</h{shifted}>\n"));
            }
            Block::Paragraph { inlines, align } => {
                let mut inner = String::new();
                inlines_xhtml(inlines, &mut inner, &mut notes_used, &doc.images);
                let class = match align {
                    Align::Center => " class=\"center\"",
                    Align::Right => " class=\"right\"",
                    Align::Justify => " class=\"justify\"",
                    Align::Left => "",
                };
                body.push_str(&format!("<p{class}>{inner}</p>\n"));
            }
            Block::Quote { inlines } => {
                let mut inner = String::new();
                inlines_xhtml(inlines, &mut inner, &mut notes_used, &doc.images);
                body.push_str(&format!("<blockquote><p>{inner}</p></blockquote>\n"));
            }
            Block::List { ordered, items } => {
                for (depth, inlines) in items {
                    let depth = *depth;
                    while open_list.last().map(|(d, _)| *d > depth).unwrap_or(false) {
                        let (_, o) = open_list.pop().unwrap();
                        body.push_str(if o { "</ol>\n" } else { "</ul>\n" });
                    }
                    let same = open_list.last().map(|(d, _)| *d == depth).unwrap_or(false);
                    if !same {
                        body.push_str(if *ordered { "<ol>\n" } else { "<ul>\n" });
                        open_list.push((depth, *ordered));
                    }
                    let mut inner = String::new();
                    inlines_xhtml(inlines, &mut inner, &mut notes_used, &doc.images);
                    body.push_str(&format!("<li>{inner}</li>\n"));
                }
            }
            Block::Table { rows } => {
                body.push_str("<table>\n");
                for row in rows {
                    body.push_str("<tr>");
                    for cell in row {
                        let mut inner = String::new();
                        inlines_xhtml(cell, &mut inner, &mut notes_used, &doc.images);
                        body.push_str(&format!("<td>{inner}</td>"));
                    }
                    body.push_str("</tr>\n");
                }
                body.push_str("</table>\n");
            }
            Block::PageBreak => body.push_str("<div style=\"page-break-before: always\"></div>\n"),
        }
    }
    close_lists(&mut body, &mut open_list);

    for index in &notes_used {
        if let Some(note) = doc.notes.get(*index) {
            let number = index + 1;
            let mut inner = String::new();
            for paragraph in &note.paragraphs {
                let mut p = String::new();
                inlines_xhtml(paragraph, &mut p, &mut Vec::new(), &doc.images);
                inner.push_str(&format!("<p>{p}</p>"));
            }
            body.push_str(&format!(
                "<aside class=\"note\" id=\"note-{number}\" epub:type=\"footnote\"><a href=\"#noteref-{number}\">{number}</a> {inner}</aside>\n"
            ));
        }
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n  <head>\n    <title>{title}</title>\n    <link rel=\"stylesheet\" type=\"text/css\" href=\"../style.css\"/>\n  </head>\n  <body>\n{body}  </body>\n</html>\n",
        lang = esc(lang),
        title = esc(&chapter.title),
    )
}

/// Builds the EPUB and writes it to `dest`. `fallback_title` (usually the file name) is used when the
/// document has no title, and as the name of a chapter that has no heading.
pub fn write_epub(doc: &Doc, fallback_title: &str, dest: &Path) -> Result<Summary, String> {
    let title = if doc.title.trim().is_empty() { fallback_title.to_string() } else { doc.title.trim().to_string() };
    let language = if doc.language.trim().is_empty() { "en".to_string() } else { doc.language.trim().to_string() };
    let author = doc.author.trim().to_string();
    let chapters = split(doc, &title);
    let top = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min()
        .unwrap_or(1);

    // Each chapter's next-level headings get ids, so the contents list can point at them.
    let mut sub_ids: Vec<Vec<String>> = Vec::new();
    let mut sub_titles: Vec<Vec<(String, String)>> = Vec::new();
    for (c, chapter) in chapters.iter().enumerate() {
        let mut ids = Vec::new();
        let mut titles = Vec::new();
        for block in &chapter.blocks {
            if let Block::Heading { level, inlines } = block {
                if *level == top + 1 {
                    let id = format!("sec{}-{}", c + 1, ids.len() + 1);
                    titles.push((id.clone(), Doc::plain(inlines)));
                    ids.push(id);
                }
            }
        }
        sub_ids.push(ids);
        sub_titles.push(titles);
    }

    let mut files: Vec<(String, Vec<u8>, bool)> = Vec::new();
    files.push(("META-INF/container.xml".into(), CONTAINER.as_bytes().to_vec(), false));

    let mut manifest = String::new();
    let mut spine = String::new();
    let mut nav_items = String::new();
    let mut ncx_points = String::new();
    let mut order = 0;
    for (c, chapter) in chapters.iter().enumerate() {
        let href = format!("text/ch{:03}.xhtml", c + 1);
        let xhtml = chapter_xhtml(chapter, top, doc, &sub_ids[c], &language);
        files.push((format!("OEBPS/{href}"), xhtml.into_bytes(), false));
        manifest.push_str(&format!("    <item id=\"ch{:03}\" href=\"{href}\" media-type=\"application/xhtml+xml\"/>\n", c + 1));
        spine.push_str(&format!("    <itemref idref=\"ch{:03}\"/>\n", c + 1));

        order += 1;
        let mut children = String::new();
        let mut child_points = String::new();
        for (id, text) in &sub_titles[c] {
            children.push_str(&format!("        <li><a href=\"{href}#{id}\">{}</a></li>\n", esc(text)));
            order += 1;
            child_points.push_str(&format!(
                "    <navPoint id=\"np{order}\" playOrder=\"{order}\"><navLabel><text>{}</text></navLabel><content src=\"{href}#{id}\"/></navPoint>\n",
                esc(text)
            ));
        }
        let nested = if children.is_empty() { String::new() } else { format!("\n          <ol>\n{children}          </ol>") };
        nav_items.push_str(&format!("        <li><a href=\"{href}\">{}</a>{nested}</li>\n", esc(&chapter.title)));
        ncx_points.push_str(&format!(
            "  <navPoint id=\"np{order}\" playOrder=\"{order}\"><navLabel><text>{}</text></navLabel><content src=\"{href}\"/>\n{child_points}  </navPoint>\n",
            esc(&chapter.title)
        ));
    }

    let mut image_manifest = String::new();
    for (i, image) in doc.images.iter().enumerate() {
        let name = format!("OEBPS/images/{}", image.name);
        let id = format!("img{:03}", i + 1);
        image_manifest.push_str(&format!("    <item id=\"{id}\" href=\"images/{}\" media-type=\"{}\"/>\n", esc(&image.name), esc(&image.media_type)));
        files.push((name, image.data.clone(), true));
    }

    let creator = if author.is_empty() { String::new() } else { format!("\n    <dc:creator>{}</dc:creator>", esc(&author)) };
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">urn:uuid:{id}</dc:identifier>
    <dc:title>{title}</dc:title>{creator}
    <dc:language>{lang}</dc:language>
    <meta property="dcterms:modified">{modified}</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
{manifest}{image_manifest}  </manifest>
  <spine toc="ncx">
{spine}  </spine>
</package>
"#,
        id = uuid::Uuid::new_v4(),
        title = esc(&title),
        creator = creator,
        lang = esc(&language),
        modified = super::super::epub::iso_utc_now(),
        manifest = manifest,
        image_manifest = image_manifest,
        spine = spine,
    );
    files.push(("OEBPS/content.opf".into(), opf.into_bytes(), false));

    let nav = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="{lang}" lang="{lang}">
  <head><title>Contents</title></head>
  <body>
    <nav epub:type="toc">
      <ol>
{nav_items}      </ol>
    </nav>
  </body>
</html>
"#,
        lang = esc(&language),
    );
    files.push(("OEBPS/nav.xhtml".into(), nav.into_bytes(), false));

    let ncx = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
  <head><meta name="dtb:uid" content="urn:uuid:book"/></head>
  <docTitle><text>{title}</text></docTitle>
  <navMap>
{ncx_points}  </navMap>
</ncx>
"#,
        title = esc(&title),
    );
    files.push(("OEBPS/toc.ncx".into(), ncx.into_bytes(), false));
    files.push(("OEBPS/style.css".into(), STYLE.as_bytes().to_vec(), false));

    write_zip(dest, &files)?;
    Ok(Summary {
        chapters: chapters.len(),
        images: doc.images.len(),
        notes: doc.notes.len(),
        skipped: doc.skipped.clone(),
    })
}

/// Writes the entries to a new ZIP file at `dest`: `mimetype` first and stored, text deflated, images
/// stored (they are already compressed). Written to a temporary file first, then renamed.
pub(crate) fn write_zip(dest: &Path, files: &[(String, Vec<u8>, bool)]) -> Result<(), String> {
    let tmp = dest.with_extension("epub.tmp");
    let result = (|| -> Result<(), String> {
        let mut writer = ZipWriter::new(File::create(&tmp).map_err(|e| e.to_string())?);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        writer.start_file("mimetype", stored).map_err(|e| e.to_string())?;
        writer.write_all(b"application/epub+zip").map_err(|e| e.to_string())?;
        for (name, data, binary) in files {
            let options = if *binary { stored } else { deflated };
            writer.start_file(name.as_str(), options).map_err(|e| e.to_string())?;
            writer.write_all(data).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?;
        Ok(())
    })();
    match result {
        Ok(()) => std::fs::rename(&tmp, dest).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading(level: u8, text: &str) -> Block {
        Block::Heading { level, inlines: vec![Inline::Text { text: text.into(), style: Style::default() }] }
    }

    fn para(text: &str) -> Block {
        Block::Paragraph { inlines: vec![Inline::Text { text: text.into(), style: Style::default() }], align: Align::Left }
    }

    #[test]
    fn chapters_start_at_the_top_heading_level_and_keep_the_text_before_the_first() {
        let doc = Doc {
            blocks: vec![para("Preface."), heading(1, "One"), para("A."), heading(2, "Part"), heading(1, "Two"), para("B.")],
            ..Default::default()
        };
        let chapters = split(&doc, "Book");
        assert_eq!(chapters.len(), 3);
        assert_eq!(chapters[0].title, "Book", "text before the first heading gets the fallback title");
        assert_eq!(chapters[1].title, "One");
        assert_eq!(chapters[2].title, "Two");
    }

    #[test]
    fn a_document_without_headings_is_one_chapter() {
        let doc = Doc { blocks: vec![para("Only text.")], ..Default::default() };
        let chapters = split(&doc, "Notes");
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].title, "Notes");
    }

    #[test]
    fn text_is_escaped_and_styles_are_marked_up() {
        let mut out = String::new();
        let inlines = vec![
            Inline::Text { text: "a < b & \"c\"".into(), style: Style::default() },
            Inline::Text { text: "bold".into(), style: Style { bold: true, italic: true, ..Default::default() } },
        ];
        inlines_xhtml(&inlines, &mut out, &mut Vec::new(), &[]);
        assert_eq!(out, "a &lt; b &amp; &quot;c&quot;<strong><em>bold</em></strong>");
    }

    #[test]
    fn the_book_has_its_contents_nav_and_ncx_and_the_images_are_referenced() {
        let doc = Doc {
            title: "A Book".into(),
            author: "Someone".into(),
            language: "fr".into(),
            blocks: vec![
                heading(1, "First"),
                Block::Paragraph { inlines: vec![Inline::Image(0)], align: Align::Left },
                heading(2, "Section A"),
                para("Text."),
                heading(1, "Second"),
                para("More."),
            ],
            images: vec![Image { name: "img001.png".into(), media_type: "image/png".into(), data: vec![0x89, b'P', b'N', b'G'] }],
            ..Default::default()
        };
        let dest = std::env::temp_dir().join(format!("sw-import-test-{}.epub", uuid::Uuid::new_v4()));
        let summary = write_epub(&doc, "fallback", &dest).unwrap();
        assert_eq!(summary.chapters, 2);
        assert_eq!(summary.images, 1);

        let book = crate::epub::open(&dest).unwrap();
        assert_eq!(book.title, "A Book");
        let opf = crate::epub::read_text(&dest, "OEBPS/content.opf").unwrap();
        assert!(opf.contains("<dc:language>fr</dc:language>"), "the language is kept");
        let nav = crate::epub::read_text(&dest, "OEBPS/nav.xhtml").unwrap();
        assert!(nav.contains(r#"<a href="text/ch001.xhtml#sec1-1">Section A</a>"#), "{nav}");
        let chapter = crate::epub::read_text(&dest, "OEBPS/text/ch001.xhtml").unwrap();
        assert!(chapter.contains(r#"<img src="../images/img001.png" alt=""/>"#), "{chapter}");
        assert!(chapter.contains(r#"<h2 id="sec1-1">Section A</h2>"#), "{chapter}");
        let _ = std::fs::remove_file(&dest);
    }
}
