//! The raw source editor: a monospace editor for XHTML and other source text.
//!
//! The text is shown as numbered rows. A long line either scrolls sideways or, with the
//! `editor_wrap` setting, wraps onto several rows. Tags are coloured with a small
//! highlighter. Typing arrives through GPUI's input handler, the same path the rich
//! editor uses. Each edit is a [`Plan`] from [`text_ops`], kept in [`History`] for undo
//! and redo.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, div, fill, font, point, prelude::*, px, relative, rgb, rgba, size, App, Bounds,
    ClipboardItem, ContentMask, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, Font, FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollHandle, ShapedLine, SharedString, Style, TextRun, UTF16Selection, Window,
};

use super::history::{self, Edit, History, Kind};
use super::syntax::{self, Marks, Syntax, Tok};
use super::text_ops::{self, Change, Indent as IndentUnit, Plan};
use super::EditorChanged;
use crate::prefs::{self, FormatIndent, TagClose};
use crate::ui::theme;

actions!(
    raw,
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
        SelectHome,
        SelectEnd,
        SelectAll,
        Backspace,
        Delete,
        Newline,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        DeleteWordLeft,
        DeleteWordRight,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        Indent,
        Outdent,
        CopyUp,
        CopyDown,
        MoveUp,
        MoveDown,
        DeleteLines,
        ToggleComment,
        ToggleWrap,
    ]
);

/// Registers the key bindings used by [`RawEditor`].
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("RawEditor");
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
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("ctrl-left", WordLeft, ctx),
        KeyBinding::new("ctrl-right", WordRight, ctx),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, ctx),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, ctx),
        KeyBinding::new("ctrl-home", DocStart, ctx),
        KeyBinding::new("ctrl-end", DocEnd, ctx),
        KeyBinding::new("ctrl-shift-home", SelectDocStart, ctx),
        KeyBinding::new("ctrl-shift-end", SelectDocEnd, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("shift-pageup", SelectPageUp, ctx),
        KeyBinding::new("shift-pagedown", SelectPageDown, ctx),
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, ctx),
        KeyBinding::new("ctrl-delete", DeleteWordRight, ctx),
        KeyBinding::new("enter", Newline, ctx),
        KeyBinding::new("tab", Indent, ctx),
        KeyBinding::new("shift-tab", Outdent, ctx),
        KeyBinding::new("shift-alt-up", CopyUp, ctx),
        KeyBinding::new("shift-alt-down", CopyDown, ctx),
        KeyBinding::new("alt-up", MoveUp, ctx),
        KeyBinding::new("alt-down", MoveDown, ctx),
        KeyBinding::new("ctrl-shift-k", DeleteLines, ctx),
        KeyBinding::new("ctrl-/", ToggleComment, ctx),
        KeyBinding::new("ctrl-c", Copy, ctx),
        KeyBinding::new("ctrl-x", Cut, ctx),
        KeyBinding::new("ctrl-v", Paste, ctx),
        KeyBinding::new("ctrl-z", Undo, ctx),
        KeyBinding::new("ctrl-y", Redo, ctx),
        KeyBinding::new("ctrl-shift-z", Redo, ctx),
        KeyBinding::new("alt-z", ToggleWrap, ctx),
    ]);
}

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;
const PAD_Y: f32 = 8.0;
const GUTTER: f32 = 56.0;
/// Space kept free at the end of a wrapped row, and past the widest line when scrolling.
const EDGE: f32 = 16.0;
/// How close to the edge of the view the caret is kept when it moves.
const MARGIN: f32 = 24.0;

const TEXT: u32 = 0xd4d4d4;
const TAG: u32 = 0x569cd6;
const NUMBER: u32 = 0x6e6e6e;
const CARET: u32 = 0xaeafad;
const SELECTION: u32 = 0x264f78;

/// One row on screen: a whole source line, or part of one when wrapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowSpan {
    /// Byte range of the row in the text. The line break is not included.
    start: usize,
    end: usize,
    /// The index of the source line the row belongs to.
    line: usize,
    /// Whether the row is the first of its line, where the line number goes.
    first: bool,
    /// Columns of indentation drawn before the row: the line's own indent on a continuation row.
    pad: usize,
}

/// The rows the text shows as, at `cols` columns when wrapping.
fn build_rows(text: &str, starts: &[usize], wrap: bool, cols: usize) -> Vec<RowSpan> {
    let mut rows = Vec::with_capacity(starts.len());
    for (line, &start) in starts.iter().enumerate() {
        let end = text_ops::line_end(text, start);
        if !wrap || cols == 0 {
            rows.push(RowSpan { start, end, line, first: true, pad: 0 });
            continue;
        }
        let pad = text_ops::measure(text_ops::leading_ws(&text[start..end]), 0).min(cols / 2);
        for (k, part) in text_ops::wrap_rows_padded(&text[start..end], cols, pad).into_iter().enumerate() {
            rows.push(RowSpan {
                start: start + part.start,
                end: start + part.end,
                line,
                first: k == 0,
                pad: if k == 0 { 0 } else { pad },
            });
        }
    }
    rows
}

pub struct RawEditor {
    focus_handle: FocusHandle,
    text: String,
    /// Byte offset where each source line starts. Kept with `text`.
    starts: Vec<usize>,
    /// Selection anchor and caret, as byte offsets.
    anchor: usize,
    head: usize,
    /// Column to keep while moving up and down.
    goal_x: Option<Pixels>,
    /// Set when the caret was put at the end of a wrapped row that is followed by another
    /// row of the same line, so it shows on that row rather than the next one.
    caret_end: bool,
    selecting: bool,
    /// The unit a double or triple click selected, and whether it is a line. A drag after
    /// the click extends the selection by whole units.
    drag: Option<(Range<usize>, bool)>,
    history: History,
    /// The kind of source: its colours, comment marks, and whether a typed `>` closes a tag.
    syntax: Syntax,
    /// The colour marks for `text`, as tokenised for the shaped rows.
    marks: Rc<Marks>,
    scroll: ScrollHandle,
    scroll_pending: bool,
    /// Whether long lines wrap, and the columns a row holds when they do (0: no wrapping).
    wrap: bool,
    cols: usize,
    rows: Rc<Vec<RowSpan>>,
    /// The rows as shaped, and the line numbers, for `laid_out`.
    shaped: Rc<Vec<ShapedLine>>,
    numbers: Rc<Vec<ShapedLine>>,
    /// The width of the widest row, plus room for the gutter.
    content_width: Pixels,
    /// Counts the changes to `text`. The shaped rows are kept for one revision, so frames
    /// that do not change the text do not shape it again.
    rev: u64,
    /// The revision, wrapping and columns `shaped` was made for, if any.
    laid_out: Option<(u64, bool, usize)>,
    /// Where the text area starts on screen, and the left edge of the view (the gutter
    /// stays at that edge while the text scrolls).
    origin: Point<Pixels>,
    view_left: Pixels,
    /// Edits are refused. The log panels are read-only: they only need selecting and copying.
    read_only: bool,
    /// Whether lines get line numbers in a gutter.
    numbered: bool,
    /// Whether lines always wrap, whatever the wrap setting says (the log panels).
    always_wrap: bool,
}

/// A click in a read-only editor that did not select anything. The index is the line clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineClicked(pub usize);

impl gpui::EventEmitter<EditorChanged> for RawEditor {}
impl gpui::EventEmitter<LineClicked> for RawEditor {}

impl RawEditor {
    pub fn new(cx: &mut Context<Self>, text: String) -> Self {
        let wrap = prefs::current().editor_wrap;
        let starts = text_ops::line_starts(&text);
        let rows = build_rows(&text, &starts, wrap, 0);
        RawEditor {
            focus_handle: cx.focus_handle(),
            text,
            starts,
            anchor: 0,
            head: 0,
            goal_x: None,
            caret_end: false,
            selecting: false,
            drag: None,
            history: History::default(),
            syntax: Syntax::Plain,
            marks: Rc::new(vec![(0, Tok::Text)]),
            scroll: ScrollHandle::new(),
            scroll_pending: false,
            wrap,
            cols: 0,
            rows: Rc::new(rows),
            shaped: Rc::new(Vec::new()),
            numbers: Rc::new(Vec::new()),
            content_width: px(0.0),
            rev: 0,
            laid_out: None,
            origin: point(px(0.0), px(0.0)),
            view_left: px(0.0),
            read_only: false,
            numbered: true,
            always_wrap: false,
        }
    }

    /// A read-only editor for the log panels: lines wrap, there are no line numbers, and
    /// edits are refused. Selecting and copying work.
    pub fn new_log(cx: &mut Context<Self>, text: String) -> Self {
        let mut e = RawEditor::new(cx, text);
        e.read_only = true;
        e.numbered = false;
        e.always_wrap = true;
        e.wrap = true;
        e
    }

    /// The width of the line-number gutter, in pixels.
    fn gutter(&self) -> f32 {
        if self.numbered { GUTTER } else { 0.0 }
    }

    /// Replaces the text of a log panel. The selection is kept, moved back to a character
    /// boundary if the new text is shorter.
    pub fn set_log_text(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.text {
            return;
        }
        let clamp = |text: &str, mut at: usize| {
            at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        self.anchor = clamp(&text, self.anchor);
        self.head = clamp(&text, self.head);
        self.text = text;
        self.changed();
        cx.notify();
    }

    /// Adds `piece` to the end of a log panel's text. The view follows the new text when
    /// it was at the bottom and nothing is selected.
    pub fn append_log(&mut self, piece: &str, cx: &mut Context<Self>) {
        if piece.is_empty() {
            return;
        }
        let at_bottom = {
            let max = self.scroll.max_offset().height;
            let shown = -self.scroll.offset().y;
            shown >= max - px(1.0)
        };
        self.text.push_str(piece);
        self.changed();
        if at_bottom && self.range().is_empty() {
            let end = self.text.len();
            self.anchor = end;
            self.head = end;
            self.goal_x = None;
            self.scroll_pending = true;
        }
        cx.notify();
    }

    /// Scrolls a log panel to its last line.
    pub fn scroll_to_end(&self) {
        self.scroll.scroll_to_bottom();
    }

    /// The source text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Sets the kind of source. It decides the colours, the comment marks, and whether a
    /// typed `>` after an opening tag adds the closing tag (XHTML, unless the setting is off).
    pub fn set_syntax(&mut self, syntax: Syntax) {
        if syntax != self.syntax {
            self.syntax = syntax;
            self.laid_out = None;
        }
    }

    /// Replaces the whole text. Not reported as an edit; undo history is cleared.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text;
        self.anchor = 0;
        self.head = 0;
        self.goal_x = None;
        self.history.clear();
        self.changed();
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    }

    /// Replaces the text with a copy made outside the editor, such as the book's own
    /// text after a save. The scroll position stays put, and the caret keeps its line
    /// and column where that line still exists. Undo history is cleared, since it no
    /// longer matches the text.
    pub fn set_text_in_place(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.text {
            return;
        }
        let head = place_after_replace(&self.text, self.head, &text);
        self.text = text;
        self.anchor = head;
        self.head = head;
        self.goal_x = None;
        self.history.clear();
        self.changed();
        cx.notify();
    }

    /// Replaces the whole text as one edit. It can be undone, and it marks the tab
    /// changed. The caret stays on the same line when the line still exists.
    pub fn replace_all(&mut self, text: String, cx: &mut Context<Self>) {
        if text == self.text {
            return;
        }
        let line = self.text[..self.head].matches('\n').count();
        let line_start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
        let caret = line_start.min(text.len());
        // Only the part that differs is recorded for undo.
        let (range, middle) = history::changed_middle(&self.text, &text);
        let plan = Plan {
            changes: vec![Change { range, text: middle.to_string() }],
            anchor: caret,
            head: caret,
        };
        self.apply(plan, Kind::Other, true, cx);
    }

    /// Selects `range` (byte offsets) and scrolls it into view. Out-of-range
    /// offsets are clamped to the text, and moved back to a character boundary.
    pub fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let clamp = |mut at: usize| {
            at = at.min(self.text.len());
            while !self.text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        self.anchor = clamp(range.start);
        self.head = clamp(range.end);
        self.goal_x = None;
        self.scroll_pending = true;
        cx.notify();
    }

    /// Recomputes what depends on the text. Called after every change to `text`.
    fn changed(&mut self) {
        self.rev += 1;
        self.caret_end = false;
        self.starts = text_ops::line_starts(&self.text);
        self.rows = Rc::new(build_rows(&self.text, &self.starts, self.wrap, self.cols));
    }

    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// The logical line that holds byte offset `pos`.
    fn line_of(&self, pos: usize) -> usize {
        text_ops::line_of(&self.starts, pos)
    }

    /// The index of the row that holds byte offset `pos`. At a wrap point the position
    /// belongs to the row after it.
    fn row_of(&self, pos: usize) -> usize {
        self.rows.partition_point(|r| r.start <= pos).saturating_sub(1)
    }

    /// The row the caret is drawn on. It is the row of the head, except that a caret put
    /// at the end of a wrapped row stays on that row.
    fn caret_row(&self) -> usize {
        let ri = self.row_of(self.head);
        if self.caret_end && ri > 0 && self.rows[ri - 1].end == self.head {
            ri - 1
        } else {
            ri
        }
    }

    /// Whether byte `pos`, placed on row `ri`, is the end of that row where another row of
    /// the same line starts. Such a position needs the end affinity to show on row `ri`.
    fn is_wrap_end(&self, ri: usize, pos: usize) -> bool {
        match (self.rows.get(ri), self.rows.get(ri + 1)) {
            (Some(row), Some(next)) => row.end == pos && next.start == pos && next.line == row.line,
            _ => false,
        }
    }

    /// The x position of byte `pos`, within row `ri`.
    fn x_in_row(&self, ri: usize, pos: usize) -> Pixels {
        let (Some(row), Some(shaped)) = (self.rows.get(ri), self.shaped.get(ri)) else {
            return px(0.0);
        };
        let line = &self.text[row.start..row.end];
        let shown = text_ops::shown_index_from(line, pos.saturating_sub(row.start).min(line.len()), row.pad);
        shaped.x_for_index((row.pad + shown).min(shaped.len()))
    }

    /// The byte offset in row `ri` closest to the x position `x`.
    fn pos_at_x(&self, ri: usize, x: Pixels) -> usize {
        let (Some(row), Some(shaped)) = (self.rows.get(ri), self.shaped.get(ri)) else {
            return self.rows.get(ri).map_or(0, |r| r.start);
        };
        let line = &self.text[row.start..row.end];
        let index = shaped.closest_index_for_x(x).min(shaped.len());
        if index < row.pad {
            return row.start;
        }
        row.start + text_ops::byte_at_shown_from(line, index - row.pad, row.pad).min(line.len())
    }

    /// Replaces `range` with `new_text` and puts the caret after it.
    fn replace(&mut self, range: Range<usize>, new_text: &str, cx: &mut Context<Self>) {
        let kind = if range.is_empty() && new_text.chars().count() == 1 {
            Kind::Typing
        } else if new_text.is_empty() && self.text[range.clone()].chars().count() == 1 {
            Kind::Erasing
        } else {
            Kind::Other
        };
        let ends_group = ends_group_at(&self.text, range.start, new_text);
        let caret = range.start + new_text.len();
        let plan = Plan {
            changes: vec![Change { range, text: new_text.to_string() }],
            anchor: caret,
            head: caret,
        };
        self.apply(plan, kind, ends_group, cx);
    }

    /// Types `new_text` over `range`. In markup, a `>` that ends an opening tag brings its
    /// closing tag with it.
    fn type_text(&mut self, range: Range<usize>, new_text: &str, cx: &mut Context<Self>) {
        if self.syntax.closes_tags()
            && new_text == ">"
            && range.is_empty()
            && prefs::current().editor_tag_close == TagClose::On
        {
            if let Some(closing) = self.closing_after(range.start) {
                let caret = range.start + 1;
                let plan = Plan {
                    changes: vec![Change { range: range.clone(), text: format!(">{closing}") }],
                    anchor: caret,
                    head: caret,
                };
                self.apply(plan, Kind::Typing, false, cx);
                return;
            }
        }
        self.replace(range, new_text, cx);
    }

    /// The closing tag for a `>` typed at `at`, if that `>` ends an opening tag.
    fn closing_after(&self, at: usize) -> Option<String> {
        let mut from = at.saturating_sub(4096);
        while !self.text.is_char_boundary(from) {
            from += 1;
        }
        let mut to = (at + 256).min(self.text.len());
        while !self.text.is_char_boundary(to) {
            to -= 1;
        }
        let mut window = String::from(&self.text[from..at]);
        window.push('>');
        let caret = window.len();
        window.push_str(&self.text[at..to]);
        text_ops::closing_tag_for(&window, caret)
    }

    /// Applies an edit plan as one undo step. A plan with no changes only moves the
    /// selection.
    fn apply(&mut self, plan: Plan, kind: Kind, ends_group: bool, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if plan.changes.is_empty() {
            self.anchor = plan.anchor;
            self.head = plan.head;
            self.goal_x = None;
            self.scroll_pending = true;
            cx.notify();
            return;
        }
        let before = (self.anchor, self.head);
        // Changes are sorted by position. Applying them last to first keeps the earlier
        // positions valid, and each recorded edit is then valid for the text it is undone on.
        let mut edits = Vec::with_capacity(plan.changes.len());
        for change in plan.changes.iter().rev() {
            let removed = self.text[change.range.clone()].to_string();
            self.text.replace_range(change.range.clone(), &change.text);
            edits.push(Edit {
                at: change.range.start,
                removed,
                inserted: change.text.clone(),
            });
        }
        self.history.record(edits, before, (plan.anchor, plan.head), kind, ends_group);
        self.changed();
        self.anchor = plan.anchor;
        self.head = plan.head;
        self.goal_x = None;
        self.scroll_pending = true;
        cx.emit(EditorChanged);
        cx.notify();
    }

    fn move_to(&mut self, pos: usize, extend: bool, cx: &mut Context<Self>) {
        self.head = pos;
        if !extend {
            self.anchor = pos;
        }
        self.goal_x = None;
        self.caret_end = false;
        self.drag = None;
        self.scroll_pending = true;
        cx.notify();
    }

    fn prev_boundary(&self, pos: usize) -> usize {
        self.text[..pos].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn next_boundary(&self, pos: usize) -> usize {
        self.text[pos..]
            .chars()
            .next()
            .map(|c| pos + c.len_utf8())
            .unwrap_or(self.text.len())
    }

    /// Moves the caret `delta` rows up (negative) or down.
    fn vertical_by(&mut self, delta: i64, extend: bool, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let ri = self.caret_row();
        let target = (ri as i64 + delta).clamp(0, self.rows.len() as i64 - 1) as usize;
        let goal = match self.goal_x {
            Some(x) => x,
            None => self.x_in_row(ri, self.head),
        };
        let pos = self.pos_at_x(target, goal);
        let end = self.is_wrap_end(target, pos);
        self.move_to(pos, extend, cx);
        self.caret_end = end;
        self.goal_x = Some(goal);
    }

    /// How many rows fit in the view, for Page Up and Page Down.
    fn page_rows(&self) -> i64 {
        let height = self.scroll.bounds().size.height;
        ((height / px(LINE_HEIGHT)) as i64 - 1).max(1)
    }

    fn index_at(&self, p: Point<Pixels>) -> usize {
        if self.rows.is_empty() {
            return 0;
        }
        let rel_y = (p.y - self.origin.y - px(PAD_Y)).max(px(0.0));
        let index = ((rel_y / px(LINE_HEIGHT)) as usize).min(self.rows.len() - 1);
        // In the gutter, which stays put while the text scrolls, the caret goes to the start.
        let x = if p.x < self.view_left + px(self.gutter()) {
            px(0.0)
        } else {
            (p.x - self.origin.x - px(self.gutter())).max(px(0.0))
        };
        self.pos_at_x(index, x)
    }

    /// The start and end of the logical line that holds `pos`, with its line break excluded.
    fn line_span(&self, pos: usize) -> Range<usize> {
        let line = self.line_of(pos);
        let start = self.starts[line];
        start..text_ops::line_end(&self.text, start)
    }

    fn copy_text(&self, cx: &mut Context<Self>) {
        let r = self.range();
        if !r.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[r].to_string()));
        }
    }

    fn indent_unit(&self) -> IndentUnit {
        match prefs::current().fmt_indent {
            FormatIndent::Spaces2 => IndentUnit::Spaces(2),
            FormatIndent::Spaces4 => IndentUnit::Spaces(4),
            FormatIndent::Spaces8 => IndentUnit::Spaces(8),
            FormatIndent::Tab => IndentUnit::Tab,
        }
    }

    // -- actions -------------------------------------------------------------

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        let pos = if r.is_empty() { self.prev_boundary(self.head) } else { r.start };
        self.move_to(pos, false, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        let pos = if r.is_empty() { self.next_boundary(self.head) } else { r.end };
        self.move_to(pos, false, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let pos = self.prev_boundary(self.head);
        self.move_to(pos, true, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let pos = self.next_boundary(self.head);
        self.move_to(pos, true, cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let pos = text_ops::word_left(&self.text, self.head);
        self.move_to(pos, false, cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let pos = text_ops::word_right(&self.text, self.head);
        self.move_to(pos, false, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let pos = text_ops::word_left(&self.text, self.head);
        self.move_to(pos, true, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let pos = text_ops::word_right(&self.text, self.head);
        self.move_to(pos, true, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_by(-1, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_by(1, false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_by(-1, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical_by(1, true, cx);
    }

    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        let n = -self.page_rows();
        self.vertical_by(n, false, cx);
    }

    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        let n = self.page_rows();
        self.vertical_by(n, false, cx);
    }

    fn select_page_up(&mut self, _: &SelectPageUp, _: &mut Window, cx: &mut Context<Self>) {
        let n = -self.page_rows();
        self.vertical_by(n, true, cx);
    }

    fn select_page_down(&mut self, _: &SelectPageDown, _: &mut Window, cx: &mut Context<Self>) {
        let n = self.page_rows();
        self.vertical_by(n, true, cx);
    }

    /// Home on a wrapped row that is not the first of its line goes to the start of that
    /// row. Otherwise it is the first non-blank character of the line; a second press goes
    /// to column 0.
    fn home_target(&self) -> usize {
        let row = self.rows[self.caret_row()];
        if !row.first && self.head > row.start {
            return row.start;
        }
        self.line_home_target()
    }

    /// The first non-blank character of the logical line, or its start when already there.
    fn line_home_target(&self) -> usize {
        let span = self.line_span(self.head);
        let first_text = span.start + text_ops::leading_ws(&self.text[span.clone()]).len();
        if self.head == first_text {
            span.start
        } else {
            first_text
        }
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let pos = self.home_target();
        self.move_to(pos, false, cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        let pos = self.home_target();
        self.move_to(pos, true, cx);
    }

    /// End on a wrapped row that is not the last of its line goes to the end of that row.
    /// Otherwise it goes to the end of the logical line.
    fn end_target(&self) -> (usize, bool) {
        let ri = self.caret_row();
        let row = self.rows[ri];
        let not_last = self.rows.get(ri + 1).is_some_and(|n| n.line == row.line);
        if not_last && self.head < row.end {
            (row.end, true)
        } else {
            (self.line_span(self.head).end, false)
        }
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let (pos, row_end) = self.end_target();
        self.move_to(pos, false, cx);
        self.caret_end = row_end;
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        let (pos, row_end) = self.end_target();
        self.move_to(pos, true, cx);
        self.caret_end = row_end;
    }

    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, false, cx);
    }

    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.text.len();
        self.move_to(end, false, cx);
    }

    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, true, cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.text.len();
        self.move_to(end, true, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.head = self.text.len();
        self.goal_x = None;
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        if !r.is_empty() {
            self.replace(r, "", cx);
        } else if self.head > 0 {
            let start = self.prev_boundary(self.head);
            self.replace(start..self.head, "", cx);
        }
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        if !r.is_empty() {
            self.replace(r, "", cx);
        } else if self.head < self.text.len() {
            let end = self.next_boundary(self.head);
            self.replace(self.head..end, "", cx);
        }
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        if !r.is_empty() {
            self.replace(r, "", cx);
        } else {
            let start = text_ops::word_left(&self.text, self.head);
            self.replace(start..self.head, "", cx);
        }
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        if !r.is_empty() {
            self.replace(r, "", cx);
        } else {
            let end = text_ops::word_right(&self.text, self.head);
            self.replace(self.head..end, "", cx);
        }
    }

    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        // The new line starts with the indentation of the line the caret is on.
        let span = self.line_span(self.head);
        let indent = text_ops::leading_ws(&self.text[span]).to_string();
        let r = self.range();
        self.replace(r, &format!("\n{indent}"), cx);
    }

    fn indent_lines(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        let plan = text_ops::indent(&self.text, self.anchor, self.head, false, self.indent_unit());
        self.apply(plan, Kind::Other, true, cx);
    }

    fn outdent_lines(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        let plan = text_ops::indent(&self.text, self.anchor, self.head, true, self.indent_unit());
        self.apply(plan, Kind::Other, true, cx);
    }

    fn copy_up(&mut self, _: &CopyUp, _: &mut Window, cx: &mut Context<Self>) {
        let plan = text_ops::copy_lines(&self.text, self.anchor, self.head, false);
        self.apply(plan, Kind::Other, true, cx);
    }

    fn copy_down(&mut self, _: &CopyDown, _: &mut Window, cx: &mut Context<Self>) {
        let plan = text_ops::copy_lines(&self.text, self.anchor, self.head, true);
        self.apply(plan, Kind::Other, true, cx);
    }

    fn move_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(plan) = text_ops::move_lines(&self.text, self.anchor, self.head, false) {
            self.apply(plan, Kind::Other, true, cx);
        }
    }

    fn move_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(plan) = text_ops::move_lines(&self.text, self.anchor, self.head, true) {
            self.apply(plan, Kind::Other, true, cx);
        }
    }

    fn delete_lines(&mut self, _: &DeleteLines, _: &mut Window, cx: &mut Context<Self>) {
        let plan = text_ops::delete_lines(&self.text, self.anchor, self.head);
        self.apply(plan, Kind::Other, true, cx);
    }

    fn toggle_comment(&mut self, _: &ToggleComment, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(plan) = text_ops::toggle_comment(&self.text, self.anchor, self.head, self.syntax) {
            self.apply(plan, Kind::Other, true, cx);
        }
    }

    fn toggle_wrap(&mut self, _: &ToggleWrap, _: &mut Window, cx: &mut Context<Self>) {
        prefs::update(|p| p.editor_wrap = !p.editor_wrap);
        self.wrap = prefs::current().editor_wrap;
        self.scroll.set_offset(point(px(0.0), self.scroll.offset().y));
        self.rows = Rc::new(build_rows(&self.text, &self.starts, self.wrap, self.cols));
        self.scroll_pending = true;
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_text(cx);
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_text(cx);
        let r = self.range();
        if !r.is_empty() {
            self.replace(r, "", cx);
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let r = self.range();
            self.replace(r, &text.replace("\r\n", "\n"), cx);
        }
    }

    fn undo_edit(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.undo(cx);
    }

    fn redo_edit(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.redo(cx);
    }

    /// Undoes the last edit, as Ctrl+Z does. Also run by Edit > Undo for a source view.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if let Some((anchor, head)) = self.history.undo(&mut self.text) {
            self.restore(anchor, head, cx);
        }
    }

    /// Redoes the last undone edit, as Ctrl+Y does. Also run by Edit > Redo.
    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if self.read_only {
            return;
        }
        if let Some((anchor, head)) = self.history.redo(&mut self.text) {
            self.restore(anchor, head, cx);
        }
    }

    fn restore(&mut self, anchor: usize, head: usize, cx: &mut Context<Self>) {
        self.changed();
        self.anchor = anchor.min(self.text.len());
        self.head = head.min(self.text.len());
        self.goal_x = None;
        self.caret_end = false;
        self.scroll_pending = true;
        cx.emit(EditorChanged);
        cx.notify();
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        let idx = self.index_at(ev.position);
        self.selecting = true;
        self.goal_x = None;
        self.caret_end = false;
        match ev.click_count {
            0 | 1 => {
                if ev.modifiers.shift {
                    self.head = idx;
                } else {
                    self.anchor = idx;
                    self.head = idx;
                }
                self.drag = None;
            }
            2 => {
                let word = text_ops::word_at(&self.text, idx);
                self.anchor = word.start;
                self.head = word.end;
                self.drag = Some((word, false));
            }
            _ => {
                // Three or more clicks select the whole line, with its line break.
                let line = self.line_of(idx);
                let start = self.starts[line];
                let end = self.starts.get(line + 1).copied().unwrap_or(self.text.len());
                self.anchor = start;
                self.head = end;
                self.drag = Some((start..end, true));
            }
        }
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting {
            return;
        }
        let idx = self.index_at(ev.position);
        match self.drag.clone() {
            Some((unit, by_line)) => {
                // Extend by whole words or lines from the unit the click selected.
                let here = if by_line {
                    let line = self.line_of(idx);
                    let start = self.starts[line];
                    start..self.starts.get(line + 1).copied().unwrap_or(self.text.len())
                } else {
                    text_ops::word_at(&self.text, idx)
                };
                if idx >= unit.start {
                    self.anchor = unit.start;
                    self.head = here.end.max(unit.end);
                } else {
                    self.anchor = unit.end;
                    self.head = here.start.min(unit.start);
                }
            }
            None => self.head = idx,
        }
        cx.notify();
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let plain_click = self.selecting && self.range().is_empty();
        self.selecting = false;
        self.drag = None;
        if plain_click && self.read_only {
            cx.emit(LineClicked(self.line_of(self.head)));
        }
    }

    // -- utf-16 helpers for the input handler -------------------------------

    fn to_utf16(&self, byte: usize) -> usize {
        self.text[..byte].encode_utf16().count()
    }

    fn from_utf16(&self, units: usize) -> usize {
        let mut count = 0;
        for (i, c) in self.text.char_indices() {
            if count >= units {
                return i;
            }
            count += c.len_utf16();
        }
        self.text.len()
    }
}

/// Whether an edit of `new_text` at byte `at` closes the group of typing before it: a
/// line break, or a space after a word.
fn ends_group_at(text: &str, at: usize, new_text: &str) -> bool {
    new_text.contains('\n')
        || (new_text.chars().any(char::is_whitespace)
            && text[..at].chars().next_back().is_some_and(|c| !c.is_whitespace()))
}

impl Focusable for RawEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for RawEditor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let start = self.from_utf16(range_utf16.start);
        let end = self.from_utf16(range_utf16.end);
        actual_range.replace(self.to_utf16(start)..self.to_utf16(end));
        Some(self.text[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let r = self.range();
        Some(UTF16Selection {
            range: self.to_utf16(r.start)..self.to_utf16(r.end),
            reversed: self.head < self.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = match range_utf16 {
            Some(r) => self.from_utf16(r.start)..self.from_utf16(r.end),
            None => self.range(),
        };
        self.type_text(range, new_text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Composition is not shown in the raw view; the text is committed as typed.
        self.replace_text_in_range(range_utf16, new_text, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let start = self.from_utf16(range_utf16.start);
        let ri = self.row_of(start);
        let x = self.x_in_row(ri, start);
        let y = bounds.top() + px(PAD_Y) + px(LINE_HEIGHT) * ri as f32;
        Some(Bounds::new(
            point(bounds.left() + px(GUTTER) + x, y),
            size(px(2.0), px(LINE_HEIGHT)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.to_utf16(self.index_at(p)))
    }
}

// ---------------------------------------------------------------------------
// Painting
// ---------------------------------------------------------------------------

/// Where the caret goes when the text changes from `old` to `new` from outside the
/// editor: the same line and column when that line still exists, otherwise the end.
fn place_after_replace(old: &str, head: usize, new: &str) -> usize {
    let head = head.min(old.len());
    let line = old[..head].matches('\n').count();
    let column = head - old[..head].rfind('\n').map_or(0, |i| i + 1);
    let lines: Vec<&str> = new.split_inclusive('\n').collect();
    if line >= lines.len() {
        return new.len();
    }
    let start: usize = lines[..line].iter().map(|l| l.len()).sum();
    let body = lines[line].trim_end_matches('\n');
    let mut at = start + column.min(body.len());
    while !new.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn text_run(len: usize, font: &Font, color: Hsla) -> TextRun {
    TextRun {
        len,
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

/// The colour of a token.
fn token_color(tok: Tok) -> u32 {
    match tok {
        Tok::Text => TEXT,
        Tok::Bracket | Tok::Meta => 0x808080,
        Tok::TagName => TAG,
        Tok::Attr | Tok::Property => 0x9cdcfe,
        Tok::Value | Tok::Str => 0xce9178,
        Tok::Comment => 0x6a9955,
        Tok::Entity | Tok::Selector => 0xd7ba7d,
        Tok::Keyword => 0xc586c0,
        Tok::Number => 0xb5cea8,
        Tok::Func => 0xdcdcaa,
        Tok::Error => theme::ERROR,
        Tok::Warning => theme::WARNING,
    }
}

/// The text of one row, where it starts in the source, and the indent drawn before it.
#[derive(Clone, Copy)]
struct RowText<'a> {
    text: &'a str,
    start: usize,
    pad: usize,
}

/// The colour runs for one row. The runs cover the row's shown text (the indent, then the
/// text with tabs expanded), so their lengths add up to its length.
fn runs_for(marks: &Marks, row: &RowText, shown: &str, font: &Font) -> Vec<TextRun> {
    let RowText { text: row, start: row_start, pad } = *row;
    let row_end = row_start + row.len();
    let mut runs = Vec::new();
    if pad > 0 {
        runs.push(text_run(pad, font, rgb(TEXT).into()));
    }
    let mut k = marks.partition_point(|(at, _)| *at <= row_start).saturating_sub(1);
    let mut pos = row_start;
    while pos < row_end {
        let tok = marks.get(k).map_or(Tok::Text, |m| m.1);
        let next = marks.get(k + 1).map_or(usize::MAX, |m| m.0);
        let seg_end = next.min(row_end);
        if seg_end > pos {
            let from = pad + text_ops::shown_index_from(row, pos - row_start, pad);
            let to = pad + text_ops::shown_index_from(row, seg_end - row_start, pad);
            let color: Hsla = rgb(token_color(tok)).into();
            runs.push(text_run(to - from, font, color));
        }
        pos = seg_end;
        k += 1;
    }
    if runs.is_empty() {
        runs.push(text_run(shown.len(), font, rgb(TEXT).into()));
    }
    runs
}

/// The canvas that lays out and paints the source rows.
struct Canvas {
    editor: Entity<RawEditor>,
}

impl IntoElement for Canvas {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

struct Painted {
    rows: Rc<Vec<RowSpan>>,
    shaped: Rc<Vec<ShapedLine>>,
    numbers: Rc<Vec<ShapedLine>>,
}

impl Element for Canvas {
    type RequestLayoutState = ();
    type PrepaintState = Painted;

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
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let e = self.editor.read(cx);
        let mut style = Style::default();
        style.size.height = px(e.rows.len().max(1) as f32 * LINE_HEIGHT + PAD_Y * 2.0).into();
        if e.wrap {
            style.size.width = relative(1.).into();
        } else {
            // As wide as the widest row, and never narrower than the view.
            style.size.width = e.content_width.into();
            style.min_size.width = relative(1.).into();
        }
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Painted {
        let font = font("Consolas");
        let font_size = px(FONT_SIZE);
        let wrap = self.editor.read(cx).always_wrap || prefs::current().editor_wrap;

        // Columns per row when wrapping: the width of the canvas over the width of a digit.
        let digit = window
            .text_system()
            .shape_line(
                "0".into(),
                font_size,
                &[text_run(1, &font, rgb(TEXT).into())],
                None,
            )
            .width;
        let cols = if wrap && digit > px(0.0) {
            let usable = bounds.size.width - px(self.editor.read(cx).gutter() + EDGE);
            ((usable / digit).floor() as usize).max(10)
        } else {
            0
        };

        let (rev, span_changed) = {
            let e = self.editor.read(cx);
            (e.rev, e.wrap != wrap || e.cols != cols)
        };
        if span_changed {
            // Rows depend on the wrapping: rebuild them, and draw again next frame, since the
            // canvas height was set before this frame's rows were known.
            self.editor.update(cx, |e, _| {
                e.wrap = wrap;
                e.cols = cols;
                e.rows = Rc::new(build_rows(&e.text, &e.starts, wrap, cols));
            });
            window.refresh();
        }

        let reuse = self.editor.read(cx).laid_out == Some((rev, wrap, cols));
        if reuse {
            let e = self.editor.read(cx);
            return Painted {
                rows: e.rows.clone(),
                shaped: e.shaped.clone(),
                numbers: e.numbers.clone(),
            };
        }

        // Unchanged text keeps the shaped rows from the last frame; only a change to the
        // text (or to the wrapping) is shaped again.
        let (text, rows, starts, syntax, numbered) = {
            let e = self.editor.read(cx);
            (e.text.clone(), e.rows.clone(), e.starts.clone(), e.syntax, e.numbered)
        };
        let marks = Rc::new(syntax::marks(syntax, &text));
        let mut shaped = Vec::with_capacity(rows.len());
        let mut widest = px(0.0);
        for row in rows.iter() {
            let line = &text[row.start..row.end];
            let shown = format!("{}{}", " ".repeat(row.pad), text_ops::shown_from(line, row.pad));
            let shown: SharedString = if shown.is_empty() { " ".into() } else { shown.into() };
            let text_row = RowText { text: line, start: row.start, pad: row.pad };
            let runs = runs_for(&marks, &text_row, &shown, &font);
            let s = window.text_system().shape_line(shown, font_size, &runs, None);
            widest = widest.max(s.width);
            shaped.push(s);
        }
        let count = if numbered { starts.len() } else { 0 };
        let mut numbers = Vec::with_capacity(count);
        for n in 0..count {
            let label: SharedString = (n + 1).to_string().into();
            let runs = [text_run(label.len(), &font, rgb(NUMBER).into())];
            numbers.push(window.text_system().shape_line(label, font_size, &runs, None));
        }
        let rows = Rc::new(rows.to_vec());
        let shaped = Rc::new(shaped);
        let numbers = Rc::new(numbers);
        self.editor.update(cx, |e, _| {
            e.marks = marks;
            e.shaped = shaped.clone();
            e.numbers = numbers.clone();
            e.content_width = widest + px(e.gutter() + EDGE * 2.0);
            e.laid_out = Some((rev, wrap, cols));
        });
        Painted { rows, shaped, numbers }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        painted: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus_handle.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);

        let line_h = px(LINE_HEIGHT);
        let gutter = self.editor.read(cx).gutter();
        let text_x = bounds.left() + px(gutter);
        let top = bounds.top() + px(PAD_Y);
        let view = self.editor.read(cx).scroll.bounds();
        let (wrap, range, head, scroll_pending) = {
            let e = self.editor.read(cx);
            (e.wrap, e.range(), e.head, e.scroll_pending)
        };
        // The gutter stays at the left of the view while the text scrolls sideways.
        self.editor.update(cx, |e, _| {
            e.origin = bounds.origin;
            e.view_left = view.origin.x;
        });
        let caret_row = self.editor.read(cx).caret_row();

        // Keep the caret on screen after keyboard moves and edits.
        let scroll = self.editor.read(cx).scroll.clone();
        let offset = scroll.offset();
        if wrap && offset.x != px(0.0) {
            scroll.set_offset(point(px(0.0), offset.y));
        }
        if scroll_pending {
            let caret_x = text_x + self.editor.read(cx).x_in_row(caret_row, head);
            let caret_y = top + line_h * caret_row as f32;
            let mut dy = px(0.0);
            if caret_y < view.origin.y {
                dy = view.origin.y - caret_y;
            } else if caret_y + line_h > view.origin.y + view.size.height {
                dy = (view.origin.y + view.size.height) - (caret_y + line_h);
            }
            let mut dx = px(0.0);
            if !wrap {
                let left = view.origin.x + px(gutter + MARGIN);
                let right = view.origin.x + view.size.width - px(MARGIN);
                if caret_x < left {
                    dx = left - caret_x;
                } else if caret_x > right {
                    dx = right - caret_x;
                }
            }
            if dx != px(0.0) || dy != px(0.0) {
                scroll.set_offset(point(offset.x + dx, offset.y + dy));
            }
            self.editor.update(cx, |e, _| e.scroll_pending = false);
        }

        // Gutter background.
        if gutter > 0.0 {
            window.paint_quad(fill(
                Bounds::new(
                    point(view.origin.x, bounds.top()),
                    size(px(gutter - 8.0), bounds.size.height),
                ),
                rgb(0x252526),
            ));
        }

        // Selection and caret are geometry, so they are worked out while the editor is
        // borrowed, and painted after.
        let (selection, caret) = {
            let e = self.editor.read(cx);
            let mut quads = Vec::new();
            if !range.is_empty() {
                for (ri, row) in e.rows.iter().enumerate() {
                    let row_y = top + line_h * ri as f32;
                    let last_of_line = e.rows.get(ri + 1).is_none_or(|next| next.line != row.line);
                    let lo = range.start.max(row.start);
                    let hi = range.end.min(row.end);
                    let breaks = last_of_line && range.end > row.end && range.start <= row.end;
                    if lo < hi || (lo == hi && breaks && range.start <= row.end) {
                        let x0 = e.x_in_row(ri, lo);
                        let mut x1 = e.x_in_row(ri, hi);
                        if breaks {
                            // The selection runs over the line break: show it as a space.
                            x1 += px(8.0);
                        }
                        quads.push(Bounds::from_corners(
                            point(text_x + x0, row_y),
                            point(text_x + x1, row_y + line_h),
                        ));
                    }
                }
            }
            let caret = (range.is_empty() && focus.is_focused(window)).then(|| {
                let x = e.x_in_row(caret_row, head);
                Bounds::new(
                    point(text_x + x, top + line_h * caret_row as f32),
                    size(px(2.0), line_h),
                )
            });
            (quads, caret)
        };

        // Only rows inside the visible part of the window are painted. A long chapter is
        // mostly out of view, and painting it all each frame made scrolling slow.
        let clip = window.content_mask().bounds;
        let (clip_top, clip_bottom) = (clip.origin.y, clip.origin.y + clip.size.height);
        let visible = |y: Pixels| y + line_h >= clip_top && y <= clip_bottom;

        // The text, the selection and the caret are clipped to the right of the gutter.
        let text_clip = Bounds::new(
            point(view.origin.x + px(gutter), clip.origin.y),
            size(view.size.width - px(gutter), clip.size.height),
        );
        let rows = painted.rows.clone();
        let shaped = painted.shaped.clone();
        window.with_content_mask(Some(ContentMask { bounds: text_clip }), |window| {
            for quad in selection {
                window.paint_quad(fill(quad, rgba(SELECTION << 8 | 0xff)));
            }
            if let Some(caret) = caret {
                window.paint_quad(fill(caret, rgb(CARET)));
            }
            for (ri, _) in rows.iter().enumerate() {
                let y = top + line_h * ri as f32;
                if !visible(y) {
                    continue;
                }
                if let Some(line) = shaped.get(ri) {
                    let _ = line.paint(point(text_x, y), line_h, window, cx);
                }
            }
        });

        // Line numbers, in the gutter, on the first row of each line.
        for (ri, row) in rows.iter().enumerate() {
            let y = top + line_h * ri as f32;
            if !row.first || !visible(y) {
                continue;
            }
            if let Some(number) = painted.numbers.get(row.line) {
                let _ = number.paint(point(view.origin.x + px(8.0), y), line_h, window, cx);
            }
        }
    }
}

impl Render for RawEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("RawEditor")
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
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_page_up))
            .on_action(cx.listener(Self::select_page_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::indent_lines))
            .on_action(cx.listener(Self::outdent_lines))
            .on_action(cx.listener(Self::copy_up))
            .on_action(cx.listener(Self::copy_down))
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::delete_lines))
            .on_action(cx.listener(Self::toggle_comment))
            .on_action(cx.listener(Self::toggle_wrap))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo_edit))
            .on_action(cx.listener(Self::redo_edit))
            .child(
                div()
                    .id("raw-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_move(cx.listener(Self::mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
                    .child(Canvas {
                        editor: cx.entity(),
                    }),
            )
    }
}

#[cfg(test)]
mod place_tests {
    use super::place_after_replace;

    #[test]
    fn keeps_line_and_column_when_the_line_is_still_there() {
        let old = "one\ntwo words\nthree\n";
        let head = old.find("words").unwrap();
        assert_eq!(place_after_replace(old, head, "zero\nalpha beta\nomega\n"), 9);
    }

    #[test]
    fn clamps_to_a_shorter_line() {
        let old = "one\nlong line here\n";
        let head = 4 + 10;
        assert_eq!(place_after_replace(old, head, "one\nhi\n"), 4 + 2);
    }

    #[test]
    fn goes_to_the_end_when_the_line_is_gone() {
        let old = "a\nb\nc\n";
        let head = old.find('c').unwrap();
        assert_eq!(place_after_replace(old, head, "a\n"), 2);
        assert_eq!(place_after_replace(old, head, ""), 0);
    }

    #[test]
    fn unchanged_text_keeps_the_place() {
        let text = "x\ny";
        assert_eq!(place_after_replace(text, 2, text), 2);
    }
}

#[cfg(test)]
mod edit_tests {
    //! The editor's commands, run on a real editor in a test window. Indentation uses the
    //! user's indent setting, so these tests check round trips rather than exact widths.
    use super::*;
    use gpui::{TestAppContext, WindowHandle};

    fn editor(cx: &mut TestAppContext, text: &str, syntax: Syntax) -> WindowHandle<RawEditor> {
        let text = text.to_string();
        cx.add_window(move |_, cx| {
            let mut e = RawEditor::new(cx, text);
            e.set_syntax(syntax);
            e
        })
    }

    fn text_of(cx: &mut TestAppContext, ed: &WindowHandle<RawEditor>) -> String {
        ed.read_with(cx, |e, _| e.text().to_string()).unwrap()
    }

    fn select(cx: &mut TestAppContext, ed: &WindowHandle<RawEditor>, anchor: usize, head: usize) {
        ed.update(cx, |e, _, _| {
            e.anchor = anchor;
            e.head = head;
        })
        .unwrap();
    }

    fn caret(cx: &mut TestAppContext, ed: &WindowHandle<RawEditor>) -> (usize, usize) {
        ed.read_with(cx, |e, _| (e.anchor, e.head)).unwrap()
    }

    fn run(cx: &mut TestAppContext, ed: &WindowHandle<RawEditor>, f: impl FnOnce(&mut RawEditor, &mut Window, &mut Context<RawEditor>)) {
        ed.update(cx, |e, window, cx| f(e, window, cx)).unwrap();
    }

    fn log_editor(cx: &mut TestAppContext, text: &str) -> WindowHandle<RawEditor> {
        let text = text.to_string();
        cx.add_window(move |_, cx| RawEditor::new_log(cx, text))
    }

    #[gpui::test]
    fn a_log_panel_refuses_edits_but_keeps_its_selection(cx: &mut TestAppContext) {
        let ed = log_editor(cx, "one\ntwo\n");
        select(cx, &ed, 0, 3);
        run(cx, &ed, |e, _, cx| e.replace(0..3, "x", cx));
        run(cx, &ed, |e, w, cx| e.indent_lines(&Indent, w, cx));
        run(cx, &ed, |e, _, cx| e.undo(cx));
        assert_eq!(text_of(cx, &ed), "one\ntwo\n");
        assert_eq!(caret(cx, &ed), (0, 3));
    }

    #[gpui::test]
    fn appended_log_text_keeps_a_selection_and_follows_an_empty_caret(cx: &mut TestAppContext) {
        let ed = log_editor(cx, "one\ntwo\n");
        select(cx, &ed, 0, 3);
        run(cx, &ed, |e, _, cx| e.append_log("three\n", cx));
        assert_eq!(text_of(cx, &ed), "one\ntwo\nthree\n");
        assert_eq!(caret(cx, &ed), (0, 3));

        select(cx, &ed, 4, 4);
        run(cx, &ed, |e, _, cx| e.append_log("four\n", cx));
        // Without a painted layout the view counts as at the bottom, so an empty selection follows.
        let len = text_of(cx, &ed).len();
        assert_eq!(caret(cx, &ed), (len, len), "an empty selection follows the new text");
    }

    #[gpui::test]
    fn set_log_text_keeps_the_selection_inside_the_new_text(cx: &mut TestAppContext) {
        let ed = log_editor(cx, "one\ntwo\nthree\n");
        select(cx, &ed, 8, 13);
        run(cx, &ed, |e, _, cx| e.set_log_text("one\n".to_string(), cx));
        assert_eq!(caret(cx, &ed), (4, 4));
    }

    #[gpui::test]
    fn tab_and_shift_tab_round_trip_the_selected_lines(cx: &mut TestAppContext) {
        let ed = editor(cx, "one\ntwo\nthree\n", Syntax::Plain);
        select(cx, &ed, 0, 7);
        run(cx, &ed, |e, w, cx| e.indent_lines(&Indent, w, cx));
        let indented = text_of(cx, &ed);
        assert!(indented.starts_with(' ') || indented.starts_with('\t'), "{indented:?}");
        assert!(indented.contains("\n") && indented.lines().nth(1).unwrap().starts_with([' ', '\t']));
        assert!(indented.lines().nth(2).unwrap().starts_with("three"), "the line the selection stops short of is not touched");
        run(cx, &ed, |e, w, cx| e.outdent_lines(&Outdent, w, cx));
        assert_eq!(text_of(cx, &ed), "one\ntwo\nthree\n");
    }

    #[gpui::test]
    fn copy_down_puts_the_copy_below_and_the_selection_on_it(cx: &mut TestAppContext) {
        let ed = editor(cx, "one\ntwo\n", Syntax::Plain);
        select(cx, &ed, 5, 5);
        run(cx, &ed, |e, w, cx| e.copy_down(&CopyDown, w, cx));
        assert_eq!(text_of(cx, &ed), "one\ntwo\ntwo\n");
        assert_eq!(caret(cx, &ed), (9, 9));
    }

    #[gpui::test]
    fn moving_and_deleting_lines(cx: &mut TestAppContext) {
        let ed = editor(cx, "one\ntwo\nthree\n", Syntax::Plain);
        select(cx, &ed, 4, 4);
        run(cx, &ed, |e, w, cx| e.move_down(&MoveDown, w, cx));
        assert_eq!(text_of(cx, &ed), "one\nthree\ntwo\n");
        run(cx, &ed, |e, w, cx| e.delete_lines(&DeleteLines, w, cx));
        assert_eq!(text_of(cx, &ed), "one\nthree\n");
    }

    #[gpui::test]
    fn undo_and_redo_restore_typing_in_groups(cx: &mut TestAppContext) {
        let ed = editor(cx, "", Syntax::Plain);
        ed.update(cx, |e, w, cx| {
            // Typing arrives one character at a time.
            for c in "hello world".chars() {
                e.replace_text_in_range(None, &c.to_string(), w, cx);
            }
        })
        .unwrap();
        assert_eq!(text_of(cx, &ed), "hello world");
        ed.update(cx, |e, _, cx| e.undo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "hello ", "the word after the space is one step");
        ed.update(cx, |e, _, cx| e.undo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "");
        ed.update(cx, |e, _, cx| e.redo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "hello ", "one redo brings back the first group");
        ed.update(cx, |e, _, cx| e.redo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "hello world");
    }

    #[gpui::test]
    fn a_new_edit_clears_redo(cx: &mut TestAppContext) {
        let ed = editor(cx, "a", Syntax::Plain);
        select(cx, &ed, 1, 1);
        ed.update(cx, |e, w, cx| e.replace_text_in_range(None, "b", w, cx)).unwrap();
        ed.update(cx, |e, _, cx| e.undo(cx)).unwrap();
        ed.update(cx, |e, w, cx| e.replace_text_in_range(None, "c", w, cx)).unwrap();
        ed.update(cx, |e, _, cx| e.redo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "ac", "the undone edit cannot come back");
    }

    #[gpui::test]
    fn enter_keeps_the_indent_of_the_line(cx: &mut TestAppContext) {
        let ed = editor(cx, "  alpha", Syntax::Plain);
        select(cx, &ed, 7, 7);
        run(cx, &ed, |e, w, cx| e.newline(&Newline, w, cx));
        assert_eq!(text_of(cx, &ed), "  alpha\n  ");
        assert_eq!(caret(cx, &ed), (10, 10));
    }

    #[gpui::test]
    fn typing_a_gt_closes_the_tag_in_markup(cx: &mut TestAppContext) {
        let ed = editor(cx, "<p><div", Syntax::Xhtml);
        select(cx, &ed, 7, 7);
        ed.update(cx, |e, w, cx| e.replace_text_in_range(None, ">", w, cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "<p><div></div>");
        assert_eq!(caret(cx, &ed), (8, 8), "the caret sits between the tags");
        ed.update(cx, |e, _, cx| e.undo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "<p><div", "one undo removes the tag and its closing tag");
    }

    #[gpui::test]
    fn a_gt_does_not_close_a_tag_outside_markup(cx: &mut TestAppContext) {
        let ed = editor(cx, "<div", Syntax::Plain);
        select(cx, &ed, 4, 4);
        ed.update(cx, |e, w, cx| e.replace_text_in_range(None, ">", w, cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "<div>");
    }

    #[gpui::test]
    fn ctrl_slash_comments_the_line_in_its_language(cx: &mut TestAppContext) {
        let ed = editor(cx, "let x = 1;", Syntax::Rhai);
        select(cx, &ed, 0, 0);
        run(cx, &ed, |e, w, cx| e.toggle_comment(&ToggleComment, w, cx));
        assert_eq!(text_of(cx, &ed), "// let x = 1;");
        run(cx, &ed, |e, w, cx| e.toggle_comment(&ToggleComment, w, cx));
        assert_eq!(text_of(cx, &ed), "let x = 1;");
    }

    #[gpui::test]
    fn word_and_document_moves(cx: &mut TestAppContext) {
        let ed = editor(cx, "alpha beta\ngamma", Syntax::Plain);
        select(cx, &ed, 0, 0);
        run(cx, &ed, |e, w, cx| e.word_right(&WordRight, w, cx));
        assert_eq!(caret(cx, &ed), (5, 5));
        run(cx, &ed, |e, w, cx| e.doc_end(&DocEnd, w, cx));
        assert_eq!(caret(cx, &ed), (16, 16));
        run(cx, &ed, |e, w, cx| e.word_left(&WordLeft, w, cx));
        assert_eq!(caret(cx, &ed), (11, 11));
        run(cx, &ed, |e, w, cx| e.doc_start(&DocStart, w, cx));
        assert_eq!(caret(cx, &ed), (0, 0));
    }

    #[gpui::test]
    fn replace_all_is_one_undo_step(cx: &mut TestAppContext) {
        let ed = editor(cx, "keep this", Syntax::Plain);
        ed.update(cx, |e, _, cx| e.replace_all("keep that".to_string(), cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "keep that");
        ed.update(cx, |e, _, cx| e.undo(cx)).unwrap();
        assert_eq!(text_of(cx, &ed), "keep this");
    }
}
