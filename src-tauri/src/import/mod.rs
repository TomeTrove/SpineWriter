//! Importing documents from other formats. Each reader turns its file into a `model::Doc`, and
//! `build::write_epub` makes the EPUB.

pub mod build;
pub mod docx;
pub mod odt;
pub mod rtf;
pub mod model;

use std::path::Path;

/// Reads a document by its extension. Anything unknown is an error that names what is supported.
pub fn read_document(path: &Path) -> Result<model::Doc, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "docx" => docx::read(path),
        "odt" => odt::read(path),
        "rtf" => rtf::read(path),
        "doc" => Err("Old .doc files are not supported. Save the document as .docx first.".into()),
        other => Err(format!("Importing .{other} files is not supported. Use .docx, .odt or .rtf.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// Builds a .docx in memory from named parts.
    fn make_docx(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default();
            for (name, text) in parts {
                zip.start_file(*name, options).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        out.into_inner()
    }

    const WORD_DOC: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
      <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter One</w:t></w:r></w:p>
      <w:p><w:r><w:t xml:space="preserve">Some </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve"> and italic</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>
      <w:p><w:r><w:t>Quoted &amp; words &#8220;here&#8221;.</w:t></w:r></w:p>
      <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter Two</w:t></w:r></w:p>
      <w:p><w:r><w:t>The end.</w:t></w:r></w:p>
    </w:body></w:document>"#;

    const WORD_STYLES: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
    </w:styles>"#;

    const WORD_CORE: &str = r#"<cp:coreProperties xmlns:cp="x" xmlns:dc="http://purl.org/dc/elements/1.1/">
      <dc:title>Round Trip</dc:title><dc:creator>Ann Writer</dc:creator></cp:coreProperties>"#;

    #[test]
    fn a_word_document_exports_to_text_with_the_same_words_in_order() {
        let bytes = make_docx(&[
            ("word/document.xml", WORD_DOC),
            ("word/styles.xml", WORD_STYLES),
            ("docProps/core.xml", WORD_CORE),
        ]);
        let doc = docx::read_bytes(&bytes).unwrap();

        let dir = std::env::temp_dir().join(format!("spinewriter-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("round-trip.epub");
        build::write_epub(&doc, "round-trip", &dest).unwrap();
        let book = crate::epub::open(&dest).unwrap();
        let read = |name: &str| crate::epub::read_text(&dest, name);
        let text = crate::export_txt::export_text(&book.opf_path, &read);
        let _ = std::fs::remove_dir_all(&dir);
        let text = text.unwrap();

        let expected = "Round Trip Ann Writer Chapter One Some bold and italic. Quoted & words “here”. Chapter Two The end.";
        assert_eq!(text.split_whitespace().collect::<Vec<_>>(), expected.split_whitespace().collect::<Vec<_>>());
    }
}
