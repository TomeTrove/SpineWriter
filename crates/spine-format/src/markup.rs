//! The markup formatter: XHTML and HTML, and plain XML (the OPF and NCX files too).
//!
//! The file is read into a small tree and printed again:
//! - the children of a block element go one per line, one level deeper;
//! - a run of text and inline elements is laid out as words on lines. The
//!   spaces between words are the only whitespace that changes;
//! - `pre`, `script`, `style` and `textarea`, declarations and CDATA are kept
//!   exactly as written.
//!
//! If the words of the output differ from the words of the input, the formatter
//! gives up and the text stays as it was.

use crate::{Inline, Options};

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr",
];

const INLINE: &[&str] = &[
    "a", "abbr", "acronym", "b", "big", "bdi", "bdo", "br", "cite", "code", "data", "del", "dfn", "em", "font", "i",
    "img", "input", "ins", "kbd", "label", "mark", "q", "s", "samp", "small", "span", "strike", "strong", "sub",
    "sup", "time", "tt", "u", "var", "wbr",
];

/// Elements whose text is kept exactly.
const RAW_TEXT: &[&str] = &["pre", "script", "style", "textarea"];

fn has(list: &[&str], name: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(name))
}

enum Node {
    Element {
        name: String,
        attrs: String,
        self_close: bool,
        children: Vec<Node>,
    },
    /// Text as written. Entities stay as they are.
    Text(String),
    /// A comment as written. It flows with the text around it.
    Comment(String),
    /// A declaration, CDATA or raw-text element, kept exactly. Always its own line.
    Raw(String),
}

struct Frame {
    name: String,
    attrs: String,
    children: Vec<Node>,
}

enum Markup {
    Leaf(Node),
    Open(Frame),
    Close(String),
}

/// Formats markup. `html` is true for XHTML and HTML; for plain XML the inline,
/// void and raw-text rules are off and wrapping does not apply.
pub(crate) fn format(src: &str, html: bool, opts: &Options) -> Option<String> {
    let nodes = parse(src, html)?;
    let opts = if html { *opts } else { Options { wrap: None, ..*opts } };
    let printer = Printer { opts, html };
    let mut lines = Vec::new();
    for seg in printer.segments(&nodes) {
        match seg {
            Seg::Block(node, blank) => {
                if blank {
                    lines.push(String::new());
                }
                printer.block_lines(node, 0, &mut lines);
            }
            Seg::Run(run, blank) => {
                if blank {
                    lines.push(String::new());
                }
                lines.extend(printer.flow(&run, printer.avail(0, 0)));
            }
        }
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    if strip_ws(&out) != strip_ws(src) {
        return None;
    }
    Some(out)
}

fn strip_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_whitespace())
}

fn push_node(root: &mut Vec<Node>, stack: &mut [Frame], node: Node) {
    match stack.last_mut() {
        Some(frame) => frame.children.push(node),
        None => root.push(node),
    }
}

/// Reads the file into a tree. `None` when the markup is not well formed enough
/// to print safely.
fn parse(src: &str, html: bool) -> Option<Vec<Node>> {
    let mut root = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();
    let bytes = src.as_bytes();
    let mut text_start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let starts_markup = match bytes.get(i + 1) {
            Some(b) => matches!(b, b'!' | b'?' | b'/') || b.is_ascii_alphabetic(),
            None => false,
        };
        if !starts_markup {
            i += 1;
            continue;
        }
        if text_start < i {
            push_node(&mut root, &mut stack, Node::Text(src[text_start..i].to_string()));
        }
        let (markup, end) = markup_at(src, i, html)?;
        match markup {
            Markup::Leaf(node) => push_node(&mut root, &mut stack, node),
            Markup::Open(frame) => stack.push(frame),
            Markup::Close(name) => {
                let frame = stack.pop()?;
                if frame.name != name {
                    return None;
                }
                let node = Node::Element {
                    name: frame.name,
                    attrs: frame.attrs,
                    self_close: false,
                    children: frame.children,
                };
                push_node(&mut root, &mut stack, node);
            }
        }
        i = end;
        text_start = end;
    }
    if text_start < src.len() {
        push_node(&mut root, &mut stack, Node::Text(src[text_start..].to_string()));
    }
    if !stack.is_empty() {
        return None;
    }
    Some(root)
}

/// The markup that starts at byte `i` (a `<`), and the byte after it.
fn markup_at(src: &str, i: usize, html: bool) -> Option<(Markup, usize)> {
    let rest = &src[i..];
    if rest.starts_with("<!--") {
        let end = i + 4 + rest[4..].find("-->")? + 3;
        return Some((Markup::Leaf(Node::Comment(src[i..end].to_string())), end));
    }
    if rest.starts_with("<![CDATA[") {
        let end = i + rest.find("]]>")? + 3;
        return Some((Markup::Leaf(Node::Raw(src[i..end].to_string())), end));
    }
    if rest.starts_with("<!") {
        let end = i + rest.find('>')? + 1;
        return Some((Markup::Leaf(Node::Raw(src[i..end].to_string())), end));
    }
    if rest.starts_with("<?") {
        let end = i + rest.find("?>")? + 2;
        return Some((Markup::Leaf(Node::Raw(src[i..end].to_string())), end));
    }
    if rest.starts_with("</") {
        let body = &rest[2..];
        let gt = body.find('>')?;
        let name = body[..gt].trim();
        if name.is_empty() || name.contains(|c: char| c.is_ascii_whitespace()) {
            return None;
        }
        return Some((Markup::Close(name.to_string()), i + 2 + gt + 1));
    }

    // An opening tag: its name, then its attributes up to the `>` that is not
    // inside a quoted value.
    let body = &rest[1..];
    let name_len = body.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')?;
    let name = &body[..name_len];
    let after = &body[name_len..];
    let mut quote: Option<char> = None;
    let mut gt = None;
    for (k, c) in after.char_indices() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '\'' => quote = Some(c),
                '>' => {
                    gt = Some(k);
                    break;
                }
                _ => {}
            },
        }
    }
    let gt = gt?;
    let raw = &after[..gt];
    let trimmed = raw.trim_end();
    let self_close = trimmed.ends_with('/');
    let attrs = norm_attrs(if self_close { &trimmed[..trimmed.len() - 1] } else { raw });
    let end = i + 1 + name_len + gt + 1;

    if html && has(RAW_TEXT, name) && !self_close {
        // Keep everything up to the matching close tag, exactly as written.
        let lower = name.to_ascii_lowercase();
        let lower_rest = src[end..].to_ascii_lowercase();
        let needle = format!("</{lower}");
        let at = lower_rest.find(&needle)?;
        let after_name = at + needle.len();
        let close_gt = after_name + lower_rest[after_name..].find('>')?;
        if !lower_rest[after_name..close_gt].trim().is_empty() {
            return None;
        }
        let stop = end + close_gt + 1;
        return Some((Markup::Leaf(Node::Raw(src[i..stop].to_string())), stop));
    }
    if self_close || (html && has(VOID, name)) {
        let node = Node::Element {
            name: name.to_string(),
            attrs,
            self_close,
            children: Vec::new(),
        };
        return Some((Markup::Leaf(node), end));
    }
    Some((
        Markup::Open(Frame {
            name: name.to_string(),
            attrs,
            children: Vec::new(),
        }),
        end,
    ))
}

/// Attributes with the whitespace between them made single spaces. Quoted values
/// are kept exactly.
fn norm_attrs(raw: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    let mut space = false;
    for c in raw.chars() {
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        if c.is_ascii_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        if c == '"' || c == '\'' {
            quote = Some(c);
        }
        out.push(c);
    }
    out
}

fn open_tag(name: &str, attrs: &str, self_close: bool) -> String {
    let mut s = format!("<{name}");
    if !attrs.is_empty() {
        s.push(' ');
        s.push_str(attrs);
    }
    if self_close {
        s.push('/');
    }
    s.push('>');
    s
}

/// A part of a block's content: a block element on its own, or a run of text and
/// inline elements. The flag says whether a blank line came before it in the source.
enum Seg<'n> {
    Block(&'n Node, bool),
    Run(Vec<&'n Node>, bool),
}

fn flush_run<'n>(run: &mut Vec<&'n Node>, blank: bool, segs: &mut Vec<Seg<'n>>) {
    while run
        .last()
        .map_or(false, |n| matches!(n, Node::Text(t) if is_blank(t)))
    {
        run.pop();
    }
    if !run.is_empty() {
        segs.push(Seg::Run(std::mem::take(run), blank));
    }
}

/// One unit of text between two pieces of content.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Br,
    Open,
    Close,
}

struct Piece {
    text: String,
    /// Whether the source had a space before this piece.
    space: bool,
    kind: Kind,
    /// An inline element's tag, when the element goes on its own line.
    own: bool,
}

fn push_piece(pieces: &mut Vec<Piece>, pending: &mut bool, text: String, kind: Kind, own: bool) {
    let space = *pending && !pieces.is_empty();
    *pending = false;
    pieces.push(Piece {
        text,
        space,
        kind,
        own,
    });
}

/// Lays the pieces out as lines. A space in the source becomes a line break only
/// where the layout needs one, and no space is ever added between two pieces that
/// had none.
fn layout(pieces: &[Piece], width: Option<usize>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<&Piece> = None;
    for p in pieces {
        let after_br = prev.is_some_and(|q| q.kind == Kind::Br);
        let own_break = p.space && (p.own || prev.is_some_and(|q| q.own));
        if after_br || (own_break && !cur.is_empty()) {
            lines.push(std::mem::take(&mut cur));
        } else if p.space && !cur.is_empty() {
            let fits = width.map_or(true, |w| cur.chars().count() + 1 + p.text.chars().count() <= w);
            if fits {
                cur.push(' ');
            } else {
                lines.push(std::mem::take(&mut cur));
            }
        }
        cur.push_str(&p.text);
        prev = Some(p);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

struct Printer {
    opts: Options,
    html: bool,
}

impl Printer {
    fn indent(&self, depth: usize) -> String {
        self.opts.indent.unit().repeat(depth)
    }

    /// The width for content at `depth` after `reserved` columns of tags, or `None`.
    fn avail(&self, depth: usize, reserved: usize) -> Option<usize> {
        self.opts
            .wrap
            .map(|w| w.saturating_sub(depth * self.opts.indent.width() + reserved).max(1))
    }

    fn is_void(&self, name: &str) -> bool {
        self.html && has(VOID, name)
    }

    fn is_inline(&self, node: &Node) -> bool {
        match node {
            Node::Text(_) | Node::Comment(_) => true,
            Node::Element { name, .. } => self.html && has(INLINE, name),
            Node::Raw(_) => false,
        }
    }

    fn has_own_element(&self, run: &[&Node]) -> bool {
        self.opts.inline == Inline::OwnLine
            && run
                .iter()
                .any(|n| self.is_inline(n) && matches!(n, Node::Element { .. }))
    }

    /// Splits children into block parts and runs, noting blank lines in the source.
    fn segments<'n>(&self, children: &'n [Node]) -> Vec<Seg<'n>> {
        let mut segs: Vec<Seg<'n>> = Vec::new();
        let mut run: Vec<&'n Node> = Vec::new();
        let mut run_blank = false;
        let mut gap = 0usize;
        for child in children {
            if let Node::Text(t) = child {
                if is_blank(t) {
                    gap += t.matches('\n').count();
                    if !run.is_empty() {
                        run.push(child);
                    }
                    continue;
                }
            }
            let blank = gap >= 2 && (!segs.is_empty() || !run.is_empty());
            gap = 0;
            if self.is_inline(child) {
                if run.is_empty() {
                    run_blank = blank;
                }
                run.push(child);
            } else {
                flush_run(&mut run, run_blank, &mut segs);
                segs.push(Seg::Block(child, blank));
            }
        }
        flush_run(&mut run, run_blank, &mut segs);
        segs
    }

    fn block_lines(&self, node: &Node, depth: usize, out: &mut Vec<String>) {
        let ind = self.indent(depth);
        match node {
            Node::Raw(text) => out.push(format!("{ind}{text}")),
            Node::Text(_) | Node::Comment(_) => {
                for line in self.flow(&[node], self.avail(depth, 0)) {
                    out.push(format!("{ind}{line}"));
                }
            }
            Node::Element {
                name,
                attrs,
                self_close,
                children,
            } => {
                let open = open_tag(name, attrs, *self_close);
                if *self_close || self.is_void(name) {
                    out.push(format!("{ind}{open}"));
                    return;
                }
                let close = format!("</{name}>");
                let segs = self.segments(children);
                if segs.is_empty() {
                    out.push(format!("{ind}{open}{close}"));
                    return;
                }
                // Content that fits on the line of its tags stays there.
                if let [Seg::Run(run, _)] = segs.as_slice() {
                    if !self.has_own_element(run) {
                        let lines = self.flow(run, self.avail(depth, open.len() + close.len()));
                        if lines.len() <= 1 {
                            out.push(format!("{ind}{open}{}{close}", lines.concat()));
                            return;
                        }
                    }
                }
                out.push(format!("{ind}{open}"));
                let inner = depth + 1;
                let inner_ind = self.indent(inner);
                for seg in &segs {
                    match seg {
                        Seg::Block(child, blank) => {
                            if *blank {
                                out.push(String::new());
                            }
                            self.block_lines(child, inner, out);
                        }
                        Seg::Run(run, blank) => {
                            if *blank {
                                out.push(String::new());
                            }
                            for line in self.flow(run, self.avail(inner, 0)) {
                                out.push(format!("{inner_ind}{line}"));
                            }
                        }
                    }
                }
                out.push(format!("{ind}{close}"));
            }
        }
    }

    /// The lines of a run of inline content, without indentation.
    fn flow(&self, nodes: &[&Node], width: Option<usize>) -> Vec<String> {
        let mut pieces = Vec::new();
        let mut pending = false;
        for node in nodes {
            self.flatten(node, &mut pieces, &mut pending);
        }
        layout(&pieces, width)
    }

    fn flatten(&self, node: &Node, pieces: &mut Vec<Piece>, pending: &mut bool) {
        match node {
            Node::Text(t) => {
                let mut word = String::new();
                for c in t.chars() {
                    if c.is_ascii_whitespace() {
                        if !word.is_empty() {
                            push_piece(pieces, pending, std::mem::take(&mut word), Kind::Word, false);
                        }
                        *pending = true;
                    } else {
                        word.push(c);
                    }
                }
                if !word.is_empty() {
                    push_piece(pieces, pending, word, Kind::Word, false);
                }
            }
            Node::Comment(t) | Node::Raw(t) => push_piece(pieces, pending, t.clone(), Kind::Word, false),
            Node::Element {
                name,
                attrs,
                self_close,
                children,
            } => {
                let open = open_tag(name, attrs, *self_close);
                if *self_close || self.is_void(name) {
                    let is_br = name.eq_ignore_ascii_case("br");
                    let kind = if is_br { Kind::Br } else { Kind::Word };
                    let own = self.opts.inline == Inline::OwnLine && self.is_inline(node) && !is_br;
                    push_piece(pieces, pending, open, kind, own);
                    return;
                }
                let own = self.opts.inline == Inline::OwnLine && self.is_inline(node);
                push_piece(pieces, pending, open, Kind::Open, own);
                for child in children {
                    self.flatten(child, pieces, pending);
                }
                push_piece(pieces, pending, format!("</{name}>"), Kind::Close, own);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Indent;

    fn fmt(src: &str) -> String {
        format(src, true, &Options::default()).expect("should format")
    }

    #[test]
    fn list_items_are_indented_and_formatting_newlines_are_not_breaks() {
        let src = "<ul>\n<li>Peanutbutter</li>\n<li>ginger</li>\n      \n    </ul>\n";
        assert_eq!(fmt(src), "<ul>\n  <li>Peanutbutter</li>\n  <li>ginger</li>\n</ul>\n");
    }

    #[test]
    fn a_link_inside_an_item_stays_on_the_item_line_in_flow_mode() {
        let src = "<li>\n        <a href=\"https://example.com/\">Turkey</a>\n</li>";
        assert_eq!(fmt(src), "<li><a href=\"https://example.com/\">Turkey</a></li>\n");
    }

    #[test]
    fn a_link_goes_on_its_own_line_in_own_line_mode() {
        let opts = Options {
            inline: Inline::OwnLine,
            ..Options::default()
        };
        let src = "<li>\n<a href=\"u\">Turkey</a>\n</li>";
        assert_eq!(
            format(src, true, &opts).unwrap(),
            "<li>\n  <a href=\"u\">Turkey</a>\n</li>\n"
        );
    }

    #[test]
    fn hard_wrapped_text_is_joined() {
        assert_eq!(fmt("<p>one\n   two</p>"), "<p>one two</p>\n");
    }

    #[test]
    fn spaces_that_matter_are_kept_and_tight_punctuation_stays_tight() {
        assert_eq!(
            fmt("<p><em>a</em> <strong>b</strong>.</p>"),
            "<p><em>a</em> <strong>b</strong>.</p>\n"
        );
        assert_eq!(fmt("<p>x <em>a</em>,</p>"), "<p>x <em>a</em>,</p>\n");
    }

    #[test]
    fn a_line_break_stays_a_break() {
        assert_eq!(fmt("<p>a<br/>\n   b</p>"), "<p>\n  a<br/>\n  b\n</p>\n");
    }

    #[test]
    fn preformatted_text_is_kept_exactly() {
        let src = "<pre>  a\n    b</pre>";
        assert_eq!(fmt(src), "<pre>  a\n    b</pre>\n");
    }

    #[test]
    fn a_blank_line_between_blocks_is_kept_once() {
        assert_eq!(fmt("<p>a</p>\n\n\n\n<p>b</p>"), "<p>a</p>\n\n<p>b</p>\n");
    }

    #[test]
    fn wrapping_breaks_long_text_into_lines() {
        let opts = Options {
            wrap: Some(8),
            ..Options::default()
        };
        assert_eq!(
            format("<p>aaa bbb ccc</p>", true, &opts).unwrap(),
            "<p>\n  aaa\n  bbb\n  ccc\n</p>\n"
        );
    }

    #[test]
    fn tabs_indent_when_chosen() {
        let opts = Options {
            indent: Indent::Tab,
            ..Options::default()
        };
        assert_eq!(format("<ul><li>a</li></ul>", true, &opts).unwrap(), "<ul>\n\t<li>a</li>\n</ul>\n");
    }

    #[test]
    fn xml_keeps_its_names_and_indents_nested_elements() {
        let src = "<package><metadata><dc:title>Book</dc:title></metadata></package>";
        assert_eq!(
            format(src, false, &Options::default()).unwrap(),
            "<package>\n  <metadata>\n    <dc:title>Book</dc:title>\n  </metadata>\n</package>\n"
        );
    }

    #[test]
    fn a_mismatched_close_tag_gives_up() {
        assert!(format("<p>a</div>", true, &Options::default()).is_none());
    }

    #[test]
    fn formatting_is_stable() {
        let samples = [
            "<ul>\n<li>Peanutbutter</li>\n<li>ginger</li>\n      \n    </ul>\n",
            "<li>\n        <a href=\"u\">Turkey</a>\n</li>",
            "<p>one\n   two <em>three</em>,\n four</p>\n<!-- c -->\n<p/>",
            "<div>\n  <p>a<br/>\n b</p>\n\n\n  <pre>x\n  y</pre>\n</div>",
        ];
        for src in samples {
            let once = fmt(src);
            assert_eq!(fmt(&once), once, "not stable for {src:?}");
        }
    }
}
