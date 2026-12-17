//! The application window's state and the commands that change it.
//!
//! The view code lives in `view.rs`. This file owns the project, the open
//! tabs, and the rules for keeping the editors and the project in step.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    actions, px, size, App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable,
    KeyBinding, Pixels, Point, SharedString, Subscription, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use spine_doc::{from_xhtml, to_xhtml, Block, BlockKind, Document, Mark, Run};
use spine_epub::{apply_package_file, package_file, Asset, Chapter, Metadata, Project};

use crate::editor::input::TextInput;
use crate::editor::raw::RawEditor;
use crate::editor::rich::RichEditor;
use crate::editor::EditorChanged;
use crate::toast::{Level, ToastQueue};

actions!(
    workspace,
    [NewBook, OpenBook, SaveBook, SaveBookAs, ValidateBook, TogglePanelKey, CloseTabKey, CloseMenu]
);

/// Binds the workspace shortcuts. Call after the editors' bindings.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("Workspace");
    cx.bind_keys([
        KeyBinding::new("ctrl-n", NewBook, ctx),
        KeyBinding::new("ctrl-o", OpenBook, ctx),
        KeyBinding::new("ctrl-s", SaveBook, ctx),
        KeyBinding::new("ctrl-shift-s", SaveBookAs, ctx),
        KeyBinding::new("f7", ValidateBook, ctx),
        KeyBinding::new("escape", CloseMenu, ctx),
        KeyBinding::new("ctrl-j", TogglePanelKey, ctx),
        KeyBinding::new("ctrl-w", CloseTabKey, ctx),
    ]);
}

/// Which representation of a chapter is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    /// WYSIWYG.
    Pretty,
    /// XHTML source.
    Raw,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelTab {
    Problems,
    Output,
}

/// A panel the activity rail can show in the sidebar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rail {
    Files,
    Search,
    Scripts,
    Settings,
}

/// A category of the Settings page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsCategory {
    Appearance,
    Editor,
    Export,
    Validation,
    About,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 5] = [
        SettingsCategory::Appearance,
        SettingsCategory::Editor,
        SettingsCategory::Export,
        SettingsCategory::Validation,
        SettingsCategory::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsCategory::Appearance => "Appearance",
            SettingsCategory::Editor => "Editor",
            SettingsCategory::Export => "Export",
            SettingsCategory::Validation => "Validation",
            SettingsCategory::About => "About",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            SettingsCategory::Appearance => "Colours, fonts and the look of the window.",
            SettingsCategory::Editor => "How the chapter editors behave while you type.",
            SettingsCategory::Export => "Defaults used when writing the EPUB file.",
            SettingsCategory::Validation => "How the epubcheck validator is run.",
            SettingsCategory::About => "The version of SpineWriter and its licences.",
        }
    }
}

/// What clicking a rail item does: showing another panel opens the sidebar on it,
/// and clicking the panel already showing toggles the sidebar (as in VS Code).
pub fn next_sidebar(current: Rail, open: bool, clicked: Rail) -> (Rail, bool) {
    if open && current == clicked {
        (current, false)
    } else {
        (clicked, true)
    }
}

/// Formatting commands for the chapter toolbar.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Mark(Mark),
    Kind(BlockKind),
    Toggle(BlockKind),
    Undo,
    Redo,
    Image,
}

/// Metadata fields that can be edited from the metadata view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Title,
    Authors,
    Language,
    Identifier,
    Publisher,
    Description,
    Date,
    Rights,
    Subjects,
}

impl Field {
    pub const ALL: [Field; 9] = [
        Field::Title,
        Field::Authors,
        Field::Language,
        Field::Identifier,
        Field::Publisher,
        Field::Description,
        Field::Date,
        Field::Rights,
        Field::Subjects,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::Title => "Title",
            Field::Authors => "Authors",
            Field::Language => "Language",
            Field::Identifier => "Identifier",
            Field::Publisher => "Publisher",
            Field::Description => "Description",
            Field::Date => "Date",
            Field::Rights => "Rights",
            Field::Subjects => "Subjects",
        }
    }

    pub fn get(self, m: &Metadata) -> String {
        match self {
            Field::Title => m.title.clone(),
            Field::Authors => m.authors.join(", "),
            Field::Language => m.language.clone(),
            Field::Identifier => m.identifier.clone().unwrap_or_default(),
            Field::Publisher => m.publisher.clone().unwrap_or_default(),
            Field::Description => m.description.clone().unwrap_or_default(),
            Field::Date => m.date.clone().unwrap_or_default(),
            Field::Rights => m.rights.clone().unwrap_or_default(),
            Field::Subjects => m.subjects.join("; "),
        }
    }

    fn set(self, m: &mut Metadata, value: &str) {
        let opt = |v: &str| (!v.is_empty()).then(|| v.to_string());
        match self {
            Field::Title => m.title = value.to_string(),
            Field::Authors => {
                m.authors = value
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect()
            }
            Field::Language => m.language = value.to_string(),
            Field::Identifier => m.identifier = opt(value),
            Field::Publisher => m.publisher = opt(value),
            Field::Description => m.description = opt(value),
            Field::Date => m.date = opt(value),
            Field::Rights => m.rights = opt(value),
            Field::Subjects => {
                m.subjects = value
                    .split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
        }
    }
}

/// Every command the window can run, from buttons, menus and shortcuts.
#[derive(Clone, PartialEq, Debug)]
pub enum Cmd {
    OpenChapter(String, View),
    /// Opens a generated package file or a text asset as source, by zip path.
    OpenFile(String),
    OpenMetadata,
    ActivateTab(usize),
    CloseTab(usize),
    SetView(View),
    NewChapter,
    RenameChapter(String),
    DuplicateChapter(String),
    MoveChapter(String, isize),
    DeleteChapter(String),
    ImportImage,
    SetCover(String),
    DeleteAsset(String),
    EditField(Field),
    ToggleFolder(String),
    SelectRail(Rail),
    SelectSettingsCategory(SettingsCategory),
    Format(Format),
    ToggleSidebar,
    TogglePanel,
    PanelTab(PanelTab),
    /// Creates an untitled book with one blank chapter.
    NewEpub,
    /// Opens an EPUB file with the file dialog.
    OpenEpub,
    Save,
    /// Saves to a new `.epub` file, leaving the open file alone.
    SaveAs,
    Validate,
    GoToProblem(usize),
    Quit,
    ShowShortcuts,
    /// Opens the Reader window on the book as it is in the editor.
    OpenReader,
}

impl Cmd {
    /// Whether the command runs with no book open. Everything else needs one.
    pub fn needs_book(&self) -> bool {
        !matches!(
            self,
            Cmd::NewEpub
                | Cmd::OpenEpub
                | Cmd::Quit
                | Cmd::ShowShortcuts
                | Cmd::ToggleSidebar
                | Cmd::TogglePanel
                | Cmd::PanelTab(_)
                | Cmd::SelectRail(_)
                | Cmd::SelectSettingsCategory(_)
        )
    }
}

pub enum PromptKind {
    NewChapter,
    RenameChapter(String),
    EditField(Field),
}

/// A single-line dialog that asks for text.
pub struct Prompt {
    pub kind: PromptKind,
    pub title: &'static str,
    pub hint: &'static str,
    pub input: Entity<TextInput>,
}

/// An action that unsaved changes can hold up. It runs once the book is saved
/// or the changes are discarded.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    NewEpub,
    OpenEpub,
    OpenPath(PathBuf),
    Quit,
    CloseWindow,
}

/// The answer to the "Save changes?" dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    Discard,
    Cancel,
}

/// Whether the held-up action may go ahead. `dirty_after_save` is whether the
/// book still has unsaved changes after a Save (a failed save or a cancelled
/// Save As leaves them, so the action stays put).
pub fn proceed_after(choice: Choice, dirty_after_save: bool) -> bool {
    match choice {
        Choice::Discard => true,
        Choice::Cancel => false,
        Choice::Save => !dirty_after_save,
    }
}

/// A right-click menu, anchored at a window position.
pub struct ContextMenu {
    pub position: Point<Pixels>,
    pub items: Vec<(SharedString, Cmd)>,
}

pub struct Problem {
    pub error: bool,
    pub message: String,
    /// Chapter to open when the problem is clicked.
    pub target: Option<String>,
    /// Line in that chapter, when epubcheck gave one.
    pub line: Option<u32>,
}

pub enum TabKind {
    Chapter {
        href: String,
        pretty: Entity<RichEditor>,
        raw: Entity<RawEditor>,
        view: View,
        /// Why the XHTML source could not be shown as a page, if it cannot.
        raw_error: Option<String>,
        _subs: Vec<Subscription>,
    },
    /// A file of the zip shown as source text. `base` is the text the editor last
    /// showed from the model; the tab only writes back when the user changed it.
    File {
        /// Zip path, e.g. `OEBPS/content.opf`.
        path: String,
        raw: Entity<RawEditor>,
        base: String,
        _subs: Vec<Subscription>,
    },
    Metadata,
}

pub struct Workspace {
    pub project: Project,
    /// Whether a book is open. False at start, when the editor shows the empty
    /// state until New or Open runs.
    pub has_book: bool,
    /// The `.epub` file the book reads from and saves to. `None` for an untitled
    /// book that has not been saved yet.
    pub file: Option<PathBuf>,
    pub dirty: bool,
    pub tabs: Vec<TabKind>,
    pub active: Option<usize>,
    pub sidebar: bool,
    /// The panel the sidebar shows.
    pub rail: Rail,
    /// The category the Settings page shows.
    pub settings_category: SettingsCategory,
    pub panel: bool,
    pub panel_tab: PanelTab,
    pub collapsed: HashSet<String>,
    pub menu: Option<ContextMenu>,
    /// Index into [`MENUS`] of the open menu-bar dropdown.
    pub menu_bar: Option<usize>,
    pub prompt: Option<Prompt>,
    pub problems: Vec<Problem>,
    pub output: Vec<String>,
    /// A message for the status bar, replaced by the next command.
    pub message: Option<SharedString>,
    /// Toast notices showing over the window.
    pub toasts: ToastQueue,
    /// Wakes the window when the next toast expires: the expiry it is set for, and the task.
    pub toast_timer: Option<(Instant, Task<()>)>,
    /// The Reader window, while it is open.
    pub reader: Option<gpui::WindowHandle<crate::reader::Reader>>,
    /// The action waiting on the "Save changes?" dialog, if it is showing.
    pub confirm: Option<Pending>,
    /// Takes the keyboard while the dialog is showing, so Enter and Escape reach it.
    pub confirm_focus: FocusHandle,
}

/// The file name of an href, e.g. `chapter-1.xhtml`.
pub fn file_name(href: &str) -> &str {
    href.rsplit('/').next().unwrap_or(href)
}

#[cfg(test)]
mod confirm_tests {
    use super::{proceed_after, Choice};

    #[test]
    fn discard_always_goes_ahead() {
        assert!(proceed_after(Choice::Discard, true));
        assert!(proceed_after(Choice::Discard, false));
    }

    #[test]
    fn cancel_never_goes_ahead() {
        assert!(!proceed_after(Choice::Cancel, false));
        assert!(!proceed_after(Choice::Cancel, true));
    }

    #[test]
    fn save_goes_ahead_only_when_the_book_is_now_clean() {
        assert!(proceed_after(Choice::Save, false));
        assert!(!proceed_after(Choice::Save, true));
    }
}

/// The folder part of an href, without the trailing slash. Empty at the top level.
fn folder_of(href: &str) -> &str {
    href.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The book New EPUB creates: untitled, with one blank chapter to type into.
pub fn new_book_project() -> Project {
    Project {
        metadata: Metadata {
            title: "Untitled book".into(),
            ..Metadata::default()
        },
        chapters: vec![Chapter {
            href: "text/chapter-1.xhtml".into(),
            linear: true,
            document: Document {
                title: "Chapter 1".into(),
                blocks: vec![Block::para(Vec::new())],
                ..Default::default()
            },
        }],
        ..Project::default()
    }
}

impl Workspace {
    /// The window's state before any book is open.
    pub fn empty(cx: &mut Context<Self>) -> Self {
        Workspace {
            confirm: None,
            confirm_focus: cx.focus_handle(),
            project: Project::default(),
            has_book: false,
            file: None,
            dirty: false,
            tabs: Vec::new(),
            active: None,
            sidebar: true,
            rail: Rail::Files,
            settings_category: SettingsCategory::Appearance,
            panel: true,
            panel_tab: PanelTab::Problems,
            collapsed: HashSet::new(),
            menu: None,
            menu_bar: None,
            prompt: None,
            problems: Vec::new(),
            output: Vec::new(),
            message: None,
            toasts: ToastQueue::default(),
            toast_timer: None,
            reader: None,
        }
    }

    /// The window's title: the book, with a mark when there are unsaved changes.
    pub fn window_title(&self) -> String {
        if !self.has_book {
            return "SpineWriter".into();
        }
        format!("{}{} - SpineWriter", self.title(), if self.dirty { " *" } else { "" })
    }

    /// Replaces the open book. Clears the tabs and the per-book state.
    fn load_book(&mut self, project: Project, file: Option<PathBuf>) {
        self.project = project;
        self.file = file;
        self.has_book = true;
        self.dirty = false;
        self.tabs.clear();
        self.active = None;
        self.collapsed.clear();
        self.problems.clear();
    }

    /// Writes the keyboard shortcuts to the Output panel.
    fn show_shortcuts(&mut self) {
        self.output.push("Keyboard shortcuts".into());
        for line in SHORTCUTS {
            self.output.push(format!("  {line}"));
        }
        self.panel = true;
        self.panel_tab = PanelTab::Output;
    }

    pub fn title(&self) -> String {
        if self.project.metadata.title.is_empty() {
            "Untitled book".into()
        } else {
            self.project.metadata.title.clone()
        }
    }

    /// The editor of the active tab, when it is a chapter shown as a page.
    fn active_pretty(&self) -> Option<Entity<RichEditor>> {
        match self.tabs.get(self.active?)? {
            TabKind::Chapter {
                pretty,
                view: View::Pretty,
                ..
            } => Some(pretty.clone()),
            _ => None,
        }
    }

    fn log(&mut self, line: impl Into<String>) {
        self.output.push(line.into());
    }

    /// Reports something that went wrong: an error toast, the status bar, and a Problems entry.
    fn fail(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.toasts.push(Level::Error, message.clone(), Instant::now());
        self.message = Some(message.clone().into());
        self.problems.push(Problem {
            error: true,
            message,
            target: None,
            line: None,
        });
    }

    /// Reports a refusal the user can act on: a warning toast and the status bar.
    fn warn(&mut self, message: impl Into<String>) {
        let message = message.into();
        self.toasts.push(Level::Warning, message.clone(), Instant::now());
        self.message = Some(message.into());
    }

    /// Reports a successful step: a toast of `level` and the status bar.
    fn say(&mut self, level: Level, message: impl Into<String>) {
        let message = message.into();
        self.toasts.push(level, message.clone(), Instant::now());
        self.message = Some(message.into());
    }

    /// Drops expired toasts and queues a redraw for when the next one expires.
    /// Called on each render, so a toast disappears without the mouse moving.
    pub fn tick_toasts(&mut self, cx: &mut Context<Self>) {
        self.toasts.prune(Instant::now());
        let Some(next) = self.toasts.next_expiry() else {
            self.toast_timer = None;
            return;
        };
        if self.toast_timer.as_ref().is_some_and(|(at, _)| *at == next) {
            return;
        }
        let wait = next.saturating_duration_since(Instant::now());
        let task = cx.spawn(async move |this, cx| {
            gpui::Timer::after(wait).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        });
        self.toast_timer = Some((next, task));
    }

    /// A chapter as the editor has it now: the open editor's text when the chapter
    /// is open, otherwise the project's copy. Unsaved edits are included.
    pub fn live_document(&self, href: &str, cx: &App) -> Option<Document> {
        for tab in &self.tabs {
            if let TabKind::Chapter { href: open, pretty, raw, view, .. } = tab {
                if open.as_str() == href {
                    return match view {
                        View::Pretty => Some(pretty.read(cx).document().clone()),
                        View::Raw => from_xhtml(raw.read(cx).text())
                            .ok()
                            .or_else(|| self.project_document(href)),
                    };
                }
            }
        }
        self.project_document(href)
    }

    fn project_document(&self, href: &str) -> Option<Document> {
        self.project
            .chapters
            .iter()
            .find(|c| c.href == href)
            .map(|c| c.document.clone())
    }

    /// Book > Open Reader: a window that reads the book as it is in the editor.
    /// Only one reader is open at a time; asking again brings it forward.
    fn open_reader(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.reader {
            if handle.update(cx, |_, window, _| window.activate_window()).is_ok() {
                return;
            }
            self.reader = None;
        }
        // Open the window after this update finishes. The reader renders as soon
        // as it opens and reads this workspace, which is still leased here.
        let workspace = cx.entity();
        cx.defer(move |cx| {
            let bounds = Bounds::centered(None, size(px(1000.0), px(760.0)), cx);
            let reader_source = workspace.clone();
            let opened = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Reader".into()),
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let reader = cx.new(|cx| crate::reader::Reader::live(reader_source, cx));
                    window.focus(&reader.focus_handle(cx));
                    reader
                },
            );
            let _ = workspace.update(cx, |ws, _| match opened {
                Ok(handle) => ws.reader = Some(handle),
                Err(err) => ws.fail(format!("Could not open the reader: {err}")),
            });
        });
    }

    /// Whether the bottom panel is shown. The Settings page has no panel; the
    /// panel's own state is kept for when another rail item is shown.
    pub fn panel_visible(&self) -> bool {
        self.panel && self.rail != Rail::Settings
    }

    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }

    // -- commands ------------------------------------------------------------

    pub fn run(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        self.message = None;
        self.menu = None;
        if !self.has_book && cmd.needs_book() {
            self.warn("Open or create an EPUB first");
            cx.notify();
            return;
        }
        match cmd {
            Cmd::OpenChapter(href, view) => self.open_chapter(&href, view, window, cx),
            Cmd::OpenFile(path) => self.open_file(&path, window, cx),
            Cmd::OpenMetadata => self.open_metadata(cx),
            Cmd::ActivateTab(i) => self.activate(i, window, cx),
            Cmd::CloseTab(i) => self.close_tab(i, window, cx),
            Cmd::SetView(view) => {
                if let Some(i) = self.active {
                    self.set_view(i, view, window, cx);
                }
            }
            Cmd::NewChapter => {
                let name = self.next_chapter_name();
                self.open_prompt(
                    PromptKind::NewChapter,
                    &name,
                    "New chapter",
                    "File name, for example chapter-3.xhtml",
                    window,
                    cx,
                );
            }
            Cmd::RenameChapter(href) => {
                let name = file_name(&href).to_string();
                self.open_prompt(
                    PromptKind::RenameChapter(href),
                    &name,
                    "Rename chapter",
                    "New file name",
                    window,
                    cx,
                );
            }
            Cmd::DuplicateChapter(href) => self.duplicate_chapter(&href, window, cx),
            Cmd::MoveChapter(href, delta) => self.move_chapter(&href, delta, cx),
            Cmd::DeleteChapter(href) => self.delete_chapter(&href, window, cx),
            Cmd::ImportImage => self.import_image(cx),
            Cmd::SetCover(href) => {
                self.project.cover = Some(href.clone());
                self.log(format!("Cover set to {href}"));
                self.mark_dirty(cx);
            }
            Cmd::DeleteAsset(href) => {
                self.project.assets.retain(|a| a.href != href);
                if self.project.cover.as_deref() == Some(href.as_str()) {
                    self.project.cover = None;
                }
                self.mark_dirty(cx);
            }
            Cmd::EditField(field) => {
                let value = field.get(&self.project.metadata);
                self.open_prompt(
                    PromptKind::EditField(field),
                    &value,
                    field.label(),
                    "Authors are separated by commas",
                    window,
                    cx,
                );
            }
            Cmd::ToggleFolder(path) => {
                if !self.collapsed.remove(&path) {
                    self.collapsed.insert(path);
                }
                cx.notify();
            }
            Cmd::Format(format) => self.format(format, cx),
            Cmd::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                cx.notify();
            }
            Cmd::SelectRail(rail) => {
                (self.rail, self.sidebar) = next_sidebar(self.rail, self.sidebar, rail);
                cx.notify();
            }
            Cmd::SelectSettingsCategory(category) => {
                self.settings_category = category;
                cx.notify();
            }
            Cmd::TogglePanel => {
                self.panel = !self.panel;
                cx.notify();
            }
            Cmd::PanelTab(tab) => {
                self.panel_tab = tab;
                self.panel = true;
                cx.notify();
            }
            Cmd::NewEpub => self.new_epub(window, cx),
            Cmd::OpenEpub => self.open_epub(window, cx),
            Cmd::Save => self.save(cx),
            Cmd::SaveAs => self.save_as(cx),
            Cmd::Validate => self.validate(cx),
            Cmd::Quit => {
                if self.guard(Pending::Quit, window, cx) {
                    cx.quit();
                }
            }
            Cmd::ShowShortcuts => self.show_shortcuts(),
            Cmd::OpenReader => self.open_reader(cx),
            Cmd::GoToProblem(index) => self.go_to_problem(index, window, cx),
        }
        cx.notify();
    }

    fn format(&mut self, format: Format, cx: &mut Context<Self>) {
        let Some(pretty) = self.active_pretty() else {
            return;
        };
        match format {
            Format::Mark(mark) => pretty.update(cx, |e, cx| e.toggle_mark(mark, cx)),
            Format::Kind(kind) => pretty.update(cx, |e, cx| e.set_kind(kind, cx)),
            Format::Toggle(kind) => pretty.update(cx, |e, cx| e.toggle_kind(kind, cx)),
            Format::Undo => pretty.update(cx, |e, cx| e.undo(cx)),
            Format::Redo => pretty.update(cx, |e, cx| e.redo(cx)),
            Format::Image => {
                let picked = rfd::FileDialog::new()
                    .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "svg"])
                    .pick_file();
                if let Some(path) = picked {
                    let result = pretty.update(cx, |e, cx| e.insert_image(&path, cx));
                    match result {
                        Ok(()) => self.collect_assets(cx),
                        Err(err) => self.fail(format!("Could not insert image: {err}")),
                    }
                }
            }
        }
    }

    // -- tabs ----------------------------------------------------------------

    fn open_chapter(&mut self, href: &str, view: View, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| {
            matches!(t, TabKind::Chapter { href: h, .. } if h == href)
        }) {
            self.set_view(i, view, window, cx);
            self.activate(i, window, cx);
            return;
        }
        let Some(chapter) = self.project.chapters.iter().find(|c| c.href == href) else {
            self.fail(format!("No such chapter: {href}"));
            return;
        };
        let doc = chapter.document.clone();
        let raw_text = to_xhtml(&doc);
        let pretty = cx.new(|cx| RichEditor::new(cx, doc));
        let raw = cx.new(|cx| RawEditor::new(cx, raw_text));
        let subs = vec![
            cx.subscribe(&pretty, |this: &mut Workspace, _, _: &EditorChanged, cx| {
                // Images inserted in the page become project assets now, so the reader can show them.
                this.collect_assets(cx);
                this.mark_dirty(cx)
            }),
            cx.subscribe(&raw, |this: &mut Workspace, _, _: &EditorChanged, cx| {
                this.mark_dirty(cx)
            }),
        ];
        self.tabs.push(TabKind::Chapter {
            href: href.to_string(),
            pretty,
            raw,
            view: View::Pretty,
            raw_error: None,
            _subs: subs,
        });
        let i = self.tabs.len() - 1;
        self.activate(i, window, cx);
        if view == View::Raw {
            self.set_view(i, View::Raw, window, cx);
        }
    }

    /// Opens a generated package file or a text asset as source text.
    fn open_file(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(t, TabKind::File { path: p, .. } if p == path))
        {
            self.activate(i, window, cx);
            return;
        }
        let Some(text) = self.file_text(path) else {
            self.fail(format!("{path} cannot be shown as text"));
            return;
        };
        let raw = cx.new(|cx| RawEditor::new(cx, text.clone()));
        let subs = vec![cx.subscribe(&raw, |this: &mut Workspace, _, _: &EditorChanged, cx| {
            this.mark_dirty(cx)
        })];
        self.tabs.push(TabKind::File {
            path: path.to_string(),
            raw,
            base: text,
            _subs: subs,
        });
        let i = self.tabs.len() - 1;
        self.activate(i, window, cx);
    }

    /// The text of a generated file, or of a text asset, as its source editor shows it.
    fn file_text(&self, path: &str) -> Option<String> {
        if let Some(text) = package_file(&self.project, path) {
            return Some(text);
        }
        let href = path.strip_prefix("OEBPS/")?;
        let asset = self.project.assets.iter().find(|a| a.href == href)?;
        std::str::from_utf8(&asset.data).ok().map(str::to_string)
    }

    /// Brings an unedited file tab up to date with the project. Edited tabs keep the
    /// user's text until they are saved.
    fn refresh_file_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        let TabKind::File { path, raw, base, .. } = &self.tabs[i] else {
            return;
        };
        let (path, raw, base) = (path.clone(), raw.clone(), base.clone());
        if raw.read(cx).text() != base.as_str() {
            return;
        }
        let Some(fresh) = self.file_text(&path) else {
            return;
        };
        if fresh == base {
            return;
        }
        raw.update(cx, |r, cx| r.set_text(fresh.clone(), cx));
        if let TabKind::File { base, .. } = &mut self.tabs[i] {
            *base = fresh;
        }
    }

    fn open_metadata(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| matches!(t, TabKind::Metadata)) {
            self.active = Some(i);
        } else {
            self.tabs.push(TabKind::Metadata);
            self.active = Some(self.tabs.len() - 1);
        }
        cx.notify();
    }

    fn activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        self.active = Some(i);
        if let TabKind::Chapter { pretty, raw, view, .. } = &self.tabs[i] {
            let focus = match view {
                View::Pretty => pretty.focus_handle(cx),
                View::Raw => raw.focus_handle(cx),
            };
            window.focus(&focus);
        }
        if let TabKind::File { raw, .. } = &self.tabs[i] {
            let focus = raw.focus_handle(cx);
            window.focus(&focus);
        }
        self.refresh_file_tab(i, cx);
        cx.notify();
    }

    fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        if let Err(err) = self.sync_tab(i, cx) {
            self.fail(format!("Closed with unsaved problems: {err}"));
        }
        self.tabs.remove(i);
        self.active = match self.active {
            _ if self.tabs.is_empty() => None,
            Some(a) if a > i => Some(a - 1),
            Some(a) if a == i => Some(i.min(self.tabs.len() - 1)),
            other => other,
        };
        if let Some(a) = self.active {
            self.activate(a, window, cx);
        }
        cx.notify();
    }

    /// Switches a chapter tab between the page and the source.
    fn set_view(&mut self, i: usize, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let TabKind::Chapter {
            pretty,
            raw,
            view: current,
            raw_error,
            ..
        } = &mut self.tabs[i]
        else {
            return;
        };
        if *current == view {
            return;
        }
        match view {
            View::Raw => {
                let xml = to_xhtml(pretty.read(cx).document());
                raw.update(cx, |r, cx| r.set_text(xml, cx));
                *raw_error = None;
                *current = View::Raw;
            }
            View::Pretty => match from_xhtml(raw.read(cx).text()) {
                Ok(doc) => {
                    pretty.update(cx, |e, cx| e.set_document(doc, cx));
                    *raw_error = None;
                    *current = View::Pretty;
                }
                Err(err) => {
                    // Stay in the source so the problem can be fixed there.
                    *raw_error = Some(err.to_string());
                }
            },
        }
        self.activate(i, window, cx);
    }

    // -- keeping the project in step with the editors ------------------------

    /// Copies a chapter tab's content into the project.
    fn sync_tab(&mut self, i: usize, cx: &mut Context<Self>) -> Result<(), String> {
        if matches!(self.tabs.get(i), Some(TabKind::File { .. })) {
            return self.sync_file(i, cx);
        }
        let TabKind::Chapter {
            href,
            pretty,
            raw,
            view,
            ..
        } = &self.tabs[i]
        else {
            return Ok(());
        };
        let (href, pretty, raw, view) = (href.clone(), pretty.clone(), raw.clone(), *view);
        let doc = match view {
            View::Pretty => pretty.read(cx).document().clone(),
            View::Raw => from_xhtml(raw.read(cx).text()).map_err(|e| format!("{href}: {e}"))?,
        };
        if let Some(chapter) = self.project.chapters.iter_mut().find(|c| c.href == href) {
            chapter.document = doc;
        }
        self.collect_assets(cx);
        Ok(())
    }

    /// Copies an edited file tab into the project. An unedited tab changes nothing,
    /// so a stale tab cannot undo a change made elsewhere.
    fn sync_file(&mut self, i: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let TabKind::File { path, raw, base, .. } = &self.tabs[i] else {
            return Ok(());
        };
        let (path, raw, base) = (path.clone(), raw.clone(), base.clone());
        let text = raw.read(cx).text().to_string();
        if text == base {
            return Ok(());
        }
        if package_file(&self.project, &path).is_some() {
            apply_package_file(&mut self.project, &path, &text).map_err(|e| format!("{path}: {e}"))?;
        } else if let Some(href) = path.strip_prefix("OEBPS/") {
            if let Some(asset) = self.project.assets.iter_mut().find(|a| a.href == href) {
                asset.data = text.clone().into_bytes();
            }
        }
        // Show the text as it now is: generated files are written again from the model.
        let fresh = self.file_text(&path).unwrap_or(text);
        raw.update(cx, |r, cx| r.set_text(fresh.clone(), cx));
        if let TabKind::File { base, .. } = &mut self.tabs[i] {
            *base = fresh;
        }
        Ok(())
    }

    /// Adds images inserted in the page editors to the project.
    fn collect_assets(&mut self, cx: &mut Context<Self>) {
        let mut added = Vec::new();
        for tab in &self.tabs {
            if let TabKind::Chapter { pretty, .. } = tab {
                added.extend(pretty.update(cx, |e, _| e.take_assets()));
            }
        }
        for (href, data) in added {
            // The page refers to images relative to `text/`, the project to `OEBPS/`.
            let href = href.trim_start_matches("../").to_string();
            match self.project.assets.iter().find(|a| a.href == href) {
                Some(existing) if existing.data == data => {}
                Some(_) => self.fail(format!("An image named {href} already exists")),
                None => {
                    self.project.assets.push(Asset::new(href, data));
                    self.dirty = true;
                }
            }
        }
    }

    /// Syncs every chapter tab. Returns the first problem, if any.
    fn sync_all(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let mut first = None;
        for i in 0..self.tabs.len() {
            if let Err(err) = self.sync_tab(i, cx) {
                first.get_or_insert(err);
            }
        }
        match first {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    // -- chapters --------------------------------------------------------------

    fn next_chapter_name(&self) -> String {
        let mut n = self.project.chapters.len() + 1;
        loop {
            let name = format!("chapter-{n}.xhtml");
            if !self.project.chapters.iter().any(|c| file_name(&c.href) == name) {
                return name;
            }
            n += 1;
        }
    }

    /// Checks that `name` can be a new chapter in `dir`, and returns its href.
    fn chapter_href(&self, dir: &str, name: &str, current: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("The file name is empty".into());
        }
        let name = if name.ends_with(".xhtml") {
            name.to_string()
        } else {
            format!("{name}.xhtml")
        };
        let href = join(dir, &name);
        spine_epub::check_href(&href)?;
        let taken = self
            .project
            .chapters
            .iter()
            .any(|c| c.href == href && Some(href.as_str()) != current);
        let asset_taken = self.project.assets.iter().any(|a| a.href == href);
        if taken || asset_taken {
            return Err(format!("{href} already exists"));
        }
        Ok(href)
    }

    fn new_chapter(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let href = match self.chapter_href("text", name, None) {
            Ok(href) => href,
            Err(err) => return self.fail(err),
        };
        let title = file_name(&href).trim_end_matches(".xhtml").to_string();
        let doc = Document {
            title: title.clone(),
            blocks: vec![Block::Heading {
                    level: 1,
                    attrs: Vec::new(),
                runs: vec![Run::plain(title)],
            }],
            ..Default::default()
        };
        self.project.chapters.push(Chapter {
            href: href.clone(),
            linear: true,
            document: doc,
        });
        self.log(format!("Added {href}"));
        self.dirty = true;
        self.open_chapter(&href, View::Pretty, window, cx);
    }

    fn rename_chapter(&mut self, old: &str, name: &str, cx: &mut Context<Self>) {
        let new = match self.chapter_href(folder_of(old), name, Some(old)) {
            Ok(href) => href,
            Err(err) => return self.fail(err),
        };
        if new == old {
            return;
        }
        if let Some(chapter) = self.project.chapters.iter_mut().find(|c| c.href == old) {
            chapter.href = new.clone();
        }
        for tab in &mut self.tabs {
            if let TabKind::Chapter { href, .. } = tab {
                if href == old {
                    *href = new.clone();
                }
            }
        }
        self.log(format!("Renamed {old} to {new}"));
        self.dirty = true;
        cx.notify();
    }

    fn duplicate_chapter(&mut self, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(err) = self.sync_tab_by_href(href, cx) {
            return self.fail(err);
        }
        let Some(index) = self.project.chapters.iter().position(|c| c.href == href) else {
            return;
        };
        let stem = file_name(href).trim_end_matches(".xhtml").to_string();
        let mut n = 1;
        let new_href = loop {
            let candidate = join(folder_of(href), &format!("{stem}-copy{n}.xhtml"));
            let taken = self.project.chapters.iter().any(|c| c.href == candidate);
            if !taken {
                break candidate;
            }
            n += 1;
        };
        let mut copy = self.project.chapters[index].clone();
        copy.href = new_href.clone();
        self.project.chapters.insert(index + 1, copy);
        self.log(format!("Duplicated {href} as {new_href}"));
        self.dirty = true;
        self.open_chapter(&new_href, View::Pretty, window, cx);
    }

    fn sync_tab_by_href(&mut self, href: &str, cx: &mut Context<Self>) -> Result<(), String> {
        match self
            .tabs
            .iter()
            .position(|t| matches!(t, TabKind::Chapter { href: h, .. } if h == href))
        {
            Some(i) => self.sync_tab(i, cx),
            None => Ok(()),
        }
    }

    fn move_chapter(&mut self, href: &str, delta: isize, cx: &mut Context<Self>) {
        let Some(index) = self.project.chapters.iter().position(|c| c.href == href) else {
            return;
        };
        let target = index as isize + delta;
        if target < 0 || target >= self.project.chapters.len() as isize {
            return;
        }
        self.project.chapters.swap(index, target as usize);
        self.dirty = true;
        cx.notify();
    }

    fn delete_chapter(&mut self, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Close the tab without syncing: the chapter is going away.
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(t, TabKind::Chapter { href: h, .. } if h == href))
        {
            self.tabs.remove(i);
            self.active = match self.active {
                _ if self.tabs.is_empty() => None,
                Some(a) if a > i => Some(a - 1),
                Some(a) if a == i => Some(i.min(self.tabs.len() - 1)),
                other => other,
            };
            if let Some(a) = self.active {
                self.activate(a, window, cx);
            }
        }
        self.project.chapters.retain(|c| c.href != href);
        self.log(format!("Deleted {href}"));
        self.dirty = true;
        cx.notify();
    }

    fn import_image(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "svg"])
            .pick_file()
        else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().replace(' ', "-"))
            .unwrap_or_else(|| "image".into());
        let href = format!("images/{name}");
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(err) => return self.fail(format!("Could not read {}: {err}", path.display())),
        };
        if self.project.assets.iter().any(|a| a.href == href) {
            return self.fail(format!("{href} already exists"));
        }
        self.project.assets.push(Asset::new(href.clone(), data));
        self.log(format!("Imported {href}"));
        self.dirty = true;
        cx.notify();
    }

    // -- prompts -----------------------------------------------------------------

    fn open_prompt(
        &mut self,
        kind: PromptKind,
        initial: &str,
        title: &'static str,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| TextInput::new(cx, "Type here"));
        input.update(cx, |i, cx| i.set_text(initial, cx));
        window.focus(&input.focus_handle(cx));
        self.prompt = Some(Prompt {
            kind,
            title,
            hint,
            input,
        });
        cx.notify();
    }

    pub fn confirm_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let text = prompt.input.read(cx).text().trim().to_string();
        match prompt.kind {
            PromptKind::NewChapter => self.new_chapter(&text, window, cx),
            PromptKind::RenameChapter(old) => self.rename_chapter(&old, &text, cx),
            PromptKind::EditField(field) => {
                field.set(&mut self.project.metadata, &text);
                self.dirty = true;
            }
        }
        cx.notify();
    }

    pub fn cancel_prompt(&mut self, cx: &mut Context<Self>) {
        self.prompt = None;
        cx.notify();
    }

    pub fn open_menu(&mut self, position: Point<Pixels>, items: Vec<(SharedString, Cmd)>, cx: &mut Context<Self>) {
        self.menu = Some(ContextMenu { position, items });
        cx.notify();
    }

    // -- unsaved changes -----------------------------------------------------------

    /// Returns true when `pending` may run now. With unsaved changes it shows the
    /// "Save changes?" dialog instead and returns false; the dialog runs `pending`
    /// later if the user saves or discards.
    pub fn guard(&mut self, pending: Pending, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.dirty {
            return true;
        }
        self.confirm = Some(pending);
        window.focus(&self.confirm_focus);
        cx.notify();
        false
    }

    /// Answers the "Save changes?" dialog, then runs the held action if it may go ahead.
    pub fn resolve_confirm(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.confirm.take() else {
            return;
        };
        match choice {
            Choice::Cancel => {}
            Choice::Discard => {
                self.dirty = false;
                self.run_pending(pending, window, cx);
            }
            Choice::Save => {
                // A failed save or a cancelled Save As leaves the book dirty: the
                // action is dropped and the book stays open.
                self.save(cx);
                if proceed_after(choice, self.dirty) {
                    self.run_pending(pending, window, cx);
                }
            }
        }
        cx.notify();
    }

    fn run_pending(&mut self, pending: Pending, window: &mut Window, cx: &mut Context<Self>) {
        match pending {
            Pending::NewEpub => self.new_epub(window, cx),
            Pending::OpenEpub => self.open_epub(window, cx),
            Pending::OpenPath(path) => self.open_epub_path(path, window, cx),
            Pending::Quit => cx.quit(),
            Pending::CloseWindow => window.remove_window(),
        }
    }

    // -- files ---------------------------------------------------------------------

    /// Saves to the open `.epub`, or asks for a file when the book is untitled.
    fn save(&mut self, cx: &mut Context<Self>) {
        match self.file.clone() {
            Some(path) => self.write_to(path, cx),
            None => self.save_as(cx),
        }
    }

    /// Saves to a file the user picks. The open file is not changed unless the
    /// save succeeds, and the dialog asks before replacing an existing file.
    fn save_as(&mut self, cx: &mut Context<Self>) {
        let mut dialog = rfd::FileDialog::new().add_filter("EPUB", &["epub"]);
        match &self.file {
            Some(file) => {
                if let Some(dir) = file.parent() {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(name) = file.file_name() {
                    dialog = dialog.set_file_name(name.to_string_lossy().into_owned());
                }
            }
            None => dialog = dialog.set_file_name(format!("{}.epub", slug(&self.title()))),
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("epub")) {
            path.set_extension("epub");
        }
        self.write_to(path, cx);
    }

    /// Writes the book to `path` and makes that file the open one.
    fn write_to(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.problems.clear();
        if let Err(err) = self.sync_all(cx) {
            return self.fail(format!("Not saved: {err}"));
        }
        // Keeps the book's identifier the same across saves.
        spine_epub::ensure_identifier(&mut self.project);
        match spine_epub::export_epub(&self.project, &path) {
            Ok(()) => {
                self.log(format!("Saved {}", path.display()));
                self.file = Some(path);
                self.dirty = false;
                self.say(Level::Success, "Saved");
            }
            Err(err) => self.fail(format!("Save failed: {err}")),
        }
    }

    /// New EPUB: an untitled book with one blank chapter, opened for typing.
    fn new_epub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.guard(Pending::NewEpub, window, cx) {
            return;
        }
        self.load_book(new_book_project(), None);
        self.log("Created a new book");
        self.say(Level::Success, "New book");
        if let Some(first) = self.project.chapters.first().map(|c| c.href.clone()) {
            self.open_chapter(&first, View::Pretty, window, cx);
        }
    }

    /// Open EPUB: picks an EPUB (EPUB 2 or 3) with the file dialog.
    fn open_epub(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.guard(Pending::OpenEpub, window, cx) {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("EPUB", &["epub"])
            .pick_file()
        else {
            return;
        };
        self.open_epub_path(path, window, cx);
    }

    /// Opens the EPUB at `path`, replacing the open book. Used by Open EPUB and
    /// by "Open with" (command-line argument or macOS open event).
    pub fn open_epub_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.guard(Pending::OpenPath(path.clone()), window, cx) {
            return;
        }
        self.problems.clear();
        self.log(format!("Opening {}", path.display()));
        match spine_epub::import_epub(&path) {
            Ok((project, report)) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.load_book(project, Some(path));
                for note in &report.notes {
                    self.log(note.clone());
                }
                for warning in &report.warnings {
                    self.log(format!("warning: {warning}"));
                    self.problems.push(Problem {
                        error: false,
                        message: warning.clone(),
                        target: None,
                        line: None,
                    });
                }
                self.panel_tab = if report.warnings.is_empty() {
                    PanelTab::Output
                } else {
                    PanelTab::Problems
                };
                let mut message = format!("Opened {name}");
                if !report.source_version.starts_with('3') {
                    message.push_str(" (EPUB 2: Save writes EPUB 3; Save As keeps the original)");
                }
                let level = if report.source_version.starts_with('3') {
                    Level::Success
                } else {
                    Level::Warning
                };
                self.say(level, message);
                if let Some(first) = self.project.chapters.first().map(|c| c.href.clone()) {
                    self.open_chapter(&first, View::Pretty, window, cx);
                }
            }
            Err(err) => self.fail(format!("Could not open: {err}")),
        }
    }

    /// Runs epubcheck on the book as it is now and lists its findings.
    fn validate(&mut self, cx: &mut Context<Self>) {
        self.problems.clear();
        self.panel = true;
        self.panel_tab = PanelTab::Problems;
        if let Err(err) = self.sync_all(cx) {
            return self.fail(format!("Not checked: {err}"));
        }
        let Some(jar) = epubcheck_jar() else {
            self.log("epubcheck was not found. Set EPUBCHECK_JAR to the path of epubcheck.jar, or put epubcheck.jar next to the program.");
            return self.fail("epubcheck was not found: set EPUBCHECK_JAR to epubcheck.jar");
        };
        let dir = std::env::temp_dir().join("spinewriter");
        let epub = dir.join(format!("check-{}.epub", slug(&self.title())));
        let written = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| spine_epub::export_epub(&self.project, &epub).map_err(|e| e.to_string()));
        if let Err(err) = written {
            return self.fail(format!("Not checked: {err}"));
        }
        let result = spine_epub::validate_epub(&epub, &jar);
        let _ = std::fs::remove_file(&epub);
        match result {
            Err(err) => {
                self.log(format!("epubcheck could not run: {err}"));
                self.fail(err);
            }
            Ok(report) => {
                use spine_epub::Severity;
                let errors = report.count(Severity::Fatal) + report.count(Severity::Error);
                let warnings = report.count(Severity::Warning);
                for line in &report.output {
                    self.log(line.clone());
                }
                let chapters: Vec<String> = self.project.chapters.iter().map(|c| c.href.clone()).collect();
                for issue in &report.issues {
                    let error = matches!(issue.severity, Severity::Fatal | Severity::Error);
                    let target = issue
                        .file
                        .as_deref()
                        .and_then(|f| f.strip_prefix("OEBPS/"))
                        .filter(|href| chapters.iter().any(|c| c == href))
                        .map(str::to_string);
                    let location = match (&issue.file, issue.line) {
                        (Some(file), Some(line)) => format!("{file}:{line} "),
                        (Some(file), None) => format!("{file} "),
                        _ => String::new(),
                    };
                    self.problems.push(Problem {
                        error,
                        message: format!("[{}] {location}{}", issue.code, shorten(&issue.message, 220)),
                        target,
                        line: issue.line,
                    });
                }
                let level = if errors > 0 {
                    Level::Error
                } else if warnings > 0 {
                    Level::Warning
                } else {
                    Level::Success
                };
                self.say(
                    level,
                    format!("epubcheck: {}, {}", plural(errors, "error"), plural(warnings, "warning")),
                );
            }
        }
    }

    /// Opens the chapter a problem refers to.
    fn go_to_problem(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(problem) = self.problems.get(index) else {
            return;
        };
        let message = problem.message.clone();
        let Some(href) = problem.target.clone() else {
            self.message = Some(message.into());
            return;
        };
        let line = problem.line;
        self.open_chapter(&href, View::Pretty, window, cx);
        self.message = Some(match line {
            Some(line) => format!("Opened {href}, line {line}"),
            None => format!("Opened {href}"),
        }.into());
    }

    /// The number of chapter tabs and the characters in the project's chapters.
    pub fn stats(&self, cx: &App) -> (usize, usize) {
        let mut chars = 0;
        for chapter in &self.project.chapters {
            let doc = self
                .tabs
                .iter()
                .find_map(|t| match t {
                    TabKind::Chapter { href, pretty, view: View::Pretty, .. } if *href == chapter.href => {
                        Some(pretty.read(cx).document().clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| chapter.document.clone());
            chars += spine_doc::total_len(&doc);
        }
        (self.project.chapters.len(), chars)
    }
}

/// A file-name-safe version of a title.
fn slug(title: &str) -> String {
    let s: String = title
        .chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "book".into()
    } else {
        s
    }
}

fn plural(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// `text` cut to `max` characters, with an ellipsis when it was cut.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}\u{2026}", text.chars().take(max).collect::<String>())
    }
}

/// The epubcheck jar: `EPUBCHECK_JAR` if set, else `epubcheck.jar` next to the program.
fn epubcheck_jar() -> Option<std::path::PathBuf> {
    let from_env = std::env::var_os("EPUBCHECK_JAR").map(std::path::PathBuf::from);
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("epubcheck.jar")));
    from_env.into_iter().chain(beside_exe).find(|p| p.is_file())
}

/// Where the project lives on GitHub.
pub const REPOSITORY: &str = "https://github.com/TomeTrove/SpineWriter";
/// The license the project is released under (see the LICENSE file).
pub const LICENSE_NAME: &str = "GNU GPL v3.0";
/// The license text as shown on GitHub.
pub const LICENSE_URL: &str = "https://github.com/TomeTrove/SpineWriter?tab=GPL-3.0-1-ov-file";

/// The menu-bar titles, in order.
pub const MENUS: [&str; 5] = ["File", "Edit", "View", "Book", "Help"];

/// The items of menu `index`: a label (with the shortcut after a tab) and its command.
pub fn menu_items_for(index: usize) -> Vec<(&'static str, Cmd)> {
    match index {
        0 => vec![
            ("New EPUB\tCtrl+N", Cmd::NewEpub),
            ("Open EPUB\tCtrl+O", Cmd::OpenEpub),
            ("Save\tCtrl+S", Cmd::Save),
            ("Save As\u{2026}\tCtrl+Shift+S", Cmd::SaveAs),
            ("Quit\tCtrl+Q", Cmd::Quit),
        ],
        1 => vec![
            ("Undo\tCtrl+Z", Cmd::Format(Format::Undo)),
            ("Redo\tCtrl+Y", Cmd::Format(Format::Redo)),
        ],
        2 => vec![
            ("Toggle Sidebar", Cmd::ToggleSidebar),
            ("Toggle Panel\tCtrl+J", Cmd::TogglePanel),
            ("Pretty View", Cmd::SetView(View::Pretty)),
            ("XHTML Source", Cmd::SetView(View::Raw)),
        ],
        3 => vec![
            ("New Chapter", Cmd::NewChapter),
            ("Metadata", Cmd::OpenMetadata),
            ("Open Reader", Cmd::OpenReader),
            ("Validate with epubcheck\tF7", Cmd::Validate),
        ],
        4 => vec![("Keyboard Shortcuts", Cmd::ShowShortcuts)],
        _ => Vec::new(),
    }
}

const SHORTCUTS: &[&str] = &[
    "Ctrl+N  New EPUB",
    "Ctrl+O  Open EPUB",
    "Ctrl+S  Save",
    "Ctrl+Shift+S  Save As",
    "F7  Validate with epubcheck",
    "Ctrl+Z / Ctrl+Y  Undo / redo",
    "Ctrl+B / Ctrl+I / Ctrl+U  Bold / italic / underline",
    "Ctrl+J  Toggle panel",
    "Ctrl+W  Close tab",
    "Ctrl+Q  Quit",
];

#[cfg(test)]
mod rail_tests {
    use super::*;

    #[test]
    fn another_rail_item_opens_the_sidebar_on_it() {
        assert_eq!(next_sidebar(Rail::Files, false, Rail::Search), (Rail::Search, true));
        assert_eq!(next_sidebar(Rail::Files, true, Rail::Settings), (Rail::Settings, true));
    }

    #[test]
    fn the_shown_item_toggles_the_sidebar() {
        assert_eq!(next_sidebar(Rail::Scripts, true, Rail::Scripts), (Rail::Scripts, false));
        assert_eq!(next_sidebar(Rail::Scripts, false, Rail::Scripts), (Rail::Scripts, true));
    }
}

#[cfg(test)]
mod menu_tests {
    use super::*;

    #[test]
    fn every_menu_has_items_and_shortcuts_are_shown() {
        for i in 0..MENUS.len() {
            assert!(!menu_items_for(i).is_empty(), "menu {} is empty", MENUS[i]);
        }
        assert!(menu_items_for(MENUS.len()).is_empty());
        assert!(menu_items_for(0).contains(&("Quit\tCtrl+Q", Cmd::Quit)));
        assert_eq!(menu_items_for(0)[0].1, Cmd::NewEpub);
        assert!(!menu_items_for(0).iter().any(|(l, _)| l.contains("Folder")));
        assert!(menu_items_for(3).iter().any(|(l, c)| *c == Cmd::Validate && l.ends_with("F7")));
    }
}

#[cfg(test)]
mod book_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn only_file_and_app_commands_work_without_a_book() {
        for cmd in [Cmd::NewEpub, Cmd::OpenEpub, Cmd::Quit, Cmd::ShowShortcuts, Cmd::TogglePanel] {
            assert!(!cmd.needs_book(), "{cmd:?} should work without a book");
        }
        for cmd in [Cmd::Save, Cmd::SaveAs, Cmd::NewChapter, Cmd::Validate, Cmd::OpenMetadata] {
            assert!(cmd.needs_book(), "{cmd:?} should need a book");
        }
    }

    #[test]
    fn a_new_book_is_a_valid_epub_that_reads_back() {
        let project = new_book_project();
        let bytes = spine_epub::write_epub(&project, Cursor::new(Vec::new()))
            .expect("new book exports")
            .into_inner();
        let (book, _) = spine_epub::import_epub_bytes(&bytes).expect("new book imports");
        assert_eq!(book.metadata.title, "Untitled book");
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].href, "text/chapter-1.xhtml");
    }
}
