//! The Markdown formatter. It is conservative: it removes trailing spaces (keeping
//! a hard line break), collapses runs of blank lines, puts blank lines around
//! headings, and turns leading tabs in list items into the indent unit. Fenced code
//! is copied exactly.

use crate::Options;

pub(crate) fn format(src: &str, opts: &Options) -> Option<String> {
    let unit = opts.indent.unit();
    let lines: Vec<&str> = src.split('\n').collect();

    // Pass 1: each line's text, and whether it is verbatim (inside a fence).
    let mut rows: Vec<(String, bool)> = Vec::new();
    let mut fence: Option<String> = None;
    for (idx, raw) in lines.iter().enumerate() {
        if let Some(marker) = fence.clone() {
            let t = raw.trim();
            let ch = marker.chars().next()?;
            let closes = !t.is_empty() && t.chars().all(|c| c == ch) && t.len() >= marker.len();
            rows.push(((*raw).to_string(), true));
            if closes {
                fence = None;
            }
            continue;
        }
        let t = raw.trim_start();
        if let Some(marker) = fence_open(t) {
            fence = Some(marker);
            rows.push(((*raw).to_string(), true));
            continue;
        }

        let content_start = raw.find(|c: char| c != ' ' && c != '\t').unwrap_or(raw.len());
        let body_src = &raw[content_start..];
        // Tabs before a list item become the indent unit. Other leading tabs may be
        // code, so they stay.
        let lead = if is_list_item(body_src) {
            raw[..content_start].replace('\t', &unit)
        } else {
            raw[..content_start].to_string()
        };
        let line = format!("{lead}{body_src}");
        let body = line.trim_end();
        let hard_break = line.ends_with("  ")
            && !body.trim().is_empty()
            && lines.get(idx + 1).is_some_and(|next| !next.trim().is_empty());
        let text = if hard_break {
            format!("{body}  ")
        } else {
            body.to_string()
        };
        rows.push((text, false));
    }

    // Pass 2: collapse blank lines and space out headings.
    let mut out: Vec<String> = Vec::new();
    let mut need_blank = false;
    for (text, verbatim) in rows {
        if !verbatim && text.trim().is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        if !verbatim {
            if need_blank && out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            let heading = is_heading(&text);
            if heading && out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            out.push(text);
            need_blank = heading;
        } else {
            out.push(text);
        }
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    if out.is_empty() {
        return Some(String::new());
    }
    let mut result = out.join("\n");
    result.push('\n');
    Some(result)
}

/// The marker (a run of three or more backticks or tildes) if `t` opens a fence.
fn fence_open(t: &str) -> Option<String> {
    let first = t.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let run = t.chars().take_while(|&c| c == first).count();
    (run >= 3).then(|| first.to_string().repeat(run))
}

/// Whether `text` starts with a bullet or a numbered marker.
fn is_list_item(text: &str) -> bool {
    if text.starts_with("- ") || text.starts_with("* ") || text.starts_with("+ ") {
        return true;
    }
    let digits = text.chars().take_while(|c| c.is_ascii_digit()).count();
    digits > 0 && (text[digits..].starts_with(". ") || text[digits..].starts_with(") "))
}

fn is_heading(text: &str) -> bool {
    let hashes = text.chars().take_while(|&c| c == '#').count();
    (1..=6).contains(&hashes) && (text.len() == hashes || text[hashes..].starts_with(' '))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(src: &str) -> String {
        format(src, &Options::default()).expect("should format")
    }

    #[test]
    fn trailing_spaces_go_but_a_hard_break_stays() {
        // Two spaces before a line that continues the paragraph make a hard break.
        assert_eq!(fmt("one   \ntwo  \nthree\n"), "one  \ntwo  \nthree\n");
        // Spaces at the end of a paragraph are not a break.
        assert_eq!(fmt("end   \n\nnext\n"), "end\n\nnext\n");
    }

    #[test]
    fn blank_lines_collapse_and_headings_get_space() {
        assert_eq!(fmt("# T\ntext\n\n\n\n## U\nend\n"), "# T\n\ntext\n\n## U\n\nend\n");
    }

    #[test]
    fn fenced_code_is_copied_exactly() {
        let src = "```\n  a   \n\n\n  b\n```\n";
        assert_eq!(fmt(src), src);
    }

    #[test]
    fn leading_tabs_in_list_items_use_the_indent_unit() {
        let opts = Options::default();
        assert_eq!(
            format("- a\n\t- b\n", &opts).unwrap(),
            "- a\n  - b\n"
        );
    }

    #[test]
    fn formatting_is_stable() {
        let once = fmt("# A\n\n\ntext  \nmore\n```\nx\n```\n");
        assert_eq!(fmt(&once), once);
    }
}
