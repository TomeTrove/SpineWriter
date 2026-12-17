//! Formatters for the text files of an EPUB: XHTML, HTML, XML (the OPF and NCX
//! files too), CSS, Markdown and YAML.
//!
//! A formatter changes layout only: indentation, line breaks and the spacing
//! between tags. It never changes the words of the file. When it cannot be sure
//! of that, it returns the text exactly as it was given.

mod css;
mod markdown;
mod markup;
mod yaml;

/// One level of indentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    /// This many spaces.
    Spaces(u8),
    /// One tab.
    Tab,
}

impl Indent {
    /// The text of one level of indentation.
    pub fn unit(self) -> String {
        match self {
            Indent::Spaces(n) => " ".repeat(n as usize),
            Indent::Tab => "\t".to_string(),
        }
    }

    /// The columns one level takes when measuring line widths. A tab counts as four.
    pub fn width(self) -> usize {
        match self {
            Indent::Spaces(n) => n as usize,
            Indent::Tab => 4,
        }
    }
}

/// How inline elements such as links and emphasis sit in a line of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inline {
    /// In the flow of the text, with the words around them.
    Flow,
    /// Each inline element on a line of its own, where it had a space before it.
    OwnLine,
}

/// The formatter settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub indent: Indent,
    /// The column text wraps at, or `None` for no wrapping.
    pub wrap: Option<usize>,
    pub inline: Inline,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            indent: Indent::Spaces(2),
            wrap: None,
            inline: Inline::Flow,
        }
    }
}

/// The kinds of file that have a formatter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Xhtml,
    Html,
    /// Plain XML, which also covers the OPF and NCX files.
    Xml,
    Css,
    Markdown,
    Yaml,
}

/// The language of a file, from its extension. `None` when no formatter applies.
pub fn language_of(path: &str) -> Option<Language> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "xhtml" => Language::Xhtml,
        "html" | "htm" => Language::Html,
        "xml" | "opf" | "ncx" => Language::Xml,
        "css" => Language::Css,
        "md" | "markdown" => Language::Markdown,
        "yml" | "yaml" => Language::Yaml,
        _ => return None,
    })
}

/// Formats `text`. Line endings are kept: a text with CRLF comes back with CRLF.
/// Text the formatter cannot handle safely comes back unchanged.
pub fn format(lang: Language, text: &str, opts: &Options) -> String {
    let crlf = text.contains("\r\n");
    let lf = text.replace("\r\n", "\n");
    let result = match lang {
        Language::Xhtml | Language::Html => markup::format(&lf, true, opts),
        Language::Xml => markup::format(&lf, false, opts),
        Language::Css => css::format(&lf, opts),
        Language::Markdown => markdown::format(&lf, opts),
        Language::Yaml => yaml::format(&lf, opts),
    };
    match result {
        Some(out) if crlf => out.replace('\n', "\r\n"),
        Some(out) => out,
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_map_to_languages() {
        assert_eq!(language_of("OEBPS/text/ch1.xhtml"), Some(Language::Xhtml));
        assert_eq!(language_of("a/b.HTM"), Some(Language::Html));
        assert_eq!(language_of("content.opf"), Some(Language::Xml));
        assert_eq!(language_of("toc.ncx"), Some(Language::Xml));
        assert_eq!(language_of("styles/book.css"), Some(Language::Css));
        assert_eq!(language_of("notes.md"), Some(Language::Markdown));
        assert_eq!(language_of("config.yml"), Some(Language::Yaml));
        assert_eq!(language_of("cover.svg"), None);
        assert_eq!(language_of("noext"), None);
    }

    #[test]
    fn crlf_is_kept() {
        let out = format(Language::Css, "a{b:c}\r\n", &Options::default());
        assert_eq!(out, "a {\r\n  b: c;\r\n}\r\n");
    }

    #[test]
    fn unsafe_text_comes_back_unchanged() {
        let text = "<p>a</div>\n";
        assert_eq!(format(Language::Xhtml, text, &Options::default()), text);
    }
}
