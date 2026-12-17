//! Small shared pieces of the window's look: colours and the button style.
//! The window's layout itself lives in `view.rs`.

use gpui::{
    div, prelude::*, px, rgb, AnyElement, AnyView, App, Context, Div, Render, SharedString, Stateful,
    Window,
};

/// Colours, from the VS Code dark theme the window imitates.
pub mod theme {
    pub const APP: u32 = 0x1e1e1e;
    pub const BAR: u32 = 0x252526;
    pub const TAB: u32 = 0x2d2d2d;
    pub const BORDER: u32 = 0x3c3c3c;
    pub const BUTTON: u32 = 0x3a3a3a;
    pub const BUTTON_HOVER: u32 = 0x4a4a4a;
    pub const SELECTED: u32 = 0x37373d;
    pub const HOVER: u32 = 0x2a2d2e;
    pub const TEXT: u32 = 0xcccccc;
    pub const MUTED: u32 = 0x8a8a8a;
    pub const ACCENT: u32 = 0x007acc;
    pub const ERROR: u32 = 0xf48771;
    pub const WARNING: u32 = 0xcca700;
    pub const SUCCESS: u32 = 0x89d185;
    pub const MENU: u32 = 0x252526;
    pub const MENU_BORDER: u32 = 0x454545;
}

/// The small box a hovered control shows its name in.
pub struct Tooltip(SharedString);

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_sm()
            .bg(rgb(theme::MENU))
            .border_1()
            .border_color(rgb(theme::MENU_BORDER))
            .text_size(px(12.0))
            .text_color(rgb(theme::TEXT))
            .child(self.0.clone())
    }
}

/// A tooltip builder for `.tooltip(...)`, showing `text`.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tooltip(text.clone())).into()
}

/// The frame shared by the sidebar panels: a fixed-width column with a small uppercase
/// header (and an optional action at its right). The caller adds the body.
pub fn sidebar_frame(title: &'static str, action: Option<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .w(px(240.0))
        .min_h_0()
        .h_full()
        .bg(rgb(theme::BAR))
        .border_r_1()
        .border_color(rgb(theme::BORDER))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .px_3()
                .py_2()
                .child(div().text_size(px(11.0)).text_color(rgb(theme::MUTED)).child(title))
                .children(action),
        )
}

/// An icon-only button (a Segoe Fluent Icons glyph) with a tooltip naming the action.
/// Add `on_click` in the caller, which knows the command.
pub fn icon_button(
    id: impl Into<SharedString>,
    glyph: &'static str,
    tip: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    let (bg, fg) = if active { (theme::ACCENT, theme::TEXT) } else { (theme::BAR, theme::MUTED) };
    div()
        .id(id.into())
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .font_family("Segoe Fluent Icons")
        .text_size(px(14.0))
        .hover(|s| s.bg(rgb(theme::BUTTON_HOVER)).text_color(rgb(theme::TEXT)))
        .cursor_pointer()
        .tooltip(tooltip(tip))
        .child(glyph)
}

/// A text button. Add `on_click` in the caller, which knows the command.
pub fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    let bg = if active { theme::ACCENT } else { theme::BUTTON };
    div()
        .id(id.into())
        .px_2()
        .py_1()
        .rounded_sm()
        .bg(rgb(bg))
        .hover(|s| s.bg(rgb(theme::BUTTON_HOVER)))
        .cursor_pointer()
        .text_size(px(12.0))
        .child(label.into())
}
