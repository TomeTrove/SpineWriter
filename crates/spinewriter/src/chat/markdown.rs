//! Markdown in chat replies, read into blocks of text with styles. The model writes
//! Markdown; this turns it into a small document that the chat page draws. Nothing is
//! dropped: raw HTML and anything unknown stays as plain text.

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// How a run of text is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Strike,
    Code,
    /// A link, with its address.
    Link(String),
}

/// A style over a byte range of an `Inline`'s text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
}

/// Text in one line or paragraph, with the styles that cover parts of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inline {
    pub text: String,
    pub spans: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Paragraph(Inline),
    /// A heading, from 1 (the largest) to 6.
    Heading(u8, Inline),
    /// A code block. `lang` is the word after the opening fence, if any.
    Code { lang: String, text: String },
    Quote(Vec<Block>),
    /// A list. `start` is the first number of an ordered list.
    List { start: Option<u64>, items: Vec<Vec<Block>> },
    Rule,
    Table { head: Vec<Inline>, rows: Vec<Vec<Inline>> },
}

/// Reads Markdown into blocks.
pub fn parse(markdown: &str) -> Vec<Block> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    let mut events = Parser::new_ext(markdown, options).peekable();
    blocks(&mut events)
}

type Events<'a> = std::iter::Peekable<Parser<'a>>;

/// The blocks up to the end of the enclosing container, which is left for the caller.
fn blocks(events: &mut Events) -> Vec<Block> {
    let mut out = Vec::new();
    while let Some(event) = events.peek() {
        match event {
            Event::End(_) => break,
            Event::Start(Tag::Paragraph) => {
                events.next();
                let text = inline(events).0;
                events.next();
                out.push(Block::Paragraph(text));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let level = heading_number(*level);
                events.next();
                let text = inline(events).0;
                events.next();
                out.push(Block::Heading(level, text));
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                events.next();
                let mut text = String::new();
                while let Some(event) = events.next() {
                    match event {
                        Event::Text(t) => text.push_str(&t),
                        Event::End(_) => break,
                        _ => {}
                    }
                }
                out.push(Block::Code { lang, text });
            }
            Event::Start(Tag::BlockQuote(_)) => {
                events.next();
                let inner = blocks(events);
                events.next();
                out.push(Block::Quote(inner));
            }
            Event::Start(Tag::List(start)) => {
                let start = *start;
                events.next();
                let mut items = Vec::new();
                while let Some(event) = events.peek() {
                    match event {
                        Event::Start(Tag::Item) => {
                            events.next();
                            items.push(blocks(events));
                            events.next();
                        }
                        Event::End(_) => {
                            events.next();
                            break;
                        }
                        _ => {
                            events.next();
                        }
                    }
                }
                out.push(Block::List { start, items });
            }
            Event::Start(Tag::Table(_)) => {
                events.next();
                out.push(table(events));
            }
            Event::Rule => {
                events.next();
                out.push(Block::Rule);
            }
            Event::Start(_) => {
                // A container this reader does not know: its content is kept as blocks.
                events.next();
                out.extend(blocks(events));
                events.next();
            }
            _ => {
                // Loose text, as in a tight list item: it reads as a paragraph.
                let (text, consumed) = inline(events);
                if consumed == 0 {
                    events.next();
                } else if !text.text.is_empty() {
                    out.push(Block::Paragraph(text));
                }
            }
        }
    }
    out
}

/// A table after its start tag: the header row, then the body rows.
fn table(events: &mut Events) -> Block {
    let mut head = Vec::new();
    let mut rows = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::TableHead) => head = cells(events, TagEnd::TableHead),
            Event::Start(Tag::TableRow) => rows.push(cells(events, TagEnd::TableRow)),
            Event::End(TagEnd::Table) => break,
            _ => {}
        }
    }
    Block::Table { head, rows }
}

/// The cells of one row, up to its end tag.
fn cells(events: &mut Events, end: TagEnd) -> Vec<Inline> {
    let mut out = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::TableCell) => {
                out.push(inline(events).0);
                events.next(); // the cell's end tag
            }
            Event::End(tag) if tag == end => break,
            _ => {}
        }
    }
    out
}

/// Text and styles up to the next block-level event. Returns the text and how many
/// events it used, so the caller can tell when nothing was read.
fn inline(events: &mut Events) -> (Inline, usize) {
    let mut out = Inline::default();
    // Open styles: where each one started, and what it is (`None` for an image's alt text).
    let mut open: Vec<(usize, Option<Style>)> = Vec::new();
    let mut used = 0;
    loop {
        let Some(event) = events.peek() else {
            break;
        };
        match event {
            Event::Start(tag) if is_inline_start(tag) => {
                let style = match tag {
                    Tag::Emphasis => Some(Style::Italic),
                    Tag::Strong => Some(Style::Bold),
                    Tag::Strikethrough => Some(Style::Strike),
                    Tag::Link { dest_url, .. } => Some(Style::Link(dest_url.to_string())),
                    _ => None,
                };
                open.push((out.text.len(), style));
            }
            Event::End(tag) if is_inline_end(tag) => match open.pop() {
                Some((start, Some(style))) => out.spans.push(Span { range: start..out.text.len(), style }),
                _ => {}
            },
            Event::Text(t) => out.text.push_str(t),
            Event::Code(t) => {
                let start = out.text.len();
                out.text.push_str(t);
                out.spans.push(Span { range: start..out.text.len(), style: Style::Code });
            }
            Event::SoftBreak => out.text.push(' '),
            Event::HardBreak => out.text.push('\n'),
            Event::Html(t) | Event::InlineHtml(t) => out.text.push_str(t),
            Event::TaskListMarker(done) => out.text.push_str(if *done { "[x] " } else { "[ ] " }),
            Event::FootnoteReference(t) => out.text.push_str(t),
            _ => break,
        }
        events.next();
        used += 1;
    }
    out.spans.retain(|s| !s.range.is_empty());
    (out, used)
}

fn is_inline_start(tag: &Tag) -> bool {
    matches!(tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. })
}

fn is_inline_end(tag: &TagEnd) -> bool {
    matches!(tag, TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image)
}

fn heading_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(text: &str) -> Block {
        Block::Paragraph(Inline { text: text.into(), spans: Vec::new() })
    }

    fn only_inline(markdown: &str) -> Inline {
        match parse(markdown).as_slice() {
            [Block::Paragraph(inline)] => inline.clone(),
            other => panic!("expected one paragraph, got {other:?}"),
        }
    }

    #[test]
    fn empty_input_has_no_blocks() {
        assert!(parse("").is_empty());
    }

    #[test]
    fn headings_keep_their_level() {
        assert_eq!(
            parse("## Title"),
            vec![Block::Heading(2, Inline { text: "Title".into(), spans: vec![] })]
        );
    }

    #[test]
    fn bold_italic_and_strike_cover_their_text() {
        let inline = only_inline("a **b** *c* ~~d~~");
        assert_eq!(inline.text, "a b c d");
        assert!(inline.spans.contains(&Span { range: 2..3, style: Style::Bold }));
        assert!(inline.spans.contains(&Span { range: 4..5, style: Style::Italic }));
        assert!(inline.spans.contains(&Span { range: 6..7, style: Style::Strike }));
    }

    #[test]
    fn nested_styles_overlap() {
        let inline = only_inline("**bold *both***");
        assert_eq!(inline.text, "bold both");
        assert!(inline.spans.contains(&Span { range: 0..9, style: Style::Bold }));
        assert!(inline.spans.contains(&Span { range: 5..9, style: Style::Italic }));
    }

    #[test]
    fn inline_code_is_its_own_span() {
        let inline = only_inline("use `x` now");
        assert_eq!(inline.text, "use x now");
        assert_eq!(inline.spans, vec![Span { range: 4..5, style: Style::Code }]);
    }

    #[test]
    fn links_carry_their_address() {
        let inline = only_inline("[site](https://example.com/)");
        assert_eq!(inline.text, "site");
        assert_eq!(
            inline.spans,
            vec![Span { range: 0..4, style: Style::Link("https://example.com/".into()) }]
        );
    }

    #[test]
    fn nested_lists_keep_their_structure() {
        let blocks = parse("- a\n  - b\n- c");
        let Block::List { start, items } = &blocks[0] else {
            panic!("expected a list, got {blocks:?}");
        };
        assert_eq!(*start, None);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0][0], para("a"));
        assert!(matches!(&items[0][1], Block::List { items, .. } if items[0][0] == para("b")));
        assert_eq!(items[1][0], para("c"));
    }

    #[test]
    fn ordered_lists_start_where_they_say() {
        let blocks = parse("3. x\n4. y");
        assert!(matches!(&blocks[0], Block::List { start: Some(3), items } if items.len() == 2));
    }

    #[test]
    fn fenced_code_keeps_its_language_and_text() {
        assert_eq!(
            parse("```rust\nfn main() {}\n```"),
            vec![Block::Code { lang: "rust".into(), text: "fn main() {}\n".into() }]
        );
    }

    #[test]
    fn an_unfinished_fence_is_still_code() {
        // A reply still streaming in may end inside a fence.
        let blocks = parse("```\nlet x");
        assert!(matches!(&blocks[0], Block::Code { text, .. } if text.contains("let x")));
    }

    #[test]
    fn tables_read_their_header_and_rows() {
        let blocks = parse("| a | b |\n|---|---|\n| 1 | 2 |");
        let Block::Table { head, rows } = &blocks[0] else {
            panic!("expected a table, got {blocks:?}");
        };
        assert_eq!(head.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    }

    #[test]
    fn quotes_hold_blocks() {
        assert_eq!(parse("> hi"), vec![Block::Quote(vec![para("hi")])]);
    }

    #[test]
    fn a_rule_is_a_block() {
        assert_eq!(parse("---"), vec![Block::Rule]);
    }

    #[test]
    fn soft_breaks_are_spaces_and_hard_breaks_are_lines() {
        assert_eq!(only_inline("a\nb").text, "a b");
        assert_eq!(only_inline("a  \nb").text, "a\nb");
    }

    #[test]
    fn raw_html_stays_as_text() {
        assert_eq!(only_inline("<b>x</b>").text, "<b>x</b>");
    }
}
