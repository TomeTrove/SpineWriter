//! The CSS formatter: one declaration per line, each rule's body indented one
//! level, and one blank line kept where the source had one.
//!
//! Strings, `url(...)` and comments are copied as they are. Text that does not
//! parse (unbalanced braces, an unclosed string or comment) makes the formatter
//! give up.

use crate::Options;

pub(crate) fn format(src: &str, opts: &Options) -> Option<String> {
    let unit = opts.indent.unit();
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut depth = 0usize;
    // The statement being read, with runs of spaces made single.
    let mut acc = String::new();
    // Line breaks since the last statement boundary.
    let mut newlines = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            if c == '\n' {
                newlines += 1;
            }
            if !acc.is_empty() && !acc.ends_with(' ') {
                acc.push(' ');
            }
            i += 1;
            continue;
        }
        match c {
            '/' if chars.get(i + 1) == Some(&'*') => {
                let close = (i + 2..chars.len().saturating_sub(1))
                    .find(|&k| chars[k] == '*' && chars[k + 1] == '/')?;
                let comment: String = chars[i..close + 2].iter().collect();
                i = close + 2;
                if acc.trim().is_empty() {
                    acc.clear();
                    start(&mut out, &mut newlines);
                    out.push(format!("{}{}", unit.repeat(depth), comment));
                } else {
                    acc.push_str(&comment);
                }
            }
            '{' => {
                let header = acc.trim().to_string();
                if header.is_empty() {
                    return None;
                }
                out.push(format!("{}{} {{", unit.repeat(depth), header));
                depth += 1;
                acc.clear();
                newlines = 0;
                i += 1;
            }
            '}' => {
                flush(&mut acc, depth, &unit, &mut out);
                newlines = 0;
                depth = depth.checked_sub(1)?;
                out.push(format!("{}}}", unit.repeat(depth)));
                i += 1;
            }
            ';' => {
                flush(&mut acc, depth, &unit, &mut out);
                newlines = 0;
                i += 1;
            }
            _ => {
                if acc.trim().is_empty() {
                    acc.clear();
                    start(&mut out, &mut newlines);
                }
                if c == '"' || c == '\'' {
                    let (text, end) = copy_quoted(&chars, i)?;
                    acc.push_str(&text);
                    i = end;
                } else if c == '(' {
                    let (text, end) = copy_parens(&chars, i)?;
                    acc.push_str(&text);
                    i = end;
                } else {
                    acc.push(c);
                    i += 1;
                }
            }
        }
    }
    if depth != 0 || !acc.trim().is_empty() {
        return None;
    }
    if out.is_empty() {
        return Some(String::new());
    }
    let mut text = out.join("\n");
    text.push('\n');
    Some(text)
}

/// A statement begins: a blank line goes before it if the source had one.
fn start(out: &mut Vec<String>, newlines: &mut usize) {
    if *newlines >= 2 && out.last().is_some_and(|l| !l.is_empty()) {
        out.push(String::new());
    }
    *newlines = 0;
}

/// Writes the declaration that `acc` holds, if any.
fn flush(acc: &mut String, depth: usize, unit: &str, out: &mut Vec<String>) {
    let text = acc.trim().to_string();
    acc.clear();
    if !text.is_empty() {
        out.push(format!("{}{}", unit.repeat(depth), declaration(&text)));
    }
}

/// `property: value;`. A text with no property (an at-rule such as `@import`)
/// keeps its own spacing.
fn declaration(text: &str) -> String {
    if !text.starts_with('@') {
        for (k, c) in text.char_indices() {
            match c {
                ':' => {
                    let prop = text[..k].trim_end();
                    let value = text[k + 1..].trim();
                    return format!("{prop}: {value};");
                }
                '(' | '"' | '\'' => break,
                _ => {}
            }
        }
    }
    format!("{text};")
}

/// A quoted string from `start` (the opening quote), and the index after it.
fn copy_quoted(chars: &[char], start: usize) -> Option<(String, usize)> {
    let quote = chars[start];
    let mut k = start + 1;
    while k < chars.len() {
        if chars[k] == '\\' {
            k += 2;
            continue;
        }
        if chars[k] == quote {
            return Some((chars[start..=k].iter().collect(), k + 1));
        }
        k += 1;
    }
    None
}

/// A parenthesised group from `start` (the `(`), and the index after it.
fn copy_parens(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut level = 0usize;
    let mut k = start;
    while k < chars.len() {
        let c = chars[k];
        if c == '"' || c == '\'' {
            let (text, end) = copy_quoted(chars, k)?;
            out.push_str(&text);
            k = end;
            continue;
        }
        out.push(c);
        if c == '(' {
            level += 1;
        } else if c == ')' {
            level -= 1;
            if level == 0 {
                return Some((out, k + 1));
            }
        }
        k += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(src: &str) -> String {
        format(src, &Options::default()).expect("should format")
    }

    #[test]
    fn rules_and_declarations_are_laid_out() {
        assert_eq!(
            fmt("a{color:red;margin:0   auto}"),
            "a {\n  color: red;\n  margin: 0 auto;\n}\n"
        );
    }

    #[test]
    fn one_blank_line_between_rules_is_kept() {
        assert_eq!(fmt("a{}\n\n\n\nb{}"), "a {\n}\n\nb {\n}\n");
        assert_eq!(fmt("a{}\nb{}"), "a {\n}\nb {\n}\n");
    }

    #[test]
    fn strings_and_urls_are_copied_exactly() {
        assert_eq!(fmt("a{content:\"x;y\"}"), "a {\n  content: \"x;y\";\n}\n");
        assert_eq!(
            fmt("a{background:url(a;b.png)}"),
            "a {\n  background: url(a;b.png);\n}\n"
        );
    }

    #[test]
    fn comments_stay_on_their_own_line() {
        assert_eq!(fmt("/* hi */\na{b:c}"), "/* hi */\na {\n  b: c;\n}\n");
    }

    #[test]
    fn at_rules_nest_their_rules() {
        assert_eq!(
            fmt("@media print{a{b:c}}"),
            "@media print {\n  a {\n    b: c;\n  }\n}\n"
        );
        assert_eq!(fmt("@import url(x.css);"), "@import url(x.css);\n");
    }

    #[test]
    fn broken_css_is_refused() {
        assert!(format("a{b:c", &Options::default()).is_none());
        assert!(format("a{b:\"c}", &Options::default()).is_none());
        assert!(format("}", &Options::default()).is_none());
    }

    #[test]
    fn formatting_is_stable() {
        let once = fmt("a,b{color:red}\n/* x */\n@media print{p{margin:0}}");
        assert_eq!(fmt(&once), once);
    }
}
