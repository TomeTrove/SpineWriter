//! The starting text of a new file, chosen by its extension: a blank chapter for
//! XHTML, a small stylesheet for CSS, an empty document for plain text.

/// Whether a new file becomes a chapter (the reading order) or a plain book file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chapter,
    Asset,
}

/// A new file: its final name (HTML is stored as XHTML), its starting text and its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub text: String,
    pub kind: Kind,
}

const CSS: &str = "/* Stylesheet */\n\nbody {\n    margin: 0;\n    line-height: 1.4;\n}\n\nh1, h2, h3 {\n    line-height: 1.2;\n}\n\np {\n    margin: 0 0 1em;\n}\n\nimg {\n    max-width: 100%;\n}\n";

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">\n</svg>\n";

const XML: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<root/>\n";

/// The template for a new file named `name`, which may include folders (`text/notes.xhtml`).
pub fn template_for(name: &str) -> Template {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !stem.ends_with('/') => (stem, ext.to_ascii_lowercase()),
        _ => (name, String::new()),
    };
    match ext.as_str() {
        "xhtml" | "html" | "htm" => {
            let title = stem.rsplit('/').next().unwrap_or(stem);
            Template {
                name: format!("{stem}.xhtml"),
                text: chapter_text(title),
                kind: Kind::Chapter,
            }
        }
        "css" => asset(name, CSS),
        "svg" => asset(name, SVG),
        "xml" => asset(name, XML),
        _ => asset(name, ""),
    }
}

fn asset(name: &str, text: &str) -> Template {
    Template {
        name: name.to_string(),
        text: text.to_string(),
        kind: Kind::Asset,
    }
}

/// A blank chapter: a heading with the title, and one empty paragraph to type into.
fn chapter_text(title: &str) -> String {
    let title = escape(title);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\">\n<head>\n<meta charset=\"utf-8\"/>\n<title>{title}</title>\n</head>\n<body>\n<h1>{title}</h1>\n<p></p>\n</body>\n</html>\n"
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_an_xhtml_chapter_with_its_title() {
        let t = template_for("text/intro.html");
        assert_eq!(t.name, "text/intro.xhtml");
        assert_eq!(t.kind, Kind::Chapter);
        assert!(t.text.contains("<h1>intro</h1>"));
        // The starting text is valid XHTML, so the chapter opens and saves cleanly.
        assert!(spine_doc::from_xhtml(&t.text).is_ok());
    }

    #[test]
    fn xhtml_title_is_escaped() {
        let t = template_for("a&b.xhtml");
        assert!(t.text.contains("<h1>a&amp;b</h1>"));
    }

    #[test]
    fn css_gets_a_scaffold() {
        let t = template_for("styles/extra.css");
        assert_eq!(t.name, "styles/extra.css");
        assert_eq!(t.kind, Kind::Asset);
        assert!(t.text.contains("line-height"));
    }

    #[test]
    fn text_and_unknown_files_are_blank() {
        for name in ["notes.txt", "README.md", "data.bin", "LICENSE"] {
            let t = template_for(name);
            assert_eq!(t.name, name);
            assert_eq!(t.kind, Kind::Asset);
            assert!(t.text.is_empty(), "{name}");
        }
    }

    #[test]
    fn svg_and_xml_get_a_root_element() {
        assert!(template_for("images/logo.svg").text.contains("<svg"));
        assert!(template_for("data.xml").text.contains("<root/>"));
    }
}
