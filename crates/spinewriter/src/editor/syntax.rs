//! Syntax colours for the source editor. The whole text is tokenised in one pass, so a
//! tag, comment or string that runs over several lines keeps its colour on every line.
//!
//! The result is a list of marks: `(byte offset, token)`. A token holds from its offset
//! up to the next mark. Text that has no mark is ordinary text.

/// The kind of source a file holds, which decides how it is coloured and commented.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Syntax {
    /// XHTML and HTML chapters: markup, and a typed `>` closes its tag.
    Xhtml,
    /// Other XML: OPF, NCX, SMIL and the like. Markup, without tag closing.
    Markup,
    Css,
    Yaml,
    /// Rhai scripts.
    Rhai,
    /// Markdown text.
    Markdown,
    /// Log output, as the Output and Problems panels show it: `error:` and `warning:` lines
    /// are coloured.
    Log,
    #[default]
    Plain,
}

impl Syntax {
    /// The syntax for a file, from its name.
    pub fn from_path(path: &str) -> Syntax {
        let lower = path.to_ascii_lowercase();
        let ext = lower.rsplit('.').next().unwrap_or("");
        match ext {
            "xhtml" | "html" | "htm" => Syntax::Xhtml,
            "xml" | "opf" | "ncx" | "smil" => Syntax::Markup,
            "css" => Syntax::Css,
            "yaml" | "yml" => Syntax::Yaml,
            "rhai" => Syntax::Rhai,
            "md" | "markdown" => Syntax::Markdown,
            _ => Syntax::Plain,
        }
    }

    /// Whether this is markup (XML or HTML).
    pub fn is_markup(self) -> bool {
        matches!(self, Syntax::Xhtml | Syntax::Markup)
    }

    /// Whether a typed `>` after an opening tag adds its closing tag.
    pub fn closes_tags(self) -> bool {
        self == Syntax::Xhtml
    }

    /// The comment marks for a line: `(open, close)`. The close is empty for line comments,
    /// which run to the end of the line.
    pub fn comment(self) -> Option<(&'static str, &'static str)> {
        match self {
            Syntax::Xhtml | Syntax::Markup => Some(("<!-- ", " -->")),
            Syntax::Css => Some(("/* ", " */")),
            Syntax::Rhai => Some(("// ", "")),
            Syntax::Yaml => Some(("# ", "")),
            Syntax::Markdown | Syntax::Log | Syntax::Plain => None,
        }
    }
}

/// What a stretch of text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Text,
    /// Tag brackets and punctuation: `<`, `>`, `/`, `=`.
    Bracket,
    TagName,
    Attr,
    Value,
    Comment,
    Entity,
    /// Declarations and processing instructions: `<!DOCTYPE ...>`, `<?xml ...?>`.
    Meta,
    Keyword,
    Number,
    Func,
    Selector,
    Property,
    Str,
    /// A log line that reports an error.
    Error,
    /// A log line that reports a warning.
    Warning,
}

/// `(byte offset, token)` pairs, in order. The first is always at offset 0.
pub type Marks = Vec<(usize, Tok)>;

/// Tokenises `text` for `syntax`.
pub fn marks(syntax: Syntax, text: &str) -> Marks {
    let mut m: Marks = vec![(0, Tok::Text)];
    match syntax {
        Syntax::Xhtml | Syntax::Markup => markup(text, &mut m),
        Syntax::Css => css(text, &mut m),
        Syntax::Yaml => yaml(text, &mut m),
        Syntax::Rhai => rhai(text, &mut m),
        Syntax::Markdown => markdown(text, &mut m),
        Syntax::Log => log(text, &mut m),
        Syntax::Plain => {}
    }
    m
}

/// Marks that the token at `at` is `tok`.
fn set(m: &mut Marks, at: usize, tok: Tok) {
    let last = m.last_mut().expect("marks start at zero");
    if last.0 == at {
        last.1 = tok;
    } else if last.1 != tok {
        m.push((at, tok));
    }
}

fn is_name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':' | b'.')
}

fn markup(text: &str, m: &mut Marks) {
    let b = text.as_bytes();
    let len = b.len();
    let mut i = 0;
    while i < len {
        if b[i] == b'<' {
            if text[i..].starts_with("<!--") {
                set(m, i, Tok::Comment);
                let end = text[i + 4..].find("-->").map_or(len, |p| i + 4 + p + 3);
                set(m, end, Tok::Text);
                i = end;
                continue;
            }
            if text[i..].starts_with("<?") || text[i..].starts_with("<!") {
                set(m, i, Tok::Meta);
                let end = text[i..].find('>').map_or(len, |p| i + p + 1);
                set(m, end, Tok::Text);
                i = end;
                continue;
            }
            // A start or end tag.
            set(m, i, Tok::Bracket);
            i += 1;
            if i < len && b[i] == b'/' {
                i += 1;
            }
            let name = i;
            while i < len && is_name(b[i]) {
                i += 1;
            }
            if i > name {
                set(m, name, Tok::TagName);
            }
            set(m, i, Tok::Text);
            // Attributes, until the end of the tag.
            while i < len && b[i] != b'>' {
                match b[i] {
                    b'=' => {
                        set(m, i, Tok::Bracket);
                        i += 1;
                        set(m, i, Tok::Text);
                    }
                    b'"' | b'\'' => {
                        let quote = b[i];
                        set(m, i, Tok::Value);
                        let close = b[i + 1..].iter().position(|&c| c == quote).map_or(len, |p| i + 1 + p + 1);
                        set(m, close, Tok::Text);
                        i = close;
                    }
                    c if c.is_ascii_alphabetic() => {
                        let start = i;
                        while i < len && is_name(b[i]) {
                            i += 1;
                        }
                        set(m, start, Tok::Attr);
                        set(m, i, Tok::Text);
                    }
                    _ => i += 1,
                }
            }
            if i < len {
                // The `>` (or `/>`) ends the tag.
                let close = if i > 0 && b[i - 1] == b'/' { i - 1 } else { i };
                set(m, close, Tok::Bracket);
                set(m, i + 1, Tok::Text);
                i += 1;
            }
            continue;
        }
        if b[i] == b'&' {
            // An entity is `&name;` or `&#123;`, with the name a short run of letters and digits.
            let rest = &b[i + 1..];
            let stop = rest.iter().take(12).position(|&c| c == b';' || !(c.is_ascii_alphanumeric() || c == b'#'));
            if let Some(p) = stop {
                if p > 0 && rest[p] == b';' {
                    set(m, i, Tok::Entity);
                    let end = i + 1 + p + 1;
                    set(m, end, Tok::Text);
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
}

fn css(text: &str, m: &mut Marks) {
    let b = text.as_bytes();
    let len = b.len();
    let mut i = 0;
    let mut depth = 0usize;
    while i < len {
        let c = b[i];
        if b[i..].starts_with(b"/*") {
            set(m, i, Tok::Comment);
            let end = text[i + 2..].find("*/").map_or(len, |p| i + 2 + p + 2);
            set(m, end, Tok::Text);
            i = end;
            continue;
        }
        match c {
            b'"' | b'\'' => {
                set(m, i, Tok::Str);
                let mut j = i + 1;
                while j < len && b[j] != c && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = (j + 1).min(len);
                set(m, end, Tok::Text);
                i = end;
            }
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'@' => {
                set(m, i, Tok::Keyword);
                i += 1;
                while i < len && is_name(b[i]) {
                    i += 1;
                }
                set(m, i, Tok::Text);
            }
            c if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) => {
                set(m, i, Tok::Number);
                while i < len && (b[i].is_ascii_alphanumeric() || b[i] == b'.' || b[i] == b'%') {
                    i += 1;
                }
                set(m, i, Tok::Text);
            }
            c if c.is_ascii_alphabetic() || c == b'-' || c == b'#' || c == b'.' => {
                let start = i;
                i += 1;
                while i < len && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b'_' | b'#')) {
                    i += 1;
                }
                let mut after = i;
                while after < len && b[after] == b' ' {
                    after += 1;
                }
                let tok = if depth == 0 {
                    Tok::Selector
                } else if after < len && b[after] == b':' {
                    Tok::Property
                } else {
                    Tok::Text
                };
                set(m, start, tok);
                set(m, i, Tok::Text);
            }
            _ => i += 1,
        }
    }
}

fn yaml(text: &str, m: &mut Marks) {
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let b = line.as_bytes();
        let body = line.trim_end_matches(['\n', '\r']);
        let mut i = 0;
        while i < body.len() && b[i] == b' ' {
            i += 1;
        }
        // A bullet in front of a key.
        if body[i..].starts_with("- ") {
            i += 2;
        }
        // A key: a word that ends at a colon followed by a space or the end.
        if let Some(colon) = body[i..].find(':') {
            let key = &body[i..i + colon];
            let after = i + colon + 1;
            if !key.is_empty() && !key.starts_with('#') && !key.contains(' ') && (after == body.len() || b[after] == b' ') {
                set(m, line_start + i, Tok::Property);
                set(m, line_start + i + colon, Tok::Text);
            }
        }
        // Strings, comments and numbers in the rest of the line.
        let mut j = 0;
        while j < body.len() {
            let c = b[j];
            if c == b'#' && (j == 0 || b[j - 1] == b' ') {
                set(m, line_start + j, Tok::Comment);
                set(m, line_start + body.len(), Tok::Text);
                break;
            }
            if c == b'"' || c == b'\'' {
                set(m, line_start + j, Tok::Str);
                let end = body[j + 1..].find(c as char).map_or(body.len(), |p| j + 1 + p + 1);
                set(m, line_start + end, Tok::Text);
                j = end;
                continue;
            }
            if c.is_ascii_digit() && (j == 0 || b[j - 1] == b' ' || b[j - 1] == b':') {
                let start = j;
                while j < body.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
                    j += 1;
                }
                if j == body.len() || b[j] == b' ' {
                    set(m, line_start + start, Tok::Number);
                    set(m, line_start + j, Tok::Text);
                }
                continue;
            }
            j += 1;
        }
        line_start += line.len();
    }
}

const RHAI_KEYWORDS: &[&str] = &[
    "let", "const", "if", "else", "while", "loop", "for", "in", "fn", "return", "break", "continue",
    "import", "export", "as", "true", "false", "this", "throw", "try", "catch", "switch", "do",
    "until", "private", "global",
];

fn rhai(text: &str, m: &mut Marks) {
    let b = text.as_bytes();
    let len = b.len();
    let mut i = 0;
    while i < len {
        let c = b[i];
        if b[i..].starts_with(b"//") {
            set(m, i, Tok::Comment);
            let end = text[i..].find('\n').map_or(len, |p| i + p);
            set(m, end, Tok::Text);
            i = end;
            continue;
        }
        if b[i..].starts_with(b"/*") {
            set(m, i, Tok::Comment);
            let end = text[i + 2..].find("*/").map_or(len, |p| i + 2 + p + 2);
            set(m, end, Tok::Text);
            i = end;
            continue;
        }
        if c == b'"' || c == b'`' {
            set(m, i, Tok::Str);
            let mut j = i + 1;
            while j < len && b[j] != c {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(len);
            set(m, end, Tok::Text);
            i = end;
            continue;
        }
        if c.is_ascii_digit() {
            set(m, i, Tok::Number);
            while i < len && (b[i].is_ascii_alphanumeric() || b[i] == b'.' || b[i] == b'_') {
                i += 1;
            }
            set(m, i, Tok::Text);
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < len && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            let mut after = i;
            while after < len && b[after] == b' ' {
                after += 1;
            }
            let tok = if RHAI_KEYWORDS.contains(&word) {
                Tok::Keyword
            } else if after < len && b[after] == b'(' {
                Tok::Func
            } else {
                Tok::Text
            };
            if tok != Tok::Text {
                set(m, start, tok);
                set(m, i, Tok::Text);
            }
            continue;
        }
        i += 1;
    }
}

/// Log text: a line that starts `error:` or `warning:` is coloured to the end of the line.
fn log(text: &str, m: &mut Marks) {
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let tok = if body.starts_with("error:") {
            Some(Tok::Error)
        } else if body.starts_with("warning:") {
            Some(Tok::Warning)
        } else {
            None
        };
        if let Some(tok) = tok {
            set(m, line_start, tok);
            set(m, line_start + body.len(), Tok::Text);
        }
        line_start += line.len();
    }
}

/// Markdown: headings, fenced code (which runs over lines), code spans, emphasis markers
/// and links. Other text is left as it is.
fn markdown(text: &str, m: &mut Marks) {
    let mut fence: Option<u8> = None;
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let trimmed = body.trim_start_matches(' ');
        let indent = body.len() - trimmed.len();
        let fence_char = match trimmed.as_bytes().first() {
            Some(&c @ (b'`' | b'~')) if trimmed.bytes().take_while(|&x| x == c).count() >= 3 => Some(c),
            _ => None,
        };
        let whole_line = |m: &mut Marks, tok: Tok| {
            set(m, line_start, tok);
            set(m, line_start + body.len(), Tok::Text);
        };
        match (fence, fence_char) {
            // Inside a fence: every line is code, and the closing fence is too.
            (Some(open), _) => {
                whole_line(m, Tok::Str);
                if fence_char == Some(open) && indent <= 3 {
                    fence = None;
                }
            }
            // An opening fence.
            (None, Some(c)) if indent <= 3 => {
                fence = Some(c);
                whole_line(m, Tok::Str);
            }
            _ => {
                let hashes = trimmed.bytes().take_while(|&c| c == b'#').count();
                let heading = (1..=6).contains(&hashes)
                    && (trimmed.len() == hashes || trimmed.as_bytes()[hashes] == b' ');
                if heading && indent <= 3 {
                    whole_line(m, Tok::Selector);
                } else {
                    md_inline(body, line_start, m);
                }
            }
        }
        line_start += line.len();
    }
}

/// The inline parts of one Markdown line: code spans, links and emphasis markers.
fn md_inline(body: &str, base: usize, m: &mut Marks) {
    let b = body.as_bytes();
    let n = b.len();
    let run_at = |from: usize, c: u8| b[from..].iter().take_while(|&&x| x == c).count();
    let mut i = 0;
    while i < n {
        match b[i] {
            b'`' => {
                let run = run_at(i, b'`');
                // A code span closes at the next run of backticks of the same length.
                let mut j = i + run;
                let mut close = None;
                while j < n {
                    if b[j] == b'`' {
                        let k = run_at(j, b'`');
                        if k == run {
                            close = Some(j + k);
                            break;
                        }
                        j += k;
                    } else {
                        j += 1;
                    }
                }
                match close {
                    Some(end) => {
                        set(m, base + i, Tok::Str);
                        set(m, base + end, Tok::Text);
                        i = end;
                    }
                    None => i += run,
                }
            }
            b'[' => {
                // A link: [text](target)
                // The first `]` must be followed by `(`, so `[a] and [b](c)` marks only `[b](c)`.
                let link_end = body[i..]
                    .find(']')
                    .map(|p| i + p)
                    .filter(|&close| b.get(close + 1) == Some(&b'('))
                    .and_then(|close| body[close + 2..].find(')').map(|p| close + 2 + p + 1));
                match link_end {
                    Some(end) => {
                        set(m, base + i, Tok::Func);
                        set(m, base + end, Tok::Text);
                        i = end;
                    }
                    _ => i += 1,
                }
            }
            c @ (b'*' | b'_') => {
                let run = run_at(i, c);
                let next = b.get(i + run).copied();
                let prev = if i == 0 { None } else { Some(b[i - 1]) };
                // `_` only marks emphasis at a word edge, so snake_case stays plain.
                let opens = next.is_some_and(|x| !x.is_ascii_whitespace())
                    && (c == b'*' || prev.is_none_or(|x| !x.is_ascii_alphanumeric()));
                let closes = prev.is_some_and(|x| !x.is_ascii_whitespace())
                    && (c == b'*' || next.is_none_or(|x| !x.is_ascii_alphanumeric()));
                if run <= 3 && (opens || closes) {
                    set(m, base + i, Tok::Keyword);
                    set(m, base + i + run, Tok::Text);
                }
                i += run;
            }
            _ => i += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The token at byte `pos`, looked up in the marks.
    fn tok_at(m: &Marks, pos: usize) -> Tok {
        m.iter().rev().find(|(at, _)| *at <= pos).map(|(_, t)| *t).unwrap_or(Tok::Text)
    }

    #[test]
    fn a_tag_is_coloured_by_its_parts() {
        let text = r#"<p class="a b">x</p>"#;
        let m = marks(Syntax::Xhtml, text);
        assert_eq!(tok_at(&m, 0), Tok::Bracket, "<");
        assert_eq!(tok_at(&m, 1), Tok::TagName, "p");
        assert_eq!(tok_at(&m, 3), Tok::Attr, "class");
        assert_eq!(tok_at(&m, 9), Tok::Value, "the quoted value");
        assert_eq!(tok_at(&m, 15), Tok::Text, "the text between the tags");
        assert_eq!(tok_at(&m, 16), Tok::Bracket, "<");
        assert_eq!(tok_at(&m, 17), Tok::Bracket, "/");
        assert_eq!(tok_at(&m, 18), Tok::TagName, "the closing name");
    }

    #[test]
    fn a_tag_and_a_comment_that_run_over_lines_keep_their_colour() {
        let text = "<div\n  class=\"long\nvalue\">\n<!-- a\ncomment -->\nplain";
        let m = marks(Syntax::Xhtml, text);
        let second_line = text.find("value").unwrap();
        assert_eq!(tok_at(&m, second_line), Tok::Value, "a value across a line break");
        let comment = text.find("comment").unwrap();
        assert_eq!(tok_at(&m, comment), Tok::Comment);
        assert_eq!(tok_at(&m, text.find("plain").unwrap()), Tok::Text);
    }

    #[test]
    fn entities_and_declarations() {
        let text = "<!DOCTYPE html>\n<p>a &amp; b &#169; c &</p>";
        let m = marks(Syntax::Xhtml, text);
        assert_eq!(tok_at(&m, 2), Tok::Meta);
        assert_eq!(tok_at(&m, text.find("&amp;").unwrap()), Tok::Entity);
        assert_eq!(tok_at(&m, text.find("&#169;").unwrap()), Tok::Entity);
        assert_eq!(tok_at(&m, text.find("&</p>").unwrap()), Tok::Text, "a bare ampersand is text");
    }

    #[test]
    fn css_selectors_properties_numbers_and_comments() {
        let text = "/* top */\n.note p { margin: 1.5em; color: #fff; }\n@media x {}";
        let m = marks(Syntax::Css, text);
        assert_eq!(tok_at(&m, 0), Tok::Comment);
        assert_eq!(tok_at(&m, text.find(".note").unwrap()), Tok::Selector);
        assert_eq!(tok_at(&m, text.find("margin").unwrap()), Tok::Property);
        assert_eq!(tok_at(&m, text.find("1.5em").unwrap()), Tok::Number);
        assert_eq!(tok_at(&m, text.find("@media").unwrap()), Tok::Keyword);
    }

    #[test]
    fn yaml_keys_strings_comments_and_numbers() {
        let text = "name: \"Book\"  # title\ncount: 3\n- item\n";
        let m = marks(Syntax::Yaml, text);
        assert_eq!(tok_at(&m, 0), Tok::Property);
        assert_eq!(tok_at(&m, text.find("\"Book\"").unwrap()), Tok::Str);
        assert_eq!(tok_at(&m, text.find("# title").unwrap()), Tok::Comment);
        assert_eq!(tok_at(&m, text.find("3").unwrap()), Tok::Number);
    }

    #[test]
    fn rhai_keywords_strings_comments_calls_and_numbers() {
        let text = "// hi\nlet x = \"a\\\"b\" + 42;\nprint(x); /* a\nb */";
        let m = marks(Syntax::Rhai, text);
        assert_eq!(tok_at(&m, 0), Tok::Comment);
        assert_eq!(tok_at(&m, text.find("let").unwrap()), Tok::Keyword);
        assert_eq!(tok_at(&m, text.find("\"a").unwrap()), Tok::Str);
        assert_eq!(tok_at(&m, text.find("42").unwrap()), Tok::Number);
        assert_eq!(tok_at(&m, text.find("print").unwrap()), Tok::Func);
        assert_eq!(tok_at(&m, text.find("\nb").unwrap() + 1), Tok::Comment, "a block comment over lines");
    }

    #[test]
    fn plain_text_has_no_marks_and_syntax_comes_from_the_path() {
        assert_eq!(marks(Syntax::Plain, "<p>"), vec![(0, Tok::Text)]);
        assert_eq!(Syntax::from_path("OEBPS/ch1.XHTML"), Syntax::Xhtml);
        assert_eq!(Syntax::from_path("content.opf"), Syntax::Markup);
        assert_eq!(Syntax::from_path("style.css"), Syntax::Css);
        assert_eq!(Syntax::from_path("tidy/main.rhai"), Syntax::Rhai);
        assert_eq!(Syntax::from_path("notes.md"), Syntax::Markdown);
        assert_eq!(Syntax::from_path("notes.txt"), Syntax::Plain);
        assert!(Syntax::Xhtml.closes_tags());
        assert!(!Syntax::Markup.closes_tags());
    }
}

#[cfg(test)]
mod markdown_tests {
    use super::*;

    #[test]
    fn headings_are_selectors() {
        assert_eq!(marks(Syntax::Markdown, "# Title\nbody"), vec![(0, Tok::Selector), (7, Tok::Text)]);
        // A hash without a space is not a heading.
        assert_eq!(marks(Syntax::Markdown, "#tag"), vec![(0, Tok::Text)]);
    }

    #[test]
    fn fenced_code_runs_over_lines() {
        let text = "```\nx = 1\n```\nafter";
        assert_eq!(
            marks(Syntax::Markdown, text),
            vec![(0, Tok::Str), (3, Tok::Text), (4, Tok::Str), (9, Tok::Text), (10, Tok::Str), (13, Tok::Text)]
        );
    }

    #[test]
    fn code_spans_and_emphasis_markers() {
        assert_eq!(
            marks(Syntax::Markdown, "a `b` *c*"),
            vec![
                (0, Tok::Text),
                (2, Tok::Str),
                (5, Tok::Text),
                (6, Tok::Keyword),
                (7, Tok::Text),
                (8, Tok::Keyword),
                (9, Tok::Text),
            ]
        );
    }

    #[test]
    fn links_are_marked_only_where_they_are() {
        assert_eq!(marks(Syntax::Markdown, "[go](u) x"), vec![(0, Tok::Func), (7, Tok::Text)]);
        // The first `]` is not followed by `(`, so the first bracket pair is plain.
        assert_eq!(
            marks(Syntax::Markdown, "[a] and [b](c)"),
            vec![(0, Tok::Text), (8, Tok::Func), (14, Tok::Text)]
        );
    }

    #[test]
    fn snake_case_is_not_emphasis() {
        assert_eq!(marks(Syntax::Markdown, "a_b_c"), vec![(0, Tok::Text)]);
    }
}

#[cfg(test)]
mod log_tests {
    use super::*;

    #[test]
    fn error_and_warning_lines_are_marked() {
        assert_eq!(
            marks(Syntax::Log, "error: bad\nok\nwarning: hm"),
            vec![(0, Tok::Error), (10, Tok::Text), (14, Tok::Warning), (25, Tok::Text)]
        );
        assert_eq!(marks(Syntax::Log, "plain line"), vec![(0, Tok::Text)]);
    }
}
