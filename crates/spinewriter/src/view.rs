//! The window's layout: title bar, activity rail, explorer, editor tabs, the
//! chapter toolbar, the bottom panel, the status bar, and the overlays.

use gpui::{
    anchored, deferred, div, prelude::*, px, rgb, rgba, white, AnyElement, ClickEvent, ClipboardItem, Context,
    Entity,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render,
    ScrollWheelEvent, SharedString, Window,
    WindowControlArea,
};
use spine_doc::{BlockKind, Mark, TableEdit};

use crate::chat;
use crate::chat::history;
use crate::chat::transcript::{Item, ToolStatus};
use crate::contributors;
use crate::markdown_view;
use crate::editor::input::TextInput;
use crate::editor::raw::RawEditor;
use crate::explorer::{self, Icon, Node, Row};
use crate::prefs::{self, ChatModel, FormatIndent, FormatInline, FormatSetting, TagClose};
use crate::toast::Level;
use crate::workspace::InlineKind;
use crate::workspace::{Drag, RAIL_W, STATUS_H};
use crate::ui::{self, theme};
use crate::workspace::{
    file_name, Choice, Cmd, Field, Format, LICENSE_NAME, LICENSE_URL, MetaView, PanelTab, Rail,
    REPOSITORY, SettingsCategory, TabKind, View, Workspace,
};

/// Height of the custom titlebar that holds the menu bar.
pub(crate) const TITLE_H: f32 = 32.0;
/// The hover colour of the close button, shared with the reader's title bar.
pub(crate) const CLOSE_HOVER: u32 = 0xe81123;

/// A source editor with a right-click menu. The menu offers Format Document when
/// `formattable` is true; otherwise the editor is shown bare.
fn source_with_menu(raw: Entity<RawEditor>, formattable: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let area = div().flex().flex_col().flex_1().min_h_0().child(raw);
    if !formattable {
        return area.into_any_element();
    }
    area.on_mouse_down(
        MouseButton::Right,
        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
            let items = vec![(SharedString::from("Format Document"), Cmd::FormatDocument)];
            this.open_menu(ev.position, items, cx);
        }),
    )
    .into_any_element()
}

/// A button on the Chat page and in its sidebar. The caller adds the click handler.
fn chat_button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(24.0))
        .px_3()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(theme::BUTTON))
        .hover(|s| s.bg(rgb(theme::BUTTON_HOVER)))
        .cursor_pointer()
        .text_color(rgb(theme::TEXT))
        .child(label)
}

/// What the empty chat shows before the first message.
fn chat_empty_state() -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .pt_8()
        .text_color(rgb(theme::MUTED))
        .child(div().text_size(px(16.0)).text_color(rgb(theme::TEXT)).child("Ask Claude about your book"))
        .child("Try \"List the chapters\", \"Check the spelling in chapter 1\", or \"Does [plot point] contradict anything i've already written?\"")
}

/// The Copy button for a message. It is a real button only while `shown` (the pointer is
/// over the message); otherwise it is a blank square of the same size, so nothing is
/// clickable out of sight and the layout does not move.
fn copy_message(i: usize, text: &str, shown: bool, cx: &mut Context<Workspace>) -> AnyElement {
    if !shown {
        return div().w(px(28.0)).h(px(28.0)).flex_none().into_any_element();
    }
    let copy_text = text.to_string();
    ui::icon_button(SharedString::from(format!("chat-copy-{i}")), markdown_view::COPY_GLYPH, "Copy message", false)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
            this.say(Level::Success, "Copied");
        }))
        .into_any_element()
}

/// One item of the transcript: a message, a tool call, an error or a notice. A message
/// shows its Copy button while `shown`; a reply is drawn as Markdown.
fn chat_item(i: usize, item: &Item, shown: bool, cx: &mut Context<Workspace>) -> AnyElement {
    match item {
        Item::User(text) => {
            let copy = copy_message(i, text, shown, cx);
            div()
                .flex()
                .flex_row()
                .justify_end()
                .items_center()
                .gap_2()
                .child(copy)
                .child(
                    div()
                        .max_w(px(560.0))
                        .px_3()
                        .py_2()
                        .bg(rgb(theme::SELECTED))
                        .text_color(rgb(theme::TEXT))
                        .child(text.clone()),
                )
                .into_any_element()
        }
        Item::Assistant { text, .. } => {
            let copy = copy_message(i, text, shown, cx);
            div()
                .w(px(680.0))
                .max_w_full()
                .flex()
                .flex_col()
                .child(div().flex_none().w_full().child(markdown_view::markdown(&chat::markdown::parse(text), i, cx)))
                .child(div().flex_none().flex().flex_row().justify_end().child(copy))
                .into_any_element()
        }
        Item::Tool { name, summary, status, .. } => {
            let (mark, color) = match status {
                ToolStatus::Running => ("\u{2026}", theme::MUTED),
                ToolStatus::Done => ("\u{2713}", theme::SUCCESS),
                ToolStatus::Failed => ("\u{2717}", theme::ERROR),
            };
            let label = if summary.is_empty() { name.clone() } else { format!("{name}  {summary}") };
            div()
                .id(("chat-item", i))
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .text_size(px(12.0))
                .text_color(rgb(theme::MUTED))
                .child(div().text_color(rgb(color)).child(mark))
                .child(div().min_w_0().child(label))
                .into_any_element()
        }
        Item::Error(text) => div()
            .id(("chat-item", i))
            .max_w(px(680.0))
            .text_color(rgb(theme::ERROR))
            .child(text.clone())
            .into_any_element(),
        Item::Notice(text) => div()
            .id(("chat-item", i))
            .text_size(px(12.0))
            .text_color(rgb(theme::MUTED))
            .child(text.clone())
            .into_any_element(),
    }
}

/// A button on the MCP page. The caller adds the click handler.
fn mcp_button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_3()
        .py_1()
        .w(px(220.0))
        .bg(rgb(theme::ACCENT))
        .text_color(white())
        .cursor_pointer()
        .child(label)
}

/// The small glyph and its colour that stand for a kind of file in the explorer.
fn icon_badge(icon: Icon) -> (&'static str, u32) {
    match icon {
        Icon::Folder => ("", theme::TEXT),
        Icon::Xhtml => ("<>", 0xe37933),
        Icon::Css => ("#", 0x42a5f5),
        Icon::Image => ("\u{25A3}", 0x89d185),
        Icon::Font => ("Aa", 0xc586c0),
        Icon::Opf => ("\u{2699}", 0xe37933),
        Icon::Ncx | Icon::Text => ("\u{2261}", theme::MUTED),
        Icon::Xml => ("<>", 0xcca700),
        Icon::Other => ("\u{00B7}", theme::MUTED),
    }
}

/// One item of the explorer list: a tree row, or an inline row for a new file or folder
/// that appears after `key` (the row index) or at the top (`usize::MAX`).
#[derive(Clone, Copy)]
enum Slot {
    Row(usize),
    NewIn { key: usize, depth: usize, icon: Icon },
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(index) = self.pending_problem.take() {
            self.run(Cmd::GoToProblem(index), window, cx);
        }
        self.sync_panel_views(cx);
        window.set_window_title(&self.window_title());
        self.sync_chat_book();
        self.tick_toasts(cx);
        let mut root = div()
            .key_context("Workspace")
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(theme::APP))
            .text_color(rgb(theme::TEXT))
            .text_size(px(13.0))
            .on_action(cx.listener(|this, _: &crate::workspace::NewBook, window, cx| {
                this.run(Cmd::NewEpub, window, cx)
            }))
            // Ctrl+Q takes the same path as File > Quit, so unsaved changes are checked.
            .on_action(cx.listener(|this, _: &crate::Quit, window, cx| {
                this.run(Cmd::Quit, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::OpenBook, window, cx| {
                this.run(Cmd::OpenEpub, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::SaveBook, window, cx| {
                this.run(Cmd::Save, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::SaveBookAs, window, cx| {
                this.run(Cmd::SaveAs, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::CloseMenu, window, cx| {
                // Escape also cancels a name being typed in the tree. The key reaches this
                // binding before the text box's own key listener, so it is handled here.
                this.menu_bar = None;
                this.menu_sub = false;
                if this.inline.is_some() {
                    this.cancel_inline(window, cx);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::ValidateBook, window, cx| {
                this.run(Cmd::Validate, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::TogglePanelKey, window, cx| {
                this.run(Cmd::TogglePanel, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::RenameKey, window, cx| {
                this.run(Cmd::RenameSelected, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::FormatDocumentKey, window, cx| {
                this.run(Cmd::FormatDocument, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::workspace::CloseTabKey, window, cx| {
                if let Some(i) = this.active {
                    this.run(Cmd::CloseTab(i), window, cx)
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                this.drag_to(ev, window, cx)
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                this.end_drag(cx)
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                this.end_drag(cx)
            }))
            // While dragging, keep the resize cursor even over the editor or the panel.
            .when(self.drag == Some(Drag::Sidebar), |root| root.cursor_col_resize())
            .when(self.drag == Some(Drag::Panel), |root| root.cursor_row_resize())
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(self.activity_rail(cx))
                    .children(self.sidebar.then(|| self.sidebar_view(cx)))
                    .child(self.main_area(cx)),
            )
            .child(self.status_bar(cx));

        if self.menu_bar.is_some() {
            // Clicks below the titlebar close the open menu; the titles stay live.
            root = root.child(deferred(
                div()
                    .absolute()
                    .top(px(TITLE_H))
                    .left(px(0.0))
                    .size_full()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.menu_bar = None;
                            this.menu_sub = false;
                            cx.notify();
                        }),
                    ),
            )
            .with_priority(1));
        }

        if let Some(menu) = &self.menu {
            let items = menu.items.clone();
            let position = menu.position;
            let mut list = div()
                .flex()
                .flex_col()
                .min_w(px(180.0))
                .py_1()
                .bg(rgb(theme::MENU))
                .border_1()
                .border_color(rgb(theme::MENU_BORDER))
                .rounded_sm();
            for (i, (label, cmd)) in items.into_iter().enumerate() {
                list = list.child(
                    div()
                        .id(("menu-item", i))
                        .px_3()
                        .py_1()
                        .hover(|s| s.bg(rgb(theme::ACCENT)))
                        .cursor_pointer()
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                this.run(cmd.clone(), window, cx)
                            }),
                        ),
                );
            }
            root = root.child(deferred(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.menu = None;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.menu = None;
                            cx.notify();
                        }),
                    )
                    .child(anchored().position(position).snap_to_window().child(list)),
            ));
        }

        if let Some(prompt) = &self.prompt {
            let input = prompt.input.clone();
            root = root.child(deferred(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .size_full()
                    .occlude()
                    .bg(rgba(0x00000080))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                        match ev.keystroke.key.as_str() {
                            "enter" => this.confirm_prompt(window, cx),
                            "escape" => this.cancel_prompt(cx),
                            _ => {}
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .w(px(440.0))
                            .p_4()
                            .bg(rgb(theme::BAR))
                            .border_1()
                            .border_color(rgb(theme::MENU_BORDER))
                            .rounded_sm()
                            .child(div().text_size(px(15.0)).child(prompt.title))
                            .child(div().text_color(rgb(theme::MUTED)).child(prompt.hint))
                            .child(input)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .justify_end()
                                    .gap_2()
                                    .child(ui::button("prompt-cancel", "Cancel", false).on_click(
                                        cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_prompt(cx)),
                                    ))
                                    .child(ui::button("prompt-ok", "OK", true).on_click(cx.listener(
                                        |this, _: &ClickEvent, window, cx| this.confirm_prompt(window, cx),
                                    ))),
                            ),
                    ),
            ));
        }

        if self.script_running()
            && self.script_prompt.is_none()
            && self.confirm.is_none()
            && !self.confirm_focus.is_focused(window)
        {
            // While a script runs, the keyboard stays on its cover so typing reaches no chapter.
            window.focus(&self.confirm_focus);
        }
        if self.confirm.is_some() {
            // Keep the keyboard on the dialog: an editor can take focus back after the
            // command that opened it, and Enter and Escape would then miss the dialog.
            if !self.confirm_focus.is_focused(window) {
                window.focus(&self.confirm_focus);
            }
            root = root.child(self.confirm_overlay(cx));
        }
        if let Some(prompt) = &self.script_prompt {
            // A question from a script takes the keyboard: its text box, or the dialog itself.
            let target = match &prompt.input {
                Some(input) => gpui::Focusable::focus_handle(input, cx),
                None => self.confirm_focus.clone(),
            };
            if !target.is_focused(window) {
                window.focus(&target);
            }
        }
        if let Some(prompt) = self.script_prompt_view(cx) {
            root = root.child(prompt);
        }

        root = root.child(self.toast_overlay(cx));
        root
    }
}

impl Workspace {
    /// "Save changes?": shown before an action that would lose unsaved edits.
    /// Enter saves, Escape cancels; the buttons are Cancel, Discard and Save.
    fn confirm_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = format!("Save changes to {}?", self.title());
        deferred(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .size_full()
                .occlude()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .track_focus(&self.confirm_focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    match ev.keystroke.key.as_str() {
                        "enter" => this.resolve_confirm(Choice::Save, window, cx),
                        "escape" => this.resolve_confirm(Choice::Cancel, window, cx),
                        _ => {}
                    }
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .w(px(440.0))
                        .p_4()
                        .bg(rgb(theme::BAR))
                        .border_1()
                        .border_color(rgb(theme::MENU_BORDER))
                        .rounded_sm()
                        .child(div().text_size(px(15.0)).child(title))
                        .child(
                            div()
                                .text_color(rgb(theme::MUTED))
                                .child("Your changes will be lost if you don't save them."),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_end()
                                .gap_2()
                                .child(ui::button("confirm-cancel", "Cancel", false).on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.resolve_confirm(Choice::Cancel, window, cx)
                                    }),
                                ))
                                .child(ui::button("confirm-discard", "Discard", false).on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.resolve_confirm(Choice::Discard, window, cx)
                                    }),
                                ))
                                .child(ui::button("confirm-save", "Save", true).on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.resolve_confirm(Choice::Save, window, cx)
                                    }),
                                )),
                        ),
                ),
        )
        .with_priority(2)
    }
}

/// The toasts: bottom-right, above the status bar, newest at the bottom. A
/// toast goes away when clicked (its × is part of it) or when its time is up.
fn toast_stack(toasts: &crate::toast::ToastQueue, cx: &mut Context<Workspace>) -> impl IntoElement {
    let mut stack = div().flex().flex_col().gap_2().items_end();
    for toast in toasts.iter() {
        let id = toast.id;
        let bar = match toast.level {
            Level::Success => theme::SUCCESS,
            Level::Warning => theme::WARNING,
            Level::Error => theme::ERROR,
        };
        stack = stack.child(
            div()
                .id(("toast", id as usize))
                .flex()
                .flex_row()
                .w(px(340.0))
                .bg(rgb(theme::MENU))
                .border_1()
                .border_color(rgb(theme::MENU_BORDER))
                .rounded_sm()
                .occlude()
                .cursor_pointer()
                .child(div().w(px(4.0)).bg(rgb(bar)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px_3()
                        .py_2()
                        .text_size(px(13.0))
                        .child(toast.text.clone()),
                )
                .child(
                    div()
                        .px_2()
                        .py_2()
                        .text_color(rgb(theme::MUTED))
                        .child("\u{00D7}"),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toasts.dismiss(id);
                    cx.notify();
                })),
        );
    }
    deferred(
        div()
            .absolute()
            .right(px(12.0))
            .bottom(px(STATUS_H + 10.0))
            .child(stack),
    )
    .with_priority(3)
}

impl Workspace {
    fn toast_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        toast_stack(&self.toasts, cx)
    }
}

/// The app icon shown at the left of the menu bar: the quill on a transparent
/// background. The PNG is embedded so the icon shows wherever the executable runs.
fn app_icon() -> impl IntoElement {
    static ICON: std::sync::OnceLock<std::sync::Arc<gpui::Image>> = std::sync::OnceLock::new();
    let icon = ICON.get_or_init(|| {
        std::sync::Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../../assets/dist/icon-mark-32.png").to_vec(),
        ))
    });
    div()
        .flex()
        .items_center()
        .px_2()
        .child(gpui::img(icon.clone()).size(px(16.0)))
}

impl Workspace {
    fn title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dirty = if self.dirty { " \u{2022}" } else { "" };
        let open = self.menu_bar;
        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(TITLE_H))
            .bg(rgb(theme::BAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .text_size(px(12.0));
        bar = bar.child(app_icon());
        for (i, name) in crate::workspace::MENUS.iter().enumerate() {
            let is_open = open == Some(i);
            let mut title = div()
                .id(("menu-title", i))
                .relative()
                .h_full()
                .flex()
                .items_center()
                .px_3()
                .cursor_pointer()
                .bg(rgb(if is_open { theme::SELECTED } else { theme::BAR }))
                .hover(|s| s.bg(rgb(theme::HOVER)))
                .child(*name)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu_bar = if this.menu_bar == Some(i) { None } else { Some(i) };
                    this.menu_sub = false;
                    cx.notify();
                }))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    // Once one menu is open, hovering another title switches to it.
                    if *hovered && this.menu_bar.is_some() && this.menu_bar != Some(i) {
                        this.menu_bar = Some(i);
                        this.menu_sub = false;
                        cx.notify();
                    }
                }));
            if is_open {
                title = title.child(self.menu_dropdown(i, cx));
            }
            bar = bar.child(title);
        }
        let maximized = window.is_maximized();
        bar.child(
            div()
                .id("title-drag")
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(WindowControlArea::Drag)
                .child(if self.has_book {
                    format!("{}{}", self.title(), dirty)
                } else {
                    "SpineWriter".to_string()
                }),
        )
        .child(caption_button("cap-min", "\u{E921}", WindowControlArea::Min, theme::HOVER))
        .child(caption_button(
            "cap-max",
            if maximized { "\u{E923}" } else { "\u{E922}" },
            WindowControlArea::Max,
            theme::HOVER,
        ))
        .child(caption_button("cap-close", "\u{E8BB}", WindowControlArea::Close, CLOSE_HOVER))
    }

    /// The dropdown under menu `index`, drawn above the rest of the window.
    fn menu_dropdown(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div()
            .absolute()
            .top(px(TITLE_H))
            .left(px(0.0))
            .min_w(px(230.0))
            .py_1()
            .bg(rgb(theme::MENU))
            .border_1()
            .border_color(rgb(theme::MENU_BORDER))
            .rounded_sm()
            .occlude();
        for (j, (label, cmd)) in crate::workspace::menu_items_for(index).into_iter().enumerate() {
            let (name, keys) = label.split_once('\t').unwrap_or((label, ""));
            // Book commands look disabled until a book is open; running one shows why.
            let disabled = !self.has_book && cmd.needs_book();
            list = list.child(
                div()
                    .id(("menu-item", index * 100 + j))
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap_6()
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .text_color(rgb(if disabled { theme::MUTED } else { theme::TEXT }))
                    .hover(move |s| if disabled { s } else { s.bg(rgb(theme::ACCENT)) })
                    .child(name)
                    .child(div().text_color(rgb(theme::MUTED)).child(keys))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if *hovered && this.menu_sub {
                            this.menu_sub = false;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // Keep the click from reaching the menu title, which would reopen the menu.
                        cx.stop_propagation();
                        this.menu_bar = None;
                        this.menu_sub = false;
                        this.run(cmd.clone(), window, cx);
                    })),
            );
            if index == 0 && j == 1 {
                list = list.child(self.open_recent_row(cx));
            }
        }
        deferred(list).with_priority(2)
    }

    /// File > Open Recent: hovering or clicking it shows the recent books beside it.
    fn open_recent_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.recent.is_empty();
        let mut row = div()
            .id("menu-open-recent")
            .relative()
            .flex()
            .flex_row()
            .justify_between()
            .gap_6()
            .px_3()
            .py_1()
            .cursor_pointer()
            .text_color(rgb(if empty { theme::MUTED } else { theme::TEXT }))
            .hover(move |s| if empty { s } else { s.bg(rgb(theme::ACCENT)) })
            .child("Open Recent")
            .child(div().text_color(rgb(theme::MUTED)).child("\u{25B8}"))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered && !this.menu_sub {
                    this.menu_sub = true;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                // Keep the click from reaching the menu title, which would close the menu.
                cx.stop_propagation();
                this.menu_sub = true;
                cx.notify();
            }));
        if self.menu_sub {
            row = row.child(self.recent_panel(cx));
        }
        row
    }

    /// The recent books, listed beside File > Open Recent.
    fn recent_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = div()
            .id("menu-recent")
            .absolute()
            .top(px(0.0))
            .left(gpui::relative(1.0))
            .min_w(px(280.0))
            .py_1()
            .bg(rgb(theme::MENU))
            .border_1()
            .border_color(rgb(theme::MENU_BORDER))
            .rounded_sm()
            .occlude();
        if self.recent.is_empty() {
            panel = panel.child(
                div().px_3().py_1().text_color(rgb(theme::MUTED)).child("No recent books"),
            );
        }
        for (n, path) in self.recent.iter().enumerate() {
            let name = path
                .file_name()
                .map(|file| file.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let folder = path.parent().map(|dir| dir.display().to_string()).unwrap_or_default();
            let cmd = crate::workspace::Cmd::OpenRecent(path.clone());
            panel = panel.child(
                div()
                    .id(("menu-recent-item", n))
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap_6()
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .text_color(rgb(theme::TEXT))
                    .hover(|s| s.bg(rgb(theme::ACCENT)))
                    .child(name)
                    .child(div().text_color(rgb(theme::MUTED)).child(folder))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.menu_bar = None;
                        this.menu_sub = false;
                        this.run(cmd.clone(), window, cx);
                    })),
            );
        }
        if !self.recent.is_empty() {
            panel = panel.child(div().h(px(1.0)).my_1().bg(rgb(theme::MENU_BORDER)));
            panel = panel.child(
                div()
                    .id("menu-recent-clear")
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .text_color(rgb(theme::TEXT))
                    .hover(|s| s.bg(rgb(theme::ACCENT)))
                    .child("Clear Recent")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.menu_bar = None;
                        this.menu_sub = false;
                        this.run(crate::workspace::Cmd::ClearRecent, window, cx);
                    })),
            );
        }
        panel
    }

    fn activity_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = |rail: Rail| self.sidebar && self.rail == rail;
        div()
            .flex()
            .flex_col()
            .w(px(RAIL_W))
            .h_full()
            .py_2()
            .gap_1()
            .items_center()
            .bg(rgb(theme::BAR))
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .child(rail_item("rail-files", "\u{E8B7}", "Files", shown(Rail::Files), Rail::Files, cx))
            .child(rail_item("rail-search", "\u{E721}", "Search", shown(Rail::Search), Rail::Search, cx))
            .child(rail_item("rail-scripts", "\u{E943}", "Scripts", shown(Rail::Scripts), Rail::Scripts, cx))
            .child(rail_item("rail-chat", "\u{E8BD}", "Chat", shown(Rail::Chat), Rail::Chat, cx))
            .child(div().flex_1())
            .child(rail_item("rail-settings", "\u{E713}", "Settings", shown(Rail::Settings), Rail::Settings, cx))
    }

    /// The sidebar: the explorer, or the panel the rail selected.
    fn sidebar_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = match self.rail {
            Rail::Files => self.explorer_view(cx).into_any_element(),
            Rail::Scripts => self.scripts_view(cx),
            Rail::Chat => self.chat_sidebar(cx),
            Rail::Settings => self.settings_sidebar(cx),
            Rail::Search => self.search_sidebar(cx),
        };
        // The wrapper gives the panel its dragged width; the panels fill it.
        div()
            .relative()
            .flex_none()
            .h_full()
            .w(px(self.sidebar_width))
            .child(body)
            .child(self.resize_handle(Drag::Sidebar, cx))
            .into_any_element()
    }

    /// The thin strip on a resizable edge that drags it. A double-click restores the default size.
    fn resize_handle(&self, drag: Drag, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = div()
            .absolute()
            .hover(|s| s.bg(rgb(theme::ACCENT)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        this.reset_size(drag, cx);
                    } else {
                        this.drag = Some(drag);
                        cx.notify();
                    }
                }),
            );
        match drag {
            Drag::Sidebar => handle.top_0().right_0().h_full().w(px(5.0)).cursor_col_resize(),
            Drag::Panel => handle.top_0().left_0().w_full().h(px(5.0)).cursor_row_resize(),
        }
    }

    /// The Settings sidebar: the list of categories. The chosen one fills the main pane.
    fn settings_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings_category;
        let mut list = div().flex().flex_col().py_1();
        for (i, category) in SettingsCategory::ALL.into_iter().enumerate() {
            let selected = category == current;
            list = list.child(
                div()
                    .id(("settings-category", i))
                    .h(px(22.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .cursor_pointer()
                    .text_color(rgb(theme::TEXT))
                    .child(category.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::SelectSettingsCategory(category), window, cx)
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .h_full()
            .bg(rgb(theme::BAR))
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(11.0))
                    .text_color(rgb(theme::MUTED))
                    .child("SETTINGS"),
            )
            .child(list)
            .into_any_element()
    }

    /// The Settings page that replaces the editor area: the chosen category's details.
    fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let category = self.settings_category;
        let body = match category {
            SettingsCategory::About => self.about_body(cx).into_any_element(),
            SettingsCategory::Integrations => self.integrations_body(cx).into_any_element(),
            SettingsCategory::Editor => self.editor_body(cx).into_any_element(),
            _ => div()
                .pt_4()
                .text_color(rgb(theme::MUTED))
                .child("Settings for this category are coming soon.")
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme::APP))
            .child(
                div()
                    .id("settings-page")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(48.0))
                    .py(px(24.0))
                    .gap_2()
                    .child(div().text_size(px(20.0)).child(category.label()))
                    .child(div().text_color(rgb(theme::MUTED)).child(category.blurb()))
                    .child(body),
            )
    }

    /// The Chat sidebar: a new chat, the model it uses, and whether Claude Code is installed.
    fn chat_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let model = prefs::current().chat_model;
        let installed = chat::find_installed().is_some();
        let mut models = div().flex().flex_col().py_1();
        for (i, (choice, label)) in [
            (ChatModel::Default, "Default"),
            (ChatModel::Sonnet, "Sonnet"),
            (ChatModel::Opus, "Opus"),
            (ChatModel::Haiku, "Haiku"),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = choice == model;
            models = models.child(
                div()
                    .id(("chat-model", i))
                    .h(px(22.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .cursor_pointer()
                    .text_color(rgb(theme::TEXT))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::SetChatModel(choice), window, cx)
                    })),
            );
        }
        let mut history_list = div()
            .id("chat-history")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_1();
        // Only the chats of the open book show. A book with no identifier has none.
        let visible = match self.book_key() {
            Some(book) => history::for_book(&self.chat.history, &book),
            None => Vec::new(),
        };
        if self.chat.book.is_none() && !self.chat.transcript.items.is_empty() {
            history_list = history_list.child(
                div()
                    .px_3()
                    .py_1()
                    .text_color(rgb(theme::MUTED))
                    .child("This chat is not saved. It is kept once a book is open."),
            );
        }
        if visible.is_empty() {
            let empty = if self.has_book { "No saved chats for this book yet." } else { "Open a book to see its chats." };
            history_list = history_list.child(div().px_3().py_1().text_color(rgb(theme::MUTED)).child(empty));
        }
        for (i, summary) in visible.into_iter().enumerate() {
            let selected = self.chat.current.as_deref() == Some(summary.id.as_str());
            let open_id = summary.id.clone();
            let delete_id = summary.id.clone();
            history_list = history_list.child(
                div()
                    .id(("chat-history", i))
                    .h(px(24.0))
                    .pl_3()
                    .pr_1()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .child(
                        div()
                            .id(("chat-open", i))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .cursor_pointer()
                            .text_color(rgb(theme::TEXT))
                            .child(summary.title.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run(Cmd::ChatOpen(open_id.clone()), window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id(("chat-delete", i))
                            .px_1()
                            .cursor_pointer()
                            .text_color(rgb(theme::MUTED))
                            .hover(|s| s.text_color(rgb(theme::ERROR)))
                            .child("\u{2715}")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run(Cmd::ChatDelete(delete_id.clone()), window, cx)
                            })),
                    ),
            );
        }
        let (status, status_color) = if installed {
            ("Claude Code found. Chats use your Claude account.", theme::MUTED)
        } else {
            ("Claude Code was not found. Install it and sign in to chat.", theme::ERROR)
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .h_full()
            .bg(rgb(theme::BAR))
            .border_r_1()
            .border_color(rgb(theme::BORDER))
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(11.0))
                    .text_color(rgb(theme::MUTED))
                    .child("CHAT"),
            )
            .child(
                chat_button("chat-new", "New chat")
                    .mx_3()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(Cmd::ChatNew, window, cx))),
            )
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .text_size(px(11.0))
                    .text_color(rgb(theme::MUTED))
                    .child("HISTORY"),
            )
            .child(history_list)
            .child(
                div()
                    .px_3()
                    .pt_3()
                    .text_size(px(11.0))
                    .text_color(rgb(theme::MUTED))
                    .child("MODEL"),
            )
            .child(models)
            .child(
                div()
                    .px_3()
                    .pt_2()
                    .text_size(px(11.0))
                    .text_color(rgb(status_color))
                    .child(status),
            )
            .into_any_element()
    }

    /// The Chat page that replaces the editor area: the conversation, and the box to write in.
    fn chat_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let chat = &self.chat;
        let mut transcript = div()
            .id("chat-transcript")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&chat.scroll)
            .on_scroll_wheel(cx.listener(|this, _: &ScrollWheelEvent, _, cx| {
                if this.chat.clear_hover() {
                    cx.notify();
                }
            }))
            .px(px(48.0))
            .pt(px(16.0));
        if chat.transcript.items.is_empty() {
            transcript = transcript.child(div().flex_none().py(px(6.0)).child(chat_empty_state()));
        }
        for (i, item) in chat.transcript.items.iter().enumerate() {
            let shown = chat.hovered == Some(i);
            transcript = transcript.child(
                div()
                    .id(("chat-row", i))
                    .flex_none()
                    .py(px(6.0))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if this.chat.hover(i, *over) {
                            cx.notify();
                        }
                    }))
                    .child(chat_item(i, item, shown, cx)),
            );
        }
        if chat.busy && !chat.transcript.streaming() {
            transcript = transcript.child(div().flex_none().py(px(6.0)).text_color(rgb(theme::MUTED)).child("Thinking\u{2026}"));
        }
        // Scrolling ignores padding at the end, so room below the last message is a spacer.
        transcript = transcript.child(div().h(px(160.0)).flex_none());
        let button = if chat.busy {
            chat_button("chat-stop", "Stop")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(Cmd::ChatStop, window, cx)))
        } else {
            chat_button("chat-send", "Send")
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(Cmd::ChatSend, window, cx)))
        };
        let composer = div()
            .flex()
            .flex_row()
            .items_end()
            .gap_2()
            .p_2()
            .border_1()
            .border_color(rgb(theme::BORDER))
            .bg(rgb(theme::TAB))
            // Enter sends; Shift+Enter starts a new line in the text box. Enter that confirms
            // an IME composition is left alone.
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let mods = &ev.keystroke.modifiers;
                let plain = !mods.shift && !mods.control && !mods.alt && !mods.platform;
                if ev.keystroke.key.as_str() == "enter" && plain && !this.chat.input.read(cx).is_composing() {
                    this.run(Cmd::ChatSend, window, cx);
                }
            }))
            .child(div().flex_1().min_w_0().child(chat.input.clone()))
            .child(button);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme::APP))
            .child(transcript)
            .child(div().px(px(48.0)).pb(px(16.0)).child(composer))
    }

    /// The MCP server's page: whether it runs, where assistants reach it, and the setup command.
    fn integrations_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.mcp.as_ref().map(|s| (s.port(), s.token().to_string()));
        let muted = theme::MUTED;
        let status = match &running {
            Some((port, _)) => format!("Running on 127.0.0.1:{port}. An assistant that connects can read and change the open book."),
            None => "Off. Turn it on to let an AI assistant read and change books through the Model Context Protocol.".to_string(),
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_4()
            .child(div().child(status))
            .child(mcp_button(
                "mcp-toggle",
                if running.is_some() { "Turn off" } else { "Turn on" },
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let on = this.mcp.is_none();
                this.run(Cmd::SetMcp(on), window, cx)
            })));
        if let Some((port, token)) = running {
            let url = format!("http://127.0.0.1:{port}/mcp");
            let setup = format!(
                "claude mcp add --transport http spinewriter {url} --header \"Authorization: Bearer {token}\""
            );
            body = body
                .child(div().child(format!("Address: {url}")))
                .child(div().text_color(rgb(muted)).child(format!("Token: {token}")))
                .child(
                    mcp_button("mcp-copy-setup", "Copy setup command for Claude Code").on_click(cx.listener(
                        move |_, _: &ClickEvent, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(setup.clone())),
                    )),
                )
                .child(
                    mcp_button("mcp-copy-token", "Copy token").on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(token.clone()))
                    })),
                )
                .child(
                    mcp_button("mcp-new-token", "New token").on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::RegenerateMcpToken, window, cx)
                    })),
                );
        }
        body.child(div().pt_2().text_color(rgb(muted)).child(
            "Clients that start a program instead of connecting over HTTP can use spinewriter-mcp, which ships beside SpineWriter. It reads the address and token from the settings folder, so it needs no setup.",
        ))
    }

    /// The Editor page: how the source formatter indents, wraps and places inline elements.
    fn editor_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = prefs::current();
        let indent = Self::choice_row(
            cx,
            "Indent",
            "fmt-indent",
            vec![
                ("2 spaces", FormatSetting::Indent(FormatIndent::Spaces2), p.fmt_indent == FormatIndent::Spaces2),
                ("4 spaces", FormatSetting::Indent(FormatIndent::Spaces4), p.fmt_indent == FormatIndent::Spaces4),
                ("8 spaces", FormatSetting::Indent(FormatIndent::Spaces8), p.fmt_indent == FormatIndent::Spaces8),
                ("Tab", FormatSetting::Indent(FormatIndent::Tab), p.fmt_indent == FormatIndent::Tab),
            ],
        );
        let wrap = Self::choice_row(
            cx,
            "Wrap lines at",
            "fmt-wrap",
            vec![
                ("Off", FormatSetting::Wrap(None), p.fmt_wrap.is_none()),
                ("80", FormatSetting::Wrap(Some(80)), p.fmt_wrap == Some(80)),
                ("100", FormatSetting::Wrap(Some(100)), p.fmt_wrap == Some(100)),
                ("120", FormatSetting::Wrap(Some(120)), p.fmt_wrap == Some(120)),
            ],
        );
        let inline = Self::choice_row(
            cx,
            "Inline elements",
            "fmt-inline",
            vec![
                ("Flow", FormatSetting::Inline(FormatInline::Flow), p.fmt_inline == FormatInline::Flow),
                ("Own line", FormatSetting::Inline(FormatInline::OwnLine), p.fmt_inline == FormatInline::OwnLine),
            ],
        );
        let long_lines = Self::choice_row(
            cx,
            "Long lines",
            "editor-wrap",
            vec![
                ("Scroll sideways", FormatSetting::EditorWrap(false), !p.editor_wrap),
                ("Wrap", FormatSetting::EditorWrap(true), p.editor_wrap),
            ],
        );
        let tag_close = Self::choice_row(
            cx,
            "Closing tags",
            "editor-tag-close",
            vec![
                ("On", FormatSetting::EditorTagClose(TagClose::On), p.editor_tag_close == TagClose::On),
                ("Off", FormatSetting::EditorTagClose(TagClose::Off), p.editor_tag_close == TagClose::Off),
            ],
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pt_4()
            .child(div().text_size(px(15.0)).child("Source editor"))
            .child(
                div().text_color(rgb(theme::MUTED)).child(
                    "How the XHTML and other source views behave. Tab and Shift+Tab indent with the Indent setting below. Alt+Z also toggles wrapping.",
                ),
            )
            .child(long_lines)
            .child(tag_close)
            .child(
                div().pt_2().text_color(rgb(theme::MUTED)).child(
                    "Closing tags: typing > after an opening tag such as <div> adds its closing tag after the cursor, in XHTML and HTML.",
                ),
            )
            .child(div().pt_4().text_size(px(15.0)).child("Source formatting"))
            .child(
                div().text_color(rgb(theme::MUTED)).child(
                    "Used when a chapter is shown as XHTML source, and by Format Document (right-click in a source editor, or Shift+Alt+F).",
                ),
            )
            .child(indent)
            .child(wrap)
            .child(inline)
            .child(
                div().pt_2().text_color(rgb(theme::MUTED)).child(
                    "Wrapping applies to XHTML and HTML text. Inline elements on their own line keep their own spacing, so no words are joined or split.",
                ),
            )
    }

    /// A label and a row of choices. The chosen one is highlighted, and a click saves it.
    fn choice_row(
        cx: &mut Context<Self>,
        label: &'static str,
        prefix: &'static str,
        choices: Vec<(&'static str, FormatSetting, bool)>,
    ) -> impl IntoElement {
        let mut buttons = div().flex().flex_row().gap_1();
        for (i, (text, setting, selected)) in choices.into_iter().enumerate() {
            buttons = buttons.child(
                div()
                    .id((prefix, i))
                    .h(px(24.0))
                    .px_3()
                    .flex()
                    .items_center()
                    .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .cursor_pointer()
                    .text_color(rgb(theme::TEXT))
                    .child(text)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::SetFormat(setting), window, cx)
                    })),
            );
        }
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(div().w(px(130.0)).text_color(rgb(theme::MUTED)).child(label))
            .child(buttons)
    }

    /// The About page: what the program is, its version, where it lives and its license.
    fn about_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let link = 0x3794ff;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_4()
            .child(
                div()
                    .text_size(px(15.0))
                    .child(format!("SpineWriter {}", env!("CARGO_PKG_VERSION"))),
            )
            .child(
                div().text_color(rgb(theme::TEXT)).child(
                    "A desktop writer for EPUB books: edit chapters, metadata and contents, \
                     read and write EPUB 3 files, and check books with epubcheck.",
                ),
            )
            .child(
                div()
                    .id("about-repository")
                    .text_color(rgb(link))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(REPOSITORY)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(REPOSITORY))),
            )
            .child(
                div()
                    .pt_2()
                    .text_color(rgb(theme::MUTED))
                    .child(format!("License: {LICENSE_NAME}. Copyright (c) 2026 SpineWriter contributors.")),
            )
            .child(
                div()
                    .id("about-license")
                    .text_color(rgb(link))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child("Read the full license")
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(LICENSE_URL))),
            )
            .child(self.contributors_section(cx))
    }

    /// The people who contributed, each with a link to their GitHub profile.
    fn contributors_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let people = contributors::all();
        let section = div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_4()
            .child(div().text_size(px(15.0)).child("Contributors"));
        if people.is_empty() {
            return section.child(
                div()
                    .text_color(rgb(theme::MUTED))
                    .child("No contributors listed yet."),
            );
        }
        // Cards in rows that wrap: each card is fixed width, so the row fills the pane and
        // the page scrolls down through the rest.
        let mut cards = Vec::new();
        for (i, person) in people.into_iter().enumerate() {
            let url = person.url.clone();
            let commits = if person.commits == 1 { "commit" } else { "commits" };
            // The picture is embedded at release time; without one, a circle with the first letter.
            let picture = match contributors::avatar(&person.login) {
                Some(image) => gpui::img(image)
                    .size(px(40.0))
                    .rounded_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .into_any_element(),
                None => div()
                    .size(px(40.0))
                    .rounded_full()
                    .bg(rgb(theme::BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(16.0))
                    .text_color(rgb(theme::MUTED))
                    .child(person.login.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default())
                    .into_any_element(),
            };
            cards.push(
                div()
                    .id(("contributor", i))
                    .w(px(220.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .bg(rgb(theme::BAR))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .cursor_pointer()
                    .child(div().flex_none().child(picture))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_color(rgb(theme::TEXT))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(person.login.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(rgb(theme::MUTED))
                                    .child(format!("{} {commits}", person.commits)),
                            ),
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url))),
            );
        }
        section.child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .pt_2()
                .children(cards),
        )
    }

    /// A sidebar panel that has no content yet.
    /// The Search rail: find and replace over the book's source, as in VS Code. The
    /// matches are listed by file, each with a Replace button.
    fn search_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::workspace::search::Opt;
        let s = &self.search;
        let toolbar = self.has_book.then(|| {
            ui::icon_button("search-refresh", "\u{E72C}", "Refresh", false)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(Cmd::SearchRefresh, window, cx)))
                .into_any_element()
        });
        // An option switch: outlined and tinted while it is on.
        let toggle = |id: &'static str, label: &'static str, tip: &'static str, on: bool, opt: Opt| {
            div()
                .id(id)
                .w(px(22.0))
                .h(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .rounded_sm()
                .border_1()
                .border_color(rgb(if on { theme::ACCENT } else { theme::BAR }))
                .bg(rgb(if on { theme::SELECTED } else { theme::BAR }))
                .text_size(px(11.0))
                .text_color(rgb(if on { theme::TEXT } else { theme::MUTED }))
                .hover(|h| h.bg(rgb(theme::HOVER)).text_color(rgb(theme::TEXT)))
                .cursor_pointer()
                .tooltip(ui::tooltip(tip))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.run(Cmd::SearchToggle(opt), window, cx)
                }))
        };
        let find_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .child(div().flex_1().min_w_0().child(s.find.clone()))
            .child(toggle("search-case", "Aa", "Match Case", s.case, Opt::Case))
            .child(toggle("search-word", "ab", "Match Whole Word", s.word, Opt::Word))
            .child(toggle("search-regex", ".*", "Use Regular Expression", s.regex, Opt::Regex));
        let replace_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_2()
            .pb_1()
            .child(div().flex_1().min_w_0().child(s.replace.clone()))
            .child(toggle("search-preserve", "AB", "Preserve Case", s.preserve, Opt::Preserve))
            .child(
                div()
                    .id("search-replace-all")
                    .h(px(22.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .flex_none()
                    .rounded_sm()
                    .bg(rgb(theme::BUTTON))
                    .text_size(px(11.0))
                    .text_color(rgb(theme::TEXT))
                    .hover(|h| h.bg(rgb(theme::BUTTON_HOVER)))
                    .cursor_pointer()
                    .child("Replace All")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::SearchReplaceAll, window, cx)
                    })),
            );
        // The line under the boxes: the regex error, the count, or nothing before a search.
        let status = if let Some(err) = &s.error {
            Some((err.clone(), theme::ERROR))
        } else if s.find.read(cx).text().is_empty() {
            None
        } else if s.total == 0 {
            Some(("No results".to_string(), theme::MUTED))
        } else {
            let more = if s.truncated {
                format!(", showing the first {}", crate::search::LIMIT)
            } else {
                String::new()
            };
            Some((format!("{} results in {} files{more}", s.total, s.files.len()), theme::MUTED))
        };
        let mut list = div().flex().flex_col().pb_2();
        for (fi, file) in s.files.iter().enumerate() {
            let shown = file.target.shown();
            let open = !s.collapsed.contains(&shown);
            let caret = if open { "\u{25BE}" } else { "\u{25B8}" };
            let fold = Cmd::SearchToggleFile(shown.clone());
            let replace_file = Cmd::SearchReplaceFile(file.target.clone());
            list = list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(22.0))
                    .pr_2()
                    .bg(rgb(theme::BAR))
                    .hover(|h| h.bg(rgb(theme::HOVER)))
                    .child(
                        div()
                            .id(SharedString::from(format!("search-file-{fi}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .cursor_pointer()
                            .overflow_hidden()
                            .child(div().flex_none().w(px(10.0)).text_color(rgb(theme::MUTED)).child(caret))
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(rgb(theme::TEXT)).child(shown.clone()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run(fold.clone(), window, cx)
                            })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px_2()
                            .text_size(px(11.0))
                            .text_color(rgb(theme::MUTED))
                            .child(file.hits.len().to_string()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("search-file-replace-{fi}")))
                            .h(px(18.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .flex_none()
                            .rounded_sm()
                            .bg(rgb(theme::BUTTON))
                            .text_size(px(11.0))
                            .text_color(rgb(theme::TEXT))
                            .hover(|h| h.bg(rgb(theme::BUTTON_HOVER)))
                            .cursor_pointer()
                            .child("Replace All")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run(replace_file.clone(), window, cx)
                            })),
                    ),
            );
            if !open {
                continue;
            }
            for hit in &file.hits {
                let open_hit = Cmd::SearchOpen(file.target.clone(), hit.index);
                let replace_hit = Cmd::SearchReplaceOne(file.target.clone(), hit.index);
                let matched = hit.matched.replace('\n', "\u{21B5}");
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .h(px(22.0))
                        .pl(px(20.0))
                        .pr_2()
                        .hover(|h| h.bg(rgb(theme::HOVER)))
                        .child(
                            div()
                                .id(SharedString::from(format!("search-hit-{fi}-{}", hit.index)))
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .cursor_pointer()
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(22.0))
                                        .text_size(px(11.0))
                                        .text_color(rgb(theme::MUTED))
                                        .child(hit.line.to_string()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .whitespace_nowrap()
                                        .text_size(px(12.0))
                                        .text_color(rgb(theme::MUTED))
                                        .child(hit.before.clone())
                                        .child(
                                            div()
                                                .bg(rgb(0x613214))
                                                .text_color(rgb(theme::TEXT))
                                                .child(matched),
                                        )
                                        .child(hit.after.clone()),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.run(open_hit.clone(), window, cx)
                                })),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("search-hit-replace-{fi}-{}", hit.index)))
                                .h(px(18.0))
                                .px_2()
                                .flex()
                                .items_center()
                                .flex_none()
                                .rounded_sm()
                                .bg(rgb(theme::BUTTON))
                                .text_size(px(11.0))
                                .text_color(rgb(theme::TEXT))
                                .hover(|h| h.bg(rgb(theme::BUTTON_HOVER)))
                                .cursor_pointer()
                                .child("Replace")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.run(replace_hit.clone(), window, cx)
                                })),
                        ),
                );
            }
        }
        ui::sidebar_frame("SEARCH", toolbar)
            .child(div().flex().flex_col().pt_1().child(find_row).child(replace_row))
            .children(status.map(|(text, color)| {
                div().px_2().pb_1().text_size(px(11.0)).text_color(rgb(color)).child(text)
            }))
            .child(
                div()
                    .id("search-results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(list),
            )
            .into_any_element()
    }

    /// The explorer's rows. They depend only on the file and folder names and on the
    /// collapsed folders, so they are kept until one of those changes. Rebuilding them
    /// on every frame made the sidebar use a full CPU core on a large book.
    fn explorer_rows(&self) -> std::rc::Rc<Vec<explorer::Row>> {
        let key = self.explorer_key();
        let mut cache = self.explorer_cache.borrow_mut();
        if let Some((cached, rows)) = cache.as_ref() {
            if *cached == key {
                return rows.clone();
            }
        }
        let rows = std::rc::Rc::new(explorer::rows(&self.project, &self.collapsed, &self.empty_folders));
        *cache = Some((key, rows.clone()));
        rows
    }

    /// A hash of everything the explorer rows are built from.
    fn explorer_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for chapter in &self.project.chapters {
            chapter.href.hash(&mut hasher);
        }
        0u8.hash(&mut hasher);
        for asset in &self.project.assets {
            asset.href.hash(&mut hasher);
        }
        0u8.hash(&mut hasher);
        // HashSet order is not stable, so sort before hashing.
        let mut collapsed: Vec<&String> = self.collapsed.iter().collect();
        collapsed.sort();
        collapsed.hash(&mut hasher);
        self.empty_folders.hash(&mut hasher);
        hasher.finish()
    }

    fn explorer_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Row height of the tree, and how many extra rows are built above and below the view.
        const ROW_H: f32 = 22.0;
        const OVERSCAN: usize = 24;
        let rows = if self.has_book {
            self.explorer_rows()
        } else {
            std::rc::Rc::new(Vec::new())
        };
        let active = self.active.and_then(|i| self.tabs.get(i));
        let edit = self.inline.as_ref();
        let new_in = match edit.map(|e| &e.kind) {
            Some(InlineKind::NewFile { folder }) => Some((folder.as_str(), false)),
            Some(InlineKind::NewFolder { parent }) => Some((parent.as_str(), true)),
            _ => None,
        };
        let folder_listed = |folder: &str| rows.iter().any(|r| matches!(&r.node, Node::Folder(p) if p == folder));
        // Every item of the list, in order: the tree rows, and the inline edit rows among them.
        let mut slots: Vec<Slot> = Vec::new();
        if let (Some(_), Some((folder, is_folder))) = (edit, new_in) {
            if !folder_listed(folder) {
                // The folder has no row yet, so the new row goes first.
                let icon = if is_folder { Icon::Folder } else { Icon::Other };
                slots.push(Slot::NewIn { key: usize::MAX, depth: 1, icon });
            }
        }
        for (i, row) in rows.iter().enumerate() {
            slots.push(Slot::Row(i));
            if let (Some(_), Some((folder, is_folder))) = (edit, new_in) {
                if matches!(&row.node, Node::Folder(p) if p == folder) {
                    let icon = if is_folder { Icon::Folder } else { Icon::Other };
                    slots.push(Slot::NewIn { key: i, depth: row.depth + 1, icon });
                }
            }
        }
        // Only the slots near the viewport are built; spacers stand in for the rest, so the
        // list keeps its full height and the scroll position stays where it is.
        let total = slots.len();
        let top = f32::from(-self.explorer_scroll.offset().y).max(0.0);
        let viewport = match f32::from(self.explorer_scroll.bounds().size.height) {
            h if h > 0.0 => h,
            _ => 900.0,
        };
        let first = (top / ROW_H) as usize;
        let start = first.saturating_sub(OVERSCAN).min(total);
        let end = (first + (viewport / ROW_H) as usize + 2 + OVERSCAN).min(total);

        let mut list = div().flex().flex_col().py_1();
        if !self.has_book {
            list = list.child(
                div()
                    .px_3()
                    .py_1()
                    .text_color(rgb(theme::MUTED))
                    .child("No book open"),
            );
        }
        list = list.child(div().h(px(start as f32 * ROW_H)));
        for slot in slots[start..end].iter().copied() {
            match slot {
                Slot::NewIn { key, depth, icon } => {
                    if let Some(edit) = edit {
                        list = list.child(self.inline_row(key, depth, icon_badge(icon), "", &edit.input, None, cx));
                    }
                }
                Slot::Row(i) => {
                    let row = &rows[i];
                    // A selected folder takes the highlight; otherwise the open file does.
                    let selected = match (&row.node, active) {
                        (Node::Folder(p), _) => self.selected_folder.as_deref() == Some(p.as_str()),
                        _ if self.selected_folder.is_some() => false,
                        (Node::Chapter(h), Some(TabKind::Chapter { href, .. })) => h == href,
                        (Node::Asset(h), Some(TabKind::File { path, .. })) => format!("OEBPS/{h}") == *path,
                        (Node::Asset(h), Some(TabKind::Image { href, .. })) => h == href,
                        (Node::Generated(p), Some(TabKind::File { path, .. })) => p == path,
                        (Node::Generated(p), Some(TabKind::Metadata { .. })) => p == "OEBPS/content.opf",
                        _ => false,
                    };
                    let caret = match (&row.node, row.expanded) {
                        (Node::Folder(_), Some(true)) => "\u{25BE}",
                        (Node::Folder(_), _) => "\u{25B8}",
                        _ => "",
                    };
                    let renamed = edit.filter(|e| matches!(&e.kind, InlineKind::Rename(node) if *node == row.node));
                    match renamed {
                        Some(edit) => list = list.child(self.inline_row(i, row.depth, icon_badge(row.icon), caret, &edit.input, None, cx)),
                        None => list = list.child(self.tree_row(i, row, selected, cx)),
                    }
                }
            }
        }
        list = list.child(div().h(px((total - end) as f32 * ROW_H)));
        // The buttons at the top right of the sidebar, as in VS Code.
        let tool = |id: &'static str, glyph: &'static str, tip: &'static str, cmd: Cmd| {
            ui::icon_button(id, glyph, tip, false).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.run(cmd.clone(), window, cx)
            }))
        };
        let toolbar = self.has_book.then(|| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(tool("explorer-new-file", "\u{E8A5}", "New file", Cmd::NewFile))
                .child(tool("explorer-new-folder", "\u{E8F4}", "New folder", Cmd::NewFolder))
                .child(tool("explorer-refresh", "\u{E72C}", "Refresh", Cmd::RefreshExplorer))
                .child(tool("explorer-collapse", "\u{E70E}", "Collapse folders", Cmd::CollapseFolders))
                .into_any_element()
        });
        ui::sidebar_frame("EXPLORER", toolbar).child(
                div()
                    .id("tree")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.explorer_scroll)
                    // A wheel turn can bring other rows into view, so redraw to build them.
                    .on_scroll_wheel(cx.listener(|_, _: &ScrollWheelEvent, _, cx| cx.notify()))
                    .child(list)
                    .child(
                        // Empty space below the rows: right-click offers book-level actions.
                        div()
                            .id("tree-background")
                            .min_h(px(120.0))
                            .w_full()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                                    let items = this.menu_items(None);
                                    this.open_menu(ev.position, items, cx);
                                }),
                            ),
                    ),
            )
    }

    /// The text box that stands in a tree row while a name is typed. Enter applies the
    /// name, Escape drops it, and a click elsewhere applies it (or drops it when empty).
    pub(crate) fn inline_row(
        &self,
        key: usize,
        depth: usize,
        badge: (&'static str, u32),
        caret: &'static str,
        input: &Entity<TextInput>,
        suffix: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (badge, badge_color) = badge;
        let indent = 6.0 + 12.0 * depth as f32;
        div()
            .id(("inline", key))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .h(px(22.0))
            .pl(px(indent))
            .pr_2()
            .bg(rgb(theme::SELECTED))
            .child(
                div()
                    .w(px(16.0))
                    .flex()
                    .justify_center()
                    .text_size(px(10.0))
                    .text_color(rgb(badge_color))
                    .child(if caret.is_empty() { badge } else { caret }),
            )
            .child(div().flex_1().min_w_0().child(input.clone()))
            .children(suffix.map(|s| div().flex_none().text_color(rgb(theme::MUTED)).child(s)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| match ev.keystroke.key.as_str() {
                "enter" => this.commit_inline(window, cx),
                "escape" => this.cancel_inline(window, cx),
                _ => {}
            }))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| this.blur_inline(window, cx)))
    }

    fn tree_row(&self, index: usize, row: &Row, selected: bool, cx: &mut Context<Self>) -> impl IntoElement {
        // VS Code style: a caret for folders, a small badge for each file's kind.
        let caret = match (&row.node, row.expanded) {
            (Node::Folder(_), Some(true)) => "\u{25BE}",
            (Node::Folder(_), _) => "\u{25B8}",
            _ => "",
        };
        let (badge, badge_color) = icon_badge(row.icon);
        // What a click does; `None` for files the editor cannot show.
        let click = match &row.node {
            Node::Folder(path) => Some(Cmd::ToggleFolder(path.clone())),
            Node::Chapter(href) => Some(Cmd::OpenChapter(href.clone(), View::Pretty)),
            Node::Generated(path) => Some(Cmd::OpenFile(path.clone())),
            Node::Asset(href) if row.icon.is_text() || row.icon == explorer::Icon::Image => {
                Some(Cmd::OpenFile(format!("OEBPS/{href}")))
            }
            Node::Asset(_) => None,
        };
        let color = if click.is_none() { theme::MUTED } else { theme::TEXT };
        let is_folder = matches!(row.node, Node::Folder(_));
        let menu_node = row.node.clone();
        let indent = 6.0 + 12.0 * row.depth as f32;
        div()
            .id(("row", index))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .h(px(22.0))
            .pl(px(indent))
            .pr_2()
            .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
            .hover(|s| s.bg(rgb(theme::HOVER)))
            .cursor_pointer()
            .text_color(rgb(color))
            .child(
                div()
                    .w(px(16.0))
                    .flex()
                    .justify_center()
                    .text_size(px(10.0))
                    .text_color(rgb(badge_color))
                    .child(if caret.is_empty() { badge } else { caret }),
            )
            .child(div().child(row.label.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // A file click leaves the folder selection; a folder click sets it (in ToggleFolder).
                if !is_folder {
                    this.selected_folder = None;
                }
                if let Some(cmd) = &click {
                    this.run(cmd.clone(), window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    // The row handles the click; the empty space below must not reopen the menu.
                    cx.stop_propagation();
                    let items = this.menu_items(Some(&menu_node));
                    this.open_menu(ev.position, items, cx);
                }),
            )
    }

    /// The right-click menu for a row, or for the empty space when `node` is `None`.
    fn menu_items(&self, node: Option<&Node>) -> Vec<(SharedString, Cmd)> {
        let item = |label: &str, cmd: Cmd| (SharedString::from(label.to_string()), cmd);
        match node {
            None => vec![
                item("New Chapter", Cmd::NewChapter),
                item("Import Image\u{2026}", Cmd::ImportImage),
            ],
            Some(Node::Folder(path)) => {
                let expanded = !self.collapsed.contains(path);
                let mut items = Vec::new();
                items.push(item("New File\u{2026}", Cmd::NewFileIn(path.clone())));
                items.push(item("New Folder\u{2026}", Cmd::NewFolderIn(path.clone())));
                if path == "OEBPS/text" || path.starts_with("OEBPS/text/") {
                    items.push(item("New Chapter", Cmd::NewChapter));
                }
                items.push(item("Import Image\u{2026}", Cmd::ImportImage));
                if path != "OEBPS" {
                    items.push(item("Rename\u{2026}", Cmd::Rename(Node::Folder(path.clone()))));
                }
                items.push(item(
                    if expanded { "Collapse" } else { "Expand" },
                    Cmd::ToggleFolder(path.clone()),
                ));
                items
            }
            Some(Node::Chapter(href)) => {
                let index = self.project.chapters.iter().position(|c| &c.href == href).unwrap_or(0);
                let last = self.project.chapters.len().saturating_sub(1);
                let mut items = vec![
                    item("Open", Cmd::OpenChapter(href.clone(), View::Pretty)),
                    item("Open Source", Cmd::OpenChapter(href.clone(), View::Raw)),
                    item("Rename\u{2026}", Cmd::Rename(Node::Chapter(href.clone()))),
                    item("Duplicate", Cmd::DuplicateChapter(href.clone())),
                ];
                if index > 0 {
                    items.push(item("Move Up", Cmd::MoveChapter(href.clone(), -1)));
                }
                if index < last {
                    items.push(item("Move Down", Cmd::MoveChapter(href.clone(), 1)));
                }
                items.push(item("Delete", Cmd::DeleteChapter(href.clone())));
                items
            }
            Some(Node::Asset(href)) => {
                let mut items = Vec::new();
                let icon = explorer::icon_for(href);
                if icon.is_text() || icon == explorer::Icon::Image {
                    items.push(item("Open", Cmd::OpenFile(format!("OEBPS/{href}"))));
                }
                if is_image(href) && self.project.cover.as_deref() != Some(href.as_str()) {
                    items.push(item("Set as Cover", Cmd::SetCover(href.clone())));
                }
                items.push(item("Rename\u{2026}", Cmd::Rename(Node::Asset(href.clone()))));
                items.push(item("Delete", Cmd::DeleteAsset(href.clone())));
                items
            }
            Some(Node::Generated(path)) => {
                let mut items = vec![item("Open", Cmd::OpenFile(path.clone()))];
                if path == "OEBPS/content.opf" {
                    items.push(item("Open Metadata Editor", Cmd::OpenMetadata));
                }
                items
            }
        }
    }

    fn main_area(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.rail == Rail::Settings {
            return self.settings_page(cx).into_any_element();
        }
        if self.rail == Rail::Chat {
            return self.chat_page(cx).into_any_element();
        }
        let mut col = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .bg(rgb(theme::APP))
            .child(self.tab_strip(cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(self.editor_area(cx))
                    .children(self.script_cover(cx)),
            );
        if self.panel_visible() {
            col = col.child(self.bottom_panel(cx));
        }
        col.into_any_element()
    }

    fn tab_strip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div()
            .flex()
            .flex_row()
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_x_hidden();
        for (i, tab) in self.tabs.iter().enumerate() {
            let label = match tab {
                TabKind::Chapter { href, .. } => file_name(href).trim_end_matches(".xhtml").to_string(),
                TabKind::File { path, .. } => file_name(path).to_string(),
                TabKind::Image { href, .. } => file_name(href).to_string(),
                TabKind::Script { path, .. } => {
                    crate::scripts::id_of(path).unwrap_or_else(|| path.to_string_lossy().to_string())
                }
                TabKind::Metadata { .. } => "content.opf".to_string(),
            };
            let active = self.active == Some(i);
            tabs = tabs.child(
                div()
                    .id(("tab", i))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h_full()
                    .bg(rgb(if active { theme::APP } else { theme::TAB }))
                    .border_r_1()
                    .border_color(rgb(theme::BORDER))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            this.run(Cmd::ActivateTab(i), window, cx)
                        }),
                    )
                    .child(label)
                    .child(
                        div()
                            .id(("tab-close", i))
                            .px_1()
                            .rounded_sm()
                            .hover(|s| s.bg(rgb(theme::BUTTON_HOVER)))
                            .child("\u{00D7}")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.run(Cmd::CloseTab(i), window, cx)
                                }),
                            ),
                    ),
            );
        }
        let mut actions = div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap_1()
            .px_2();
        for action in self.tab_actions(cx) {
            actions = actions.child(action);
        }
        div()
            .flex()
            .flex_row()
            .h(px(34.0))
            .min_w_0()
            .bg(rgb(theme::BAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(tabs)
            .child(actions)
    }

    /// Icon buttons at the right end of the tab bar, for the active tab's kind only.
    fn tab_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) else {
            return Vec::new();
        };
        match tab {
            TabKind::Chapter { view, .. } => {
                let (glyph, tip, target) = if *view == View::Pretty {
                    ("\u{E943}", "Show XHTML source", View::Raw)
                } else {
                    ("\u{E7C3}", "Show formatted page", View::Pretty)
                };
                vec![ui::icon_button("tab-view", glyph, tip, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::SetView(target), window, cx)
                    }))
                    .into_any_element()]
            }
            TabKind::Script { path, .. } => {
                let (glyph, tip, command, active) = if self.script_running() {
                    ("\u{E71A}", "Stop script", Cmd::StopScript, true)
                } else {
                    // A file of a package runs the package's main file.
                    let name = crate::scripts::id_of(path)
                        .map(|id| crate::scripts::run_id_for(&id))
                        .unwrap_or_default();
                    ("\u{E768}", "Run script", Cmd::RunScript(name), false)
                };
                vec![ui::icon_button("tab-script-run", glyph, tip, active)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(command.clone(), window, cx)
                    }))
                    .into_any_element()]
            }
            TabKind::Metadata { view, .. } => {
                let (glyph, tip, target) = if *view == MetaView::Form {
                    ("\u{E943}", "Show content.opf source", MetaView::Source)
                } else {
                    ("\u{E77B}", "Edit book metadata", MetaView::Form)
                };
                vec![ui::icon_button("tab-metadata", glyph, tip, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::SetMetaView(target), window, cx)
                    }))
                    .into_any_element()]
            }
            _ => Vec::new(),
        }
    }

    /// The editor area with no book open: says what is needed, with the two ways to start.
    fn empty_book(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .text_color(rgb(theme::MUTED))
            .child(
                div()
                    .text_size(px(16.0))
                    .text_color(rgb(theme::TEXT))
                    .child("No book is open"),
            )
            .child("Create a new EPUB or open an existing one.")
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .mt_2()
                    .child(ui::button("empty-new", "New EPUB", true).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.run(Cmd::NewEpub, window, cx),
                    )))
                    .child(ui::button("empty-open", "Open EPUB", false).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| this.run(Cmd::OpenEpub, window, cx),
                    ))),
            )
    }

    fn editor_area(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.active.and_then(|i| self.tabs.get(i));
        match tab {
            None if !self.has_book => self.empty_book(cx).into_any_element(),
            None => div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_color(rgb(theme::MUTED))
                .child("Open a chapter from the explorer, or Book > Book Metadata for the book's details.")
                .into_any_element(),
            Some(TabKind::Metadata { view: MetaView::Form, .. }) => self.metadata_view(cx).into_any_element(),
            Some(TabKind::Metadata { raw, raw_error, .. }) => {
                let mut col = div().flex().flex_col().flex_1().min_h_0().child(
                    div()
                        .px_3()
                        .py_1()
                        .bg(rgb(theme::BAR))
                        .border_b_1()
                        .border_color(rgb(theme::BORDER))
                        .text_size(px(12.0))
                        .text_color(rgb(theme::MUTED))
                        .child("OEBPS/content.opf"),
                );
                if let Some(err) = raw_error {
                    col = col.child(
                        div()
                            .px_3()
                            .py_1()
                            .bg(rgb(0x5a1d1d))
                            .text_color(rgb(theme::ERROR))
                            .child(format!("Cannot show this as the book's details: {err}")),
                    );
                }
                col.child(source_with_menu(raw.clone(), true, cx)).into_any_element()
            }
            Some(TabKind::Script { path, raw, .. }) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .bg(rgb(theme::BAR))
                        .border_b_1()
                        .border_color(rgb(theme::BORDER))
                        .text_size(px(12.0))
                        .text_color(rgb(theme::MUTED))
                        .child(path.display().to_string()),
                )
                .child(raw.clone())
                .into_any_element(),
            Some(TabKind::Image { href, image }) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .bg(rgb(theme::BAR))
                        .border_b_1()
                        .border_color(rgb(theme::BORDER))
                        .text_size(px(12.0))
                        .text_color(rgb(theme::MUTED))
                        .child(format!("OEBPS/{href}")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_4()
                        .child(gpui::img(image.clone()).max_w_full().max_h_full()),
                )
                .into_any_element(),
            Some(TabKind::File { path, raw, .. }) => div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .px_3()
                        .py_1()
                        .bg(rgb(theme::BAR))
                        .border_b_1()
                        .border_color(rgb(theme::BORDER))
                        .text_size(px(12.0))
                        .text_color(rgb(theme::MUTED))
                        .child(path.clone()),
                )
                .child(source_with_menu(raw.clone(), spine_format::language_of(path).is_some(), cx))
                .into_any_element(),
            Some(TabKind::Chapter {
                pretty,
                raw,
                view,
                raw_error,
                ..
            }) => {
                let mut toolbar = div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .bg(rgb(theme::BAR))
                    .border_b_1()
                    .border_color(rgb(theme::BORDER));
                if *view == View::Pretty {
                    for (id, label, format) in format_buttons() {
                        toolbar = toolbar.child(ui::button(id, label, false).on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.run(Cmd::Format(format), window, cx)
                            },
                        )));
                    }
                    if pretty.read(cx).in_table() {
                        for (id, label, edit) in table_buttons() {
                            toolbar = toolbar.child(ui::button(id, label, false).on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.run(Cmd::Format(Format::TableEdit(edit)), window, cx)
                                },
                            )));
                        }
                    }
                } else {
                    toolbar = toolbar.child(
                        div()
                            .px_2()
                            .text_size(px(12.0))
                            .text_color(rgb(theme::MUTED))
                            .child("XHTML source"),
                    );
                }

                let mut col = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(toolbar);
                if let Some(err) = raw_error {
                    col = col.child(
                        div()
                            .px_3()
                            .py_1()
                            .bg(rgb(0x5a1d1d))
                            .text_color(rgb(theme::ERROR))
                            .child(format!("Cannot show this as a page: {err}")),
                    );
                }
                let content = match view {
                    View::Pretty => pretty.clone().into_any_element(),
                    View::Raw => source_with_menu(raw.clone(), true, cx),
                };
                col.child(content).into_any_element()
            }
        }
    }

    fn metadata_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("metadata")
            .track_focus(&self.meta_focus)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(48.0))
            .py(px(24.0))
            .gap_1()
            .child(div().text_size(px(18.0)).pb_2().child("Book metadata"))
            .child(
                div()
                    .text_color(rgb(theme::MUTED))
                    .pb_3()
                    .child("Click a value to change it. Changes are saved with the book. Other package metadata is kept; edit it in Source."),
            );
        for (i, field) in Field::ALL.iter().copied().enumerate() {
            let value = field.get(&self.project.metadata);
            let shown = if value.is_empty() { "(not set)".to_string() } else { value.clone() };
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(theme::BORDER))
                    .child(
                        div()
                            .w(px(140.0))
                            .text_color(rgb(theme::MUTED))
                            .child(field.label()),
                    )
                    .child(
                        div()
                            .id(("meta", i))
                            .flex_1()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(theme::HOVER)))
                            .text_color(rgb(if value.is_empty() { theme::MUTED } else { theme::TEXT }))
                            .child(shown)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.run(Cmd::EditField(field), window, cx)
                            })),
                    ),
            );
        }
        let cover = self.project.cover.clone().unwrap_or_else(|| "(none)".into());
        body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .py_1()
                .child(div().w(px(140.0)).text_color(rgb(theme::MUTED)).child("Cover"))
                .child(div().px_2().child(cover)),
        )
        .child(
            div()
                .pt_3()
                .text_color(rgb(theme::MUTED))
                .child("To set a cover, right-click an image in the explorer and choose Set as Cover."),
        )
    }

    fn bottom_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let problems = self.problems.len();
        let tab = |id: &'static str, label: String, tab: PanelTab, active: bool| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .cursor_pointer()
                .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
                .border_b_1()
                .border_color(rgb(if active { theme::ACCENT } else { theme::BAR }))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.run(Cmd::PanelTab(tab), window, cx)
                }))
        };
        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .h(px(28.0))
            .px_2()
            .bg(rgb(theme::BAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(tab(
                "panel-problems",
                format!("PROBLEMS {problems}"),
                PanelTab::Problems,
                self.panel_tab == PanelTab::Problems,
            ))
            .child(tab(
                "panel-output",
                "OUTPUT".into(),
                PanelTab::Output,
                self.panel_tab == PanelTab::Output,
            ))
            .child(div().flex_1())
            .children(self.script_running().then(|| {
                ui::icon_button("panel-stop-script", "\u{E71A}", "Stop script", true)
                    .mr_1()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::StopScript, window, cx)
                    }))
                    .into_any_element()
            }))
            .child(
                div()
                    .id("panel-close")
                    .px_2()
                    .cursor_pointer()
                    .child("\u{00D7}")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::TogglePanel, window, cx)
                    })),
            );

        // The Output and Problems text is read-only and selectable; the editors show it.
        let muted = |text: &'static str| div().px_3().py_1().text_color(rgb(theme::MUTED)).child(text);
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .font_family("Consolas")
            .child(match self.panel_tab {
                PanelTab::Problems if self.problems.is_empty() => muted("No problems.").into_any_element(),
                PanelTab::Problems => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .py_1()
                    .child(self.problems_view.clone())
                    .into_any_element(),
                PanelTab::Output if self.output.is_empty() => muted("No output yet.").into_any_element(),
                PanelTab::Output => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .py_1()
                    .child(self.output_view.clone())
                    .into_any_element(),
            });

        div()
            .flex()
            .flex_col()
            .relative()
            .h(px(self.panel_height))
            .bg(rgb(theme::APP))
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .child(header)
            .child(body)
            .child(self.resize_handle(Drag::Panel, cx))
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (chapters, chars) = self.stats(cx);
        let left: SharedString = match (&self.link_hint, &self.message) {
            (Some(hint), _) => hint.clone().into(),
            (None, Some(message)) => message.clone(),
            (None, None) if !self.has_book => "No book open".into(),
            (None, None) => format!(
                "{chapters} chapters \u{00B7} {chars} characters{}",
                if self.dirty { " \u{00B7} unsaved changes" } else { "" }
            )
            .into(),
        };
        let view = if self.rail == Rail::Settings {
            "Settings"
        } else if self.rail == Rail::Chat {
            "Chat"
        } else {
            match self.active.and_then(|i| self.tabs.get(i)) {
                Some(TabKind::Chapter { view: View::Pretty, .. }) => "Pretty",
                Some(TabKind::Chapter { view: View::Raw, .. }) => "XHTML source",
                Some(TabKind::Metadata { view: MetaView::Form, .. }) => "Metadata",
                Some(TabKind::Metadata { .. }) => "Source",
                Some(TabKind::File { .. }) => "Source",
                Some(TabKind::Image { .. }) => "Image",
                Some(TabKind::Script { .. }) => "Script",
                None => "",
            }
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(STATUS_H))
            .px_3()
            .bg(rgb(theme::ACCENT))
            .text_color(white())
            .text_size(px(12.0))
            .child(left)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(format!("{}", view))
                    .children(self.mcp.as_ref().map(|s| format!("MCP :{}", s.port())))
                    .child(format!("Problems: {}", self.problems.len())),
            )
    }
}

/// A window caption button (minimize, maximize/restore, close). The platform
/// handles the click through its control area, so no click handler is needed.
pub(crate) fn caption_button(id: &'static str, glyph: &str, area: WindowControlArea, hover: u32) -> impl IntoElement {
    div()
        .id(id)
        .w(px(46.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe Fluent Icons")
        .text_size(px(10.0))
        .window_control_area(area)
        .hover(move |s| s.bg(rgb(hover)))
        .child(glyph.to_string())
}

/// One icon of the activity rail. Clicking selects its panel; the tooltip names it.
fn rail_item(
    id: &'static str,
    glyph: &'static str,
    tooltip: &'static str,
    active: bool,
    rail: Rail,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(40.0))
        .h(px(40.0))
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe Fluent Icons")
        .text_size(px(18.0))
        .border_l_2()
        .border_color(rgb(if active { theme::ACCENT } else { theme::BAR }))
        .text_color(rgb(if active { theme::TEXT } else { theme::MUTED }))
        .cursor_pointer()
        .hover(|s| s.text_color(rgb(theme::TEXT)))
        .tooltip(ui::tooltip(tooltip))
        .child(glyph)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.run(Cmd::SelectRail(rail), window, cx)
        }))
}

fn format_buttons() -> [(&'static str, &'static str, Format); 16] {
    [
        ("undo", "Undo", Format::Undo),
        ("redo", "Redo", Format::Redo),
        ("bold", "B", Format::Mark(Mark::Bold)),
        ("italic", "I", Format::Mark(Mark::Italic)),
        ("underline", "U", Format::Mark(Mark::Underline)),
        ("code", "</>", Format::Mark(Mark::Code)),
        ("paragraph", "P", Format::Kind(BlockKind::Paragraph)),
        ("h1", "H1", Format::Toggle(BlockKind::Heading(1))),
        ("h2", "H2", Format::Toggle(BlockKind::Heading(2))),
        ("h3", "H3", Format::Toggle(BlockKind::Heading(3))),
        ("bullets", "\u{2022} List", Format::Toggle(BlockKind::ListItem { ordered: false })),
        ("numbers", "1. List", Format::Toggle(BlockKind::ListItem { ordered: true })),
        ("quote", "Quote", Format::Toggle(BlockKind::Quote)),
        ("image", "Image", Format::Image),
        ("link", "Link", Format::Link),
        ("table", "Table", Format::Table),
    ]
}

/// The row, column and table commands shown in the toolbar while the caret is in a table.
fn table_buttons() -> [(&'static str, &'static str, TableEdit); 7] {
    [
        ("row-above", "+ Row above", TableEdit::RowAbove),
        ("row-below", "+ Row below", TableEdit::RowBelow),
        ("row-delete", "- Row", TableEdit::DeleteRow),
        ("col-left", "+ Column left", TableEdit::ColLeft),
        ("col-right", "+ Column right", TableEdit::ColRight),
        ("col-delete", "- Column", TableEdit::DeleteCol),
        ("table-delete", "Delete table", TableEdit::DeleteTable),
    ]
}

fn is_image(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}
