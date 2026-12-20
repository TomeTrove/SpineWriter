//! The raw source editor: a multi-line monospace editor for XHTML.
//!
//! Lines are not wrapped, so every line number is a visible line. Tags are
//! coloured with a small highlighter. Typing arrives through GPUI's input
//! handler, the same path the rich editor uses.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    actions, div, fill, font, point, prelude::*, px, relative, rgb, rgba, size, App, Bounds,
    ClipboardItem, Context, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, Focusable, GlobalElementId, Hsla, InspectorElementId, IntoElement, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollHandle, ShapedLine, SharedString, Style, TextRun, UTF16Selection, Window,
};

use super::EditorChanged;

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
        SelectAll,
        Backspace,
        Delete,
        Newline,
        Copy,
        Cut,
        Paste,
        Undo,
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
        KeyBinding::new("ctrl-a", SelectAll, ctx),
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("enter", Newline, ctx),
        KeyBinding::new("ctrl-c", Copy, ctx),
        KeyBinding::new("ctrl-x", Cut, ctx),
        KeyBinding::new("ctrl-v", Paste, ctx),
        KeyBinding::new("ctrl-z", Undo, ctx),
    ]);
}

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;
const PAD_Y: f32 = 8.0;
const GUTTER: f32 = 56.0;
const UNDO_LIMIT: usize = 300;
/// The most text the undo history keeps, across all its steps.
const UNDO_BYTES: usize = 64 << 20;

const TEXT: u32 = 0xd4d4d4;
const TAG: u32 = 0x569cd6;
const NUMBER: u32 = 0x6e6e6e;
const CARET: u32 = 0xaeafad;
const SELECTION: u32 = 0x264f78;

/// One source line as shaped for painting and hit-testing.
struct LineLayout {
    /// Byte offsets of the line within the text (the newline is not included).
    start: usize,
    end: usize,
    /// The whole line, used for caret and mouse positions.
    shaped: ShapedLine,
    /// The line in colour, one piece per run of tag or text: `(byte offset in line, piece)`.
    /// GPUI paints a shaped line in one colour, so each piece is shaped on its own.
    pieces: Vec<(usize, ShapedLine)>,
}

pub struct RawEditor {
    focus_handle: FocusHandle,
    text: String,
    /// Selection anchor and caret, as byte offsets.
    anchor: usize,
    head: usize,
    /// Column to keep while moving up and down.
    goal_x: Option<Pixels>,
    selecting: bool,
    undo: Vec<(String, usize, usize)>,
    scroll: ScrollHandle,
    scroll_pending: bool,
    lines: Rc<Vec<LineLayout>>,
    numbers: Rc<Vec<ShapedLine>>,
    /// Counts the changes to `text`. The shaped lines are kept for one revision, so
    /// frames that do not change the text do not shape it again.
    rev: u64,
    /// The revision `lines` and `numbers` were shaped for, if any.
    laid_out: Option<u64>,
    origin: Point<Pixels>,
}

impl gpui::EventEmitter<EditorChanged> for RawEditor {}

impl RawEditor {
    pub fn new(cx: &mut Context<Self>, text: String) -> Self {
        RawEditor {
            focus_handle: cx.focus_handle(),
            text,
            anchor: 0,
            head: 0,
            goal_x: None,
            selecting: false,
            undo: Vec::new(),
            scroll: ScrollHandle::new(),
            scroll_pending: false,
            lines: Rc::new(Vec::new()),
            numbers: Rc::new(Vec::new()),
            rev: 0,
            laid_out: None,
            origin: point(px(0.0), px(0.0)),
        }
    }

    /// The source text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the whole text. Not reported as an edit; undo history is cleared.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text;
        self.rev += 1;
        self.anchor = 0;
        self.head = 0;
        self.goal_x = None;
        self.undo.clear();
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
        self.rev += 1;
        self.anchor = head;
        self.head = head;
        self.goal_x = None;
        self.undo.clear();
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
        let end = self.text.len();
        self.replace(0..end, &text, cx);
        self.anchor = caret;
        self.head = caret;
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

    fn line_count(&self) -> usize {
        self.text.split('\n').count()
    }

    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Replaces `range` with `new_text` and puts the caret after it.
    fn replace(&mut self, range: Range<usize>, new_text: &str, cx: &mut Context<Self>) {
        if self.undo.len() >= UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push((self.text.clone(), self.anchor, self.head));
        // Each step keeps a whole copy of the text, so the steps are also capped by size:
        // a large chapter would otherwise hold hundreds of megabytes of undo history.
        let mut kept: usize = self.undo.iter().map(|(text, _, _)| text.len()).sum();
        while kept > UNDO_BYTES && self.undo.len() > 1 {
            kept -= self.undo.remove(0).0.len();
        }
        self.text.replace_range(range.clone(), new_text);
        self.rev += 1;
        let caret = range.start + new_text.len();
        self.anchor = caret;
        self.head = caret;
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

    /// Index of the layout line that holds byte offset `pos`.
    fn line_of(&self, pos: usize) -> usize {
        self.lines
            .iter()
            .position(|l| pos >= l.start && pos <= l.end)
            .unwrap_or_else(|| self.lines.len().saturating_sub(1))
    }

    fn vertical(&mut self, dir: i32, extend: bool, cx: &mut Context<Self>) {
        if self.lines.is_empty() {
            return;
        }
        let li = self.line_of(self.head);
        let target = (li as i32 + dir).clamp(0, self.lines.len() as i32 - 1) as usize;
        let goal = match self.goal_x {
            Some(x) => x,
            None => {
                let line = &self.lines[li];
                line.shaped.x_for_index(self.head - line.start)
            }
        };
        let line = &self.lines[target];
        let pos = line.start + line.shaped.closest_index_for_x(goal).min(line.end - line.start);
        self.move_to(pos, extend, cx);
        self.goal_x = Some(goal);
    }

    fn index_at(&self, p: Point<Pixels>) -> usize {
        if self.lines.is_empty() {
            return 0;
        }
        let rel_y = (p.y - self.origin.y - px(PAD_Y)).max(px(0.0));
        let index = ((rel_y / px(LINE_HEIGHT)) as usize).min(self.lines.len() - 1);
        let line = &self.lines[index];
        let x = (p.x - self.origin.x - px(GUTTER)).max(px(0.0));
        line.start + line.shaped.closest_index_for_x(x).min(line.end - line.start)
    }

    fn copy_text(&self, cx: &mut Context<Self>) {
        let r = self.range();
        if !r.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[r].to_string()));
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

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1, true, cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let start = self.lines.get(self.line_of(self.head)).map(|l| l.start).unwrap_or(0);
        self.move_to(start, false, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let end = self.lines.get(self.line_of(self.head)).map(|l| l.end).unwrap_or(self.text.len());
        self.move_to(end, false, cx);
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

    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.range();
        self.replace(r, "\n", cx);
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

    /// Undoes the last edit, as Ctrl+Z does. Also run by Edit > Undo for a source view.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some((text, anchor, head)) = self.undo.pop() {
            self.text = text;
            self.rev += 1;
            self.anchor = anchor;
            self.head = head;
            self.scroll_pending = true;
            cx.emit(EditorChanged);
            cx.notify();
        }
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle);
        let idx = self.index_at(ev.position);
        self.selecting = true;
        if ev.modifiers.shift {
            self.head = idx;
        } else {
            self.anchor = idx;
            self.head = idx;
        }
        self.goal_x = None;
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.head = self.index_at(ev.position);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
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
        self.replace(range, new_text, cx);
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
        let li = self.line_of(start);
        let line = self.lines.get(li)?;
        let x = line.shaped.x_for_index(start - line.start);
        let y = bounds.top() + px(PAD_Y) + px(LINE_HEIGHT) * li as f32;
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

/// Splits a line into pieces: `(byte range, is_tag)`. Tags are `<...>`.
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

fn segments(line: &str) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<(Range<usize>, bool)> = Vec::new();
    let mut in_tag = false;
    let mut start = 0;
    for (i, c) in line.char_indices() {
        if c == '<' && !in_tag {
            if i > start {
                out.push((start..i, false));
            }
            start = i;
            in_tag = true;
        } else if c == '>' && in_tag {
            out.push((start..i + 1, true));
            start = i + 1;
            in_tag = false;
        }
    }
    if start < line.len() {
        out.push((start..line.len(), in_tag));
    }
    out
}

/// The canvas that lays out and paints the source lines.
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
    lines: Rc<Vec<LineLayout>>,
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
        let count = self.editor.read(cx).line_count();
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(count as f32 * LINE_HEIGHT + PAD_Y * 2.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Painted {
        // Unchanged text keeps the layout from the last frame; only a change to the text
        // is shaped again. Shaping every line on every frame was the cost of scrolling and
        // of moving the caret in a large chapter.
        let (rev, reuse) = {
            let e = self.editor.read(cx);
            (e.rev, e.laid_out == Some(e.rev))
        };
        if reuse {
            let e = self.editor.read(cx);
            return Painted {
                lines: e.lines.clone(),
                numbers: e.numbers.clone(),
            };
        }

        let font = font("Consolas");
        let font_size = px(FONT_SIZE);
        let text = self.editor.read(cx).text.clone();

        let mut lines = Vec::new();
        let mut numbers = Vec::new();
        let mut start = 0;
        for (n, line) in text.split('\n').enumerate() {
            let end = start + line.len();
            let shown: SharedString = if line.is_empty() { " ".into() } else { line.to_string().into() };
            let plain = [TextRun {
                len: shown.len(),
                font: font.clone(),
                color: rgb(TEXT).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
            let shaped = window.text_system().shape_line(shown, font_size, &plain, None);
            let mut pieces = Vec::new();
            for (range, is_tag) in segments(line) {
                let color: Hsla = rgb(if is_tag { TAG } else { TEXT }).into();
                let piece: SharedString = line[range.clone()].to_string().into();
                let runs = [TextRun {
                    len: piece.len(),
                    font: font.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }];
                let shaped_piece = window.text_system().shape_line(piece, font_size, &runs, None);
                pieces.push((range.start, shaped_piece));
            }
            lines.push(LineLayout {
                start,
                end,
                shaped,
                pieces,
            });

            let num_runs = vec![TextRun {
                len: (n + 1).to_string().len(),
                font: font.clone(),
                color: rgb(NUMBER).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }];
            numbers.push(window.text_system().shape_line(
                (n + 1).to_string().into(),
                font_size,
                &num_runs,
                None,
            ));
            start = end + 1;
        }
        let lines = Rc::new(lines);
        let numbers = Rc::new(numbers);
        self.editor.update(cx, |e, _| {
            e.lines = lines.clone();
            e.numbers = numbers.clone();
            e.laid_out = Some(rev);
        });
        Painted { lines, numbers }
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
        let text_x = bounds.left() + px(GUTTER);
        let top = bounds.top() + px(PAD_Y);
        let (range, head, scroll_pending) = {
            let e = self.editor.read(cx);
            (e.range(), e.head, e.scroll_pending)
        };
        let caret_line = painted
            .lines
            .iter()
            .position(|l| head >= l.start && head <= l.end)
            .unwrap_or(0);

        // Keep the caret on screen after keyboard moves and edits.
        if scroll_pending {
            let scroll = self.editor.read(cx).scroll.clone();
            let view = scroll.bounds();
            let offset = scroll.offset();
            let caret_y = top + line_h * caret_line as f32;
            let mut dy = px(0.0);
            if caret_y < view.origin.y {
                dy = view.origin.y - caret_y;
            } else if caret_y + line_h > view.origin.y + view.size.height {
                dy = (view.origin.y + view.size.height) - (caret_y + line_h);
            }
            if dy != px(0.0) {
                scroll.set_offset(point(offset.x, offset.y + dy));
            }
            self.editor.update(cx, |e, _| e.scroll_pending = false);
        }

        // Gutter background and selection.
        window.paint_quad(fill(
            Bounds::new(bounds.origin, size(px(GUTTER - 8.0), bounds.size.height)),
            rgb(0x252526),
        ));
        // Only lines inside the visible part of the window are painted. A long chapter is
        // mostly out of view, and painting it all each frame made scrolling slow.
        let clip = window.content_mask().bounds;
        let (clip_top, clip_bottom) = (clip.origin.y, clip.origin.y + clip.size.height);
        let visible = |y: Pixels| y + line_h >= clip_top && y <= clip_bottom;
        for (i, line) in painted.lines.iter().enumerate() {
            let y = top + line_h * i as f32;
            if !visible(y) {
                continue;
            }
            if !range.is_empty() && range.start <= line.end && range.end > line.start {
                let from = range.start.max(line.start) - line.start;
                let to = range.end.min(line.end) - line.start;
                let x0 = line.shaped.x_for_index(from);
                let mut x1 = line.shaped.x_for_index(to);
                if range.end > line.end {
                    // The selection runs over the line break: show it as a space.
                    x1 += px(8.0);
                }
                window.paint_quad(fill(
                    Bounds::from_corners(point(text_x + x0, y), point(text_x + x1, y + line_h)),
                    rgba(SELECTION << 8 | 0xff),
                ));
            }
        }

        // Caret.
        if focus.is_focused(window) && range.is_empty() {
            let line = &painted.lines[caret_line];
            let x = line.shaped.x_for_index(head - line.start);
            window.paint_quad(fill(
                Bounds::new(
                    point(text_x + x, top + line_h * caret_line as f32),
                    size(px(2.0), line_h),
                ),
                rgb(CARET),
            ));
        }

        // Text and line numbers.
        for (i, line) in painted.lines.iter().enumerate() {
            let y = top + line_h * i as f32;
            if !visible(y) {
                continue;
            }
            for (offset, piece) in &line.pieces {
                let x = text_x + line.shaped.x_for_index(*offset);
                let _ = piece.paint(point(x, y), line_h, window, cx);
            }
            let _ = painted.numbers[i].paint(point(bounds.left() + px(8.0), y), line_h, window, cx);
        }

        // The layout itself is kept by prepaint, for hit-testing and the input handler.
        self.editor.update(cx, |e, _| {
            e.origin = bounds.origin;
        });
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
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo_edit))
            .child(
                div()
                    .id("raw-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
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
