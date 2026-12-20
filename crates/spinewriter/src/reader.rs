//! The EPUB reader window. It shows one chapter at a time with a contents list.
//!
//! Two sources: a live reader that follows the book open in the editor (including
//! edits not yet saved), and a standalone reader started with `--reader`, which
//! opens a file on its own. The window draws its own title bar with File, View and
//! Help menus, and a Preferences dialog sets the theme, text size and column width.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    deferred, div, point, prelude::*, px, rgb, rgba, AnyElement, App, ClickEvent, Context, Div,
    Entity, FocusHandle, Focusable, Font, Hsla, Image, ImageFormat, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, ScrollHandle, SharedString, Stateful, StyledText, Subscription, Window,
    WindowControlArea, relative,
};
use spine_doc::{attr, Block, Document, Run};
use spine_epub::{Asset, Project, TocEntry};

use crate::editor::rich::{self, styled_runs};
use crate::prefs::{self, Prefs, TextSize, Theme, Width};
use crate::ui::theme;
use crate::view::{caption_button, CLOSE_HOVER, TITLE_H};
use crate::workspace::{file_name, Workspace, LICENSE_NAME, REPOSITORY};

/// Width of the contents list on the left.
use crate::preview::Shown;

const SIDEBAR_W: f32 = 240.0;

// ---------------------------------------------------------------------------
// Pure helpers
// ---------------------------------------------------------------------------

/// Turns an image `src` written in chapter `chapter` into the zip href of the
/// asset, relative to `OEBPS/` (for example `text/c.xhtml` + `../images/a.png`
/// gives `images/a.png`). Returns `None` for links to other places (`https:`,
/// `data:`) and for empty sources.
pub fn resolve_href(chapter: &str, src: &str) -> Option<String> {
    let src = src.split(['?', '#']).next()?.trim();
    if src.is_empty() || src.contains(':') {
        return None;
    }
    let mut parts: Vec<&str> = if src.starts_with('/') {
        Vec::new()
    } else {
        chapter
            .rsplit_once('/')
            .map(|(dir, _)| dir.split('/').collect())
            .unwrap_or_default()
    };
    for segment in src.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// The chapter `delta` steps from `current`, clamped to the ends of the book.
pub fn step(len: usize, current: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    (current as isize + delta).clamp(0, len as isize - 1) as usize
}

/// What is on screen, for telling when the view changed: a chapter, or a file by name.
fn shown_key(content: &Option<Shown>, current: &str) -> String {
    match content {
        None | Some(Shown::Chapter(_)) => format!("chapter:{current}"),
        Some(Shown::Page { name, .. }) | Some(Shown::Svg { name, .. }) | Some(Shown::Raw { name, .. }) => {
            format!("file:{name}")
        }
        Some(Shown::Image { href, .. }) => format!("image:{href}"),
    }
}

/// The name of a file on screen, for the toolbar.
fn shown_name(shown: &Shown) -> String {
    match shown {
        Shown::Chapter(href) => href.clone(),
        Shown::Page { name, .. } | Shown::Image { name, .. } | Shown::Svg { name, .. } | Shown::Raw { name, .. } => {
            name.clone()
        }
    }
}

/// A picture filling the page, centred.
fn picture(image: Arc<Image>) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(gpui::img(image).max_w_full().max_h_full())
        .into_any_element()
}

/// A line in the contents list.
#[derive(Debug, Clone, PartialEq)]
pub struct TocRow {
    pub depth: usize,
    pub label: String,
    /// Chapter href, without any `#fragment`.
    pub href: String,
}

/// The contents list: the book's own table of contents when it has one, otherwise
/// one line per chapter. `chapters` pairs each chapter's href with its label.
pub fn toc_rows(toc: &[TocEntry], chapters: &[(String, String)]) -> Vec<TocRow> {
    if toc.is_empty() {
        return chapters
            .iter()
            .map(|(href, label)| TocRow {
                depth: 0,
                label: label.clone(),
                href: href.clone(),
            })
            .collect();
    }
    fn walk(entries: &[TocEntry], depth: usize, out: &mut Vec<TocRow>) {
        for entry in entries {
            out.push(TocRow {
                depth,
                label: entry.label.clone(),
                href: entry.href.split('#').next().unwrap_or("").to_string(),
            });
            walk(&entry.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(toc, 0, &mut out);
    out
}

/// A chapter's name for the contents list: its title, else its first heading, else
/// its file name.
pub fn chapter_label(doc: &Document, href: &str) -> String {
    let title = doc.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    for block in &doc.blocks {
        if let Block::Heading { runs, .. } = block {
            let text = plain(runs);
            if !text.is_empty() {
                return text;
            }
        }
    }
    file_name(href).to_string()
}

fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect::<String>().trim().to_string()
}

/// The image format GPUI should decode for a file name, by its extension.
pub(crate) fn format_for(href: &str) -> Option<ImageFormat> {
    let ext = href.rsplit('.').next()?.to_ascii_lowercase();
    match ext.as_str() {
        "png" => Some(ImageFormat::Png),
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "gif" => Some(ImageFormat::Gif),
        "webp" => Some(ImageFormat::Webp),
        "svg" => Some(ImageFormat::Svg),
        _ => None,
    }
}

/// The menus of the reader's title bar, left to right.
pub const READER_MENUS: [&str; 3] = ["File", "View", "Help"];

/// A command from the reader's menus, keys or buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderCmd {
    Open,
    Preferences,
    Close,
    ToggleContents,
    PreviousChapter,
    NextChapter,
    About,
}

/// The items of menu `index` in [`READER_MENUS`]: a label (with the shortcut after
/// a tab) and its command. The contents item's label follows whether it is shown.
pub fn reader_menu_items(index: usize, sidebar_open: bool) -> Vec<(String, ReaderCmd)> {
    let items: Vec<(&str, ReaderCmd)> = match index {
        0 => vec![
            ("Open...\tCtrl+O", ReaderCmd::Open),
            ("Preferences...\tCtrl+,", ReaderCmd::Preferences),
            ("Close\tCtrl+W", ReaderCmd::Close),
        ],
        1 => vec![
            (
                if sidebar_open { "Hide Contents\tCtrl+B" } else { "Show Contents\tCtrl+B" },
                ReaderCmd::ToggleContents,
            ),
            ("Previous Chapter\tLeft", ReaderCmd::PreviousChapter),
            ("Next Chapter\tRight", ReaderCmd::NextChapter),
        ],
        _ => vec![("About SpineWriter Reader", ReaderCmd::About)],
    };
    items.into_iter().map(|(label, cmd)| (label.to_string(), cmd)).collect()
}

/// The colours of the reader window. The dark palette is the look the reader has
/// always had; the light one is for reading in bright rooms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub page: u32,
    pub body_text: u32,
    pub sidebar: u32,
    pub bar: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub selected: u32,
    pub hover: u32,
    pub button: u32,
    pub button_hover: u32,
    pub accent: u32,
    pub error: u32,
    pub link: u32,
    pub code_bg: u32,
    pub code_block_bg: u32,
    pub quote_bar: u32,
    pub rule: u32,
    pub menu: u32,
    pub menu_border: u32,
}

impl Palette {
    pub fn of(theme: Theme) -> Palette {
        match theme {
            Theme::Dark => Palette::dark(),
            Theme::Light => Palette::light(),
        }
    }

    pub fn dark() -> Palette {
        Palette {
            page: theme::APP,
            body_text: rich::TEXT,
            sidebar: theme::BAR,
            bar: theme::BAR,
            border: theme::BORDER,
            text: theme::TEXT,
            muted: rich::MUTED,
            selected: theme::SELECTED,
            hover: theme::HOVER,
            button: theme::BUTTON,
            button_hover: theme::BUTTON_HOVER,
            accent: theme::ACCENT,
            error: theme::ERROR,
            link: rich::LINK,
            code_bg: rich::CODE_BG,
            code_block_bg: rich::CODE_BLOCK_BG,
            quote_bar: rich::QUOTE_BAR,
            rule: rich::RULE,
            menu: theme::MENU,
            menu_border: theme::MENU_BORDER,
        }
    }

    pub fn light() -> Palette {
        Palette {
            page: 0xffffff,
            body_text: 0x1f1f1f,
            sidebar: 0xf3f3f3,
            bar: 0xe9e9e9,
            border: 0xd4d4d4,
            text: 0x1f1f1f,
            muted: 0x6b6b6b,
            selected: 0xcfe3f7,
            hover: 0xe2e2e2,
            button: 0xdcdcdc,
            button_hover: 0xc9c9c9,
            accent: 0x0066b8,
            error: 0xc72e0f,
            link: 0x0a58ca,
            code_bg: 0xeeeeee,
            code_block_bg: 0xf4f4f4,
            quote_bar: 0xb5b5b5,
            rule: 0xc8c8c8,
            menu: 0xffffff,
            menu_border: 0xc8c8c8,
        }
    }
}

/// What the page is drawn with this frame: colours, text scale and column width.
#[derive(Clone, Copy)]
struct Look {
    pal: Palette,
    scale: f32,
    column: f32,
}

impl Look {
    fn now() -> Look {
        let prefs: Prefs = prefs::current();
        Look {
            pal: Palette::of(prefs.theme),
            scale: prefs.text.scale(),
            column: prefs.width.column(),
        }
    }
}

// ---------------------------------------------------------------------------
// The view
// ---------------------------------------------------------------------------

/// Where the reader gets its book.
pub enum Source {
    /// The book open in the editor. Reads the live chapter text, so unsaved edits show.
    Live(Entity<Workspace>),
    /// A book opened by the reader itself. `error` is why the file would not open.
    Own {
        project: Option<Project>,
        error: Option<SharedString>,
    },
}

/// A dialog over the reader window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    Preferences,
    About,
    /// A message with an OK button, such as a file that would not open.
    Error(SharedString),
}

pub struct Reader {
    source: Source,
    /// The chapter on screen, by href.
    current: Option<String>,
    scroll: ScrollHandle,
    /// Decoded images by asset href, with the byte length they were decoded from.
    images: HashMap<String, (usize, Arc<Image>)>,
    focus: FocusHandle,
    /// Whether the contents sidebar is shown. Per window, not saved between runs.
    sidebar: bool,
    /// Index into [`READER_MENUS`] of the open menu.
    menu_open: Option<usize>,
    dialog: Option<Dialog>,
    /// Keeps the reader in step with the editor. Only set for a live reader, and
    /// dropped once the reader opens a file of its own.
    _observe: Option<Subscription>,
    /// What a live reader shows: the editor's active tab as of the last render.
    shown: Option<Shown>,
    /// What was on screen last, so the scroll resets when it changes.
    shown_key: String,
    /// The SVG last decoded, kept while its text is unchanged.
    svg: Option<(String, Arc<Image>)>,
}

impl Reader {
    /// A reader that follows the editor's book.
    pub fn live(workspace: Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&workspace, |_, _, cx| cx.notify());
        Reader {
            source: Source::Live(workspace),
            ..Self::base(cx)
        }
        .with_observe(observe)
    }

    /// A standalone reader, showing `project` if there is one.
    pub fn own(project: Option<Project>, error: Option<String>, cx: &mut Context<Self>) -> Self {
        Reader {
            source: Source::Own {
                project,
                error: error.map(Into::into),
            },
            ..Self::base(cx)
        }
    }

    fn base(cx: &mut Context<Self>) -> Self {
        Reader {
            source: Source::Own {
                project: None,
                error: None,
            },
            current: None,
            scroll: ScrollHandle::new(),
            images: HashMap::new(),
            focus: cx.focus_handle(),
            sidebar: true,
            menu_open: None,
            dialog: None,
            _observe: None,
            shown: None,
            shown_key: String::new(),
            svg: None,
        }
    }

    fn with_observe(mut self, observe: Subscription) -> Self {
        self._observe = Some(observe);
        self
    }

    /// Runs `f` on the book, if one is open.
    fn with_project<R>(&self, cx: &App, f: impl FnOnce(&Project) -> R) -> Option<R> {
        match &self.source {
            Source::Live(workspace) => {
                let ws = workspace.read(cx);
                ws.has_book.then(|| f(&ws.project))
            }
            Source::Own { project, .. } => project.as_ref().map(f),
        }
    }

    /// Whether a book is on screen.
    fn book_showing(&self, cx: &App) -> bool {
        self.with_project(cx, |_| ()).is_some()
    }

    /// A chapter's document as it is now. For a chapter open in the editor this is
    /// the editor's text, not the copy saved in the project.
    fn doc_of(&self, href: &str, cx: &App) -> Option<Document> {
        match &self.source {
            Source::Live(workspace) => workspace.read(cx).live_document(href, cx),
            Source::Own { project, .. } => project
                .as_ref()?
                .chapters
                .iter()
                .find(|c| c.href == href)
                .map(|c| c.document.clone()),
        }
    }

    fn chapter_hrefs(&self, cx: &App) -> Vec<String> {
        self.with_project(cx, |p| p.chapters.iter().map(|c| c.href.clone()).collect())
            .unwrap_or_default()
    }

    /// The contents list, with each chapter's label taken from its current text.
    fn contents(&self, cx: &App) -> Vec<TocRow> {
        let toc = self.with_project(cx, |p| p.toc.clone()).unwrap_or_default();
        let chapters: Vec<(String, String)> = self
            .chapter_hrefs(cx)
            .into_iter()
            .map(|href| {
                let label = self
                    .label_of(&href, cx)
                    .unwrap_or_else(|| file_name(&href).to_string());
                (href, label)
            })
            .collect();
        toc_rows(&toc, &chapters)
    }

    /// A chapter's contents label, read in place. Copying every chapter for this, on every
    /// frame, made the reader slow on a large book.
    fn label_of(&self, href: &str, cx: &App) -> Option<String> {
        match &self.source {
            Source::Live(workspace) => workspace
                .read(cx)
                .with_live_document(href, cx, |doc| chapter_label(doc, href)),
            Source::Own { project, .. } => project
                .as_ref()?
                .chapters
                .iter()
                .find(|c| c.href == href)
                .map(|c| chapter_label(&c.document, href)),
        }
    }

    fn book_title(&self, cx: &App) -> Option<String> {
        self.with_project(cx, |p| {
            if p.metadata.title.trim().is_empty() {
                "Untitled book".to_string()
            } else {
                p.metadata.title.clone()
            }
        })
    }

    /// The asset with `href`, read in place so large images are not copied.
    fn with_asset<R>(&self, href: &str, cx: &App, f: impl FnOnce(&Asset) -> R) -> Option<R> {
        self.with_project(cx, |p| p.assets.iter().find(|a| a.href == href).map(f))
            .flatten()
    }

    /// The decoded image for an asset, or `None` if it is missing or not an image
    /// format GPUI can show (such as a font).
    fn image_for(&mut self, href: &str, cx: &App) -> Option<Arc<Image>> {
        let format = format_for(href)?;
        let len = self.with_asset(href, cx, |a| a.len() as usize)?;
        if let Some((cached_len, image)) = self.images.get(href) {
            if *cached_len == len {
                return Some(image.clone());
            }
        }
        let bytes = self.with_asset(href, cx, |a| a.bytes().ok().map(|b| b.into_owned()))??;
        let image = Arc::new(Image::from_bytes(format, bytes));
        self.images.insert(href.to_string(), (len, image.clone()));
        Some(image)
    }

    /// Shows or hides the contents sidebar. The page keeps its scroll position.
    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar = !self.sidebar;
        cx.notify();
    }

    fn select(&mut self, href: &str, cx: &mut Context<Self>) {
        if self.chapter_hrefs(cx).iter().any(|h| h == href) {
            self.current = Some(href.to_string());
            self.scroll.set_offset(point(px(0.0), px(0.0)));
            cx.notify();
        }
    }

    /// Shows a chapter the reader was asked for. A live reader opens its tab in the
    /// editor, which then shows it here; the standalone reader shows it directly.
    fn choose(&mut self, href: &str, cx: &mut Context<Self>) {
        match &self.source {
            Source::Live(workspace) => {
                let workspace = workspace.clone();
                workspace.update(cx, |ws, cx| ws.reader_open_chapter(href, cx));
            }
            Source::Own { .. } => self.select(href, cx),
        }
    }

    fn go(&mut self, delta: isize, cx: &mut Context<Self>) {
        let hrefs = self.chapter_hrefs(cx);
        let here = self
            .current
            .as_ref()
            .and_then(|c| hrefs.iter().position(|h| h == c))
            .unwrap_or(0);
        if let Some(next) = hrefs.get(step(hrefs.len(), here, delta)).cloned() {
            self.choose(&next, cx);
        }
    }

    /// Scrolls the page by about nine tenths of its height in `dir` (1 down, -1 up).
    fn scroll_page(&mut self, dir: f32, cx: &mut Context<Self>) {
        let viewport = self.scroll.bounds().size.height;
        let offset = self.scroll.offset();
        let max = self.scroll.max_offset().height;
        let y = (offset.y - px(dir * 0.9 * f32::from(viewport))).max(-max).min(px(0.0));
        self.scroll.set_offset(point(offset.x, y));
        cx.notify();
    }

    /// Shows a book read in the background when the reader was started with one on the
    /// command line. A file that would not open says why.
    pub fn finish_import(&mut self, path: std::path::PathBuf, result: Result<Project, String>, cx: &mut Context<Self>) {
        match result {
            Ok(project) => {
                self.source = Source::Own {
                    project: Some(project),
                    error: None,
                };
                self._observe = None;
                self.current = None;
                self.images.clear();
                self.scroll.set_offset(point(px(0.0), px(0.0)));
            }
            Err(err) => {
                self.source = Source::Own {
                    project: None,
                    error: Some(format!("Could not open {}: {err}", path.display()).into()),
                };
            }
        }
        cx.notify();
    }

    /// File > Open: picks an EPUB and shows it in this window. The reader stops
    /// following the editor. A file that will not open leaves the book on screen
    /// and says why in a dialog.
    fn open_book(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("EPUB", &["epub"])
            .pick_file()
        else {
            return;
        };
        match spine_epub::import_epub(&path) {
            Ok((project, _)) => {
                self.source = Source::Own {
                    project: Some(project),
                    error: None,
                };
                self._observe = None;
                self.current = None;
                self.images.clear();
                self.scroll.set_offset(point(px(0.0), px(0.0)));
            }
            Err(err) => {
                let message = format!("Could not open {}: {err}", path.display());
                if self.book_showing(cx) {
                    self.dialog = Some(Dialog::Error(message.into()));
                } else {
                    self.source = Source::Own {
                        project: None,
                        error: Some(message.into()),
                    };
                }
            }
        }
        cx.notify();
    }

    /// Runs a menu, toolbar or key command.
    fn run(&mut self, cmd: ReaderCmd, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = None;
        match cmd {
            ReaderCmd::Open => self.open_book(cx),
            ReaderCmd::Preferences => self.dialog = Some(Dialog::Preferences),
            ReaderCmd::Close => window.remove_window(),
            ReaderCmd::ToggleContents => self.toggle_sidebar(cx),
            ReaderCmd::PreviousChapter => self.go(-1, cx),
            ReaderCmd::NextChapter => self.go(1, cx),
            ReaderCmd::About => self.dialog = Some(Dialog::About),
        }
        cx.notify();
    }

    /// Changes a setting for every reader window, and saves it.
    fn set_pref(&mut self, change: fn(&mut Prefs), cx: &mut Context<Self>) {
        prefs::update(change);
        cx.notify();
    }

    fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        if key == "escape" {
            if self.dialog.is_some() {
                self.dialog = None;
            } else {
                self.menu_open = None;
            }
            cx.notify();
            return;
        }
        if let Some(dialog) = &self.dialog {
            if key == "enter" && matches!(dialog, Dialog::Error(_)) {
                self.dialog = None;
                cx.notify();
            }
            return;
        }
        if self.menu_open.is_some() {
            return;
        }
        match (key, ctrl) {
            ("right", _) => self.go(1, cx),
            ("left", _) => self.go(-1, cx),
            ("pagedown" | "space", _) => self.scroll_page(1.0, cx),
            ("pageup", _) => self.scroll_page(-1.0, cx),
            ("w", true) => self.run(ReaderCmd::Close, window, cx),
            ("b", true) => self.run(ReaderCmd::ToggleContents, window, cx),
            ("o", true) => self.run(ReaderCmd::Open, window, cx),
            (",", true) => self.run(ReaderCmd::Preferences, window, cx),
            _ => {}
        }
    }

    /// One block of the page. `ordinal` is the number of an ordered list item.
    fn block_element(
        &mut self,
        chapter: &str,
        block: &Block,
        ordinal: usize,
        base: &Font,
        look: Look,
        cx: &App,
    ) -> AnyElement {
        let pal = look.pal;
        let (size, above, below, indent) = rich::metrics(block);
        let (size, above, below) = (size * look.scale, above * look.scale, below * look.scale);
        match block {
            Block::Paragraph { runs, .. } => div()
                .text_size(px(size))
                .pt(px(above))
                .pb(px(below))
                .pl(px(indent))
                .child(rich_text(runs, base, pal.body_text, false, &pal))
                .into_any_element(),
            Block::Heading { runs, .. } => div()
                .text_size(px(size))
                .pt(px(above))
                .pb(px(below))
                .child(rich_text(runs, base, pal.body_text, true, &pal))
                .into_any_element(),
            Block::Cell { runs, .. } => div()
                .text_size(px(size))
                .pt(px(above))
                .pb(px(below))
                .child(rich_text(runs, base, pal.body_text, false, &pal))
                .into_any_element(),
            Block::Quote { runs, .. } => div()
                .pt(px(above))
                .pb(px(below))
                .pl(px(12.0))
                .border_l_3()
                .border_color(rgb(pal.quote_bar))
                .text_size(px(size))
                .child(rich_text(runs, base, pal.body_text, false, &pal))
                .into_any_element(),
            Block::ListItem { ordered, runs, .. } => {
                let marker = if *ordered {
                    format!("{ordinal}.")
                } else {
                    "\u{2022}".to_string()
                };
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .pb(px(below))
                    .pl(px(indent))
                    .text_size(px(size))
                    .child(div().w(px(24.0)).text_color(rgb(pal.muted)).child(marker))
                    .child(div().flex_1().child(rich_text(runs, base, pal.body_text, false, &pal)))
                    .into_any_element()
            }
            Block::Image { src, alt, .. } => {
                let shown = resolve_href(chapter, src).and_then(|href| self.image_for(&href, cx));
                match shown {
                    Some(image) => div()
                        .pt(px(above))
                        .pb(px(below))
                        .child(gpui::img(image).max_w_full())
                        .into_any_element(),
                    None => div()
                        .pt(px(above))
                        .pb(px(below))
                        .text_color(rgb(pal.muted))
                        .child(format!("[image: {alt}]"))
                        .into_any_element(),
                }
            }
            Block::HorizontalRule => div()
                .pt(px(above))
                .pb(px(below))
                .child(div().h(px(1.0)).bg(rgb(pal.rule)))
                .into_any_element(),
            Block::CodeBlock(code) => div()
                .pt(px(above))
                .pb(px(below))
                .child(
                    div()
                        .p_3()
                        .rounded_sm()
                        .bg(rgb(pal.code_block_bg))
                        .font(rich::mono_font())
                        .text_size(px(13.0 * look.scale))
                        .child(code.clone()),
                )
                .into_any_element(),
            Block::Raw(_) => div()
                .pt(px(above))
                .pb(px(below))
                .text_size(px(13.0 * look.scale))
                .text_color(rgb(pal.muted))
                .child("Content the reader does not show (see the XHTML source in the editor).")
                .into_any_element(),
            Block::GroupStart { .. } | Block::GroupEnd { .. } => div().into_any_element(),
        }
    }

    /// The page of the current chapter.
    fn page(&mut self, href: &str, window: &Window, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc_of(href, cx) else {
            return div()
                .p_6()
                .text_color(rgb(look.pal.muted))
                .child("This chapter is not in the book.")
                .into_any_element();
        };
        self.page_for(href, doc, window, look, cx)
    }

    /// A document laid out as a page. `href` is where it sits in the book, so its
    /// images resolve from there.
    fn page_for(&mut self, href: &str, doc: Document, window: &Window, look: Look, cx: &App) -> AnyElement {
        let base = window.text_style().font();
        let mut blocks = Vec::with_capacity(doc.blocks.len());
        let mut ordinal = 0usize;
        let mut prev_ordered = false;
        let mut i = 0usize;
        while i < doc.blocks.len() {
            let block = &doc.blocks[i];
            if matches!(block, Block::GroupStart { tag, .. } if tag == "table") {
                let end = (i + 1..doc.blocks.len())
                    .find(|&j| matches!(&doc.blocks[j], Block::GroupEnd { tag } if tag == "table"))
                    .unwrap_or(doc.blocks.len() - 1);
                blocks.push(table_element(&doc.blocks[i..=end], &base, look));
                prev_ordered = false;
                i = end + 1;
                continue;
            }
            let ordered = matches!(block, Block::ListItem { ordered: true, .. });
            ordinal = if ordered && prev_ordered { ordinal + 1 } else { 1 };
            prev_ordered = ordered;
            blocks.push(self.block_element(href, block, ordinal, &base, look, cx));
            i += 1;
        }
        div()
            .id("reader-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w(px(look.column))
                            .max_w_full()
                            .px_6()
                            .py_8()
                            .text_color(rgb(look.pal.body_text))
                            .children(blocks),
                    ),
            )
            .into_any_element()
    }

    /// A file the editor shows, drawn in the reader: a page, a picture, or plain text.
    fn shown_page(&mut self, shown: &Shown, window: &Window, look: Look, cx: &mut Context<Self>) -> AnyElement {
        match shown {
            Shown::Chapter(href) => self.page(href, window, look, cx),
            Shown::Page { base, text, markdown, .. } => {
                let doc = if *markdown {
                    crate::preview::markdown_to_document(text)
                } else {
                    crate::preview::html_to_document(text)
                };
                // A page with an element the reader cannot draw (such as a nav's <nav>, kept as
                // a raw block) shows its source, as a file the reader cannot render does.
                match doc {
                    Some(doc) if !doc.blocks.iter().any(|b| matches!(b, Block::Raw(_))) => {
                        self.page_for(base, doc, window, look, cx)
                    }
                    _ => self.raw_view(text, look),
                }
            }
            Shown::Image { href, .. } => match self.image_for(href, cx) {
                Some(image) => picture(image),
                None => div()
                    .p_6()
                    .text_color(rgb(look.pal.muted))
                    .child("This image cannot be shown.")
                    .into_any_element(),
            },
            Shown::Svg { text, .. } => {
                let image = match &self.svg {
                    Some((known, image)) if known == text => image.clone(),
                    _ => {
                        let image = Arc::new(Image::from_bytes(ImageFormat::Svg, text.clone().into_bytes()));
                        self.svg = Some((text.clone(), image.clone()));
                        image
                    }
                };
                picture(image)
            }
            Shown::Raw { text, .. } => self.raw_view(text, look),
        }
    }

    /// Plain text, one line per row, in a box that scrolls.
    fn raw_view(&self, text: &str, look: Look) -> AnyElement {
        let mut lines = div()
            .flex()
            .flex_col()
            .p_6()
            .font(rich::mono_font())
            .text_size(px(13.0 * look.scale))
            .text_color(rgb(look.pal.body_text));
        for line in text.lines() {
            let line = if line.is_empty() { " ".to_string() } else { line.to_string() };
            lines = lines.child(div().child(line));
        }
        div()
            .id("reader-raw")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(lines)
            .into_any_element()
    }

    fn empty_state(&self, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let pal = look.pal;
        let (message, error, offer_open) = match &self.source {
            Source::Live(_) => ("Open a book in the editor first.", None, false),
            Source::Own { error, .. } => ("No book is open.", error.clone(), true),
        };
        let mut col = div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .text_color(rgb(pal.muted))
            .child(div().text_size(px(16.0)).text_color(rgb(pal.text)).child(message));
        if let Some(error) = error {
            col = col.child(div().text_color(rgb(pal.error)).child(error));
        }
        if offer_open {
            col = col.child(
                pbutton("reader-open", "Open EPUB", true, pal)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(ReaderCmd::Open, window, cx))),
            );
        }
        col.into_any_element()
    }

    /// The title bar: menus at the left, the book title centred (and the drag
    /// area), and the caption buttons at the right.
    fn title_bar(&self, title: &str, look: Look, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = look.pal;
        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(TITLE_H))
            .bg(rgb(pal.bar))
            .border_b_1()
            .border_color(rgb(pal.border))
            .text_size(px(12.0));
        for (i, name) in READER_MENUS.iter().enumerate() {
            let is_open = self.menu_open == Some(i);
            let mut item = div()
                .id(("reader-menu", i))
                .relative()
                .h_full()
                .flex()
                .items_center()
                .px_3()
                .cursor_pointer()
                .bg(rgb(if is_open { pal.selected } else { pal.bar }))
                .hover(move |s| s.bg(rgb(pal.hover)))
                .child(*name)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.menu_open = if this.menu_open == Some(i) { None } else { Some(i) };
                    cx.notify();
                }))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    // Once one menu is open, hovering another title switches to it.
                    if *hovered && this.menu_open.is_some() && this.menu_open != Some(i) {
                        this.menu_open = Some(i);
                        cx.notify();
                    }
                }));
            if is_open {
                item = item.child(self.menu_dropdown(i, look, cx));
            }
            bar = bar.child(item);
        }
        let maximized = window.is_maximized();
        bar.child(
            div()
                .id("reader-title")
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(WindowControlArea::Drag)
                .child(title.to_string()),
        )
        .child(caption_button("rcap-min", "\u{E921}", WindowControlArea::Min, pal.hover))
        .child(caption_button(
            "rcap-max",
            if maximized { "\u{E923}" } else { "\u{E922}" },
            WindowControlArea::Max,
            pal.hover,
        ))
        .child(caption_button("rcap-close", "\u{E8BB}", WindowControlArea::Close, CLOSE_HOVER))
    }

    /// The dropdown under menu `index`, drawn above the rest of the window.
    fn menu_dropdown(&self, index: usize, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let pal = look.pal;
        let mut list = div()
            .absolute()
            .top(px(TITLE_H))
            .left(px(0.0))
            .min_w(px(230.0))
            .py_1()
            .bg(rgb(pal.menu))
            .border_1()
            .border_color(rgb(pal.menu_border))
            .rounded_sm()
            .occlude();
        for (j, (label, cmd)) in reader_menu_items(index, self.sidebar).into_iter().enumerate() {
            let (name, keys) = label.split_once('\t').unwrap_or((label.as_str(), ""));
            list = list.child(
                div()
                    .id(("reader-menu-item", index * 100 + j))
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap_6()
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .text_color(rgb(pal.text))
                    .hover(move |s| s.bg(rgb(pal.accent)))
                    .child(name.to_string())
                    .child(div().text_color(rgb(pal.muted)).child(keys.to_string()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // Keep the click from reaching the menu title, which would reopen the menu.
                        cx.stop_propagation();
                        this.run(cmd, window, cx);
                    })),
            );
        }
        deferred(list).with_priority(2).into_any_element()
    }

    /// Covers the page while a menu is open, so a click outside the menu closes it.
    /// The title bar is left clear so the other menu titles still respond.
    fn menu_backdrop(&self, cx: &mut Context<Self>) -> AnyElement {
        deferred(
            div()
                .id("reader-backdrop")
                .absolute()
                .top(px(TITLE_H))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.menu_open = None;
                        cx.notify();
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.menu_open = None;
                        cx.notify();
                    }),
                ),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// A dialog over the whole window, with its box in the middle.
    fn dialog_overlay(&self, dialog: &Dialog, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let pal = look.pal;
        let body = match dialog {
            Dialog::Preferences => preferences_body(look, cx),
            Dialog::About => about_body(look, cx),
            Dialog::Error(message) => error_body(message.clone(), look, cx),
        };
        deferred(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .occlude()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .w(px(460.0))
                        .p_4()
                        .bg(rgb(pal.menu))
                        .border_1()
                        .border_color(rgb(pal.menu_border))
                        .rounded_sm()
                        .text_color(rgb(pal.text))
                        .child(body),
                ),
        )
        .with_priority(3)
        .into_any_element()
    }
}

/// A text button in the reader's colours.
fn pbutton(id: &'static str, label: &'static str, active: bool, pal: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_sm()
        .cursor_pointer()
        .text_size(px(12.0))
        .text_color(rgb(if active { 0xffffff } else { pal.text }))
        .bg(rgb(if active { pal.accent } else { pal.button }))
        .hover(move |s| s.bg(rgb(if active { pal.accent } else { pal.button_hover })))
        .child(label)
}

/// The hamburger that shows or hides the contents: three lines, lit while open.
fn hamburger(active: bool, pal: Palette, cx: &mut Context<Reader>) -> AnyElement {
    let line = || div().w(px(16.0)).h(px(2.0)).bg(rgb(pal.text));
    div()
        .id("reader-toggle")
        .w(px(28.0))
        .h(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded_sm()
        .cursor_pointer()
        .bg(rgb(if active { pal.selected } else { pal.button }))
        .hover(move |s| s.bg(rgb(pal.button_hover)))
        .child(line())
        .child(line())
        .child(line())
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_sidebar(cx)))
        .into_any_element()
}

/// One choice in a preferences row, drawn as a segment.
fn choice(
    id: &'static str,
    label: &'static str,
    active: bool,
    pal: Palette,
    apply: fn(&mut Prefs),
    cx: &mut Context<Reader>,
) -> AnyElement {
    pbutton(id, label, active, pal)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_pref(apply, cx)))
        .into_any_element()
}

fn preferences_body(look: Look, cx: &mut Context<Reader>) -> AnyElement {
    let pal = look.pal;
    let now = prefs::current();
    let row = |label: &'static str, buttons: Vec<AnyElement>| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .child(div().w(px(110.0)).text_color(rgb(pal.muted)).child(label))
            .children(buttons)
    };
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().text_size(px(15.0)).child("Preferences"))
        .child(row(
            "Theme",
            vec![
                choice("pref-theme-dark", "Dark", now.theme == Theme::Dark, pal, |p| p.theme = Theme::Dark, cx),
                choice("pref-theme-light", "Light", now.theme == Theme::Light, pal, |p| p.theme = Theme::Light, cx),
            ],
        ))
        .child(row(
            "Text size",
            vec![
                choice("pref-text-small", "Small", now.text == TextSize::Small, pal, |p| p.text = TextSize::Small, cx),
                choice("pref-text-normal", "Normal", now.text == TextSize::Normal, pal, |p| p.text = TextSize::Normal, cx),
                choice("pref-text-large", "Large", now.text == TextSize::Large, pal, |p| p.text = TextSize::Large, cx),
            ],
        ))
        .child(row(
            "Column width",
            vec![
                choice("pref-width-narrow", "Narrow", now.width == Width::Narrow, pal, |p| p.width = Width::Narrow, cx),
                choice("pref-width-normal", "Normal", now.width == Width::Normal, pal, |p| p.width = Width::Normal, cx),
                choice("pref-width-wide", "Wide", now.width == Width::Wide, pal, |p| p.width = Width::Wide, cx),
            ],
        ))
        .child(close_row(look, cx))
        .into_any_element()
}

fn about_body(look: Look, cx: &mut Context<Reader>) -> AnyElement {
    let pal = look.pal;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(15.0)).child("SpineWriter Reader"))
        .child(format!("Version {}", env!("CARGO_PKG_VERSION")))
        .child("Reads EPUB 2 and EPUB 3 books.")
        .child(
            div()
                .id("about-repository")
                .text_color(rgb(pal.link))
                .cursor_pointer()
                .hover(|s| s.underline())
                .child(REPOSITORY)
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(REPOSITORY))),
        )
        .child(div().text_color(rgb(pal.muted)).child(format!("License: {LICENSE_NAME}")))
        .child(close_row(look, cx))
        .into_any_element()
}

fn error_body(message: SharedString, look: Look, cx: &mut Context<Reader>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(div().text_color(rgb(look.pal.error)).child(message))
        .child(close_row(look, cx))
        .into_any_element()
}

/// The dialog's button row, with Close at the right.
fn close_row(look: Look, cx: &mut Context<Reader>) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .justify_end()
        .child(
            pbutton("dialog-close", "Close", true, look.pal).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.dialog = None;
                cx.notify();
            })),
        )
        .into_any_element()
}

/// Body text with the editor's marks (bold, italic, links) and real line breaks.
/// A flattened table (`table` start to end, inclusive) as a bordered grid. Each row is a
/// flex row; cells share the width in proportion to their column spans.
fn table_element(table: &[Block], base: &Font, look: Look) -> AnyElement {
    let pal = look.pal;
    let mut rows: Vec<Vec<(usize, bool, &[Run])>> = Vec::new();
    for block in table {
        match block {
            Block::GroupStart { tag, .. } if tag == "tr" => rows.push(Vec::new()),
            Block::Cell { header, runs, attrs } => {
                let span = attr(attrs, "colspan")
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                if let Some(row) = rows.last_mut() {
                    row.push((span, *header, runs.as_slice()));
                }
            }
            _ => {}
        }
    }
    let columns = rows
        .iter()
        .map(|row| row.iter().map(|c| c.0).sum::<usize>())
        .max()
        .unwrap_or(1)
        .max(1);
    let size = 16.0 * look.scale;
    let mut grid = div()
        .flex()
        .flex_col()
        .my_2()
        .border_1()
        .border_color(rgb(pal.rule));
    for row in rows {
        let mut line = div().flex().flex_row().w_full();
        for (span, header, runs) in row {
            let mut cell = div()
                .w(relative(span as f32 / columns as f32))
                .p_2()
                .border_r_1()
                .border_color(rgb(pal.rule))
                .text_size(px(size))
                .child(rich_text(runs, base, pal.body_text, header, &pal));
            if header {
                cell = cell.bg(rgb(pal.code_block_bg));
            }
            line = line.child(cell);
        }
        grid = grid.child(line.border_b_1().border_color(rgb(pal.rule)));
    }
    grid.into_any_element()
}

fn rich_text(runs: &[Run], base: &Font, color: u32, bold: bool, pal: &Palette) -> StyledText {
    let color: Hsla = rgb(color).into();
    let (text, styled) = styled_runs(runs, base, color, bold, false, pal.link, pal.code_bg);
    StyledText::new(text).with_runs(styled)
}

impl Focusable for Reader {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.book_title(cx);
        window.set_window_title(&match &title {
            Some(title) => format!("{title} - Reader"),
            None => "Reader".to_string(),
        });
        let look = Look::now();
        let bar_title = title.clone().unwrap_or_else(|| "Reader".to_string());

        let root = div()
            .key_context("Reader")
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(look.pal.page))
            .text_color(rgb(look.pal.text))
            .text_size(px(15.0));

        let bar = self.title_bar(&bar_title, look, window, cx);
        let hrefs = self.chapter_hrefs(cx);
        // A live reader shows the editor's active tab. While the editor has nothing of the
        // book active (such as a script), the last thing shown stays.
        if let Source::Live(workspace) = &self.source {
            if let Some(shown) = workspace.read(cx).reader_view(cx) {
                self.shown = Some(shown);
            }
        }
        let content = self.shown.clone();
        if let Some(Shown::Chapter(href)) = &content {
            self.current = Some(href.clone());
        }
        let body = if title.is_none() || hrefs.is_empty() {
            self.empty_state(look, cx)
        } else {
            // Show the first chapter when none is chosen yet, or the chosen one is gone.
            if self.current.as_ref().is_none_or(|c| !hrefs.contains(c)) {
                self.current = hrefs.first().cloned();
            }
            let current = self.current.clone().unwrap_or_default();
            let index = hrefs.iter().position(|h| *h == current).unwrap_or(0);
            let contents = self.contents(cx);
            let pal = look.pal;
            let chapter_shown = matches!(content, None | Some(Shown::Chapter(_)));

            // Contents list.
            let mut list = div().flex().flex_col().py_2();
            for (i, row) in contents.iter().enumerate() {
                let active = chapter_shown && row.href == current;
                let href = row.href.clone();
                let item = div()
                    .id(("reader-toc", i))
                    .pl(px(12.0 + 12.0 * row.depth as f32))
                    .pr_3()
                    .py_1()
                    .bg(rgb(if active { pal.selected } else { pal.sidebar }))
                    .child(row.label.clone());
                // A section has no chapter of its own, so it is a heading that does not respond to clicks.
                let item = if href.is_empty() {
                    item
                } else {
                    item.cursor_pointer()
                        .hover(move |s| s.bg(rgb(pal.hover)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(&href, cx)))
                };
                list = list.child(item);
            }
            // The sidebar is only built while it is shown; the page then takes the full width.
            let sidebar = self.sidebar.then(|| {
                div()
                    .w(px(SIDEBAR_W))
                    .h_full()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .bg(rgb(pal.sidebar))
                    .border_r_1()
                    .border_color(rgb(pal.border))
                    .child(div().id("reader-contents").flex_1().min_h_0().overflow_y_scroll().child(list))
            });

            // Toolbar across the top of the content: hamburger, previous, chapter position, next.
            let label = contents
                .iter()
                .find(|row| row.href == current)
                .map(|row| row.label.clone())
                .unwrap_or_default();
            let position = if chapter_shown {
                format!("{label}  \u{00B7}  {} of {}", index + 1, hrefs.len())
            } else {
                content.as_ref().map(shown_name).unwrap_or_default()
            };
            let toolbar = div()
                .flex()
                .flex_row()
                .items_center()
                .flex_none()
                .gap_3()
                .px_3()
                .py_2()
                .bg(rgb(pal.bar))
                .border_b_1()
                .border_color(rgb(pal.border))
                .child(hamburger(self.sidebar, pal, cx))
                .child(
                    pbutton("reader-prev", "Previous", false, pal)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(ReaderCmd::PreviousChapter, window, cx))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_center()
                        .overflow_hidden()
                        .child(position),
                )
                .child(
                    pbutton("reader-next", "Next", false, pal)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(ReaderCmd::NextChapter, window, cx))),
                );

            let key = shown_key(&content, &current);
            if key != self.shown_key {
                self.shown_key = key;
                self.scroll.set_offset(point(px(0.0), px(0.0)));
            }
            let page = match content {
                Some(shown) if !chapter_shown => self.shown_page(&shown, window, look, cx),
                _ => self.page(&current, window, look, cx),
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(toolbar)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .min_h_0()
                        .children(sidebar)
                        .child(div().flex().flex_col().flex_1().min_w_0().child(page)),
                )
                .into_any_element()
        };

        // Keys go to the body, not the root: a focus-tracked root stops the title bar
        // from starting a window drag.
        let body = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key_down(ev, window, cx)))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(body);
        let mut root = root.child(bar).child(body);
        if self.menu_open.is_some() {
            root = root.child(self.menu_backdrop(cx));
        }
        if let Some(dialog) = self.dialog.clone() {
            root = root.child(self.dialog_overlay(&dialog, look, cx));
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_paths_resolve_from_the_chapter_folder() {
        assert_eq!(resolve_href("text/c.xhtml", "../images/a.png"), Some("images/a.png".into()));
        assert_eq!(resolve_href("text/c.xhtml", "a.png#x"), Some("text/a.png".into()));
        assert_eq!(resolve_href("c.xhtml", "./images/a.png?v=2"), Some("images/a.png".into()));
        assert_eq!(resolve_href("text/c.xhtml", "/images/a.png"), Some("images/a.png".into()));
        assert_eq!(resolve_href("text/c.xhtml", "https://example.com/a.png"), None);
        assert_eq!(resolve_href("text/c.xhtml", "data:image/png;base64,AAAA"), None);
        assert_eq!(resolve_href("text/c.xhtml", ""), None);
    }

    #[test]
    fn stepping_clamps_at_the_ends() {
        assert_eq!(step(3, 0, -1), 0);
        assert_eq!(step(3, 0, 1), 1);
        assert_eq!(step(3, 2, 1), 2);
        assert_eq!(step(0, 0, 1), 0);
    }

    #[test]
    fn contents_follow_the_book_toc_when_there_is_one() {
        let toc = vec![TocEntry {
            label: "Part one".into(),
            href: "text/a.xhtml#p1".into(),
            children: vec![TocEntry {
                label: "Start".into(),
                href: "text/b.xhtml".into(),
                children: Vec::new(),
            }],
        }];
        let chapters = vec![("text/a.xhtml".to_string(), "A".to_string())];
        let rows = toc_rows(&toc, &chapters);
        assert_eq!(
            rows,
            vec![
                TocRow { depth: 0, label: "Part one".into(), href: "text/a.xhtml".into() },
                TocRow { depth: 1, label: "Start".into(), href: "text/b.xhtml".into() },
            ]
        );
    }

    #[test]
    fn a_section_is_a_heading_with_no_chapter() {
        let toc = vec![TocEntry {
            label: "Part One".into(),
            href: String::new(),
            children: vec![TocEntry {
                label: "Start".into(),
                href: "text/b.xhtml".into(),
                children: vec![],
            }],
        }];
        let chapters = vec![("text/a.xhtml".to_string(), "A".to_string())];
        let rows = toc_rows(&toc, &chapters);
        assert_eq!(
            rows,
            [
                TocRow { depth: 0, label: "Part One".into(), href: String::new() },
                TocRow { depth: 1, label: "Start".into(), href: "text/b.xhtml".into() },
            ]
        );
    }

    #[test]
    fn contents_list_each_chapter_without_a_toc() {
        let chapters = vec![
            ("text/a.xhtml".to_string(), "One".to_string()),
            ("text/b.xhtml".to_string(), "Two".to_string()),
        ];
        let rows = toc_rows(&[], &chapters);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].href, "text/b.xhtml");
        assert_eq!(rows[1].depth, 0);
    }

    #[test]
    fn chapter_labels_prefer_title_then_heading_then_file() {
        let titled = Document { title: "Intro".into(), ..Default::default() };
        assert_eq!(chapter_label(&titled, "text/a.xhtml"), "Intro");

        let headed = Document {
            blocks: vec![Block::Heading { level: 1, runs: vec![Run::plain(" Chapter One ")], attrs: Vec::new() }],
            ..Default::default()
        };
        assert_eq!(chapter_label(&headed, "text/a.xhtml"), "Chapter One");

        assert_eq!(chapter_label(&Document::default(), "text/a.xhtml"), "a.xhtml");
    }

    #[test]
    fn every_menu_has_items_and_the_contents_label_follows_the_state() {
        for index in 0..READER_MENUS.len() {
            assert!(!reader_menu_items(index, true).is_empty(), "menu {index} is empty");
        }
        let file = reader_menu_items(0, true);
        assert!(file.iter().any(|(_, cmd)| *cmd == ReaderCmd::Open));
        assert!(file.iter().any(|(_, cmd)| *cmd == ReaderCmd::Preferences));
        assert!(file.iter().any(|(_, cmd)| *cmd == ReaderCmd::Close));
        let shown = reader_menu_items(1, true);
        let hidden = reader_menu_items(1, false);
        assert!(shown[0].0.starts_with("Hide Contents"));
        assert!(hidden[0].0.starts_with("Show Contents"));
        assert!(reader_menu_items(2, true).iter().any(|(_, cmd)| *cmd == ReaderCmd::About));
    }

    #[test]
    fn the_dark_palette_is_the_look_the_reader_had() {
        let dark = Palette::dark();
        assert_eq!(dark.page, theme::APP);
        assert_eq!(dark.body_text, rich::TEXT);
        assert_eq!(dark.link, rich::LINK);
        assert_ne!(Palette::light().page, dark.page);
    }
}
