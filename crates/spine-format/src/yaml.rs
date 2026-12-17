//! The YAML formatter (conservative). Nesting is re-indented to the chosen size,
//! trailing spaces go, and runs of blank lines collapse to one. The lines of a
//! block scalar (`|` or `>`) keep their text and their spacing relative to each
//! other. Text with tabs in its indentation is refused, because YAML forbids them.

use crate::{Indent, Options};

struct Scalar {
    /// The source indentation of the line that opened the block scalar.
    key_src: usize,
    /// The new indentation of the scalar's lines.
    child: usize,
    /// The source indentation of the first scalar line.
    base: Option<usize>,
}

pub(crate) fn format(src: &str, opts: &Options) -> Option<String> {
    // YAML indentation is spaces only. A tab style falls back to two spaces.
    let unit = match opts.indent {
        Indent::Spaces(n) => n as usize,
        Indent::Tab => 2,
    };
    if src.lines().any(|l| l.trim_start_matches(' ').starts_with('\t')) {
        return None;
    }

    // Each output line, and whether it is part of a block scalar.
    let mut out: Vec<(String, bool)> = Vec::new();
    // (source indentation, new indentation of the children) for open lines.
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut scalar: Option<Scalar> = None;

    for raw in src.split('\n') {
        let content = raw.trim();
        let s = raw.len() - raw.trim_start_matches(' ').len();

        if let Some(sc) = scalar.as_mut() {
            if content.is_empty() {
                out.push((String::new(), true));
                continue;
            }
            if s > sc.key_src {
                let base = *sc.base.get_or_insert(s);
                if s < base {
                    return None;
                }
                out.push((format!("{}{}", " ".repeat(sc.child), &raw[base..]), true));
                continue;
            }
            scalar = None;
        }

        if content.is_empty() {
            out.push((String::new(), false));
            continue;
        }
        if s == 0 && (raw.starts_with("---") || raw.starts_with("...")) {
            stack.clear();
            out.push((raw.trim_end().to_string(), false));
            continue;
        }

        // Lines at or below this one's indentation close the open levels.
        while stack.last().is_some_and(|&(src_ind, _)| src_ind >= s) {
            stack.pop();
        }
        let n = stack.last().map_or(0, |&(_, child)| child);
        let is_item = content == "-" || content.starts_with("- ");
        let text = raw[s..].trim_end();
        out.push((format!("{}{}", " ".repeat(n), text), false));

        let child = n + if is_item { 2 } else { unit };
        stack.push((s, child));
        if opens_block_scalar(content) {
            scalar = Some(Scalar {
                key_src: s,
                child,
                base: None,
            });
        }
    }

    // Tidy: no leading or trailing blank lines, one blank at most, no trailing
    // spaces outside block scalars.
    let mut res: Vec<String> = Vec::new();
    for (text, in_scalar) in out {
        if text.is_empty() && !in_scalar {
            if res.last().is_some_and(|l| !l.is_empty()) {
                res.push(String::new());
            }
            continue;
        }
        res.push(if in_scalar { text } else { text.trim_end().to_string() });
    }
    while res.last().is_some_and(|l| l.is_empty()) {
        res.pop();
    }
    if res.is_empty() {
        return Some(String::new());
    }
    let mut text = res.join("\n");
    text.push('\n');
    Some(text)
}

/// Whether a line's value is a block scalar header: `key: |`, `- >-`, and so on.
fn opens_block_scalar(content: &str) -> bool {
    let last = content.rsplit(' ').next().unwrap_or("");
    let mut chars = last.chars();
    match chars.next() {
        Some('|') | Some('>') => chars.all(|c| "+-0123456789".contains(c)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(src: &str) -> String {
        format(src, &Options::default()).expect("should format")
    }

    #[test]
    fn nesting_is_reindented_to_the_chosen_size() {
        assert_eq!(fmt("a:\n    b:\n        c: 1\n"), "a:\n  b:\n    c: 1\n");
    }

    #[test]
    fn list_items_keep_their_keys_aligned() {
        let src = "items:\n- a: 1\n  b: 2\n- a: 3\n";
        assert_eq!(fmt(src), "items:\n- a: 1\n  b: 2\n- a: 3\n");
    }

    #[test]
    fn block_scalars_keep_their_text() {
        let src = "text: |\n      line one\n        indented\n\n      line two\nnext: 1\n";
        assert_eq!(
            fmt(src),
            "text: |\n  line one\n    indented\n\n  line two\nnext: 1\n"
        );
    }

    #[test]
    fn trailing_spaces_and_extra_blank_lines_go() {
        assert_eq!(fmt("\n\na: 1  \n\n\n\nb: 2\n\n"), "a: 1\n\nb: 2\n");
    }

    #[test]
    fn tabs_in_indentation_are_refused() {
        assert!(format("a:\n\tb: 1\n", &Options::default()).is_none());
    }

    #[test]
    fn formatting_is_stable() {
        let once = fmt("a:\n    - x\n    - y: 1\n      z: 2\nb: >\n    text\n");
        assert_eq!(fmt(&once), once);
    }
}
