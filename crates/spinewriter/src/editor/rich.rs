//! The rich (WYSIWYG) chapter editor.
//!
//! One canvas element lays out and paints the whole chapter: every block is
//! wrapped to the window width, and the caret, selection and mouse all map onto
//! the global character offsets of `spine_doc`. Text input arrives through
//! GPUI's input handler (IME-aware), so typing, composition and key commands
//! share one code path.

use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use gpui::{
    actions, div, fill, font, point, prelude::*, px, relative, rgb, size, App, AvailableSpace,
    Bounds, ClipboardItem, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, Font, FontStyle, FontWeight, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle, Style, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, WrappedLine,
};
use spine_doc::{
    self as doc, attr, Block, BlockKind, Document, History, Mark, Marks, Run, Selection, ANCHOR_CHAR,
    OBJECT_CHAR,
};

use super::text_ops;
use super::{EditorChanged, LinkHover, LinkRequest, OpenLink};

actions!(
    rich,
    [
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        Home,
        End,
        SelectAll,
        Backspace,
        Delete,
        Newline,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        ToggleCode,
        SetParagraph,
        SetHeading1,
        SetHeading2,
        SetHeading3,
        ToggleBullets,
        ToggleNumbers,
        ToggleQuote,
        NextCell,
        PrevCell,
        EditLink,
    ]
);

/// Registers the key bindings used by [`RichEditor`].
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("RichEditor");
    cx.bind_keys([
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("enter", Newline, ctx),
        KeyBinding::new("ctrl-c", Copy, ctx),
        KeyBinding::new("ctrl-x", Cut, ctx),
        KeyBinding::new("ctrl-v", Paste, ctx),
        KeyBinding::new("ctrl-z", Undo, ctx),
        KeyBinding::new("ctrl-y", Redo, ctx),
        KeyBinding::new("ctrl-b", ToggleBold, ctx),
        KeyBinding::new("ctrl-i", ToggleItalic, ctx),
        KeyBinding::new("ctrl-u", ToggleUnderline, ctx),
        KeyBinding::new("ctrl-e", ToggleCode, ctx),
        KeyBinding::new("ctrl-0", SetParagraph, ctx),
        KeyBinding::new("ctrl-1", SetHeading1, ctx),
        KeyBinding::new("ctrl-2", SetHeading2, ctx),
        KeyBinding::new("ctrl-3", SetHeading3, ctx),
        KeyBinding::new("ctrl-shift-l", ToggleBullets, ctx),
        KeyBinding::new("ctrl-shift-m", ToggleNumbers, ctx),
        KeyBinding::new("ctrl-shift-q", ToggleQuote, ctx),
        KeyBinding::new("ctrl-shift-z", Redo, ctx),
        KeyBinding::new("tab", NextCell, ctx),
        KeyBinding::new("shift-tab", PrevCell, ctx),
        KeyBinding::new("ctrl-k", EditLink, ctx),
    ]);
}

// ---------------------------------------------------------------------------
// Look
// ---------------------------------------------------------------------------

pub(crate) const TEXT: u32 = 0xd4d4d4;
pub(crate) const LINK: u32 = 0x4fc1ff;
pub(crate) const CODE_BG: u32 = 0x3c3c3c;
pub(crate) const CODE_BLOCK_BG: u32 = 0x262626;
pub(crate) const MUTED: u32 = 0x8a8a8a;
pub(crate) const QUOTE_BAR: u32 = 0x5a5a5a;
const IMAGE_BG: u32 = 0x2d2d2d;
pub(crate) const RULE: u32 = 0x555555;
const CARET: u32 = 0x58a6ff;
const SELECTION: u32 = 0x264f78;
const LINE_RATIO: f32 = 1.5;
const IMAGE_HEIGHT: f32 = 180.0;

#[derive(Clone, Copy, PartialEq)]
enum Visual {
    Plain,
    Quote,
    Bullet,
    Number(usize),
    Image,
    Rule,
    Code,
    Raw,
    /// A table cell. The flag is set for a header cell.
    Cell(bool),
}

/// Where a block was laid out, relative to the canvas.
#[derive(Clone)]
pub(crate) struct BlockLayout {
    start: usize,
    len: usize,
    atomic: bool,
    visual: Visual,
    indent: Pixels,
    /// Top of the block's content box.
    top: Pixels,
    height: Pixels,
    line_height: Pixels,
    /// The shaped text. Line breaks are shown as `↵`, which keeps the character count.
    display: String,
    lines: Vec<WrappedLine>,
    /// Width the text wraps to. For a cell it is the cell's width less its padding.
    text_width: Pixels,
    /// The cell's box, relative to the canvas. `None` for blocks that are not cells.
    cell: Option<Bounds<Pixels>>,
}

/// `(font px, margin above, margin below, indent)` for a block.
pub(crate) fn metrics(block: &Block) -> (f32, f32, f32, f32) {
    match block {
        Block::Paragraph { .. } => (16.0, 0.0, 10.0, 0.0),
        Block::Heading { level, .. } => {
            let size = match level {
                1 => 30.0,
                2 => 24.0,
                3 => 20.0,
                4 => 18.0,
                _ => 17.0,
            };
            (size, 18.0, 8.0, 0.0)
        }
        Block::Quote { .. } => (16.0, 0.0, 10.0, 28.0),
        Block::ListItem { .. } => (16.0, 0.0, 4.0, 28.0),
        Block::Image { .. } => (14.0, 10.0, 10.0, 0.0),
        Block::HorizontalRule => (14.0, 12.0, 12.0, 0.0),
        Block::CodeBlock(_) => (14.0, 6.0, 12.0, 0.0),
        Block::GroupStart { .. } | Block::GroupEnd { .. } => (12.0, 4.0, 4.0, 0.0),
        Block::Cell { .. } => (16.0, 0.0, 0.0, 0.0),
        Block::Raw(_) => (13.0, 6.0, 6.0, 0.0),
    }
}

pub(crate) fn mono_font() -> Font {
    font("Consolas")
}

/// Shaped text and styled runs for a run list. `bold_all` is for headings. `link`
/// and `code_bg` are the colours of links and inline code.
pub(crate) fn styled_runs(
    runs: &[Run],
    base: &Font,
    color: Hsla,
    bold_all: bool,
    show_breaks: bool,
    link: u32,
    code_bg: u32,
) -> (String, Vec<TextRun>) {
    let mut text = String::new();
    let mut out = Vec::new();
    for run in runs {
        if run.text.is_empty() {
            continue;
        }
            let m = &run.marks;
        let glyph = m.anchor.is_some() && run.text == ANCHOR_CHAR.to_string();
        let shown = if glyph {
            "\u{25C7}".to_string()
        } else if show_breaks {
            run.text.replace('\n', "\u{21B5}")
        } else {
            run.text.clone()
        };
        let mut f = if m.code { mono_font() } else { base.clone() };
        if m.bold || bold_all {
            f.weight = FontWeight::BOLD;
        }
        if m.italic {
            f.style = FontStyle::Italic;
        }
        let is_link = m.link.is_some();
        let c: Hsla = if is_link {
            rgb(link).into()
        } else if glyph {
            rgb(MUTED).into()
        } else {
            color
        };
        let underline = (m.underline || is_link).then(|| UnderlineStyle {
            color: Some(c),
            thickness: px(1.0),
            wavy: false,
        });
        out.push(TextRun {
            len: shown.len(),
            font: f,
            color: c,
            background_color: m.code.then(|| rgb(code_bg).into()),
            underline,
            strikethrough: None,
        });
        text.push_str(&shown);
    }
    (text, out)
}

fn plain_runs(text: &str, font: Font, color: Hsla) -> Vec<TextRun> {
    if text.is_empty() {
        return Vec::new();
    }
    vec![TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }]
}

fn text_height(lines: &[WrappedLine], line_height: Pixels) -> Pixels {
    if lines.is_empty() {
        return line_height;
    }
    lines
        .iter()
        .fold(px(0.0), |acc, l| acc + l.size(line_height).height)
}

/// Space between a table cell's border and its text, in pixels.
const CELL_PAD: f32 = 6.0;
/// Font size of table cells, in pixels.
const CELL_FONT: f32 = 16.0;
/// Space above and below a table, in pixels.
const TABLE_MARGIN: f32 = 8.0;
const HEADER_BG: u32 = 0x2a2d2e;

/// Index of the `</tr>` that closes the row whose `<tr>` is at `first`.
fn row_end(doc: &Document, first: usize) -> usize {
    (first + 1..doc.blocks.len())
        .find(|&j| matches!(&doc.blocks[j], Block::GroupEnd { tag } if tag == "tr"))
        .unwrap_or(doc.blocks.len() - 1)
}

/// The number of columns of the table that holds block `at`.
fn table_columns(doc: &Document, at: usize) -> usize {
    match doc::table_span(doc, at) {
        Some(table) => doc::cell_grid(doc, &table)
            .iter()
            .map(|c| c.col + c.span)
            .max()
            .unwrap_or(1)
            .max(1),
        None => 1,
    }
}

/// Lays out one table row, whose `<tr>` is at `first` and `</tr>` at `last`, from `top`.
/// Its cells sit side by side in equal columns and share the row's height. Returns the
/// bottom of the row.
fn layout_row(
    window: &mut Window,
    doc: &Document,
    starts: &[usize],
    first: usize,
    last: usize,
    width: Pixels,
    top: Pixels,
    out: &mut Vec<BlockLayout>,
) -> Pixels {
    let text_system = window.text_system().clone();
    let base = window.text_style().font();
    let color: Hsla = rgb(TEXT).into();
    let col_w = width / (table_columns(doc, first) as f32);
    let pad = px(CELL_PAD);
    let font_size = px(CELL_FONT);
    let line_height = font_size * LINE_RATIO;
    let mut col = 0usize;
    let mut content = line_height;
    let mut placed = Vec::new();
    for i in first + 1..last {
        let Block::Cell { header, runs, attrs } = &doc.blocks[i] else {
            continue;
        };
        let span = attr(attrs, "colspan")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(1)
            .max(1);
        let x = col_w * (col as f32);
        let w = col_w * (span as f32);
        let wrap = (w - pad * 2.0).max(px(40.0));
        let (display, styled) = styled_runs(runs, &base, color, *header, true, LINK, CODE_BG);
        let lines = if display.is_empty() {
            Vec::new()
        } else {
            text_system
                .shape_text(display.clone().into(), font_size, &styled, Some(wrap), None)
                .map(|v| v.into_vec())
                .unwrap_or_default()
        };
        let height = text_height(&lines, line_height);
        content = content.max(height);
        let len: usize = runs.iter().map(|r| r.text.chars().count()).sum();
        placed.push(out.len());
        out.push(BlockLayout {
            start: starts[i],
            len,
            atomic: false,
            visual: Visual::Cell(*header),
            indent: x + pad,
            top: top + pad,
            height,
            line_height,
            display,
            lines,
            text_width: wrap,
            cell: Some(Bounds::new(point(x, top), size(w, px(0.0)))),
        });
        col += span;
    }
    let bottom = top + content + pad * 2.0;
    for index in placed {
        if let Some(cell) = out[index].cell.as_mut() {
            cell.size.height = bottom - top;
        }
    }
    bottom
}

/// Lays out every block for a canvas of `width`. Returns the blocks and the total
/// height. A table row lays out its cells side by side; the table's own markers take
/// no space.
fn layout_document(window: &mut Window, doc: &Document, width: Pixels) -> (Vec<BlockLayout>, Pixels) {
    let text_system = window.text_system().clone();
    let base = window.text_style().font();
    // The page's own text colour. Not the inherited style: this runs while the layout is
    // measured, where the page's colour is not in effect, and the result is cached.
    let color: Hsla = rgb(TEXT).into();
    let starts = doc::block_starts(doc);
    let mut out = Vec::with_capacity(doc.blocks.len());
    let mut y = px(0.0);
    let mut number = 0usize;
    let mut prev_ordered = false;

    let mut i = 0usize;
    while i < doc.blocks.len() {
        let block = &doc.blocks[i];
        match block {
            Block::GroupStart { tag, .. } if tag == "tr" => {
                let end = row_end(doc, i);
                y = layout_row(window, doc, &starts, i, end, width, y, &mut out);
                i = end + 1;
                continue;
            }
            Block::GroupStart { tag, .. } if tag == "table" => y += px(TABLE_MARGIN),
            Block::GroupEnd { tag } if tag == "table" => y += px(TABLE_MARGIN),
            Block::GroupStart { tag, .. } | Block::GroupEnd { tag }
                if matches!(tag.as_str(), "thead" | "tbody" | "tfoot") => {}
            _ => {
                let (font_px, margin_top, margin_bottom, indent) = metrics(block);
                let font_size = px(font_px);
                let line_height = font_size * LINE_RATIO;
                let indent = px(indent);
                let wrap = (width - indent).max(px(40.0));

                let (visual, display, lines, height, len, atomic) = match block {
                    Block::Paragraph { runs, .. }
                    | Block::Quote { runs, .. }
                    | Block::Heading { runs, .. }
                    | Block::ListItem { runs, .. }
                    | Block::Cell { runs, .. } => {
                        let bold_all = matches!(block, Block::Heading { .. });
                        let (display, styled) = styled_runs(runs, &base, color, bold_all, true, LINK, CODE_BG);
                        let lines = if display.is_empty() {
                            Vec::new()
                        } else {
                            text_system
                                .shape_text(display.clone().into(), font_size, &styled, Some(wrap), None)
                                .map(|v| v.into_vec())
                                .unwrap_or_default()
                        };
                        let height = text_height(&lines, line_height);
                        let visual = match block {
                            Block::Quote { .. } => Visual::Quote,
                            Block::ListItem { ordered: true, .. } => {
                                number = if prev_ordered { number + 1 } else { 1 };
                                Visual::Number(number)
                            }
                            Block::ListItem { ordered: false, .. } => Visual::Bullet,
                            _ => Visual::Plain,
                        };
                        let len: usize = runs.iter().map(|r| r.text.chars().count()).sum();
                        (visual, display, lines, height, len, false)
                    }
                    Block::Image { src, alt, .. } => (
                        Visual::Image,
                        format!("Image: {alt}  ({src})"),
                        Vec::new(),
                        px(IMAGE_HEIGHT),
                        1,
                        true,
                    ),
                    Block::HorizontalRule => (Visual::Rule, String::new(), Vec::new(), px(1.0), 1, true),
                    Block::GroupStart { .. } | Block::GroupEnd { .. } => {
                        // Containers show as thin labelled markers; their content is ordinary blocks.
                        let label = match block {
                            Block::GroupStart { tag, attrs } => {
                                let shown: String = attrs
                                    .iter()
                                    .map(|(k, v)| format!(" {k}=\"{v}\""))
                                    .collect();
                                format!("<{tag}{shown}>")
                            }
                            Block::GroupEnd { tag } => format!("</{tag}>"),
                            _ => String::new(),
                        };
                        let muted: Hsla = rgb(MUTED).into();
                        let lines = text_system
                            .shape_text(
                                label.clone().into(),
                                font_size,
                                &plain_runs(&label, mono_font(), muted),
                                None,
                                None,
                            )
                            .map(|v| v.into_vec())
                            .unwrap_or_default();
                        let height = text_height(&lines, line_height).max(line_height);
                        (Visual::Raw, label, lines, height, 1, true)
                    }
                    Block::CodeBlock(code) => {
                        let lines = text_system
                            .shape_text(
                                code.clone().into(),
                                font_size,
                                &plain_runs(code, mono_font(), color),
                                None,
                                None,
                            )
                            .map(|v| v.into_vec())
                            .unwrap_or_default();
                        let height = text_height(&lines, line_height).max(line_height);
                        (Visual::Code, code.clone(), lines, height, 1, true)
                    }
                    Block::Raw(xml) => {
                        let label: String = xml.chars().take(200).collect::<String>().replace('\n', " ");
                        let muted: Hsla = rgb(MUTED).into();
                        let lines = text_system
                            .shape_text(
                                label.clone().into(),
                                font_size,
                                &plain_runs(&label, mono_font(), muted),
                                None,
                                None,
                            )
                            .map(|v| v.into_vec())
                            .unwrap_or_default();
                        let height = text_height(&lines, line_height).max(line_height);
                        (Visual::Raw, label, lines, height, 1, true)
                    }
                };

                prev_ordered = matches!(block, Block::ListItem { ordered: true, .. });
                y += px(margin_top);
                out.push(BlockLayout {
                    start: starts[i],
                    len,
                    atomic,
                    visual,
                    indent,
                    top: y,
                    height,
                    line_height,
                    display,
                    lines,
                    text_width: wrap,
                    cell: None,
                });
                y += height + px(margin_bottom);
            }
        }
        i += 1;
    }
    (out, y)
}

/// Byte index of character `chars` in `display`.
fn byte_index(display: &str, chars: usize) -> usize {
    display
        .char_indices()
        .nth(chars)
        .map(|(i, _)| i)
        .unwrap_or(display.len())
}

/// Character index of byte `bytes` in `display`.
fn char_index(display: &str, bytes: usize) -> usize {
    display.get(..bytes).map_or(0, |s| s.chars().count())
}

fn flip(marks: &mut Marks, mark: Mark) {
    match mark {
        Mark::Bold => marks.bold = !marks.bold,
        Mark::Italic => marks.italic = !marks.italic,
        Mark::Underline => marks.underline = !marks.underline,
        Mark::Code => marks.code = !marks.code,
    }
}

/// Character index for a UTF-16 offset, as used by the platform input system.
fn utf16_to_char(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (i, ch) in text.chars().enumerate() {
        if units >= utf16 {
            return i;
        }
        units += ch.len_utf16();
    }
    text.chars().count()
}

fn char_to_utf16(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(|c| c.len_utf16()).sum()
}

// ---------------------------------------------------------------------------
// The editor
// ---------------------------------------------------------------------------

impl gpui::EventEmitter<EditorChanged> for RichEditor {}
impl gpui::EventEmitter<OpenLink> for RichEditor {}
impl gpui::EventEmitter<LinkHover> for RichEditor {}
impl gpui::EventEmitter<LinkRequest> for RichEditor {}

/// The laid-out document for one width, kept until the document changes.
struct LayoutCache {
    rev: u64,
    width: Pixels,
    layouts: Rc<Vec<BlockLayout>>,
    height: Pixels,
}

pub struct RichEditor {
    focus_handle: FocusHandle,
    doc: Document,
    /// Counts the changes to `doc`. Layouts and the flat text are kept for one revision.
    rev: u64,
    layout_cache: Option<LayoutCache>,
    /// The document's text, as the input method sees it, for one revision.
    flat: RefCell<Option<(u64, Rc<str>)>>,
    sel: Selection,
    history: History,
    /// Formatting for the next typed text, set by toggling a mark with no selection.
    pending_marks: Option<Marks>,
    /// Text being composed by an input method.
    marked: Option<Range<usize>>,
    selecting: bool,
    scroll: ScrollHandle,
    scroll_pending: bool,
    layout: Rc<Vec<BlockLayout>>,
    origin: Point<Pixels>,
    canvas_width: Pixels,
    /// Image files added to the chapter: `(href, bytes)`.
    assets: Vec<(String, Vec<u8>)>,
    /// The link under the pointer, as last reported.
    hover_link: Option<String>,
}

impl RichEditor {
    pub fn new(cx: &mut Context<Self>, mut doc: Document) -> Self {
        doc::ensure_nonempty(&mut doc);
        RichEditor {
            focus_handle: cx.focus_handle(),
            doc,
            rev: 0,
            layout_cache: None,
            flat: RefCell::new(None),
            sel: Selection::default(),
            history: History::new(),
            pending_marks: None,
            marked: None,
            selecting: false,
            scroll: ScrollHandle::new(),
            scroll_pending: false,
            layout: Rc::new(Vec::new()),
            origin: point(px(0.0), px(0.0)),
            canvas_width: px(0.0),
            assets: Vec::new(),
            hover_link: None,
        }
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// The chapter laid out at `width`. It is laid out once per change to the document
    /// and width; frames that paint again, or move the caret, reuse it.
    fn layout_at(&mut self, window: &mut Window, width: Pixels) -> (Rc<Vec<BlockLayout>>, Pixels) {
        if let Some(cache) = &self.layout_cache {
            if cache.rev == self.rev && cache.width == width {
                return (cache.layouts.clone(), cache.height);
            }
        }
        let (layouts, height) = layout_document(window, &self.doc, width);
        let layouts = Rc::new(layouts);
        self.layout = layouts.clone();
        self.layout_cache = Some(LayoutCache {
            rev: self.rev,
            width,
            layouts: layouts.clone(),
            height,
        });
        (layouts, height)
    }

    /// The document's text as the input method sees it. Kept until the document changes,
    /// since the input method asks for it several times for each key.
    fn flat_text(&self) -> Rc<str> {
        let mut cache = self.flat.borrow_mut();
        if let Some((rev, text)) = cache.as_ref() {
            if *rev == self.rev {
                return text.clone();
            }
        }
        let text: Rc<str> = doc::flat_text(&self.doc).into();
        *cache = Some((self.rev, text.clone()));
        text
    }

    /// Replaces the chapter being edited. Resets undo history and the caret; it
    /// is not reported as an edit.
    pub fn set_document(&mut self, mut doc: Document, cx: &mut Context<Self>) {
        doc::ensure_nonempty(&mut doc);
        self.rev += 1;
        self.doc = doc;
        self.sel = Selection::default();
        self.history = History::new();
        self.pending_marks = None;
        self.marked = None;
        self.scroll_pending = true;
        cx.notify();
    }

    /// Images inserted since the last call, as `(href, bytes)`. The caller adds
    /// them to the project.
    pub fn take_assets(&mut self) -> Vec<(String, Vec<u8>)> {
        std::mem::take(&mut self.assets)
    }

    /// Whether the caret is in a table cell.
    pub fn in_table(&self) -> bool {
        doc::in_cell(&self.doc, self.sel.head)
    }

    /// The address of the link at the caret, if there is one.
    pub fn link_target(&self) -> Option<String> {
        doc::link_at(&self.doc, self.sel.head).map(|(href, _)| href)
    }

    /// Sets the link on the selection, or on the link at the caret. With neither, `href`
    /// is inserted at the caret as linked text. `None` removes the link.
    pub fn set_link(&mut self, href: Option<String>, cx: &mut Context<Self>) {
        let sel = self.sel;
        if !sel.is_empty() {
            let r = sel.range();
            self.edit(None, cx, |d, s| {
                doc::set_link(d, r.start, r.end, href.clone());
                s
            });
        } else if let Some((_, range)) = doc::link_at(&self.doc, sel.head) {
            self.edit(None, cx, |d, s| {
                doc::set_link(d, range.start, range.end, href.clone());
                s
            });
        } else if let Some(href) = href {
            let at = sel.head;
            self.edit(None, cx, |d, _| {
                let marks = Marks {
                    link: Some(href.clone()),
                    ..Default::default()
                };
                Selection::caret(doc::insert_text(d, at, &href, Some(marks)))
            });
        }
    }

    /// Inserts a table of `rows` by `cols` after the current block.
    pub fn insert_table(&mut self, rows: usize, cols: usize, cx: &mut Context<Self>) {
        self.edit(None, cx, |d, s| Selection::caret(doc::insert_table(d, s.head, rows, cols)));
    }

    /// Adds or removes rows and columns of the table at the caret.
    pub fn edit_table(&mut self, edit: doc::TableEdit, cx: &mut Context<Self>) {
        self.edit(None, cx, |d, s| Selection::caret(doc::table_edit(d, s.head, edit)));
    }

    /// Moves the caret to `pos` and scrolls it into view.
    pub fn go_to(&mut self, pos: usize, cx: &mut Context<Self>) {
        self.move_to(pos, false, cx);
        self.scroll_pending = true;
        cx.notify();
    }

    /// The kind of the block the caret is in.
    pub fn caret_kind(&self) -> Option<BlockKind> {
        doc::kind_at(&self.doc, self.sel.head)
    }

    // -- edits -------------------------------------------------------------

    /// Runs one edit. The closure returns the new selection.
    fn edit(
        &mut self,
        group: Option<&'static str>,
        cx: &mut Context<Self>,
        op: impl FnOnce(&mut Document, Selection) -> Selection,
    ) {
        self.history.record(&self.doc, self.sel, group);
        self.sel = op(&mut self.doc, self.sel);
        self.rev += 1;
        cx.emit(EditorChanged);
        self.touch(cx);
    }

    fn touch(&mut self, cx: &mut Context<Self>) {
        self.scroll_pending = true;
        cx.notify();
    }

    /// Replaces the selection with `text` (typing, paste or Enter).
    fn insert_str(&mut self, text: &str, group: Option<&'static str>, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        let marks = self.pending_marks.take();
        self.edit(group, cx, |d, s| {
            let r = s.range();
            let p = if r.is_empty() {
                r.start
            } else {
                doc::delete_range(d, r.start, r.end)
            };
            Selection::caret(doc::insert_text(d, p, text, marks))
        });
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(sel) = self.history.undo(&mut self.doc, self.sel) {
            self.rev += 1;
            self.sel = sel;
            self.pending_marks = None;
            cx.emit(EditorChanged);
            self.touch(cx);
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(sel) = self.history.redo(&mut self.doc, self.sel) {
            self.rev += 1;
            self.sel = sel;
            self.pending_marks = None;
            cx.emit(EditorChanged);
            self.touch(cx);
        }
    }

    /// Toggles bold, italic, underline or code. With no selection it changes the
    /// formatting of the next typed text instead.
    pub fn toggle_mark(&mut self, mark: Mark, cx: &mut Context<Self>) {
        if self.sel.is_empty() {
            let mut marks = self
                .pending_marks
                .clone()
                .unwrap_or_else(|| doc::marks_at(&self.doc, self.sel.head));
            flip(&mut marks, mark);
            self.pending_marks = Some(marks);
            self.touch(cx);
        } else {
            let r = self.sel.range();
            self.edit(None, cx, |d, s| {
                doc::toggle_mark(d, r.start, r.end, mark);
                s
            });
        }
    }

    /// Sets the kind of every block the selection touches.
    pub fn set_kind(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        let r = self.sel.range();
        self.edit(None, cx, |d, s| {
            doc::set_block_kind(d, r.start, r.end, kind);
            s
        });
    }

    /// Like [`set_kind`](Self::set_kind), but a block already of that kind becomes a paragraph.
    pub fn toggle_kind(&mut self, kind: BlockKind, cx: &mut Context<Self>) {
        let target = if self.caret_kind() == Some(kind) {
            BlockKind::Paragraph
        } else {
            kind
        };
        self.set_kind(target, cx);
    }

    /// Inserts an image file after the current block. The bytes are kept with the
    /// chapter's assets, and the chapter refers to the image as `../images/<name>`.
    pub fn insert_image(&mut self, path: &Path, cx: &mut Context<Self>) -> std::io::Result<()> {
        let bytes = std::fs::read(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".into());
        let href = format!("../images/{name}");
        let alt = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.assets.push((href.clone(), bytes));
        self.edit(None, cx, |d, s| {
            Selection::caret(doc::insert_block(d, s.head, Block::Image { src: href, alt, attrs: Vec::new() }))
        });
        Ok(())
    }

    // -- navigation --------------------------------------------------------

    fn move_to(&mut self, head: usize, extend: bool, cx: &mut Context<Self>) {
        self.sel.head = head;
        if !extend {
            self.sel.anchor = head;
        }
        self.history.break_group();
        self.pending_marks = None;
        self.touch(cx);
    }

    /// Position one line up (`dir < 0`) or down, keeping the horizontal position.
    fn vertical_target(&self, dir: f32) -> usize {
        let head = self.sel.head;
        let Some(caret) = self.caret_rect(head) else {
            return head;
        };
        let lh = caret.size.height;
        let y = caret.origin.y + lh * 0.5 + lh * dir;
        self.index_at(point(caret.origin.x, y))
    }

    // -- geometry ----------------------------------------------------------

    /// The layout entry that contains `pos`.
    fn block_for(&self, pos: usize) -> Option<&BlockLayout> {
        self.layout
            .iter()
            .find(|b| b.start <= pos && pos <= b.start + b.len)
    }

    /// Caret rectangle for a position, in window coordinates.
    fn caret_rect(&self, pos: usize) -> Option<Bounds<Pixels>> {
        let b = self.block_for(pos)?;
        let lh = b.line_height;
        let x0 = self.origin.x + b.indent;
        let y0 = self.origin.y + b.top;
        if b.atomic {
            let y = if pos == b.start { y0 } else { y0 + b.height - lh };
            return Some(Bounds::new(point(self.origin.x, y), size(px(2.0), lh)));
        }
        let byte = byte_index(&b.display, pos - b.start);
        let p = b
            .lines
            .first()
            .and_then(|l| l.position_for_index(byte, lh))
            .unwrap_or(point(px(0.0), px(0.0)));
        Some(Bounds::new(point(x0 + p.x, y0 + p.y), size(px(2.0), lh)))
    }

    /// The position under a window coordinate.
    fn index_at(&self, p: Point<Pixels>) -> usize {
        let Some(first) = self.layout.first() else {
            return 0;
        };
        let y = p.y - self.origin.y;
        let x = p.x - self.origin.x;
        if y < first.top {
            return 0;
        }
        for b in self.layout.iter() {
            if b.cell.map_or(y <= b.top + b.height, |cell| {
                y >= cell.origin.y
                    && y <= cell.origin.y + cell.size.height
                    && x >= cell.origin.x
                    && x < cell.origin.x + cell.size.width
            }) {
                if b.atomic {
                    let past_middle = x > self.canvas_width * 0.5;
                    return b.start + usize::from(past_middle);
                }
                let local = point(x - b.indent, y - b.top);
                let byte = match b.lines.first().map(|l| l.index_for_position(local, b.line_height)) {
                    Some(Ok(i)) | Some(Err(i)) => i,
                    None => 0,
                };
                return b.start + char_index(&b.display, byte).min(b.len);
            }
        }
        doc::total_len(&self.doc)
    }

    /// The word around `pos`, for double-click selection.
    /// The word a double click at `pos` selects: the run of characters of the same kind
    /// (letters and digits, spaces, or symbols, as the source editor counts them). A line
    /// break is a word of its own.
    fn word_range_at(&self, pos: usize) -> Range<usize> {
        let flat: Vec<char> = self.flat_text().chars().collect();
        if flat.is_empty() {
            return 0..0;
        }
        let pivot = pos.min(flat.len() - 1);
        let class = text_ops::class_of(flat[pivot]);
        if class == text_ops::Class::Break {
            return pivot..pivot + 1;
        }
        let mut a = pivot;
        while a > 0 && text_ops::class_of(flat[a - 1]) == class {
            a -= 1;
        }
        let mut b = pivot + 1;
        while b < flat.len() && text_ops::class_of(flat[b]) == class {
            b += 1;
        }
        a..b
    }

    /// The paragraph a triple click at `pos` selects: its text, without the line break
    /// that ends it.
    fn paragraph_range_at(&self, pos: usize) -> Range<usize> {
        let flat: Vec<char> = self.flat_text().chars().collect();
        let p = pos.min(flat.len());
        let mut a = p;
        while a > 0 && flat[a - 1] != '\n' {
            a -= 1;
        }
        let mut b = p;
        while b < flat.len() && flat[b] != '\n' {
            b += 1;
        }
        a..b
    }

    /// Scrolls the viewport just enough to show the caret.
    fn scroll_to_caret(&mut self) {
        let Some(caret) = self.caret_rect(self.sel.head) else {
            return;
        };
        let view = self.scroll.bounds();
        let offset = self.scroll.offset();
        let mut dy = px(0.0);
        if caret.origin.y < view.origin.y {
            dy = view.origin.y - caret.origin.y;
        } else if caret.origin.y + caret.size.height > view.origin.y + view.size.height {
            dy = (view.origin.y + view.size.height) - (caret.origin.y + caret.size.height);
        }
        if dy != px(0.0) {
            self.scroll.set_offset(point(offset.x, offset.y + dy));
        }
    }

    // -- key commands ------------------------------------------------------

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.sel.range();
        let target = if self.sel.is_empty() { r.start.saturating_sub(1) } else { r.start };
        self.move_to(target, false, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.sel.range();
        let total = doc::total_len(&self.doc);
        let target = if self.sel.is_empty() { (r.end + 1).min(total) } else { r.end };
        self.move_to(target, false, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let head = self.sel.head.saturating_sub(1);
        self.move_to(head, true, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let head = (self.sel.head + 1).min(doc::total_len(&self.doc));
        self.move_to(head, true, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1.0);
        self.move_to(target, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1.0);
        self.move_to(target, false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(-1.0);
        self.move_to(target, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical_target(1.0);
        self.move_to(target, true, cx);
    }

    fn next_cell(&mut self, _: &NextCell, _: &mut Window, cx: &mut Context<Self>) {
        let head = self.sel.head;
        if let Some(p) = doc::adjacent_cell(&self.doc, head, true) {
            self.move_to(p, false, cx);
        } else if doc::in_cell(&self.doc, head) {
            // Tab from the last cell adds a row, as in a word processor.
            self.edit(None, cx, |d, s| Selection::caret(doc::add_row_for_tab(d, s.head)));
        }
    }

    fn prev_cell(&mut self, _: &PrevCell, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = doc::adjacent_cell(&self.doc, self.sel.head, false) {
            self.move_to(p, false, cx);
        }
    }

    /// Ctrl+K: asks the workspace for a link address.
    fn edit_link(&mut self, _: &EditLink, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(LinkRequest);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let start = self.block_for(self.sel.head).map_or(0, |b| b.start);
        self.move_to(start, false, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.block_for(self.sel.head).map_or(0, |b| b.start + b.len);
        self.move_to(end, false, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.sel = Selection {
            anchor: 0,
            head: doc::total_len(&self.doc),
        };
        self.history.break_group();
        self.touch(cx);
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.sel.range();
        self.edit(None, cx, |d, s| {
            let p = if r.is_empty() {
                doc::delete_backward(d, s.head)
            } else {
                doc::delete_range(d, r.start, r.end)
            };
            Selection::caret(p)
        });
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.sel.range();
        self.edit(None, cx, |d, s| {
            let p = if r.is_empty() {
                doc::delete_forward(d, s.head)
            } else {
                doc::delete_range(d, r.start, r.end)
            };
            Selection::caret(p)
        });
    }

    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        self.insert_str("\n", None, cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.sel.range();
        if !r.is_empty() {
            let text: String = doc::text_between(&self.doc, r)
                .chars()
                .filter(|&c| c != OBJECT_CHAR)
                .collect();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        self.backspace(&Backspace, window, cx);
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.insert_str(&text, None, cx);
        }
    }

    fn on_undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.undo(cx);
    }

    fn on_redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.redo(cx);
    }

    // -- mouse -------------------------------------------------------------

    fn toggle_bold(&mut self, _: &ToggleBold, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Mark::Bold, cx);
    }

    fn toggle_italic(&mut self, _: &ToggleItalic, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Mark::Italic, cx);
    }

    fn toggle_underline(&mut self, _: &ToggleUnderline, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Mark::Underline, cx);
    }

    fn toggle_code(&mut self, _: &ToggleCode, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mark(Mark::Code, cx);
    }

    fn set_paragraph(&mut self, _: &SetParagraph, _: &mut Window, cx: &mut Context<Self>) {
        self.set_kind(BlockKind::Paragraph, cx);
    }

    fn set_heading1(&mut self, _: &SetHeading1, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_kind(BlockKind::Heading(1), cx);
    }

    fn set_heading2(&mut self, _: &SetHeading2, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_kind(BlockKind::Heading(2), cx);
    }

    fn set_heading3(&mut self, _: &SetHeading3, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_kind(BlockKind::Heading(3), cx);
    }

    fn toggle_bullets(&mut self, _: &ToggleBullets, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_kind(BlockKind::ListItem { ordered: false }, cx);
    }

    fn toggle_numbers(&mut self, _: &ToggleNumbers, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_kind(BlockKind::ListItem { ordered: true }, cx);
    }

    fn toggle_quote(&mut self, _: &ToggleQuote, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_kind(BlockKind::Quote, cx);
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        let idx = self.index_at(ev.position);
        if ev.modifiers.control {
            if let Some((href, _)) = doc::link_at(&self.doc, idx) {
                cx.emit(OpenLink(href));
                return;
            }
        }
        self.selecting = true;
        if ev.click_count == 2 {
            let w = self.word_range_at(idx);
            self.sel = Selection {
                anchor: w.start,
                head: w.end,
            };
        } else if ev.click_count >= 3 {
            let p = self.paragraph_range_at(idx);
            self.sel = Selection {
                anchor: p.start,
                head: p.end,
            };
        } else if ev.modifiers.shift {
            self.sel.head = idx;
        } else {
            self.sel = Selection::caret(idx);
        }
        self.history.break_group();
        self.pending_marks = None;
        self.touch(cx);
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let idx = self.index_at(ev.position);
        if self.selecting {
            self.sel.head = idx;
            cx.notify();
        } else {
            let hover = doc::link_at(&self.doc, idx).map(|(href, _)| href);
            if hover != self.hover_link {
                self.hover_link = hover.clone();
                cx.emit(LinkHover(hover));
            }
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }
}

impl Focusable for RichEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for RichEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("RichEditor")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(rgb(0x1e1e1e))
            .text_color(rgb(TEXT))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::toggle_bold))
            .on_action(cx.listener(Self::toggle_italic))
            .on_action(cx.listener(Self::toggle_underline))
            .on_action(cx.listener(Self::toggle_code))
            .on_action(cx.listener(Self::set_paragraph))
            .on_action(cx.listener(Self::set_heading1))
            .on_action(cx.listener(Self::set_heading2))
            .on_action(cx.listener(Self::set_heading3))
            .on_action(cx.listener(Self::toggle_bullets))
            .on_action(cx.listener(Self::toggle_numbers))
            .on_action(cx.listener(Self::toggle_quote))
            .on_action(cx.listener(Self::next_cell))
            .on_action(cx.listener(Self::prev_cell))
            .on_action(cx.listener(Self::edit_link))
            .child(
                div()
                    .id("rich-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(px(48.0))
                    .py(px(24.0))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_move(cx.listener(Self::mouse_move))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        // Leaving the page clears the link hint, since no further move would.
                        if !*hovered && this.hover_link.take().is_some() {
                            cx.emit(LinkHover(None));
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                    .child(Canvas {
                        editor: cx.entity(),
                    }),
            )
    }
}

impl EntityInputHandler for RichEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let flat = self.flat_text();
        let a = utf16_to_char(&flat, range_utf16.start);
        let b = utf16_to_char(&flat, range_utf16.end);
        actual_range.replace(char_to_utf16(&flat, a)..char_to_utf16(&flat, b));
        Some(flat.chars().skip(a).take(b - a).collect())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let flat = self.flat_text();
        let r = self.sel.range();
        Some(UTF16Selection {
            range: char_to_utf16(&flat, r.start)..char_to_utf16(&flat, r.end),
            reversed: self.sel.head < self.sel.anchor,
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        let flat = self.flat_text();
        self.marked
            .as_ref()
            .map(|r| char_to_utf16(&flat, r.start)..char_to_utf16(&flat, r.end))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let flat = self.flat_text();
        let range = match range_utf16 {
            Some(r) => utf16_to_char(&flat, r.start)..utf16_to_char(&flat, r.end),
            None => self.marked.clone().unwrap_or_else(|| self.sel.range()),
        };
        self.marked = None;
        self.sel = Selection {
            anchor: range.start,
            head: range.end,
        };
        let group = (!new_text.contains('\n')).then_some("typing");
        self.insert_str(new_text, group, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let flat = self.flat_text();
        let range = match range_utf16 {
            Some(r) => utf16_to_char(&flat, r.start)..utf16_to_char(&flat, r.end),
            None => self.marked.clone().unwrap_or_else(|| self.sel.range()),
        };
        self.sel = Selection {
            anchor: range.start,
            head: range.end,
        };
        let start = range.start;
        self.insert_str(new_text, None, cx);
        let n = new_text.chars().count();
        self.marked = (n > 0).then(|| start..start + n);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let flat = self.flat_text();
        let pos = utf16_to_char(&flat, range_utf16.start);
        self.caret_rect(pos)
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let flat = self.flat_text();
        let idx = self.index_at(point);
        Some(char_to_utf16(&flat, idx))
    }
}

// ---------------------------------------------------------------------------
// The canvas
// ---------------------------------------------------------------------------

/// Paints a [`RichEditor`]'s chapter. Layout happens in `prepaint`, which also
/// records the positions the editor needs for mouse and IME.
struct Canvas {
    editor: Entity<RichEditor>,
}

impl IntoElement for Canvas {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Canvas {
    type RequestLayoutState = ();
    type PrepaintState = Rc<Vec<BlockLayout>>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        let editor = self.editor.clone();
        let layout = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(w) => w,
                _ => px(800.0),
            });
            let (_, height) = editor.update(cx, |e, _| e.layout_at(window, width));
            size(width, height)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let width = bounds.size.width;
        self.editor.update(cx, |editor, _| {
            let (layouts, _) = editor.layout_at(window, width);
            editor.origin = bounds.origin;
            editor.canvas_width = width;
            if editor.scroll_pending {
                editor.scroll_pending = false;
                editor.scroll_to_caret();
            }
            layouts
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        layouts: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (focus, sel) = {
            let editor = self.editor.read(cx);
            (editor.focus_handle.clone(), editor.sel)
        };
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        let focused = focus.is_focused(window);
        // Only the blocks that fall inside the visible part of the window are painted. The
        // editor sits in a scrolling page, so most of a long chapter is usually out of view.
        let clip = window.content_mask().bounds;
        let (clip_top, clip_bottom) = (clip.origin.y, clip.origin.y + clip.size.height);
        for layout in layouts.iter() {
            let top = bounds.origin.y + layout.top;
            if top + layout.height < clip_top || top > clip_bottom {
                continue;
            }
            paint_block(window, cx, bounds, layout, sel, focused);
        }
    }
}

fn paint_block(
    window: &mut Window,
    cx: &mut App,
    bounds: Bounds<Pixels>,
    b: &BlockLayout,
    sel: Selection,
    focused: bool,
) {
    let origin = bounds.origin;
    let width = bounds.size.width;
    let left = origin.x + b.indent;
    let top = origin.y + b.top;
    let lh = b.line_height;
    let block_end = b.start + b.len;

    // Decoration behind the text.
    match b.visual {
        Visual::Quote => {
            let bar = Bounds::new(point(left - px(12.0), top), size(px(3.0), b.height));
            window.paint_quad(fill(bar, rgb(QUOTE_BAR)));
        }
        Visual::Cell(header) => {
            if let Some(cell) = b.cell {
                let x = origin.x + cell.origin.x;
                let y = origin.y + cell.origin.y;
                let (w, h) = (cell.size.width, cell.size.height);
                if header {
                    window.paint_quad(fill(Bounds::new(point(x, y), size(w, h)), rgb(HEADER_BG)));
                }
                let edges = [
                    Bounds::new(point(x, y), size(w, px(1.0))),
                    Bounds::new(point(x, y + h - px(1.0)), size(w, px(1.0))),
                    Bounds::new(point(x, y), size(px(1.0), h)),
                    Bounds::new(point(x + w - px(1.0), y), size(px(1.0), h)),
                ];
                for edge in edges {
                    window.paint_quad(fill(edge, rgb(RULE)));
                }
            }
        }
        Visual::Image => {
            let rect = Bounds::new(point(origin.x, top), size(width, b.height));
            window.paint_quad(fill(rect, rgb(IMAGE_BG)));
        }
        Visual::Rule => {
            let rect = Bounds::new(point(origin.x, top), size(width, px(1.0)));
            window.paint_quad(fill(rect, rgb(RULE)));
        }
        Visual::Code => {
            let rect = Bounds::new(point(origin.x, top - px(4.0)), size(width, b.height + px(8.0)));
            window.paint_quad(fill(rect, rgb(CODE_BLOCK_BG)));
        }
        _ => {}
    }

    // Selection.
    let sel_range = sel.range();
    if !sel.is_empty() && sel_range.start < block_end && sel_range.end > b.start {
        if b.atomic {
            let rect = Bounds::new(point(origin.x, top), size(width, b.height));
            window.paint_quad(fill(rect, rgb(SELECTION)));
        } else if let Some(line) = b.lines.first() {
            let lo = sel_range.start.max(b.start) - b.start;
            let hi = sel_range.end.min(block_end) - b.start;
            let p1 = line
                .position_for_index(byte_index(&b.display, lo), lh)
                .unwrap_or(point(px(0.0), px(0.0)));
            let p2 = line
                .position_for_index(byte_index(&b.display, hi), lh)
                .unwrap_or(p1);
            let text_width = b.text_width;
            let mut y = p1.y;
            loop {
                let x0 = if y == p1.y { p1.x } else { px(0.0) };
                let x1 = if y == p2.y { p2.x } else { text_width };
                if x1 > x0 {
                    let rect = Bounds::new(point(left + x0, top + y), size(x1 - x0, lh));
                    window.paint_quad(fill(rect, rgb(SELECTION)));
                }
                if y >= p2.y {
                    break;
                }
                y += lh;
            }
        }
    }

    // List markers sit in the indent.
    let marker = match b.visual {
        Visual::Bullet => Some("\u{2022}".to_string()),
        Visual::Number(n) => Some(format!("{n}.")),
        _ => None,
    };
    if let Some(text) = marker {
        let color: Hsla = rgb(MUTED).into();
        let runs = plain_runs(&text, font_for_marker(window), color);
        let shaped = window
            .text_system()
            .shape_line(text.into(), lh / LINE_RATIO, &runs, None);
        let _ = shaped.paint(point(origin.x + b.indent - px(22.0), top), lh, window, cx);
    }

    // Content.
    match b.visual {
        Visual::Rule => {}
        Visual::Image => {
            // Images are shown as a labelled placeholder in this version.
            let color: Hsla = rgb(MUTED).into();
            let runs = plain_runs(&b.display, font_for_marker(window), color);
            let shaped = window
                .text_system()
                .shape_line(b.display.clone().into(), px(14.0), &runs, None);
            let _ = shaped.paint(point(origin.x + px(12.0), top + px(12.0)), lh, window, cx);
        }
        _ => {
            let mut y = top;
            for line in &b.lines {
                let _ = line.paint(point(left, y), lh, TextAlign::Left, None, window, cx);
                y += line.size(lh).height;
            }
        }
    }

    // Caret.
    if focused && sel.is_empty() && sel.head >= b.start && sel.head <= block_end {
        if b.atomic {
            if b.visual != Visual::Rule {
                let y = if sel.head == b.start { top } else { top + b.height - lh };
                let caret = Bounds::new(point(origin.x, y), size(px(2.0), lh));
                window.paint_quad(fill(caret, rgb(CARET)));
            }
        } else {
            let byte = byte_index(&b.display, sel.head - b.start);
            let p = b
                .lines
                .first()
                .and_then(|l| l.position_for_index(byte, lh))
                .unwrap_or(point(px(0.0), px(0.0)));
            let caret = Bounds::new(point(left + p.x, top + p.y), size(px(2.0), lh));
            window.paint_quad(fill(caret, rgb(CARET)));
        }
    }
}

fn font_for_marker(window: &Window) -> Font {
    window.text_style().font()
}
