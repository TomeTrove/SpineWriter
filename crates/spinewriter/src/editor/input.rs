//! Shared text-input core: editable text with a caret, selection, mouse
//! selection, clipboard and IME (composition) support.
//!
//! Single-line by default. A multiline input soft-wraps to its width, grows
//! with its content up to a cap, then scrolls to keep the caret in view.
//! This is the foundation for both the raw XHTML editor and the rich editor.
//! Ported from GPUI's `input` example (gpui 0.2.x).

use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable,
    GlobalElementId, Hsla, InspectorElementId, IntoElement, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, SharedString, Style,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, div, fill,
    hsla, point, prelude::*, px, relative, rgb, rgba, size,
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy,
        Up,
        Down,
        SelectUp,
        SelectDown,
        Newline,
    ]
);

/// How many visual rows a multiline input grows to before it scrolls.
const MAX_ROWS: usize = 8;

/// Registers the key bindings used by [`TextInput`].
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        // Only acted on by multiline inputs; single-line inputs leave these to their parent.
        KeyBinding::new("shift-enter", Newline, Some("TextInput")),
        KeyBinding::new("up", Up, Some("TextInput")),
        KeyBinding::new("down", Down, Some("TextInput")),
        KeyBinding::new("shift-up", SelectUp, Some("TextInput")),
        KeyBinding::new("shift-down", SelectDown, Some("TextInput")),
    ]);
}

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<TextLayout>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    /// How far the text is scrolled, when it is taller than its cap.
    scroll_y: Pixels,
    /// Whether Shift+Enter inserts a line break and the text soft-wraps.
    multiline: bool,
    /// The most visual rows shown before the input scrolls.
    max_rows: usize,
    /// A small single-line style for editing inside a tree row.
    compact: bool,
}

impl TextInput {
    fn build(cx: &mut Context<Self>, placeholder: impl Into<SharedString>, multiline: bool) -> Self {
        TextInput {
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            scroll_y: px(0.),
            multiline,
            max_rows: if multiline { MAX_ROWS } else { 1 },
            compact: false,
        }
    }

    pub fn new(cx: &mut Context<Self>, placeholder: impl Into<SharedString>) -> Self {
        Self::build(cx, placeholder, false)
    }

    /// The same input in the smaller style used inside an explorer row.
    pub fn new_compact(cx: &mut Context<Self>, placeholder: impl Into<SharedString>) -> Self {
        let mut input = Self::build(cx, placeholder, false);
        input.compact = true;
        input
    }

    /// An input where Shift+Enter starts a new line and Enter is left to the owner.
    pub fn new_multiline(cx: &mut Context<Self>, placeholder: impl Into<SharedString>) -> Self {
        Self::build(cx, placeholder, true)
    }

    /// Selects the text from the start up to `end` bytes, so typing replaces only that part.
    pub fn select_prefix(&mut self, end: usize, cx: &mut Context<Self>) {
        self.selected_range = 0..end.min(self.content.len());
        self.selection_reversed = false;
        cx.notify();
    }

    /// The current text.
    pub fn text(&self) -> &str {
        &self.content
    }

    /// True while an IME composition is in progress, so Enter should confirm it rather than send.
    pub fn is_composing(&self) -> bool {
        self.marked_range.is_some()
    }

    /// Replaces the text and selects all of it, so typing overwrites it.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.content = normalize_input(text, self.multiline).into();
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        self.marked_range = None;
        cx.emit(InputChanged);
        cx.notify();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), cx);
        } else {
            self.move_to(self.selected_range.start, cx);
        }
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), cx);
        } else {
            self.move_to(self.selected_range.end, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let offset = if self.multiline { self.row_edge(false) } else { 0 };
        self.move_to(offset, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let offset = if self.multiline { self.row_edge(true) } else { self.content.len() };
        self.move_to(offset, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1, false, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1, false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1, true, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1, true, cx);
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.previous_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.select_to(self.next_boundary(self.cursor_offset()), cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            let text = normalize_input(&text, self.multiline);
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.is_selecting = true;
        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), cx);
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    /// Moves the caret one visual row up (`direction` -1) or down (+1), keeping its x position.
    fn move_vertical(&mut self, direction: i32, extend: bool, cx: &mut Context<Self>) {
        let Some(layout) = self.last_layout.as_ref() else {
            return;
        };
        let caret = layout.position_for_index(self.cursor_offset());
        let target_y = caret.y + layout.line_height * direction as f32;
        // The layout may hold the placeholder while the text is empty, so clamp to the text.
        let offset = if target_y < px(0.) {
            0
        } else if target_y >= layout.height() {
            self.content.len()
        } else {
            layout.index_for_point(point(caret.x, target_y + layout.line_height / 2.)).min(self.content.len())
        };
        if extend {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    /// The offset at the start (or end) of the visual row the caret is on.
    fn row_edge(&self, end: bool) -> usize {
        let Some(layout) = self.last_layout.as_ref() else {
            return self.cursor_offset();
        };
        let caret = layout.position_for_index(self.cursor_offset());
        let y = caret.y + layout.line_height / 2.;
        let x = if end { px(100_000.) } else { px(0.) };
        layout.index_for_point(point(x, y)).min(self.content.len())
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(layout)) = (self.last_bounds.as_ref(), self.last_layout.as_ref()) else {
            return 0;
        };
        if self.content.is_empty() {
            return 0;
        }
        layout.index_for_point(point(
            position.x - bounds.left(),
            position.y - bounds.top() + self.scroll_y,
        ))
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    /// The text to draw: the placeholder while the input is empty.
    fn display_text(&self) -> SharedString {
        if self.content.is_empty() {
            self.placeholder.clone()
        } else {
            self.content.clone()
        }
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }
}

/// Emitted after the text changes, by typing, pasting, deleting or `set_text`.
pub struct InputChanged;

impl gpui::EventEmitter<InputChanged> for TextInput {}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.marked_range.take();
        cx.emit(InputChanged);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content = (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..]).into();
        self.marked_range = (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .map(|r| r.start + range.start..r.end + range.start)
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        cx.emit(InputChanged);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let start = layout.position_for_index(range.start);
        let end = layout.position_for_index(range.end);
        let top = bounds.top() + start.y - self.scroll_y;
        Some(Bounds::from_corners(
            point(bounds.left() + start.x, top),
            point(bounds.left() + end.x, top + layout.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&position)?;
        let layout = self.last_layout.as_ref()?;
        if self.content.is_empty() {
            return Some(0);
        }
        let utf8_index = layout.index_for_point(point(local.x, local.y + self.scroll_y));
        Some(self.offset_to_utf16(utf8_index))
    }
}

/// One logical line (the text between `\n`s), shaped and soft-wrapped.
struct Segment {
    /// Byte offset of the segment's first character in the whole text.
    start: usize,
    len: usize,
    /// `None` for an empty segment, which has no glyphs to shape.
    line: Option<WrappedLine>,
    /// Visual rows the segment takes up (more than 1 only when it wraps).
    rows: usize,
}

/// The whole text as stacked visual rows. Offsets and positions are in the whole
/// text's coordinates, with the origin at its top-left.
struct TextLayout {
    segments: Vec<Segment>,
    line_height: Pixels,
}

impl TextLayout {
    /// Shapes `text` line by line. With `wrap_width` set, lines wrap to that width.
    fn new(
        text: &str,
        runs: &[TextRun],
        font_size: Pixels,
        wrap_width: Option<Pixels>,
        line_height: Pixels,
        window: &Window,
    ) -> Self {
        let mut segments = Vec::new();
        let mut start = 0;
        for part in text.split('\n') {
            let len = part.len();
            let shaped = (!part.is_empty()).then(|| {
                window.text_system().shape_text(
                    part.to_string().into(),
                    font_size,
                    &slice_runs(runs, start, start + len),
                    wrap_width,
                    None,
                )
            });
            let line = shaped
                .and_then(Result::ok)
                .and_then(|lines| lines.into_iter().next());
            let rows = line.as_ref().map_or(1, |line| line.wrap_boundaries().len() + 1);
            segments.push(Segment { start, len, line, rows });
            start += len + 1;
        }
        Self { segments, line_height }
    }

    /// The total height of all rows.
    fn height(&self) -> Pixels {
        self.line_height * self.segments.iter().map(|segment| segment.rows).sum::<usize>() as f32
    }

    /// The top-left corner of the caret for a byte offset.
    fn position_for_index(&self, index: usize) -> Point<Pixels> {
        let last = self.segments.len() - 1;
        let mut top = px(0.);
        for (i, segment) in self.segments.iter().enumerate() {
            if index <= segment.start + segment.len || i == last {
                let local = index.saturating_sub(segment.start).min(segment.len);
                let within = segment
                    .line
                    .as_ref()
                    .and_then(|line| line.position_for_index(local, self.line_height));
                return match within {
                    Some(within) => point(within.x, within.y + top),
                    None => point(px(0.), top),
                };
            }
            top += self.line_height * segment.rows as f32;
        }
        point(px(0.), px(0.))
    }

    /// The byte offset nearest to a point, relative to the top-left of the text.
    fn index_for_point(&self, position: Point<Pixels>) -> usize {
        let last = self.segments.len() - 1;
        let mut top = px(0.);
        for (i, segment) in self.segments.iter().enumerate() {
            let height = self.line_height * segment.rows as f32;
            if position.y < top + height || i == last {
                let Some(line) = segment.line.as_ref() else {
                    return segment.start;
                };
                let local_y = (position.y - top).max(px(0.)).min(height - px(1.));
                let index = line
                    .closest_index_for_position(point(position.x, local_y), self.line_height)
                    .unwrap_or_else(|index| index);
                return segment.start + index.min(segment.len);
            }
            top += height;
        }
        0
    }

    fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let mut top = px(0.);
        for segment in &self.segments {
            if let Some(line) = segment.line.as_ref() {
                line.paint(
                    point(origin.x, origin.y + top),
                    self.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                )
                .unwrap();
            }
            top += self.line_height * segment.rows as f32;
        }
    }
}

/// The part of `runs` that covers the byte range `start..end`, with lengths adjusted to match.
fn slice_runs(runs: &[TextRun], start: usize, end: usize) -> Vec<TextRun> {
    let mut sliced = Vec::new();
    let mut run_start = 0;
    for run in runs {
        let run_end = run_start + run.len;
        let from = run_start.max(start);
        let to = run_end.min(end);
        if from < to {
            sliced.push(TextRun { len: to - from, ..run.clone() });
        }
        run_start = run_end;
    }
    sliced
}

/// Clipboard and set-text input: a single line folds line breaks into spaces,
/// a multiline input keeps them as `\n`.
fn normalize_input(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.replace("\r\n", " ").replace(['\r', '\n'], " ")
    }
}

/// Paints the text, selection, caret and IME underline for a [`TextInput`].
struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    layout: Option<TextLayout>,
    cursor: Option<PaintQuad>,
    selections: Vec<PaintQuad>,
    scroll_y: Pixels,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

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
        let input = self.input.read(cx);
        let text = input.display_text();
        let max_height = window.line_height() * input.max_rows as f32;
        let wrap = input.multiline;
        let text_style = window.text_style();
        let font = text_style.font();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();

        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let layout_id = window.request_measured_layout(style, move |known, available, window, _cx| {
            let width = if wrap {
                known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                })
            } else {
                None
            };
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: hsla(0., 0., 0., 1.),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let layout = TextLayout::new(&text, &[run], font_size, width, line_height, window);
            size(
                width.unwrap_or(px(0.)),
                layout.height().min(max_height).max(line_height),
            )
        });
        (layout_id, ())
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
        let input = self.input.read(cx);
        let display_text = input.display_text();
        let placeholder_shown = input.content.is_empty();
        let selected_range = input.selected_range.clone();
        let cursor_offset = input.cursor_offset();
        let previous_scroll = input.scroll_y;
        let multiline = input.multiline;
        let marked_range = input.marked_range.clone();
        let style = window.text_style();

        let text_color: Hsla = if placeholder_shown {
            rgb(0x9a9a9a).into()
        } else {
            style.color
        };

        let run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if let Some(marked) = marked_range {
            vec![
                TextRun { len: marked.start, ..run.clone() },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun { len: display_text.len() - marked.end, ..run },
            ]
            .into_iter()
            .filter(|r| r.len > 0)
            .collect()
        } else {
            vec![run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let wrap_width = multiline.then_some(bounds.size.width);
        let layout = TextLayout::new(&display_text, &runs, font_size, wrap_width, line_height, window);

        // Keep the caret inside the visible part of the text.
        let caret = layout.position_for_index(cursor_offset);
        let max_scroll = (layout.height() - bounds.size.height).max(px(0.));
        let mut scroll_y = previous_scroll.min(max_scroll).max(px(0.));
        if caret.y < scroll_y {
            scroll_y = caret.y;
        }
        if caret.y + line_height > scroll_y + bounds.size.height {
            scroll_y = caret.y + line_height - bounds.size.height;
        }
        let scroll_y = scroll_y.min(max_scroll).max(px(0.));

        let mut selections = Vec::new();
        let mut cursor = None;
        if selected_range.is_empty() {
            cursor = Some(fill(
                Bounds::new(
                    point(bounds.left() + caret.x, bounds.top() + caret.y - scroll_y),
                    size(px(2.), line_height),
                ),
                hsla(0., 0., 0.95, 1.),
            ));
        } else {
            let start = layout.position_for_index(selected_range.start);
            let end = layout.position_for_index(selected_range.end);
            let first_row = (start.y / line_height).floor() as usize;
            let last_row = (end.y / line_height).floor() as usize;
            for row in first_row..=last_row {
                let x0 = if row == first_row { start.x } else { px(0.) };
                let x1 = if row == last_row { end.x } else { bounds.size.width };
                if x1 > x0 {
                    let top = bounds.top() + line_height * row as f32 - scroll_y;
                    selections.push(fill(
                        Bounds::new(point(bounds.left() + x0, top), size(x1 - x0, line_height)),
                        rgba(0x007acc66),
                    ));
                }
            }
        }

        PrepaintState {
            layout: Some(layout),
            cursor,
            selections,
            scroll_y,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(&focus_handle, ElementInputHandler::new(bounds, self.input.clone()), cx);

        let layout = prepaint.layout.take().unwrap();
        let scroll_y = prepaint.scroll_y;
        let origin = point(bounds.left(), bounds.top() - scroll_y);
        let focused = focus_handle.is_focused(window);
        let cursor = prepaint.cursor.take();
        let selections = std::mem::take(&mut prepaint.selections);

        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for selection in selections {
                window.paint_quad(selection);
            }
            layout.paint(origin, window, cx);
            if focused {
                if let Some(cursor) = cursor {
                    window.paint_quad(cursor);
                }
            }
        });

        self.input.update(cx, |input, _| {
            input.last_layout = Some(layout);
            input.last_bounds = Some(bounds);
            input.scroll_y = scroll_y;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (line, pad) = if self.compact { (18., 0.) } else { (24., 4.) };
        let multiline = self.multiline;
        div()
            .flex()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .when(multiline, |input| {
                input
                    .on_action(cx.listener(Self::newline))
                    .on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
                    .on_action(cx.listener(Self::select_up))
                    .on_action(cx.listener(Self::select_down))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .bg(rgb(0x2b2b2b))
            .text_color(hsla(0., 0., 0.94, 1.))
            .line_height(px(line))
            .text_size(px(if self.compact { 13. } else { 16. }))
            .child(
                div()
                    .w_full()
                    .p(px(pad))
                    .child(TextElement { input: cx.entity() }),
            )
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(len: usize) -> TextRun {
        TextRun {
            len,
            font: gpui::font("Segoe UI"),
            color: hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    #[test]
    fn single_line_input_folds_line_breaks() {
        assert_eq!(normalize_input("a\r\nb\nc", false), "a b c");
    }

    #[test]
    fn multiline_input_keeps_line_breaks() {
        assert_eq!(normalize_input("a\r\nb\rc\nd", true), "a\nb\nc\nd");
    }

    #[test]
    fn slice_runs_trims_runs_to_the_range() {
        let runs = [run(3), run(4)];
        let lens: Vec<usize> = slice_runs(&runs, 2, 5).iter().map(|r| r.len).collect();
        assert_eq!(lens, vec![1, 2]);
    }

    #[test]
    fn slice_runs_skips_runs_outside_the_range() {
        let runs = [run(3), run(4)];
        let lens: Vec<usize> = slice_runs(&runs, 3, 7).iter().map(|r| r.len).collect();
        assert_eq!(lens, vec![4]);
    }
}
