//! Draws a chat reply's Markdown (read by `chat::markdown`): styled text, headings,
//! lists, quotes, rules, tables and code blocks. Links open in the browser, and code
//! blocks have a Copy button that copies just the code.

use std::ops::Range;

use gpui::{
    div, font, prelude::*, px, rgb, AnyElement, App, ClickEvent, ClipboardItem, Context, Div, ElementId, Font,
    FontStyle, FontWeight, Hsla, InteractiveText, SharedString, Stateful, StrikethroughStyle, StyledText, TextRun,
    UnderlineStyle,
};

use crate::chat::markdown::{Block, Inline, Style};
use crate::toast::Level;
use crate::ui::{self, theme};
use crate::workspace::Workspace;

/// The Segoe Fluent Icons "Copy" glyph, used by the copy buttons.
pub(crate) const COPY_GLYPH: &str = "\u{E8C8}";
const LINK: u32 = 0x3794ff;
const CODE_BG: u32 = 0x2d2d30;
const BLOCK_BG: u32 = 0x1e1e1e;
const TEXT_FONT: &str = ".SystemUIFont";
const MONO: &str = "Consolas";

/// Hands out ids that are unique within one message.
struct Ids {
    key: usize,
    next: usize,
}

impl Ids {
    fn id(&mut self, kind: &str) -> SharedString {
        self.next += 1;
        SharedString::from(format!("md-{kind}-{}-{}", self.key, self.next))
    }
}

/// The Markdown of one chat message as elements. `key` is the message's position in
/// the transcript, so ids stay unique across messages.
pub fn markdown(blocks: &[Block], key: usize, cx: &mut Context<Workspace>) -> AnyElement {
    let mut ids = Ids { key, next: 0 };
    let mut column = div().flex().flex_col().gap_2().w_full().text_color(rgb(theme::TEXT));
    for block in blocks {
        column = column.child(block_el(block, &mut ids, cx));
    }
    column.into_any_element()
}

fn block_el(block: &Block, ids: &mut Ids, cx: &mut Context<Workspace>) -> AnyElement {
    match block {
        Block::Paragraph(inline) => text(inline, None, false, ids),
        Block::Heading(level, inline) => {
            let size = match level {
                1 => 20.0,
                2 => 17.0,
                3 => 15.0,
                _ => 14.0,
            };
            text(inline, Some(size), true, ids)
        }
        Block::Code { lang, text: code } => code_block(lang, code, ids, cx),
        Block::Quote(blocks) => {
            let mut quote = div()
                .flex()
                .flex_col()
                .gap_2()
                .pl_3()
                .border_l_2()
                .border_color(rgb(theme::BORDER))
                .text_color(rgb(theme::MUTED));
            for block in blocks {
                quote = quote.child(block_el(block, ids, cx));
            }
            quote.into_any_element()
        }
        Block::List { start, items } => {
            let mut list = div().flex().flex_col().gap_1();
            for (n, item) in items.iter().enumerate() {
                let marker = match start {
                    Some(first) => format!("{}.", first + n as u64),
                    None => "\u{2022}".to_string(),
                };
                let mut body = div().flex().flex_col().gap_1().flex_1().min_w_0();
                for block in item {
                    body = body.child(block_el(block, ids, cx));
                }
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(div().w(px(22.0)).flex_none().text_color(rgb(theme::MUTED)).child(marker))
                        .child(body),
                );
            }
            list.into_any_element()
        }
        Block::Rule => div().h(px(1.0)).w_full().my_1().bg(rgb(theme::BORDER)).into_any_element(),
        Block::Table { head, rows } => table(head, rows, ids),
    }
}

fn table(head: &[Inline], rows: &[Vec<Inline>], ids: &mut Ids) -> AnyElement {
    let mut grid = div().flex().flex_col().border_1().border_color(rgb(theme::BORDER));
    let lines = std::iter::once((true, head)).chain(rows.iter().map(|row| (false, row.as_slice())));
    for (is_head, cells) in lines {
        let mut line = div().flex().flex_row().border_b_1().border_color(rgb(theme::BORDER));
        for cell in cells {
            line = line.child(
                div()
                    .flex_1()
                    .min_w(px(60.0))
                    .px_2()
                    .py_1()
                    .border_r_1()
                    .border_color(rgb(theme::BORDER))
                    .child(text(cell, None, is_head, ids)),
            );
        }
        grid = grid.child(line);
    }
    grid.into_any_element()
}

/// Styled text. Links in it are clickable; only web addresses open.
fn text(inline: &Inline, size: Option<f32>, bold: bool, ids: &mut Ids) -> AnyElement {
    let (plain, runs, links) = runs(inline, bold);
    let styled = StyledText::new(plain).with_runs(runs);
    let mut wrap = div();
    if let Some(size) = size {
        wrap = wrap.text_size(px(size));
    }
    if links.is_empty() {
        return wrap.child(styled).into_any_element();
    }
    let ranges: Vec<Range<usize>> = links.iter().map(|(range, _)| range.clone()).collect();
    let urls: Vec<String> = links.into_iter().map(|(_, url)| url).collect();
    let id = ids.id("text");
    wrap.child(InteractiveText::new(id, styled).on_click(ranges, move |ix, _window, app: &mut App| {
        if let Some(url) = urls.get(ix) {
            if url.starts_with("https://") || url.starts_with("http://") {
                app.open_url(url);
            }
        }
    }))
    .into_any_element()
}

/// The plain text of a paragraph, its styled runs, and its links with their addresses.
/// The runs cover the whole text: every boundary of a style starts a new run.
fn runs(inline: &Inline, bold: bool) -> (String, Vec<TextRun>, Vec<(Range<usize>, String)>) {
    let len = inline.text.len();
    let mut cuts = vec![0, len];
    for span in &inline.spans {
        cuts.push(span.range.start.min(len));
        cuts.push(span.range.end.min(len));
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut out = Vec::new();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let mut run_font: Font = font(TEXT_FONT);
        if bold {
            run_font.weight = FontWeight::BOLD;
        }
        let mut color: Hsla = rgb(theme::TEXT).into();
        let mut background = None;
        let mut underline = None;
        let mut strikethrough = None;
        for span in inline.spans.iter().filter(|s| s.range.start <= start && end <= s.range.end) {
            match &span.style {
                Style::Bold => run_font.weight = FontWeight::BOLD,
                Style::Italic => run_font.style = FontStyle::Italic,
                Style::Strike => strikethrough = Some(StrikethroughStyle { thickness: px(1.0), color: None }),
                Style::Code => {
                    run_font.family = MONO.into();
                    background = Some(rgb(CODE_BG).into());
                }
                Style::Link(_) => {
                    color = rgb(LINK).into();
                    underline = Some(UnderlineStyle { thickness: px(1.0), color: Some(color), wavy: false });
                }
            }
        }
        out.push(TextRun {
            len: end - start,
            font: run_font,
            color,
            background_color: background,
            underline,
            strikethrough,
        });
    }

    let links = inline
        .spans
        .iter()
        .filter_map(|span| match &span.style {
            Style::Link(url) => Some((span.range.clone(), url.clone())),
            _ => None,
        })
        .collect();
    (inline.text.clone(), out, links)
}

/// A code block: its language, a Copy button, and the code, which scrolls sideways
/// rather than wrapping.
fn code_block(lang: &str, code: &str, ids: &mut Ids, cx: &mut Context<Workspace>) -> AnyElement {
    let code_for_copy = code.to_string();
    let copy = ui::icon_button(ids.id("copy"), COPY_GLYPH, "Copy code", false).on_click(cx.listener(
        move |this, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(code_for_copy.clone()));
            this.say(Level::Success, "Copied code");
        },
    ));
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px_3()
        .py_1()
        .child(div().text_size(px(11.0)).text_color(rgb(theme::MUTED)).child(lang.to_string()))
        .child(copy);
    let body = div()
        .id(ids.id("code-body"))
        .overflow_x_scroll()
        .px_3()
        .py_2()
        .font_family(MONO)
        .whitespace_nowrap()
        .child(code.to_string());
    div()
        .flex()
        .flex_col()
        .bg(rgb(BLOCK_BG))
        .border_1()
        .border_color(rgb(theme::BORDER))
        .text_size(px(13.0))
        .child(header)
        .child(body)
        .into_any_element()
}
