//! References inside the `<bindings>` and `<collection>` elements the package keeps as
//! written. The model names files by href. The file as written names a `<mediaType>`'s
//! handler by manifest id, and a `<link>` by path, so the two are converted at import and
//! export. Only `<mediaType>` and `<link>` elements are looked at; everything else is kept
//! exactly as it was.

/// Elements that name a file: `<mediaType handler="…">` and `<link href="…">`.
const NAMED: [&str; 2] = ["mediaType", "link"];

/// Visits every `<mediaType>` and `<link>` tag. `f` returns the tag's new text, or `None` to
/// keep it as it is. Other text is copied unchanged.
fn each_tag(raw: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..=end];
        let name = tag[1..]
            .split(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .next()
            .unwrap_or("");
        let local = name.rsplit(':').next().unwrap_or(name);
        match NAMED.contains(&local).then(|| f(tag)).flatten() {
            Some(new) => out.push_str(&new),
            None => out.push_str(tag),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The byte range of an attribute's value in a tag, quoted either way.
fn value_range(tag: &str, name: &str) -> Option<(usize, usize)> {
    let bytes = tag.as_bytes();
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        let after = at + name.len();
        let named = at > 0 && bytes[at - 1].is_ascii_whitespace() && bytes.get(after) == Some(&b'=');
        if named {
            if let Some(&quote) = bytes.get(after + 1).filter(|q| **q == b'"' || **q == b'\'') {
                let start = after + 2;
                if let Some(len) = tag[start..].find(quote as char) {
                    return Some((start, start + len));
                }
            }
        }
        from = after;
    }
    None
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    value_range(tag, name).map(|(s, e)| &tag[s..e])
}

/// Replaces an attribute's value in a tag. Returns `None` when the tag does not have it.
fn with_attr(tag: &str, name: &str, value: &str) -> Option<String> {
    let (s, e) = value_range(tag, name)?;
    Some(format!("{}{value}{}", &tag[..s], &tag[e..]))
}

fn self_closing(tag: &str) -> bool {
    tag.trim_end_matches('>').trim_end().ends_with('/')
}

/// Whether a reference leaves the book (`https:`, `mailto:`, …).
fn external(reference: &str) -> bool {
    reference.contains(':')
}

/// Renames a file: every `handler` or `href` that named `from` names `to` now.
pub fn retarget_refs(raw: &str, from: &str, to: &str) -> String {
    each_tag(raw, |tag| {
        let mut new = tag.to_string();
        let mut changed = false;
        for name in ["handler", "href"] {
            if attr(&new, name) == Some(from) {
                new = with_attr(&new, name, to).expect("the attribute was just found");
                changed = true;
            }
        }
        changed.then_some(new)
    })
}

/// Removes the self-closing elements that name a deleted file. Other elements are kept, since
/// they may hold other children.
pub fn forget_refs(raw: &str, href: &str) -> String {
    each_tag(raw, |tag| {
        let names = attr(tag, "handler") == Some(href) || attr(tag, "href") == Some(href);
        (names && self_closing(tag)).then(String::new)
    })
}

/// Import: a handler id becomes the href of the file it names, and a `<link>` path becomes
/// the project href of its file. Ids and paths that name nothing in the book are kept as
/// written; export drops them.
pub fn import_refs(
    raw: &str,
    href_of_id: &dyn Fn(&str) -> Option<String>,
    fix_path: &dyn Fn(&str) -> String,
) -> String {
    each_tag(raw, |tag| {
        let mut new = tag.to_string();
        let mut changed = false;
        if let Some(id) = attr(&new, "handler") {
            if let Some(href) = href_of_id(id) {
                new = with_attr(&new, "handler", &href).expect("the attribute was just found");
                changed = true;
            }
        }
        if let Some(path) = attr(&new, "href") {
            let fixed = fix_path(path);
            if fixed != path {
                new = with_attr(&new, "href", &fixed).expect("the attribute was just found");
                changed = true;
            }
        }
        changed.then_some(new)
    })
}

/// Export: a handler href becomes the manifest id of its file. A self-closing element whose
/// file the book no longer has is left out, since nothing would answer it.
pub fn export_refs(raw: &str, id_of_href: &dyn Fn(&str) -> Option<String>) -> String {
    each_tag(raw, |tag| {
        if let Some(href) = attr(tag, "handler") {
            return match id_of_href(href) {
                Some(id) => with_attr(tag, "handler", &id),
                None if self_closing(tag) => Some(String::new()),
                None => None,
            };
        }
        match attr(tag, "href") {
            Some(path) if !external(path) && id_of_href(path).is_none() && self_closing(tag) => {
                Some(String::new())
            }
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = r#"<bindings><mediaType media-type="application/x-dictionary" handler="text/d.xhtml"/></bindings>"#;

    #[test]
    fn renaming_a_file_retargets_its_handler_and_link_paths() {
        let raw = format!("{RAW}\n<collection role=\"index\"><link href='text/d.xhtml' rel=\"x\"/></collection>");
        let out = retarget_refs(&raw, "text/d.xhtml", "text/dict.xhtml");
        assert!(out.contains(r#"handler="text/dict.xhtml""#), "{out}");
        assert!(out.contains("href='text/dict.xhtml'"), "{out}");
    }

    #[test]
    fn deleting_a_file_removes_only_the_elements_that_name_it() {
        let raw = format!("{RAW}\n<collection><link href=\"text/d.xhtml\"/><link href=\"http://e.com\"/></collection>");
        let out = forget_refs(&raw, "text/d.xhtml");
        assert!(!out.contains("text/d.xhtml"), "{out}");
        assert!(out.contains("http://e.com"), "{out}");
        assert!(out.contains("<bindings>") && out.contains("<collection>"), "{out}");
    }

    #[test]
    fn import_turns_handler_ids_into_hrefs_and_fixes_paths() {
        let raw = r#"<bindings><mediaType media-type="x" handler="dict"/></bindings>"#;
        let out = import_refs(raw, &|id| (id == "dict").then(|| "text/d.xhtml".into()), &|p| format!("../{p}"));
        assert!(out.contains(r#"handler="text/d.xhtml""#), "{out}");
        let link = import_refs(r#"<collection><link href="a.xhtml"/></collection>"#, &|_| None, &|p| format!("x/{p}"));
        assert!(link.contains(r#"href="x/a.xhtml""#), "{link}");
    }

    #[test]
    fn export_writes_current_ids_and_drops_what_the_book_lacks() {
        let raw = format!("{RAW}\n<collection><link href=\"gone.xhtml\"/><link href=\"http://e.com/x\"/></collection>");
        let out = export_refs(&raw, &|href| (href == "text/d.xhtml").then(|| "chapter-3".to_string()));
        assert!(out.contains(r#"handler="chapter-3""#), "{out}");
        assert!(!out.contains("gone.xhtml"), "{out}");
        assert!(out.contains("http://e.com/x"), "{out}");
    }
}
