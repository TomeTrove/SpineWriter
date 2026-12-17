//! The EPUB reader window. It shows one chapter at a time with a contents list.
//!
//! Two sources: a live reader that follows the book open in the editor (including
//! edits not yet saved), and a standalone reader started with `--reader`, which
//! opens a file on its own.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    div, point, prelude::*, px, rgb, App, ClickEvent, Context, Entity, FocusHandle, Focusable,
    Font, Hsla, Image, ImageFormat, KeyDownEvent, Render, ScrollHandle, SharedString, StyledText,
    Subscription, Window,
};
use spine_doc::{Block, Document, Run};
use spine_epub::{Asset, Project, TocEntry};

use crate::editor::rich::{self, styled_runs};
use crate::ui::{self, theme};
use crate::workspace::{file_name, Workspace};

/// Width of the reading column. Text stays centred in the page at any window width.
const COLUMN_W: f32 = 720.0;
/// Width of the contents list on the left.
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
fn format_for(href: &str) -> Option<ImageFormat> {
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
    /// Keeps the reader in step with the editor. Only set for a live reader.
    _observe: Option<Subscription>,
}

impl Reader {
    /// A reader that follows the editor's book.
    pub fn live(workspace: Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&workspace, |_, _, cx| cx.notify());
        Reader {
            source: Source::Live(workspace),
            current: None,
            scroll: ScrollHandle::new(),
            images: HashMap::new(),
            focus: cx.focus_handle(),
            sidebar: true,
            _observe: Some(observe),
        }
    }

    /// A standalone reader, showing `project` if there is one.
    pub fn own(project: Option<Project>, error: Option<String>, cx: &mut Context<Self>) -> Self {
        Reader {
            source: Source::Own {
                project,
                error: error.map(Into::into),
            },
            current: None,
            scroll: ScrollHandle::new(),
            images: HashMap::new(),
            focus: cx.focus_handle(),
            sidebar: true,
            _observe: None,
        }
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
                    .doc_of(&href, cx)
                    .map(|doc| chapter_label(&doc, &href))
                    .unwrap_or_else(|| file_name(&href).to_string());
                (href, label)
            })
            .collect();
        toc_rows(&toc, &chapters)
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
        let len = self.with_asset(href, cx, |a| a.data.len())?;
        if let Some((cached_len, image)) = self.images.get(href) {
            if *cached_len == len {
                return Some(image.clone());
            }
        }
        let bytes = self.with_asset(href, cx, |a| a.data.clone())?;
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

    fn go(&mut self, delta: isize, cx: &mut Context<Self>) {
        let hrefs = self.chapter_hrefs(cx);
        let here = self
            .current
            .as_ref()
            .and_then(|c| hrefs.iter().position(|h| h == c))
            .unwrap_or(0);
        if let Some(next) = hrefs.get(step(hrefs.len(), here, delta)).cloned() {
            self.select(&next, cx);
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
                self.current = None;
                self.images.clear();
            }
            Err(err) => {
                self.source = Source::Own {
                    project: None,
                    error: Some(format!("Could not open: {err}").into()),
                };
            }
        }
        cx.notify();
    }

    /// One block of the page. `ordinal` is the number of an ordered list item.
    fn block_element(
        &mut self,
        chapter: &str,
        block: &Block,
        ordinal: usize,
        base: &Font,
        cx: &App,
    ) -> gpui::AnyElement {
        let (size, above, below, indent) = rich::metrics(block);
        match block {
            Block::Paragraph { runs, .. } => div()
                .text_size(px(size))
                .pt(px(above))
                .pb(px(below))
                .pl(px(indent))
                .child(rich_text(runs, base, rich::TEXT, false))
                .into_any_element(),
            Block::Heading { runs, .. } => div()
                .text_size(px(size))
                .pt(px(above))
                .pb(px(below))
                .child(rich_text(runs, base, rich::TEXT, true))
                .into_any_element(),
            Block::Quote { runs, .. } => div()
                .pt(px(above))
                .pb(px(below))
                .pl(px(12.0))
                .border_l_3()
                .border_color(rgb(rich::QUOTE_BAR))
                .text_size(px(size))
                .child(rich_text(runs, base, rich::TEXT, false))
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
                    .child(div().w(px(24.0)).text_color(rgb(rich::MUTED)).child(marker))
                    .child(div().flex_1().child(rich_text(runs, base, rich::TEXT, false)))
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
                        .text_color(rgb(rich::MUTED))
                        .child(format!("[image: {alt}]"))
                        .into_any_element(),
                }
            }
            Block::HorizontalRule => div()
                .pt(px(above))
                .pb(px(below))
                .child(div().h(px(1.0)).bg(rgb(rich::RULE)))
                .into_any_element(),
            Block::CodeBlock(code) => div()
                .pt(px(above))
                .pb(px(below))
                .child(
                    div()
                        .p_3()
                        .rounded_sm()
                        .bg(rgb(rich::CODE_BLOCK_BG))
                        .font(rich::mono_font())
                        .text_size(px(13.0))
                        .child(code.clone()),
                )
                .into_any_element(),
            Block::Raw(_) => div()
                .pt(px(above))
                .pb(px(below))
                .text_size(px(13.0))
                .text_color(rgb(rich::MUTED))
                .child("Content the reader does not show (see the XHTML source in the editor).")
                .into_any_element(),
            Block::GroupStart { .. } | Block::GroupEnd { .. } => div().into_any_element(),
        }
    }

    /// The page of the current chapter.
    fn page(&mut self, href: &str, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let base = window.text_style().font();
        let Some(doc) = self.doc_of(href, cx) else {
            return div()
                .p_6()
                .text_color(rgb(theme::MUTED))
                .child("This chapter is not in the book.")
                .into_any_element();
        };
        let mut blocks = Vec::with_capacity(doc.blocks.len());
        let mut ordinal = 0usize;
        let mut prev_ordered = false;
        for block in &doc.blocks {
            let ordered = matches!(block, Block::ListItem { ordered: true, .. });
            ordinal = if ordered && prev_ordered { ordinal + 1 } else { 1 };
            prev_ordered = ordered;
            blocks.push(self.block_element(href, block, ordinal, &base, cx));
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
                            .w(px(COLUMN_W))
                            .max_w_full()
                            .px_6()
                            .py_8()
                            .text_color(rgb(rich::TEXT))
                            .children(blocks),
                    ),
            )
            .into_any_element()
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (message, error, offer_open) = match &self.source {
            Source::Live(_) => ("Open a book in the editor first.", None, false),
            Source::Own { error, .. } => (
                "No book is open.",
                error.clone(),
                true,
            ),
        };
        let mut col = div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .text_color(rgb(theme::MUTED))
            .child(div().text_size(px(16.0)).text_color(rgb(theme::TEXT)).child(message));
        if let Some(error) = error {
            col = col.child(div().text_color(rgb(theme::ERROR)).child(error));
        }
        if offer_open {
            col = col.child(ui::button("reader-open", "Open EPUB", true).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| this.open_book(cx),
            )));
        }
        col.into_any_element()
    }
}

/// Body text with the editor's marks (bold, italic, links) and real line breaks.
fn rich_text(runs: &[Run], base: &Font, color: u32, bold: bool) -> StyledText {
    let color: Hsla = rgb(color).into();
    let (text, styled) = styled_runs(runs, base, color, bold, false);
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

        let root = div()
            .key_context("Reader")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match ev.keystroke.key.as_str() {
                    "right" => this.go(1, cx),
                    "left" => this.go(-1, cx),
                    "pagedown" | "space" => this.scroll_page(1.0, cx),
                    "pageup" => this.scroll_page(-1.0, cx),
                    "w" if ev.keystroke.modifiers.control => window.remove_window(),
                    "b" if ev.keystroke.modifiers.control => this.toggle_sidebar(cx),
                    _ => {}
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(theme::APP))
            .text_size(px(15.0));

        let hrefs = self.chapter_hrefs(cx);
        if title.is_none() || hrefs.is_empty() {
            return root.child(self.empty_state(cx));
        }
        // Show the first chapter when none is chosen yet, or the chosen one is gone.
        if self.current.as_ref().is_none_or(|c| !hrefs.contains(c)) {
            self.current = hrefs.first().cloned();
        }
        let current = self.current.clone().unwrap_or_default();
        let index = hrefs.iter().position(|h| *h == current).unwrap_or(0);
        let contents = self.contents(cx);

        // Contents list.
        let mut list = div().flex().flex_col().py_2();
        for (i, row) in contents.iter().enumerate() {
            let active = row.href == current;
            let href = row.href.clone();
            list = list.child(
                div()
                    .id(("reader-toc", i))
                    .pl(px(12.0 + 12.0 * row.depth as f32))
                    .pr_3()
                    .py_1()
                    .cursor_pointer()
                    .bg(rgb(if active { theme::SELECTED } else { theme::BAR }))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .child(row.label.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(&href, cx))),
            );
        }
        // The sidebar is only built while it is shown; the page then takes the full width.
        let sidebar = self.sidebar.then(|| {
            div()
                .w(px(SIDEBAR_W))
                .h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .bg(rgb(theme::BAR))
                .border_r_1()
                .border_color(rgb(theme::BORDER))
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(11.0))
                        .text_color(rgb(theme::MUTED))
                        .child(title.clone().unwrap_or_default().to_uppercase()),
                )
                .child(div().id("reader-contents").flex_1().min_h_0().overflow_y_scroll().child(list))
        });

        // Toolbar: contents toggle, previous, chapter position, next.
        let label = contents
            .iter()
            .find(|row| row.href == current)
            .map(|row| row.label.clone())
            .unwrap_or_default();
        let toggle_label = if self.sidebar { "Hide contents" } else { "Contents" };
        let toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_3()
            .px_3()
            .py_2()
            .bg(rgb(theme::BAR))
            .border_b_1()
            .border_color(rgb(theme::BORDER))
            .child(
                ui::button("reader-toggle", toggle_label, false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_sidebar(cx))),
            )
            .child(
                ui::button("reader-prev", "Previous", false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go(-1, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .overflow_hidden()
                    .child(format!("{label}  \u{00B7}  {} of {}", index + 1, hrefs.len())),
            )
            .child(
                ui::button("reader-next", "Next", false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go(1, cx))),
            );

        let page = self.page(&current, window, cx);
        root.child(
            div()
                .flex()
                .flex_row()
                .flex_1()
                .min_h_0()
                .children(sidebar)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(toolbar)
                        .child(page),
                ),
        )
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
}
