//! The application window's state and the commands that change it.
//!
//! The view code lives in `view.rs`. This file owns the project, the open
//! tabs, and the rules for keeping the editors and the project in step.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use gpui::{
    actions, px, size, App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable,
    KeyBinding, MouseButton, MouseMoveEvent, Pixels, Point, ScrollHandle, SharedString, Subscription,
    Task, TitlebarOptions,
    Window, WindowBounds, WindowOptions,
};
use spine_doc::{from_xhtml, to_xhtml, Block, BlockKind, Document, Mark, TableEdit};
use spine_format::Language;
use spine_epub::{apply_package_file, check_href, package_file, Asset, Chapter, Metadata, Project};
use spine_script::Request;

use crate::editor::input::TextInput;
use crate::prefs::{self, ChatModel, FormatSetting};
use crate::editor::raw::{LineClicked, RawEditor};
use crate::editor::syntax::Syntax;
use crate::editor::rich::RichEditor;
use crate::editor::{EditorChanged, LinkHover, LinkRequest, OpenLink};
use crate::toast::{Level, ToastQueue};
use crate::explorer::{self, Node};
use crate::recent;
use crate::rename;
use crate::templates;

mod chat;
mod llm;
mod script;
pub mod search;
pub use chat::Chat;
pub use script::ScriptRun;

actions!(
    workspace,
    [NewBook, OpenBook, SaveBook, SaveBookAs, ValidateBook, TogglePanelKey, CloseTabKey, CloseMenu, RenameKey, FormatDocumentKey]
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
        KeyBinding::new("f2", RenameKey, ctx),
        KeyBinding::new("shift-alt-f", FormatDocumentKey, ctx),
    ]);
}

/// The package file that the `content.opf` tab edits.
const OPF: &str = "OEBPS/content.opf";
/// The largest non-text file that is read to be shown as text. Bigger ones (videos,
/// audio) are refused, so opening them does not load them into memory.
const MAX_TEXT_OPEN_BYTES: u64 = 5 << 20;

/// Width of the activity rail, which sits at the left edge beside the sidebar.
pub(crate) const RAIL_W: f32 = 48.0;
/// Height of the status bar at the bottom of the window.
pub(crate) const STATUS_H: f32 = 22.0;
/// The sidebar's width at start, and after a double-click on its edge.
pub(crate) const SIDEBAR_W: f32 = 240.0;
/// The bottom panel's height at start, and after a double-click on its edge.
pub(crate) const PANEL_H: f32 = 180.0;

/// The edge being dragged to resize.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drag {
    Sidebar,
    Panel,
}

/// The sidebar width for a pointer at `x` in a window `window_w` wide. The sidebar stays
/// between 160 px and half the window (at most 600 px), so the editor keeps its room.
pub fn sidebar_width_for(x: f32, window_w: f32) -> f32 {
    let max = (window_w * 0.5).min(600.0).max(160.0);
    (x - RAIL_W).clamp(160.0, max)
}

/// The bottom panel height for a pointer at `y` in a window `window_h` tall. The panel
/// stays at least 60 px, and the editor keeps at least 120 px above it.
pub fn panel_height_for(y: f32, window_h: f32) -> f32 {
    let max = (window_h - crate::view::TITLE_H - 120.0 - STATUS_H).max(60.0);
    (window_h - STATUS_H - y).clamp(60.0, max)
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
    /// The chat with Claude, on a full page like Settings.
    Chat,
    Settings,
}

/// A category of the Settings page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsCategory {
    Appearance,
    Editor,
    Export,
    Validation,
    Integrations,
    About,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 6] = [
        SettingsCategory::Appearance,
        SettingsCategory::Editor,
        SettingsCategory::Export,
        SettingsCategory::Validation,
        SettingsCategory::Integrations,
        SettingsCategory::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsCategory::Appearance => "Appearance",
            SettingsCategory::Editor => "Editor",
            SettingsCategory::Export => "Export",
            SettingsCategory::Validation => "Validation",
            SettingsCategory::Integrations => "MCP server",
            SettingsCategory::About => "About",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            SettingsCategory::Appearance => "Colours, fonts and the look of the window.",
            SettingsCategory::Editor => "How the chapter editors behave, and how their source is formatted.",
            SettingsCategory::Export => "Defaults used when writing the EPUB file.",
            SettingsCategory::Validation => "How the epubcheck validator is run.",
            SettingsCategory::Integrations => "Lets AI assistants read and change the open book through the Model Context Protocol.",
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
    /// Opens the link dialog for the selection or the link at the caret.
    Link,
    /// Opens the table size dialog.
    Table,
    /// A row or column command for the table at the caret.
    TableEdit(TableEdit),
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
    /// Shows content.opf as the book's details (the form).
    OpenMetadata,
    /// Switches the active content.opf tab between the form and the XML source.
    SetMetaView(MetaView),
    ActivateTab(usize),
    CloseTab(usize),
    SetView(View),
    NewChapter,
    /// Renames a chapter, asset or folder in place in the explorer.
    Rename(Node),
    /// Renames the selected folder, or the file in the active tab (F2).
    RenameSelected,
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
    /// Opens a book from File > Open Recent.
    OpenRecent(PathBuf),
    /// Empties File > Open Recent.
    ClearRecent,
    Save,
    /// Saves to a new `.epub` file, leaving the open file alone.
    SaveAs,
    Validate,
    GoToProblem(usize),
    Quit,
    ShowShortcuts,
    /// Opens the Reader window on the book as it is in the editor.
    OpenReader,
    /// Runs a script from the scripts folder, by file name, against the open book.
    RunScript(String),
    /// Stops the running script at its next step.
    StopScript,
    /// Creates a script from the template and opens it.
    NewScript,
    /// Opens a script file in a source tab.
    OpenScript(String),
    /// Starts the inline rename of a script in the Scripts sidebar, by its id.
    RenameScript(String),
    /// Makes a new package (a folder with a main file) and starts its inline rename.
    NewScriptPackage,
    /// Makes a new script file inside the package with this name, and opens it.
    NewScriptFile(String),
    /// Starts the inline rename of a package folder, by its name.
    RenameScriptPackage(String),
    /// Shows or hides the files of a package in the Scripts sidebar, by its name.
    ToggleScriptPackage(String),
    /// Starts a blank file row in the selected folder (or `OEBPS/text`).
    NewFile,
    /// Starts a blank file row in the given folder, which becomes the selection.
    NewFileIn(String),
    /// Starts a blank folder row in the selected folder (or `OEBPS`).
    NewFolder,
    /// Starts a blank folder row in the given folder, which becomes the selection.
    NewFolderIn(String),
    /// Syncs open editors into the book and refreshes the open tabs from it.
    RefreshExplorer,
    /// Collapses every folder in the explorer.
    CollapseFolders,
    /// Turns the MCP server on or off, and saves the setting.
    SetMcp(bool),
    /// Makes a new token for the MCP server and restarts it if it is running.
    RegenerateMcpToken,
    /// Sends the text in the chat box to Claude.
    ChatSend,
    /// Stops the reply in progress. The next message continues the conversation.
    ChatStop,
    /// Clears the chat and starts a new conversation.
    ChatNew,
    /// Chooses the model the chat uses, and saves it.
    SetChatModel(ChatModel),
    /// Saves one formatting option from the Editor settings.
    SetFormat(FormatSetting),
    /// Formats the source of the open tab (Edit > Format Document).
    FormatDocument,
    /// Shows a saved conversation, by id, and resumes it on the next message.
    ChatOpen(String),
    /// Deletes a saved conversation, by id.
    ChatDelete(String),
    /// Turns one of the Search rail's switches on or off.
    SearchToggle(search::Opt),
    /// Searches the book again and rebuilds the Search rail's list.
    SearchRefresh,
    /// Opens a search result: the file in its source view, with the match at this index selected.
    SearchOpen(search::Target, usize),
    /// Replaces one match in the list, by its index in the file.
    SearchReplaceOne(search::Target, usize),
    /// Replaces every match in one file.
    SearchReplaceFile(search::Target),
    /// Replaces every match in every file.
    SearchReplaceAll,
    /// Shows or hides one file's matches in the Search rail, by its shown name.
    SearchToggleFile(String),
}

impl Cmd {
    /// Whether the command may run while a script changes the book. Views and
    /// opening files only read; the rest would change the book under the script.
    pub fn allowed_while_scripting(&self) -> bool {
        matches!(
            self,
            Cmd::OpenChapter(..)
                | Cmd::OpenFile(_)
                | Cmd::OpenMetadata
                | Cmd::ActivateTab(_)
                | Cmd::CloseTab(_)
                | Cmd::SetView(_)
                | Cmd::ToggleFolder(_)
                | Cmd::CollapseFolders
                | Cmd::SelectRail(_)
                | Cmd::SelectSettingsCategory(_)
                | Cmd::ToggleSidebar
                | Cmd::TogglePanel
                | Cmd::PanelTab(_)
                | Cmd::StopScript
                | Cmd::ChatSend
                | Cmd::ChatStop
                | Cmd::ChatNew
                | Cmd::SetChatModel(_)
                | Cmd::SetFormat(_)
                | Cmd::ChatOpen(_)
                | Cmd::ChatDelete(_)
                | Cmd::OpenScript(_)
                | Cmd::SearchToggle(_)
                | Cmd::SearchRefresh
                | Cmd::SearchOpen(..)
                | Cmd::SearchToggleFile(_)
                | Cmd::ShowShortcuts
                | Cmd::Quit
        )
    }

    /// Whether the command runs with no book open. Everything else needs one.
    pub fn needs_book(&self) -> bool {
        !matches!(
            self,
            Cmd::NewEpub
                | Cmd::OpenEpub
                | Cmd::OpenRecent(_)
                | Cmd::ClearRecent
                | Cmd::Quit
                | Cmd::ShowShortcuts
                | Cmd::ToggleSidebar
                | Cmd::TogglePanel
                | Cmd::PanelTab(_)
                | Cmd::SelectRail(_)
                | Cmd::SelectSettingsCategory(_)
                | Cmd::SetMcp(_)
                | Cmd::RegenerateMcpToken
                | Cmd::ChatSend
                | Cmd::ChatStop
                | Cmd::ChatNew
                | Cmd::SetChatModel(_)
                | Cmd::SetFormat(_)
                | Cmd::ChatOpen(_)
                | Cmd::ChatDelete(_)
                | Cmd::RenameScript(_)
                | Cmd::ToggleScriptPackage(_)
        )
    }
}

pub enum PromptKind {
    EditField(Field),
    /// The address of the link at the caret or of the selection.
    SetLink,
    /// The rows and columns of a new table, such as "3x3".
    InsertTable,
}

/// What the explorer's text box is for.
#[derive(Clone, Debug, PartialEq)]
pub enum InlineKind {
    /// A new file in the folder with this zip path. The file is made from its template
    /// once it has a name.
    NewFile { folder: String },
    /// A new folder inside the folder with this zip path.
    NewFolder { parent: String },
    /// Renaming this chapter, asset or folder.
    Rename(Node),
    /// Renaming this script, by its id. Only the part before `.rhai` is typed.
    RenameScript(String),
    /// Renaming this package folder, by its name.
    RenameScriptPackage(String),
}

/// The text box standing in the explorer tree while a name is typed.
pub struct InlineEdit {
    pub kind: InlineKind,
    pub input: Entity<TextInput>,
    /// Keeps the focus-out listener alive for as long as the box is shown.
    _blur: Subscription,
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

/// The two views of the `content.opf` tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MetaView {
    /// The book's details as a form.
    Form,
    /// The package file as XML source.
    Source,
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
    /// An image of the book, shown as a picture. Read-only.
    Image {
        href: String,
        image: std::sync::Arc<gpui::Image>,
    },
    /// The `content.opf` tab: the book's details as a form, or the package XML as source.
    Metadata {
        raw: Entity<RawEditor>,
        /// The XML as last shown from the model; edits in `raw` are applied only when they differ.
        base: String,
        view: MetaView,
        /// Why the XML could not be applied, when the source view has an error.
        raw_error: Option<String>,
        _subs: Vec<Subscription>,
    },
    /// A script file, shown as source. Saving it writes the script, not the book.
    Script {
        path: PathBuf,
        raw: Entity<RawEditor>,
        /// The text as last saved or loaded.
        base: String,
    },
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
    /// Width of the sidebar in px. Set by dragging its right edge.
    pub sidebar_width: f32,
    /// Height of the bottom panel in px. Set by dragging its top edge.
    pub panel_height: f32,
    /// The edge being dragged to resize, while the mouse button is held.
    pub drag: Option<Drag>,
    pub collapsed: HashSet<String>,
    /// The folder the user last selected in the explorer, by zip path. New files and
    /// folders go inside it.
    pub selected_folder: Option<String>,
    /// Folders made in this session that hold no file yet, by zip path. An EPUB cannot
    /// hold an empty folder, so these are not saved.
    pub empty_folders: BTreeSet<String>,
    pub menu: Option<ContextMenu>,
    /// Index into [`MENUS`] of the open menu-bar dropdown.
    pub menu_bar: Option<usize>,
    /// Whether File > Open Recent's list is showing beside its row.
    pub menu_sub: bool,
    /// The books opened lately, most recent first (see [`recent`]).
    pub recent: Vec<PathBuf>,
    pub prompt: Option<Prompt>,
    /// The text box in the explorer for a name being typed, if one is open.
    pub inline: Option<InlineEdit>,
    pub problems: Vec<Problem>,
    pub output: Vec<String>,
    /// Scroll position of the Output panel; it follows new lines while at the bottom.
    /// The Output panel's editor, kept in step with `output`.
    pub output_view: Entity<RawEditor>,
    /// The Problems panel's editor: one line per problem, kept in step with `problems`.
    pub problems_view: Entity<RawEditor>,
    /// How many lines of `output` the Output panel has been given.
    pub output_shown: usize,
    /// A problem line that was clicked, to open on the next frame.
    pub pending_problem: Option<usize>,
    /// Keeps the Problems panel's click handler subscribed.
    pub _problem_click: Subscription,
    /// A message for the status bar, replaced by the next command.
    pub message: Option<SharedString>,
    /// The link under the pointer in the page, shown in the status bar while it is there.
    pub link_hint: Option<String>,
    /// Toast notices showing over the window.
    pub toasts: ToastQueue,
    /// Wakes the window when the next toast expires: the expiry it is set for, and the task.
    pub toast_timer: Option<(Instant, Task<()>)>,
    /// The Reader window, while it is open.
    pub reader: Option<gpui::WindowHandle<crate::reader::Reader>>,
    /// The window this workspace is shown in, for opening tabs on the reader's behalf.
    pub editor_window: Option<gpui::AnyWindowHandle>,
    /// The action waiting on the "Save changes?" dialog, if it is showing.
    pub confirm: Option<Pending>,
    /// Takes the keyboard while the dialog is showing, so Enter and Escape reach it.
    pub confirm_focus: FocusHandle,
    /// Takes the keyboard while the content.opf form is shown, so the shortcuts still work there.
    pub meta_focus: FocusHandle,
    /// The script running against the book, if one is.
    pub script: Option<script::ScriptRun>,
    /// The question a running script is waiting on, while its dialog is open.
    pub script_prompt: Option<script::ScriptPrompt>,
    /// Packages whose files are hidden in the Scripts sidebar. Others show their files.
    pub script_packages_closed: HashSet<String>,
    /// The MCP server for AI assistants, while it is on.
    pub mcp: Option<crate::mcp::Server>,
    /// Brings the server's tool calls to this window. Dropping it ends the calls.
    pub mcp_task: Option<Task<()>>,
    /// The EPUB being read on a background thread by `open_epub_path`.
    pub loading: Option<Task<()>>,
    /// The search waiting for typing to pause. Starting a new one drops (cancels) the last.
    pub search_pending: Option<Task<()>>,
    /// True while a save is writing in the background.
    pub saving: bool,
    /// The background save, kept so it is not dropped (which would cancel it).
    pub save_task: Option<Task<()>>,
    /// Counts the changes to the book. A save notes the count when it starts.
    pub edits: u64,
    /// The chat with Claude, shown on the Chat page.
    pub chat: Chat,
    /// The Search rail: the find and replace boxes, the switches and the last results.
    pub search: search::SearchState,
    /// The explorer's rows and the key they were built for (see `explorer_rows`).
    pub explorer_cache: std::cell::RefCell<Option<(u64, std::rc::Rc<Vec<explorer::Row>>)>>,
    /// Scroll position of the explorer. Only the rows near the viewport are built.
    pub explorer_scroll: ScrollHandle,
}

/// Where edited binary data too large for memory is written. One folder per running app,
/// so two copies of the app never share files.
fn spill_dir() -> PathBuf {
    std::env::temp_dir()
        .join("spinewriter")
        .join(std::process::id().to_string())
}

/// The file name of an href, e.g. `chapter-1.xhtml`.
pub fn file_name(href: &str) -> &str {
    href.rsplit('/').next().unwrap_or(href)
}

/// A path for the log: the zip path without its `OEBPS/` prefix.
fn shown_path(path: &str) -> &str {
    path.strip_prefix("OEBPS/").unwrap_or(path)
}

/// The text of a generated package file as the source editor shows it: formatted with
/// the user's formatter settings. The saved file is not formatted. `None` when `path`
/// is not a package file.
fn package_source(project: &Project, path: &str, opts: &spine_format::Options) -> Option<String> {
    let text = package_file(project, path)?;
    Some(match spine_format::language_of(path) {
        Some(language) => spine_format::format(language, &text, opts),
        None => text,
    })
}

/// The zip path of the folder that holds the file or folder `node` names.
fn parent_zip(node: &Node) -> String {
    let rel = match node {
        Node::Folder(zip) | Node::Generated(zip) => zip.strip_prefix("OEBPS/").unwrap_or(zip),
        Node::Chapter(href) | Node::Asset(href) => href.as_str(),
    };
    match folder_of(rel) {
        "" => "OEBPS".to_string(),
        dir => format!("OEBPS/{dir}"),
    }
}

#[cfg(test)]
mod resize_tests {
    use super::{panel_height_for, sidebar_width_for, PANEL_H, RAIL_W, SIDEBAR_W};

    #[test]
    fn sidebar_follows_pointer_past_rail() {
        assert_eq!(sidebar_width_for(300.0, 1600.0), 252.0);
    }

    #[test]
    fn sidebar_has_a_minimum() {
        assert_eq!(sidebar_width_for(60.0, 1600.0), 160.0);
        assert_eq!(sidebar_width_for(-500.0, 1600.0), 160.0);
    }

    #[test]
    fn sidebar_maximum_is_half_the_window_or_600() {
        assert_eq!(sidebar_width_for(1500.0, 1600.0), 600.0);
        assert_eq!(sidebar_width_for(900.0, 1000.0), 500.0);
    }

    #[test]
    fn sidebar_keeps_minimum_in_a_tiny_window() {
        assert_eq!(sidebar_width_for(400.0, 200.0), 160.0);
    }

    #[test]
    fn sidebar_default_is_reachable() {
        assert_eq!(sidebar_width_for(SIDEBAR_W + RAIL_W, 1600.0), SIDEBAR_W);
    }

    #[test]
    fn panel_follows_pointer_above_status_bar() {
        // 800 - 22 (status) - 500 = 278
        assert_eq!(panel_height_for(500.0, 800.0), 278.0);
    }

    #[test]
    fn panel_leaves_the_editor_room() {
        // Largest panel: 800 - 32 (title) - 120 - 22 (status) = 626
        assert_eq!(panel_height_for(0.0, 800.0), 626.0);
        // Pointer near the bottom gives the minimum.
        assert_eq!(panel_height_for(790.0, 800.0), 60.0);
    }

    #[test]
    fn panel_keeps_minimum_in_a_tiny_window() {
        assert_eq!(panel_height_for(100.0, 150.0), 60.0);
    }

    #[test]
    fn panel_default_is_reachable() {
        // Pointer at 800 - 22 - 180 = 598 gives the default height.
        assert_eq!(panel_height_for(598.0, 800.0), PANEL_H);
    }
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
        let output_view = cx.new(|cx| {
            let mut e = RawEditor::new_log(cx, String::new());
            e.set_syntax(Syntax::Log);
            e
        });
        let problems_view = cx.new(|cx| {
            let mut e = RawEditor::new_log(cx, String::new());
            e.set_syntax(Syntax::Log);
            e
        });
        let problem_click = cx.subscribe(&problems_view, |this: &mut Workspace, _, ev: &LineClicked, cx| {
            this.pending_problem = Some(ev.0);
            cx.notify();
        });
        Workspace {
            confirm: None,
            confirm_focus: cx.focus_handle(),
            meta_focus: cx.focus_handle(),
            script: None,
            script_prompt: None,
            script_packages_closed: HashSet::new(),
            mcp: None,
            mcp_task: None,
            chat: Chat::new(cx),
            search: search::SearchState::new(cx),
            explorer_cache: Default::default(),
            explorer_scroll: ScrollHandle::new(),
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
            sidebar_width: SIDEBAR_W,
            panel_height: PANEL_H,
            drag: None,
            collapsed: HashSet::new(),
            selected_folder: None,
            empty_folders: BTreeSet::new(),
            menu: None,
            menu_bar: None,
            menu_sub: false,
            recent: recent::load(),
            prompt: None,
            inline: None,
            problems: Vec::new(),
            output: Vec::new(),
            output_view,
            problems_view,
            output_shown: 0,
            pending_problem: None,
            _problem_click: problem_click,
            message: None,
            link_hint: None,
            toasts: ToastQueue::default(),
            toast_timer: None,
            loading: None,
            search_pending: None,
            saving: false,
            save_task: None,
            edits: 0,
            reader: None,
            editor_window: None,
        }
    }

    /// Follows a resize drag with the pointer. If the button came up outside the window,
    /// no release reached us, so the drag ends here instead.
    pub fn drag_to(&mut self, ev: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
        } else {
            let viewport = window.viewport_size();
            let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
            match drag {
                Drag::Sidebar => self.sidebar_width = sidebar_width_for(f32::from(ev.position.x), w),
                Drag::Panel => self.panel_height = panel_height_for(f32::from(ev.position.y), h),
            }
        }
        cx.notify();
    }

    /// Ends a resize drag when the button is released.
    pub fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// Restores an edge's default size.
    pub fn reset_size(&mut self, drag: Drag, cx: &mut Context<Self>) {
        match drag {
            Drag::Sidebar => self.sidebar_width = SIDEBAR_W,
            Drag::Panel => self.panel_height = PANEL_H,
        }
        cx.notify();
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
        // A script still running would change the new book; stop it first.
        self.abandon_script();
        self.project = project;
        // Files spilled for the previous book are no longer referenced.
        let _ = std::fs::remove_dir_all(spill_dir());
        self.file = file;
        self.has_book = true;
        self.dirty = false;
        self.tabs.clear();
        self.active = None;
        self.collapsed.clear();
        self.selected_folder = None;
        self.empty_folders.clear();
        self.inline = None;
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
    /// The source editor the active tab shows as text: an XHTML source view, a file,
    /// content.opf's XML, or a script. `None` for page views and the Form.
    fn active_source_editor(&self) -> Option<Entity<RawEditor>> {
        match self.tabs.get(self.active?)? {
            TabKind::Chapter { raw, view: View::Raw, .. }
            | TabKind::File { raw, .. }
            | TabKind::Metadata { raw, view: MetaView::Source, .. }
            | TabKind::Script { raw, .. } => Some(raw.clone()),
            _ => None,
        }
    }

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
        // The Output panel's editor takes the new line on the next frame (see sync_panel_views).
        self.output.push(line.into());
    }

    /// Brings the Output and Problems editors up to date with `output` and `problems`.
    /// Called before each frame.
    pub(crate) fn sync_panel_views(&mut self, cx: &mut Context<Self>) {
        if self.output.len() < self.output_shown {
            self.output_shown = 0;
            self.output_view.update(cx, |e, cx| e.set_log_text(String::new(), cx));
        }
        if self.output.len() > self.output_shown {
            let sep = if self.output_shown > 0 { "\n" } else { "" };
            let piece = format!("{sep}{}", self.output[self.output_shown..].join("\n"));
            self.output_shown = self.output.len();
            self.output_view.update(cx, |e, cx| e.append_log(&piece, cx));
        }
        let problems = problems_text(&self.problems);
        self.problems_view.update(cx, |e, cx| e.set_log_text(problems, cx));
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
    pub(crate) fn say(&mut self, level: Level, message: impl Into<String>) {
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

    /// Runs `f` on the chapter as `live_document` would return it, without copying the
    /// project's copy. An open page editor is read in place. Use this for reads that
    /// happen often (such as the reader's contents list).
    pub fn with_live_document<R>(&self, href: &str, cx: &App, f: impl FnOnce(&Document) -> R) -> Option<R> {
        for tab in &self.tabs {
            if let TabKind::Chapter { href: open, pretty, view, .. } = tab {
                if open.as_str() == href {
                    return match view {
                        View::Pretty => Some(f(pretty.read(cx).document())),
                        // A chapter in source view is parsed, as `live_document` does.
                        View::Raw => self.live_document(href, cx).map(|doc| f(&doc)),
                    };
                }
            }
        }
        self.project.chapters.iter().find(|c| c.href == href).map(|c| f(&c.document))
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
    fn open_reader(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.editor_window = Some(window.window_handle());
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
                        // The reader draws its own title bar with its menus.
                        appears_transparent: true,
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

    /// What the reader should show for the editor's active tab. Read from the live text,
    /// so unsaved edits show. `None` for a script tab or when nothing is open.
    pub fn reader_view(&self, cx: &App) -> Option<crate::preview::Shown> {
        use crate::preview::{shows, Shown, Shows};
        let tab = self.active.and_then(|i| self.tabs.get(i))?;
        Some(match tab {
            TabKind::Chapter { href, .. } => Shown::Chapter(href.clone()),
            TabKind::File { path, raw, .. } => {
                let name = file_name(path).to_string();
                let text = raw.read(cx).text().to_string();
                let base = path.strip_prefix("OEBPS/").unwrap_or(path).to_string();
                match shows(path) {
                    Shows::Markdown => Shown::Page { name, base, text, markdown: true },
                    Shows::Html => Shown::Page { name, base, text, markdown: false },
                    Shows::Svg => Shown::Svg { name, text },
                    Shows::Image | Shows::Raw => Shown::Raw { name, text },
                }
            }
            TabKind::Image { href, .. } => Shown::Image {
                name: file_name(href).to_string(),
                href: href.clone(),
            },
            // The tab's own XML is kept in step with the book, so it is read here rather than
            // regenerated (generating it again would restamp the modified date on every frame).
            TabKind::Metadata { raw, .. } => Shown::Raw {
                name: "content.opf".into(),
                text: raw.read(cx).text().to_string(),
            },
            TabKind::Script { .. } => return None,
        })
    }

    /// Opens a chapter's tab in the editor, for the reader's contents. The tab is opened
    /// in the editor's own window, since that needs the window.
    pub fn reader_open_chapter(&mut self, href: &str, cx: &mut Context<Self>) {
        let Some(handle) = self.editor_window else {
            return;
        };
        let href = href.to_string();
        let workspace = cx.entity();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                workspace.update(cx, |ws, cx| ws.open_chapter(&href, View::Pretty, window, cx));
            });
        });
    }

    /// Whether the bottom panel is shown. The Settings page has no panel; the
    /// panel's own state is kept for when another rail item is shown.
    pub fn panel_visible(&self) -> bool {
        self.panel && !matches!(self.rail, Rail::Settings | Rail::Chat)
    }

    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        self.mark_changed();
        cx.notify();
    }

    /// Records a change to the book. A save that is running does not include it, so the
    /// book stays unsaved when that save finishes.
    pub(super) fn mark_changed(&mut self) {
        self.dirty = true;
        self.edits += 1;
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
        if self.script.is_some() && !cmd.allowed_while_scripting() {
            self.warn("A script is running. Stop it, or wait for it to finish.");
            cx.notify();
            return;
        }
        match cmd {
            Cmd::RunScript(name) => self.run_script(&name, cx),
            Cmd::StopScript => self.stop_script(cx),
            Cmd::NewScript => self.new_script(window, cx),
            Cmd::OpenScript(name) => self.open_script(&name, window, cx),
            Cmd::RenameScript(name) => self.begin_script_rename(&name, window, cx),
            Cmd::NewScriptPackage => self.new_script_package(window, cx),
            Cmd::NewScriptFile(package) => self.new_script_file(&package, window, cx),
            Cmd::RenameScriptPackage(name) => self.begin_script_package_rename(&name, window, cx),
            Cmd::ToggleScriptPackage(name) => {
                if !self.script_packages_closed.remove(&name) {
                    self.script_packages_closed.insert(name);
                }
                cx.notify();
            }
            Cmd::OpenChapter(href, view) => self.open_chapter(&href, view, window, cx),
            Cmd::SearchToggle(opt) => self.search_toggle(opt, cx),
            Cmd::SearchRefresh => self.search_refresh(cx),
            Cmd::SearchOpen(target, index) => self.search_open(&target, index, window, cx),
            Cmd::SearchReplaceOne(target, index) => self.search_replace_one(&target, index, cx),
            Cmd::SearchReplaceFile(target) => self.search_replace_file(&target, cx),
            Cmd::SearchReplaceAll => self.search_replace_all(cx),
            Cmd::SearchToggleFile(shown) => self.search_toggle_file(&shown, cx),
            Cmd::OpenFile(path) => self.open_file(&path, window, cx),
            Cmd::OpenMetadata => self.open_metadata(MetaView::Form, window, cx),
            Cmd::SetMetaView(view) => {
                if let Some(i) = self.active {
                    self.set_meta_view(i, view, window, cx);
                }
            }
            Cmd::ActivateTab(i) => self.activate(i, window, cx),
            Cmd::CloseTab(i) => self.close_tab(i, window, cx),
            Cmd::SetView(view) => {
                if let Some(i) = self.active {
                    self.set_view(i, view, window, cx);
                }
            }
            Cmd::NewChapter => self.begin_new_chapter(window, cx),
            Cmd::Rename(node) => self.begin_rename(node, window, cx),
            Cmd::RenameSelected => self.rename_selected(window, cx),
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
                    self.collapsed.insert(path.clone());
                }
                self.selected_folder = Some(path);
                cx.notify();
            }
            Cmd::NewFile => self.begin_new_file(None, window, cx),
            Cmd::NewFileIn(folder) => self.begin_new_file(Some(folder), window, cx),
            Cmd::NewFolder => self.begin_new_folder(None, window, cx),
            Cmd::NewFolderIn(folder) => self.begin_new_folder(Some(folder), window, cx),
            Cmd::RefreshExplorer => self.refresh_explorer(cx),
            Cmd::CollapseFolders => {
                self.collapsed = explorer::rows(&self.project, &HashSet::new(), &self.empty_folders)
                    .into_iter()
                    .filter_map(|row| match row.node {
                        // OEBPS stays open: it is the book's own folder, and its contents are what matters.
                        explorer::Node::Folder(path) if path != "OEBPS" => Some(path),
                        _ => None,
                    })
                    .collect();
                cx.notify();
            }
            Cmd::SetMcp(on) => self.set_mcp(on, window, cx),
            Cmd::RegenerateMcpToken => self.regenerate_mcp_token(window, cx),
            Cmd::ChatSend => self.chat_send(window, cx),
            Cmd::ChatStop => self.chat_stop(cx),
            Cmd::ChatNew => self.chat_new(cx),
            Cmd::SetChatModel(model) => self.set_chat_model(model, cx),
            Cmd::SetFormat(setting) => self.set_format(setting, cx),
            Cmd::FormatDocument => self.format_document(cx),
            Cmd::ChatOpen(id) => self.chat_open(id, cx),
            Cmd::ChatDelete(id) => self.chat_delete(id, cx),
            Cmd::Format(format) => self.format(format, window, cx),
            Cmd::ToggleSidebar => {
                self.sidebar = !self.sidebar;
                cx.notify();
            }
            Cmd::SelectRail(rail) => {
                (self.rail, self.sidebar) = next_sidebar(self.rail, self.sidebar, rail);
                if self.rail == Rail::Search {
                    // The list is rebuilt when the rail opens, so it shows the book as it is now.
                    self.search_refresh(cx);
                }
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
                if tab == PanelTab::Output {
                    self.output_view.read(cx).scroll_to_end();
                }
                self.panel_tab = tab;
                self.panel = true;
                cx.notify();
            }
            Cmd::NewEpub => self.new_epub(window, cx),
            Cmd::OpenEpub => self.open_epub(window, cx),
            Cmd::OpenRecent(path) => self.open_epub_path(path, window, cx),
            Cmd::ClearRecent => {
                self.recent.clear();
                recent::save(&self.recent);
                cx.notify();
            }
            Cmd::Save => {
                // Ctrl+S in a script tab saves that script; anywhere else it saves the book.
                if !self.save_active_script(cx) {
                    self.save(cx);
                }
            }
            Cmd::SaveAs => self.save_as(cx),
            Cmd::Validate => self.validate(cx),
            Cmd::Quit => {
                if self.guard(Pending::Quit, window, cx) {
                    cx.quit();
                }
            }
            Cmd::ShowShortcuts => self.show_shortcuts(),
            Cmd::OpenReader => self.open_reader(window, cx),
            Cmd::GoToProblem(index) => self.go_to_problem(index, window, cx),
        }
        cx.notify();
    }

    /// Saves one formatting option. Open tabs keep their layout until they are formatted again.
    fn set_format(&mut self, setting: FormatSetting, cx: &mut Context<Self>) {
        prefs::update(|p| match setting {
            FormatSetting::Indent(v) => p.fmt_indent = v,
            FormatSetting::Wrap(v) => p.fmt_wrap = v,
            FormatSetting::Inline(v) => p.fmt_inline = v,
            FormatSetting::EditorWrap(v) => p.editor_wrap = v,
            FormatSetting::EditorTagClose(v) => p.editor_tag_close = v,
        });
        cx.notify();
    }

    /// Formats the source of the active tab, when that tab is a source editor: a
    /// chapter in XHTML source view, a file tab, or the package file in source view.
    /// Reached from the right-click menu of a source editor, or Shift+Alt+F.
    fn format_document(&mut self, cx: &mut Context<Self>) {
        enum Target {
            Source(Entity<RawEditor>, Language),
            Refuse(String),
        }
        let Some(i) = self.active else {
            return;
        };
        let target = match &self.tabs[i] {
            TabKind::Chapter { raw, view: View::Raw, .. } => Target::Source(raw.clone(), Language::Xhtml),
            TabKind::Chapter { .. } => Target::Refuse("Switch to XHTML Source to format this chapter".into()),
            TabKind::File { path, raw, .. } => match spine_format::language_of(path) {
                Some(language) => Target::Source(raw.clone(), language),
                None => Target::Refuse(format!("No formatter for {}", file_name(path))),
            },
            TabKind::Metadata { raw, view: MetaView::Source, .. } => Target::Source(raw.clone(), Language::Xml),
            TabKind::Metadata { .. } => Target::Refuse("Switch to Source to format the package file".into()),
            TabKind::Image { .. } => Target::Refuse("Images are not formatted".into()),
            TabKind::Script { .. } => Target::Refuse("Scripts are not formatted".into()),
        };
        let (raw, language) = match target {
            Target::Source(raw, language) => (raw, language),
            Target::Refuse(message) => return self.warn(message),
        };
        let text = raw.read(cx).text().to_string();
        let formatted = spine_format::format(language, &text, &prefs::current().format_options());
        if formatted == text {
            self.message = Some("Already formatted".into());
        } else {
            raw.update(cx, |r, cx| r.replace_all(formatted, cx));
            self.message = Some("Formatted".into());
        }
        cx.notify();
    }

    fn format(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        // Undo and redo in a source view act on that editor's text; page views keep their own history.
        if matches!(format, Format::Undo | Format::Redo) {
            if let Some(raw) = self.active_source_editor() {
                if matches!(format, Format::Undo) {
                    raw.update(cx, |r, cx| r.undo(cx));
                } else {
                    raw.update(cx, |r, cx| r.redo(cx));
                }
                return;
            }
        }
        let Some(pretty) = self.active_pretty() else {
            return;
        };
        match format {
            Format::Mark(mark) => pretty.update(cx, |e, cx| e.toggle_mark(mark, cx)),
            Format::Kind(kind) => pretty.update(cx, |e, cx| e.set_kind(kind, cx)),
            Format::Toggle(kind) => pretty.update(cx, |e, cx| e.toggle_kind(kind, cx)),
            Format::Undo => pretty.update(cx, |e, cx| e.undo(cx)),
            Format::Redo => pretty.update(cx, |e, cx| e.redo(cx)),
            Format::Link => self.edit_link(window, cx),
            Format::Table => self.open_prompt(
                PromptKind::InsertTable,
                "3x3",
                "Insert table",
                "Rows and columns, such as 3x3 (up to 20 each)",
                window,
                cx,
            ),
            Format::TableEdit(edit) => pretty.update(cx, |e, cx| e.edit_table(edit, cx)),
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
            // Contents can point at other files in the book (images, SVG, SMIL): open those as files.
            if self.project.assets.iter().any(|a| a.href == href) {
                return self.open_file(&format!("OEBPS/{href}"), window, cx);
            }
            self.fail(format!("No such chapter: {href}"));
            return;
        };
        let doc = chapter.document.clone();
        let raw_text = to_xhtml(&doc);
        let pretty = cx.new(|cx| RichEditor::new(cx, doc));
        let raw = cx.new(|cx| {
            let mut raw = RawEditor::new(cx, raw_text);
            raw.set_syntax(Syntax::Xhtml);
            raw
        });
        let link_chapter = href.to_string();
        let subs = vec![
            cx.subscribe(&pretty, |this: &mut Workspace, _, _: &EditorChanged, cx| {
                // Images inserted in the page become project assets now, so the reader can show them.
                this.collect_assets(cx);
                this.mark_dirty(cx)
            }),
            cx.subscribe(&raw, |this: &mut Workspace, _, _: &EditorChanged, cx| {
                this.mark_dirty(cx)
            }),
            cx.subscribe_in(&pretty, window, move |this: &mut Workspace, _, event: &OpenLink, window, cx| {
                this.follow_link(&link_chapter, &event.0, window, cx)
            }),
            cx.subscribe_in(&pretty, window, |this: &mut Workspace, _, event: &LinkHover, _, cx| {
                this.link_hint = event.0.as_ref().map(|href| format!("Ctrl+click to open: {href}"));
                cx.notify();
            }),
            cx.subscribe_in(&pretty, window, |this: &mut Workspace, _, _: &LinkRequest, window, cx| {
                this.edit_link(window, cx)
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
        if path == OPF {
            return self.open_metadata(MetaView::Form, window, cx);
        }
        if let Some(href) = path.strip_prefix("OEBPS/") {
            if crate::preview::shows(href) == crate::preview::Shows::Image {
                return self.open_image(href, window, cx);
            }
            // A video or audio file is not text. Reading it would load hundreds of
            // megabytes on the UI thread just to find that out, so it is refused by size.
            if let Some(asset) = self.project.assets.iter().find(|a| a.href == href) {
                if !search::text_named(href) && asset.len() > MAX_TEXT_OPEN_BYTES {
                    let mib = asset.len() >> 20;
                    return self.warn(format!("{href} is a {mib} MiB file; it can't be opened as text"));
                }
            }
        }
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
        let syntax = Syntax::from_path(path);
        let raw = cx.new(|cx| {
            let mut raw = RawEditor::new(cx, text.clone());
            raw.set_syntax(syntax);
            raw
        });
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

    /// Opens an image of the book as a picture. A tab already open is shown again.
    fn open_image(&mut self, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| matches!(t, TabKind::Image { href: h, .. } if h == href)) {
            self.activate(i, window, cx);
            return;
        }
        let Some(image) = self.image_of(href) else {
            return self.fail(format!("{href} cannot be shown as an image"));
        };
        self.tabs.push(TabKind::Image { href: href.to_string(), image });
        let i = self.tabs.len() - 1;
        self.activate(i, window, cx);
    }

    /// The picture of an image asset, decoded by its file type. `None` if the asset is
    /// missing or is not an image GPUI can show.
    fn image_of(&self, href: &str) -> Option<std::sync::Arc<gpui::Image>> {
        let format = crate::reader::format_for(href)?;
        let asset = self.project.assets.iter().find(|a| a.href == href)?;
        Some(std::sync::Arc::new(gpui::Image::from_bytes(format, asset.bytes().ok()?.into_owned())))
    }

    /// The text of a generated file, or of a text asset, as its source editor shows it.
    fn file_text(&self, path: &str) -> Option<String> {
        if let Some(text) = package_source(&self.project, path, &prefs::current().format_options()) {
            return Some(text);
        }
        let href = path.strip_prefix("OEBPS/")?;
        let asset = self.project.assets.iter().find(|a| a.href == href)?;
        let bytes = asset.bytes().ok()?;
        std::str::from_utf8(&bytes).ok().map(str::to_string)
    }

    /// Brings an unedited file tab up to date with the project. Edited tabs keep the
    /// user's text until they are saved.
    fn refresh_file_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some((path, raw, base)) = self.file_tab_parts(i) else {
            return;
        };
        if raw.read(cx).text() != base.as_str() {
            return;
        }
        let Some(fresh) = self.file_text(&path) else {
            return;
        };
        if fresh == base {
            return;
        }
        raw.update(cx, |r, cx| r.set_text_in_place(fresh.clone(), cx));
        self.set_file_tab_base(i, fresh);
    }

    /// The path, editor and text last shown for a tab that edits a package file: a
    /// `File` tab, or the `content.opf` tab.
    fn file_tab_parts(&self, i: usize) -> Option<(String, Entity<RawEditor>, String)> {
        match self.tabs.get(i)? {
            TabKind::File { path, raw, base, .. } => Some((path.clone(), raw.clone(), base.clone())),
            TabKind::Metadata { raw, base, .. } => Some((OPF.to_string(), raw.clone(), base.clone())),
            _ => None,
        }
    }

    /// Records the text a file tab now shows as the model's text.
    fn set_file_tab_base(&mut self, i: usize, text: String) {
        if let Some(TabKind::File { base, .. } | TabKind::Metadata { base, .. }) = self.tabs.get_mut(i) {
            *base = text;
        }
    }

    /// Shows `content.opf` as the book's details (`Form`) or as XML source. There is one
    /// such tab; switching views keeps the form and the XML in step.
    fn open_metadata(&mut self, view: MetaView, window: &mut Window, cx: &mut Context<Self>) {
        let i = match self.tabs.iter().position(|t| matches!(t, TabKind::Metadata { .. })) {
            Some(i) => i,
            None => {
                // The XML is built only when the Source view is first shown (see
                // `set_meta_view` and `refresh_file_tab`). Building it here renders every
                // chapter, which made opening a large book wait for nothing visible.
                let text = String::new();
                let raw = cx.new(|cx| {
                    let mut raw = RawEditor::new(cx, text.clone());
                    raw.set_syntax(Syntax::Markup);
                    raw
                });
                let subs = vec![cx.subscribe(&raw, |this: &mut Workspace, _, _: &EditorChanged, cx| {
                    this.mark_dirty(cx)
                })];
                self.tabs.push(TabKind::Metadata {
                    raw,
                    base: text,
                    view: MetaView::Form,
                    raw_error: None,
                    _subs: subs,
                });
                self.tabs.len() - 1
            }
        };
        self.set_meta_view(i, view, window, cx);
    }

    /// Switches the `content.opf` tab between its views. Going to the form applies the
    /// XML first; if it does not parse, the tab stays on the source and says why. Going
    /// to the source shows the book's current XML.
    fn set_meta_view(&mut self, i: usize, view: MetaView, window: &mut Window, cx: &mut Context<Self>) {
        let current = match self.tabs.get(i) {
            Some(TabKind::Metadata { view, .. }) => *view,
            _ => return,
        };
        if current != view {
            let result = match view {
                MetaView::Form => self.sync_file(i, cx),
                MetaView::Source => {
                    self.refresh_file_tab(i, cx);
                    Ok(())
                }
            };
            let error = result.err();
            if let Some(TabKind::Metadata { view: shown, raw_error, .. }) = self.tabs.get_mut(i) {
                if error.is_none() {
                    *shown = view;
                }
                *raw_error = error.clone();
            }
            if let Some(err) = error {
                self.fail(err);
            }
        }
        self.activate(i, window, cx);
    }

    /// Brings the `content.opf` source up to date after the book's details change.
    fn refresh_meta_tab(&mut self, cx: &mut Context<Self>) {
        // The Form view does not show the XML, so it is rebuilt when Source is shown.
        if let Some(i) = self.tabs.iter().position(|t| matches!(t, TabKind::Metadata { view: MetaView::Source, .. })) {
            self.refresh_file_tab(i, cx);
        }
    }

    fn activate(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        self.active = Some(i);
        // Showing a file makes it the selection, not the folder above it.
        self.selected_folder = None;
        if let TabKind::Chapter { pretty, raw, view, .. } = &self.tabs[i] {
            let focus = match view {
                View::Pretty => pretty.focus_handle(cx),
                View::Raw => raw.focus_handle(cx),
            };
            window.focus(&focus);
        }
        if let TabKind::File { raw, .. } | TabKind::Script { raw, .. } | TabKind::Metadata { raw, view: MetaView::Source, .. } = &self.tabs[i] {
            let focus = raw.focus_handle(cx);
            window.focus(&focus);
        }
        if let TabKind::Metadata { view: MetaView::Form, .. } = &self.tabs[i] {
            window.focus(&self.meta_focus);
        }
        // A Form-view metadata tab shows no XML, so there is nothing to bring up to date.
        if !matches!(&self.tabs[i], TabKind::Metadata { view: MetaView::Form, .. }) {
            self.refresh_file_tab(i, cx);
        }
        cx.notify();
    }

    fn close_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() {
            return;
        }
        // A script tab saves its script when it closes.
        if let Err(err) = self.save_script_tab(i, cx) {
            self.fail(err);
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
                let xml = spine_format::format(
                Language::Xhtml,
                &to_xhtml(pretty.read(cx).document()),
                &prefs::current().format_options(),
            );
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
        if matches!(self.tabs.get(i), Some(TabKind::File { .. } | TabKind::Metadata { .. })) {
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

    /// Copies an edited file tab (a `File` tab, or the `content.opf` tab) into the project.
    /// An unedited tab changes nothing, so a stale tab cannot undo a change made elsewhere.
    fn sync_file(&mut self, i: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let Some((path, raw, base)) = self.file_tab_parts(i) else {
            return Ok(());
        };
        let text = raw.read(cx).text().to_string();
        if text == base {
            return Ok(());
        }
        if package_file(&self.project, &path).is_some() {
            apply_package_file(&mut self.project, &path, &text).map_err(|e| format!("{path}: {e}"))?;
        } else if let Some(href) = path.strip_prefix("OEBPS/") {
            if let Some(asset) = self.project.assets.iter_mut().find(|a| a.href == href) {
                asset.set_bytes(text.clone().into_bytes());
            }
        }
        // Show the text as it now is: generated files are written again from the model.
        let fresh = self.file_text(&path).unwrap_or(text);
        raw.update(cx, |r, cx| r.set_text_in_place(fresh.clone(), cx));
        self.set_file_tab_base(i, fresh);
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
                Some(existing) if existing.bytes().ok().as_deref() == Some(data.as_slice()) => {}
                Some(_) => self.fail(format!("An image named {href} already exists")),
                None => {
                    let mut asset = Asset::new(href, data);
                    // A large pasted image goes to a file rather than staying in memory.
                    let _ = asset.spill(&spill_dir());
                    self.project.assets.push(asset);
                    self.mark_changed();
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

    // -- naming in the explorer tree -------------------------------------------

    /// Puts a text box in the explorer and focuses it. `reveal` is the folder to open
    /// so the box shows. `select_end` selects that many bytes of `initial`, so typing
    /// replaces only the stem of a file name.
    fn begin_inline(
        &mut self,
        kind: InlineKind,
        initial: &str,
        select_end: Option<usize>,
        reveal: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A box already open keeps what was typed in it.
        if self.inline.is_some() {
            self.blur_inline(window, cx);
        }
        // A script rename stays in the Scripts sidebar; every other box shows in the Files tree.
        if !matches!(kind, InlineKind::RenameScript(_) | InlineKind::RenameScriptPackage(_)) {
            (self.rail, self.sidebar) = (Rail::Files, true);
            self.reveal_folder(reveal);
        }
        let input = cx.new(|cx| TextInput::new_compact(cx, "Name"));
        input.update(cx, |i, cx| {
            i.set_text(initial, cx);
            if let Some(end) = select_end {
                i.select_prefix(end, cx);
            }
        });
        let focus = input.focus_handle(cx);
        window.focus(&focus);
        // Leaving the box ends the edit: a name is kept, an empty one is dropped.
        let blur = cx.on_focus_out(&focus, window, |this, _, window, cx| this.blur_inline(window, cx));
        self.inline = Some(InlineEdit {
            kind,
            input,
            _blur: blur,
        });
        cx.notify();
    }

    /// Opens `folder` and every folder above it in the explorer.
    fn reveal_folder(&mut self, folder: &str) {
        let parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
        for end in 1..=parts.len() {
            self.collapsed.remove(&parts[..end].join("/"));
        }
    }

    /// New file: a blank row in `folder` (which becomes the selection when given), or in
    /// the selected folder, or in `OEBPS/text` when no folder inside `OEBPS` is selected.
    fn begin_new_file(&mut self, folder: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(folder) = folder {
            self.selected_folder = Some(folder);
        }
        let folder = self.target_folder().unwrap_or_else(|| "OEBPS/text".to_string());
        self.begin_inline(InlineKind::NewFile { folder: folder.clone() }, "", None, &folder, window, cx);
    }

    /// New chapter: a row in `OEBPS/text` with the next free chapter name, stem selected.
    fn begin_new_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.next_chapter_name();
        let stem = name.trim_end_matches(".xhtml").len();
        let folder = "OEBPS/text".to_string();
        self.begin_inline(
            InlineKind::NewFile { folder: folder.clone() },
            &name,
            Some(stem),
            &folder,
            window,
            cx,
        );
    }

    /// New folder: a blank row in `parent` (which becomes the selection when given), or in
    /// the selected folder, or in `OEBPS`.
    fn begin_new_folder(&mut self, parent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = parent {
            self.selected_folder = Some(parent);
        }
        let parent = self.target_folder().unwrap_or_else(|| "OEBPS".to_string());
        self.begin_inline(InlineKind::NewFolder { parent: parent.clone() }, "", None, &parent, window, cx);
    }

    /// Rename in place: the row's label becomes the text box. A file's extension is not
    /// selected, so typing replaces only the name.
    fn begin_rename(&mut self, node: Node, window: &mut Window, cx: &mut Context<Self>) {
        let (name, select_end) = match &node {
            Node::Folder(zip) if zip == "OEBPS" => return self.warn("The OEBPS folder cannot be renamed"),
            Node::Folder(zip) => (file_name(zip).to_string(), None),
            Node::Chapter(href) | Node::Asset(href) => {
                let name = file_name(href).to_string();
                let stem = name.rfind('.').filter(|&i| i > 0).unwrap_or(name.len());
                (name, Some(stem))
            }
            Node::Generated(path) => return self.warn(format!("{} cannot be renamed", file_name(path))),
        };
        let reveal = parent_zip(&node);
        self.begin_inline(InlineKind::Rename(node), &name, select_end, &reveal, window, cx);
    }

    /// F2: renames the selected folder, or else the file in the active tab.
    fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // With the Scripts sidebar showing, F2 renames the script of the active tab.
        if self.rail == Rail::Scripts {
            return match self.active.and_then(|i| self.tabs.get(i)) {
                Some(TabKind::Script { path, .. }) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.begin_script_rename(&name, window, cx)
                }
                _ => self.warn("Open a script to rename it"),
            };
        }
        let node = if let Some(folder) = &self.selected_folder {
            Some(Node::Folder(folder.clone()))
        } else {
            match self.active.and_then(|i| self.tabs.get(i)) {
                Some(TabKind::Chapter { href, .. }) => Some(Node::Chapter(href.clone())),
                Some(TabKind::Image { href, .. }) => Some(Node::Asset(href.clone())),
                Some(TabKind::File { path, .. }) if package_file(&self.project, path).is_some() => {
                    Some(Node::Generated(path.clone()))
                }
                Some(TabKind::File { path, .. }) => {
                    Some(Node::Asset(path.strip_prefix("OEBPS/").unwrap_or(path).to_string()))
                }
                _ => None,
            }
        };
        match node {
            Some(node) => self.begin_rename(node, window, cx),
            None => self.warn("Select a file or folder to rename"),
        }
    }

    /// Enter in the box: names the new file or folder, or applies the rename. An empty
    /// name cancels. A name that fails keeps the box open so it can be fixed.
    pub fn commit_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.inline.take() else {
            return;
        };
        let name = edit.input.read(cx).text().trim().to_string();
        if !name.is_empty() {
            match self.apply_inline(&edit.kind, &name, window, cx) {
                // The box was the focus; hand it back to the open tab so shortcuts keep working.
                Ok(()) => self.focus_active_tab(window, cx),
                Err(err) => {
                    self.inline = Some(edit);
                    self.fail(err);
                }
            }
        }
        cx.notify();
    }

    /// Escape: drops the box and changes nothing. The keyboard goes back to the open tab.
    pub fn cancel_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inline = None;
        self.focus_active_tab(window, cx);
        cx.notify();
    }

    /// Gives the keyboard to the active tab's editor, if there is one.
    fn focus_active_tab(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active.and_then(|i| self.tabs.get(i)) else {
            return;
        };
        let focus = match tab {
            TabKind::Chapter { pretty, raw, view, .. } => match view {
                View::Pretty => pretty.focus_handle(cx),
                View::Raw => raw.focus_handle(cx),
            },
            TabKind::File { raw, .. }
            | TabKind::Script { raw, .. }
            | TabKind::Metadata { raw, view: MetaView::Source, .. } => raw.focus_handle(cx),
            TabKind::Metadata { .. } => self.meta_focus.clone(),
            TabKind::Image { .. } => return,
        };
        window.focus(&focus);
    }

    /// The box lost focus, or the mouse went elsewhere: a name is applied and an empty
    /// one is dropped. A name that fails is reported and the box closes.
    pub fn blur_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.inline.take() else {
            return;
        };
        let name = edit.input.read(cx).text().trim().to_string();
        if !name.is_empty() {
            if let Err(err) = self.apply_inline(&edit.kind, &name, window, cx) {
                self.fail(err);
            }
        }
        cx.notify();
    }

    fn apply_inline(
        &mut self,
        kind: &InlineKind,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match kind {
            InlineKind::NewFile { folder } => self.create_file(folder, name, window, cx),
            InlineKind::NewFolder { parent } => self.create_folder(parent, name, cx),
            InlineKind::Rename(node) => self.rename_node(node.clone(), name, cx),
            InlineKind::RenameScript(old) => self.rename_script(old, name, cx),
            InlineKind::RenameScriptPackage(old) => self.rename_script_package(old, name, cx),
        }
    }

    /// The selected folder, if it is `OEBPS` or inside it: the place new files go.
    fn target_folder(&self) -> Option<String> {
        let selected = self.selected_folder.as_ref()?;
        (selected == "OEBPS" || selected.starts_with("OEBPS/")).then(|| selected.clone())
    }

    /// Creates a file from its template in `folder` (a zip path inside `OEBPS`). The name
    /// may include sub-folders. Chapters open in the editor; text files open as source;
    /// other files just appear in the explorer. An existing name is refused, not reused.
    fn create_file(
        &mut self,
        folder: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let name = name.trim().trim_matches('/');
        if name.is_empty() {
            return Err("The name is empty".into());
        }
        let prefix = folder.strip_prefix("OEBPS").unwrap_or("").trim_matches('/');
        let template = templates::template_for(&join(prefix, name));
        check_href(&template.name)?;
        let href = template.name.clone();
        if self.project.chapters.iter().any(|c| c.href == href) || self.project.assets.iter().any(|a| a.href == href) {
            return Err(format!("{href} already exists"));
        }
        spine_script::apply(&mut self.project, Request::Create(href.clone(), template.text))?;
        // Show the new file: open the folders above it.
        self.reveal_folder(&format!("OEBPS/{}", folder_of(&href)));
        let zip = format!("OEBPS/{href}");
        self.log(format!("Added {href}"));
        self.mark_changed();
        match template.kind {
            templates::Kind::Chapter => self.open_chapter(&href, View::Pretty, window, cx),
            templates::Kind::Asset if explorer::icon_for(&href).is_text() => self.open_file(&zip, window, cx),
            templates::Kind::Asset => cx.notify(),
        }
        Ok(())
    }

    /// Makes an empty folder inside `parent` (a zip path inside `OEBPS`) and selects it,
    /// so New file goes straight into it.
    fn create_folder(&mut self, parent: &str, name: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let name = name.trim().trim_matches('/');
        if name.is_empty() {
            return Err("The name is empty".into());
        }
        let prefix = parent.strip_prefix("OEBPS").unwrap_or("").trim_matches('/');
        let rel = join(prefix, name);
        check_href(&rel)?;
        let zip = format!("OEBPS/{rel}");
        let under = format!("{rel}/");
        let exists = self.empty_folders.contains(&zip)
            || self.project.chapters.iter().any(|c| c.href == rel || c.href.starts_with(&under))
            || self.project.assets.iter().any(|a| a.href == rel || a.href.starts_with(&under));
        if exists {
            return Err(format!("{rel} already exists"));
        }
        self.reveal_folder(&zip);
        self.empty_folders.insert(zip.clone());
        self.selected_folder = Some(zip);
        self.log(format!("Created folder {rel}. Empty folders are not saved until they contain a file."));
        cx.notify();
        Ok(())
    }

    /// Renames a chapter, asset or folder, and every reference to it. Names are checked
    /// before anything changes, so a refused name leaves the book as it was.
    fn rename_node(&mut self, node: Node, name: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.sync_all(cx)?;
        let moves = rename::plan_moves(&self.project, &node, name)?;
        let name = name.trim();
        let (old, new) = match &node {
            Node::Folder(zip) => {
                let rel = zip.strip_prefix("OEBPS/").unwrap_or(zip);
                let new_rel = join(folder_of(rel), name);
                let new_zip = format!("OEBPS/{new_rel}");
                if &new_zip == zip {
                    return Ok(());
                }
                let under = format!("{new_rel}/");
                let taken = self.empty_folders.contains(&new_zip)
                    || self.project.chapters.iter().any(|c| c.href.starts_with(&under))
                    || self.project.assets.iter().any(|a| a.href.starts_with(&under));
                if taken {
                    return Err(format!("{new_rel} already exists"));
                }
                (zip.clone(), new_zip)
            }
            _ => match moves.first() {
                Some((from, to)) => (from.clone(), to.clone()),
                None => return Ok(()),
            },
        };
        let changed = if moves.is_empty() {
            Vec::new()
        } else {
            rename::apply_moves(&mut self.project, &moves)?
        };
        for (from, to) in &moves {
            self.rename_tabs_for(from, to);
        }
        for href in &changed {
            self.refresh_tabs_for(href, cx);
        }
        if matches!(node, Node::Folder(_)) {
            self.remap_folder_state(&old, &new);
        }
        // An empty folder is not part of the book until it holds a file, so renaming it changes nothing saved.
        if !moves.is_empty() {
            self.mark_changed();
        }
        self.log(format!("Renamed {} to {}", shown_path(&old), shown_path(&new)));
        cx.notify();
        Ok(())
    }

    /// Points the folder state (open folders, the selection and empty folders) at a
    /// folder that was renamed from `old` to `new` (zip paths).
    fn remap_folder_state(&mut self, old: &str, new: &str) {
        let renamed = |path: &str| -> Option<String> {
            if path == old {
                Some(new.to_string())
            } else {
                path.strip_prefix(&format!("{old}/")).map(|rest| format!("{new}/{rest}"))
            }
        };
        self.collapsed = self
            .collapsed
            .iter()
            .map(|p| renamed(p).unwrap_or_else(|| p.clone()))
            .collect();
        self.empty_folders = self
            .empty_folders
            .iter()
            .map(|p| renamed(p).unwrap_or_else(|| p.clone()))
            .collect();
        if let Some(selected) = self.selected_folder.as_deref().and_then(renamed) {
            self.selected_folder = Some(selected);
        }
    }

    /// Brings the explorer and the open tabs up to date with the book.
    fn refresh_explorer(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.sync_all(cx) {
            return self.fail(err);
        }
        for i in 0..self.tabs.len() {
            self.refresh_file_tab(i, cx);
        }
        self.say(Level::Success, "Explorer refreshed");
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
        self.mark_changed();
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
        self.mark_changed();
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
        self.mark_changed();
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
        let mut asset = Asset::new(href.clone(), data);
        // A large image goes to a file rather than staying in memory.
        let _ = asset.spill(&spill_dir());
        self.project.assets.push(asset);
        self.log(format!("Imported {href}"));
        self.mark_changed();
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
            PromptKind::EditField(field) => {
                field.set(&mut self.project.metadata, &text);
                self.mark_changed();
                self.refresh_meta_tab(cx);
                // The dialog took the keyboard; give it back so the shortcuts work again.
                self.focus_active_tab(window, cx);
            }
            PromptKind::SetLink => {
                let href = (!text.is_empty()).then_some(text);
                if let Some(pretty) = self.active_pretty() {
                    pretty.update(cx, |e, cx| e.set_link(href, cx));
                }
                self.focus_active_tab(window, cx);
            }
            PromptKind::InsertTable => match parse_table_size(&text) {
                Some((rows, cols)) => {
                    if let Some(pretty) = self.active_pretty() {
                        pretty.update(cx, |e, cx| e.insert_table(rows, cols, cx));
                    }
                    self.focus_active_tab(window, cx);
                }
                None => self.fail("Enter a size such as 3x3, up to 20 by 20"),
            },
        }
        cx.notify();
    }

    /// Opens the link dialog for the link at the caret, or for the selection.
    fn edit_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pretty) = self.active_pretty() else {
            return;
        };
        let initial = pretty.read(cx).link_target().unwrap_or_default();
        self.open_prompt(
            PromptKind::SetLink,
            &initial,
            "Link",
            "Address: https://..., mailto:..., or another chapter. Leave empty to remove the link.",
            window,
            cx,
        );
    }

    /// Follows a link clicked in `chapter`. Web and mail addresses open outside the app,
    /// `#id` jumps within the chapter, and other addresses open the chapter they name.
    fn follow_link(&mut self, chapter: &str, href: &str, window: &mut Window, cx: &mut Context<Self>) {
        if ["http:", "https:", "mailto:"].iter().any(|scheme| href.starts_with(scheme)) {
            cx.open_url(href);
            return;
        }
        if let Some(id) = href.strip_prefix('#') {
            self.jump_to_id(chapter, id, window, cx);
            return;
        }
        let (path, fragment) = match href.split_once('#') {
            Some((path, fragment)) => (path, Some(fragment)),
            None => (href, None),
        };
        let target = crate::reader::resolve_href(chapter, path)
            .filter(|t| self.project.chapters.iter().any(|c| &c.href == t));
        let Some(target) = target else {
            self.fail(format!("No chapter for link: {href}"));
            return;
        };
        self.open_chapter(&target, View::Pretty, window, cx);
        if let Some(id) = fragment {
            self.jump_to_id(&target, id, window, cx);
        }
    }

    /// Moves the caret of the open page for `chapter` to the element with `id`.
    fn jump_to_id(&mut self, chapter: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pretty = self.tabs.iter().find_map(|t| match t {
            TabKind::Chapter { href, pretty, .. } if href == chapter => Some(pretty.clone()),
            _ => None,
        });
        let Some(pretty) = pretty else {
            self.fail(format!("No chapter for link: {chapter}"));
            return;
        };
        match spine_doc::position_of_id(pretty.read(cx).document(), id) {
            Some(pos) => {
                pretty.update(cx, |e, cx| e.go_to(pos, cx));
                self.focus_active_tab(window, cx);
            }
            None => self.fail(format!("No place with id \"{id}\" in this chapter")),
        }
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
        if self.script.is_some() {
            return self.warn("Wait for the script to finish before saving");
        }
        match self.file.clone() {
            Some(path) => self.write_to(path, cx),
            None => self.save_as(cx),
        }
    }

    /// Saves to a file the user picks. The open file is not changed unless the
    /// save succeeds, and the dialog asks before replacing an existing file.
    fn save_as(&mut self, cx: &mut Context<Self>) {
        if self.script.is_some() {
            return self.warn("Wait for the script to finish before saving");
        }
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
        let started = Instant::now();
        self.write_to_inner(path, cx);
        crate::trace::mark(&format!("save: UI thread busy {} ms", started.elapsed().as_millis()));
    }

    fn write_to_inner(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.problems.clear();
        if self.saving {
            return self.warn("Already saving. Wait for it to finish");
        }
        if let Err(err) = self.sync_all(cx) {
            return self.fail(format!("Not saved: {err}"));
        }
        // Keeps the book's identifier the same across saves.
        spine_epub::ensure_identifier(&mut self.project);
        // The zip is written from a copy on a background thread, so a large book does not
        // freeze the window. The file at `path` is replaced only when the copy is complete.
        let snapshot = self.project.clone();
        let edits_at_start = self.edits;
        self.saving = true;
        self.message = Some("Saving...".into());
        let target = path.clone();
        self.save_task = Some(cx.spawn(async move |this, cx| {
            let written = cx
                .background_executor()
                .spawn(async move {
                    spine_epub::export_to_temp(&snapshot, &target).map_err(|err| format!("Save failed: {err}"))
                })
                .await;
            let _ = this.update(cx, move |ws, cx| ws.finish_save(path, edits_at_start, written, cx));
        }));
    }

    /// Completes a save started by `write_to`: moves the written copy into place and makes
    /// the file the open one. The book stays unsaved if it changed while the copy was written.
    fn finish_save(
        &mut self,
        path: PathBuf,
        edits_at_start: u64,
        written: Result<PathBuf, String>,
        cx: &mut Context<Self>,
    ) {
        self.saving = false;
        self.message = None;
        crate::trace::mark("save: copy written");
        let tmp = match written {
            Ok(tmp) => tmp,
            Err(err) => return self.fail(err),
        };
        if let Err(err) = spine_epub::commit_export(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return self.fail(format!("Save failed: {err}"));
        }
        // Must follow the rename: it reads the file that was just written.
        if let Err(err) = self.project.saved_to(&path) {
            return self.fail(format!("Save failed: {err}"));
        }
        self.log(format!("Saved {}", path.display()));
        self.remember(&path);
        self.file = Some(path);
        if self.edits == edits_at_start {
            self.dirty = false;
        }
        self.say(Level::Success, "Saved");
        cx.notify();
    }

    /// Writes the book to `path` and makes that file the open one. On failure the
    /// book is unchanged and the reason is returned.
    pub(super) fn write_book(&mut self, path: PathBuf, cx: &mut Context<Self>) -> Result<(), String> {
        self.sync_all(cx).map_err(|err| format!("Not saved: {err}"))?;
        // Keeps the book's identifier the same across saves.
        spine_epub::ensure_identifier(&mut self.project);
        spine_epub::export_epub(&self.project, &path).map_err(|err| format!("Save failed: {err}"))?;
        self.project
            .saved_to(&path)
            .map_err(|err| format!("Save failed: {err}"))?;
        self.log(format!("Saved {}", path.display()));
        self.remember(&path);
        self.file = Some(path);
        self.dirty = false;
        Ok(())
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
    /// by "Open with" (command-line argument or macOS open event). The file is
    /// read and parsed on a background thread so the window keeps responding.
    pub fn open_epub_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.guard(Pending::OpenPath(path.clone()), window, cx) {
            return;
        }
        self.log(format!("Opening {}", path.display()));
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.message = Some(format!("Opening {name}...").into());
        // Assigning a new task drops (cancels) any load that is still running.
        let job = path.clone();
        self.loading = Some(cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            let result = cx
                .background_executor()
                .spawn(async move {
                    spine_epub::import_epub(&job)
                        .map(|done| (done, started.elapsed()))
                        .map_err(|err| err.to_string())
                })
                .await;
            let _ = this.update_in(cx, move |ws, window, cx| {
                ws.finish_open(path, result, window, cx);
            });
        }));
    }

    /// Installs a book read by `open_epub_path`. If the open book has unsaved edits
    /// made while it was loading, the usual confirmation is asked first.
    fn finish_open(
        &mut self,
        path: PathBuf,
        result: Result<((spine_epub::Project, spine_epub::ImportReport), std::time::Duration), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.guard(Pending::OpenPath(path.clone()), window, cx) {
            return;
        }
        self.problems.clear();
        match result {
            Ok(((project, report), took)) => {
                self.log(format!("Read in {} ms", took.as_millis()));
                crate::trace::mark("read done");
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.remember(&path);
                self.load_book(project, Some(path));
                crate::trace::mark("book installed");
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
                // A newly opened book starts on its package file, shown as the book's details.
                self.open_metadata(MetaView::Form, window, cx);
                crate::trace::mark("metadata tab open");
            }
            Err(err) => {
                // A file that is gone is dropped from the list, so it stops being offered.
                if !path.exists() {
                    self.forget(&path);
                }
                self.fail(format!("Could not open: {err}"));
            }
        }
    }

    /// Moves `path` to the top of File > Open Recent and saves the list.
    fn remember(&mut self, path: &Path) {
        recent::push(&mut self.recent, path);
        recent::save(&self.recent);
    }

    /// Drops `path` from File > Open Recent and saves the list.
    fn forget(&mut self, path: &Path) {
        recent::remove(&mut self.recent, path);
        recent::save(&self.recent);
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
    pub(crate) fn go_to_problem(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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
        // Runs every frame (the status bar), so it reads the documents in place
        // rather than cloning each chapter.
        let mut chars = 0;
        for chapter in &self.project.chapters {
            let open = self.tabs.iter().find_map(|t| match t {
                TabKind::Chapter { href, pretty, view: View::Pretty, .. } if *href == chapter.href => {
                    Some(pretty.read(cx).document())
                }
                _ => None,
            });
            chars += spine_doc::total_len(open.unwrap_or(&chapter.document));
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

/// The Problems panel's text: one line per problem, so line N is problem N. Line breaks
/// in a message become spaces.
pub fn problems_text(problems: &[Problem]) -> String {
    problems
        .iter()
        .map(|p| {
            let kind = if p.error { "error:" } else { "warning:" };
            format!("{kind} {}", p.message.replace(['\r', '\n'], " "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    #[test]
    fn problems_text_has_one_line_per_problem() {
        let problems = vec![
            Problem { error: true, message: "bad\nthing".into(), target: None, line: None },
            Problem { error: false, message: "odd".into(), target: None, line: None },
        ];
        assert_eq!(problems_text(&problems), "error: bad thing\nwarning: odd");
        assert_eq!(problems_text(&[]), "");
    }
}

/// Reads a table size such as "3x3" as rows and columns. Each must be from 1 to `MAX_TABLE`.
fn parse_table_size(text: &str) -> Option<(usize, usize)> {
    let lower = text.trim().to_ascii_lowercase();
    let (rows, cols) = lower.split_once('x')?;
    let rows: usize = rows.trim().parse().ok()?;
    let cols: usize = cols.trim().parse().ok()?;
    let fits = |n: usize| (1..=spine_doc::MAX_TABLE).contains(&n);
    (fits(rows) && fits(cols)).then_some((rows, cols))
}

#[cfg(test)]
mod table_size_tests {
    use super::parse_table_size;

    #[test]
    fn sizes_are_rows_then_columns_within_limits() {
        assert_eq!(parse_table_size("3x3"), Some((3, 3)));
        assert_eq!(parse_table_size(" 2 X 5 "), Some((2, 5)));
        assert_eq!(parse_table_size("20x1"), Some((20, 1)));
        assert_eq!(parse_table_size("0x3"), None);
        assert_eq!(parse_table_size("21x2"), None);
        assert_eq!(parse_table_size("3"), None);
        assert_eq!(parse_table_size("axb"), None);
    }
}

#[cfg(test)]
mod package_source_tests {
    use super::*;
    use spine_epub::{apply_package_file, package_file, TocEntry};

    /// The starter book, with a section that groups its first chapter.
    fn book_with_section() -> Project {
        let mut p = new_book_project();
        let first = p.chapters[0].href.clone();
        p.toc = vec![TocEntry {
            label: "Part One".into(),
            href: String::new(),
            children: vec![TocEntry { label: "Start".into(), href: first, children: vec![] }],
        }];
        p
    }

    #[test]
    fn nav_is_shown_formatted_and_reads_back_to_the_same_contents() {
        let p = book_with_section();
        let generated = package_file(&p, "OEBPS/nav.xhtml").unwrap();
        let shown = package_source(&p, "OEBPS/nav.xhtml", &spine_format::Options::default()).unwrap();
        assert_ne!(shown, generated);
        assert!(shown.lines().any(|line| line.starts_with("  ")));

        let mut back = new_book_project();
        apply_package_file(&mut back, "OEBPS/nav.xhtml", &shown).unwrap();
        assert_eq!(back.toc, p.toc);
    }

    #[test]
    fn opf_and_ncx_are_shown_formatted_and_apply_back() {
        let p = book_with_section();
        for path in ["OEBPS/content.opf", "OEBPS/toc.ncx"] {
            let generated = package_file(&p, path).unwrap();
            let shown = package_source(&p, path, &spine_format::Options::default()).unwrap();
            assert_ne!(shown, generated, "{path} is not formatted");
            let mut back = new_book_project();
            apply_package_file(&mut back, path, &shown).unwrap();
            assert_eq!(back.metadata.title, p.metadata.title, "{path}");
        }
    }

    #[test]
    fn bare_items_survive_a_formatted_round_trip() {
        let mut p = new_book_project();
        let first = p.chapters[0].href.clone();
        let nav = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li>Part Two<ol><li><a href="{first}">Start</a></li></ol></li><li></li></ol></nav>
</body></html>"#
        );
        apply_package_file(&mut p, "OEBPS/nav.xhtml", &nav).unwrap();
        let shown = package_source(&p, "OEBPS/nav.xhtml", &spine_format::Options::default()).unwrap();
        let mut back = new_book_project();
        apply_package_file(&mut back, "OEBPS/nav.xhtml", &shown).unwrap();
        assert_eq!(back.toc, p.toc);
        assert_eq!(p.toc.len(), 2);
    }

    #[test]
    fn only_package_files_have_a_formatted_source() {
        let p = book_with_section();
        assert!(package_source(&p, "OEBPS/text/nothing.xhtml", &spine_format::Options::default()).is_none());
    }
}

const SHORTCUTS: &[&str] = &[
    "F2  Rename the selected file or folder",
    "Ctrl+N  New EPUB",
    "Ctrl+O  Open EPUB",
    "Ctrl+S  Save",
    "Ctrl+Shift+S  Save As",
    "F7  Validate with epubcheck",
    "Ctrl+Z / Ctrl+Y  Undo / redo",
    "Ctrl+B / Ctrl+I / Ctrl+U  Bold / italic / underline",
    "Ctrl+K  Add, edit or remove a link",
    "Tab / Shift+Tab  Next / previous table cell",
    "Source view: Tab / Shift+Tab  Indent / unindent the selected lines",
    "Source view: Shift+Alt+Up / Down  Copy the lines; Alt+Up / Down  Move them",
    "Source view: Ctrl+Shift+K  Delete the lines; Ctrl+/  Comment or uncomment; Alt+Z  Wrap long lines",
    "Source view: Ctrl+Left / Right  Move by word; double click a word, triple click a line",
    "Shift+Alt+F  Format the open source (XHTML, CSS, Markdown, YAML and others)",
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
        // Format Document lives on the source editor's right-click menu, not the Edit menu.
        assert!(!menu_items_for(1).iter().any(|(_, c)| *c == Cmd::FormatDocument));
        assert!(menu_items_for(1).iter().any(|(_, c)| *c == Cmd::Format(Format::Undo)));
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
        for cmd in [
            Cmd::NewEpub,
            Cmd::OpenEpub,
            Cmd::OpenRecent(PathBuf::new()),
            Cmd::ClearRecent,
            Cmd::Quit,
            Cmd::ShowShortcuts,
            Cmd::TogglePanel,
        ] {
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
