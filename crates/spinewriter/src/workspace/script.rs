//! Scripts: running them against the open book, showing their changes as they
//! happen, editing script files, and the Scripts panel that shows them.
//!
//! A script runs on its own thread (see `spine_script::spawn`). Each book call
//! comes back here, is applied to the project on the window's thread, and is
//! answered, so the explorer and the open tabs follow the script while it runs.
//! The book is left dirty; saving it is up to the user.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

use gpui::{
    div, prelude::*, px, rgb, AnyElement, ClickEvent, Context, KeyDownEvent, MouseButton, MouseDownEvent, SharedString,
    Task, Window,
};
use serde_json::json;
use spine_doc::to_xhtml;
use spine_script::{Change, Event, Reply, Request, ScriptError};

use super::{Cmd, InlineKind, PanelTab, Rail, TabKind, Workspace};
use crate::editor::raw::RawEditor;
use crate::scripts;
use crate::toast::Level;
use crate::ui::{self, theme};

/// The script running against the book. Dropping it abandons the run: the script
/// stops at its next call, because nothing answers it any more.
pub struct ScriptRun {
    pub name: String,
    pub cancel: Arc<AtomicBool>,
    /// Gets the run's summary when it ends, for a caller that waits (the MCP server).
    pub waiter: Option<mpsc::Sender<Result<String, String>>>,
    /// Where this run's lines start in the Output panel.
    pub output_start: usize,
    _task: Task<()>,
}

/// Where a script run's source comes from.
pub(super) enum Origin {
    /// A file in the scripts folder, by name.
    File(String),
    /// Source given directly, not saved anywhere.
    Inline(String),
}

/// The tab title and the href a file tab uses for a book file: `OEBPS/` plus the href.
fn file_path_of(href: &str) -> String {
    format!("OEBPS/{href}")
}

/// A finished run for a caller that waited: how it ended, the error if any, and the lines it printed.
fn run_summary(name: &str, result: &Result<(), ScriptError>, output: &[String]) -> String {
    let (status, error) = match result {
        Ok(()) => ("finished", serde_json::Value::Null),
        Err(err) if err.message == "Stopped" => ("stopped", serde_json::Value::Null),
        Err(err) => ("error", json!({ "message": err.message, "line": err.line })),
    };
    json!({ "script": name, "status": status, "error": error, "output": output }).to_string()
}

impl Workspace {
    /// Whether a script is running.
    pub fn script_running(&self) -> bool {
        self.script.is_some()
    }

    /// Runs `name` from the scripts folder against the open book.
    pub(super) fn run_script(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.script.is_some() {
            return self.warn("A script is already running");
        }
        if let Err(err) = self.start_run(Origin::File(name.to_string()), None, cx) {
            self.fail(err);
        }
    }

    /// Starts a run. Script tabs and the editors are saved into the book first, so the
    /// script starts from what the user sees. `reply`, when given, gets the run's
    /// summary when the script ends.
    pub(super) fn start_run(
        &mut self,
        origin: Origin,
        reply: Option<mpsc::Sender<Result<String, String>>>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.script.is_some() {
            return Err("A script is already running".into());
        }
        self.save_script_tabs(cx)?;
        self.sync_all(cx)?;
        let (name, source) = match origin {
            Origin::File(name) => {
                let dir = scripts::dir().ok_or("There is no settings folder to find scripts in")?;
                let path = dir.join(&name);
                let source = std::fs::read_to_string(&path)
                    .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
                (name, source)
            }
            Origin::Inline(source) => ("inline script".to_string(), source),
        };
        self.panel = true;
        self.panel_tab = PanelTab::Output;
        self.output_scroll.scroll_to_bottom();
        let output_start = self.output.len();
        self.log(format!("Running {name}"));

        let cancel = Arc::new(AtomicBool::new(false));
        let events = spine_script::spawn(source, cancel.clone());
        let run_name = name.clone();
        let task = cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                match event {
                    Event::Call(request, reply) => {
                        // If the window is gone, `reply` is dropped and the script ends with an error.
                        if this.update(cx, |ws, cx| ws.script_call(request, reply, cx)).is_err() {
                            break;
                        }
                    }
                    Event::Finished(result) => {
                        let _ = this.update(cx, |ws, cx| ws.script_finished(&run_name, result, cx));
                        break;
                    }
                }
            }
        });
        self.script = Some(ScriptRun {
            name: name.clone(),
            cancel,
            waiter: reply,
            output_start,
            _task: task,
        });
        self.message = Some(format!("Running {name}").into());
        cx.notify();
        Ok(())
    }

    /// Asks the running script to stop. It stops at its next step.
    pub(super) fn stop_script(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &self.script {
            run.cancel.store(true, Ordering::Relaxed);
            self.message = Some(format!("Stopping {}", run.name).into());
        }
        cx.notify();
    }

    /// Drops the running script, if any, without waiting for it.
    pub(super) fn abandon_script(&mut self) {
        if let Some(run) = self.script.take() {
            run.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Handles one call from the running script: applies it to the book and sends the
    /// answer back to the script.
    fn script_call(
        &mut self,
        request: Request,
        reply: async_channel::Sender<Result<Reply, String>>,
        cx: &mut Context<Self>,
    ) {
        let answer = self.apply_request(request, cx);
        // If the script is gone, the answer has nowhere to go and is dropped.
        let _ = reply.try_send(answer);
    }

    /// Applies one book request, shows what changed in the open tabs, and returns the
    /// reply. Scripts and the MCP server both change the book this way.
    pub(super) fn apply_request(&mut self, request: Request, cx: &mut Context<Self>) -> Result<Reply, String> {
        let (value, changes) = spine_script::apply(&mut self.project, request)?;
        // Only real changes make the book dirty: a search that finds nothing does not.
        if changes.iter().any(|c| !matches!(c, Change::Log(_))) {
            self.mark_changed();
        }
        for change in changes {
            self.show_change(change, cx);
        }
        cx.notify();
        Ok(value)
    }

    /// Brings the open tabs in line with one change the script made.
    fn show_change(&mut self, change: Change, cx: &mut Context<Self>) {
        match change {
            Change::Log(line) => self.log(line),
            Change::Changed(href) => self.refresh_tabs_for(&href, cx),
            Change::Removed(href) => self.remove_tabs_for(&href),
            Change::Renamed { from, to } => self.rename_tabs_for(&from, &to),
            // The explorer and the metadata view read the book when they draw, so they follow by themselves.
            Change::Reordered => {}
            // The form reads the book as it draws; an open source view of content.opf follows here.
            Change::Meta => self.refresh_meta_tab(cx),
        }
    }

    /// Shows a changed chapter or asset in its open tabs. A chapter's editors are
    /// refreshed without counting as an edit; undo history for that tab is reset.
    pub(super) fn refresh_tabs_for(&mut self, href: &str, cx: &mut Context<Self>) {
        if let Some(fresh) = self.image_of(href) {
            for tab in &mut self.tabs {
                if let TabKind::Image { href: shown, image } = tab {
                    if shown.as_str() == href {
                        *image = fresh.clone();
                    }
                }
            }
        }
        let file_path = file_path_of(href);
        let doc = self.project.chapters.iter().find(|c| c.href == href).map(|c| c.document.clone());
        let mut chapter_editors = Vec::new();
        let mut file_tabs = Vec::new();
        for (i, tab) in self.tabs.iter().enumerate() {
            match tab {
                TabKind::Chapter { href: h, pretty, raw, .. } if h == href => {
                    chapter_editors.push((pretty.clone(), raw.clone()));
                }
                TabKind::File { path, .. } if *path == file_path => file_tabs.push(i),
                _ => {}
            }
        }
        if let Some(doc) = doc {
            let xhtml = to_xhtml(&doc);
            for (pretty, raw) in chapter_editors {
                pretty.update(cx, |e, cx| e.set_document(doc.clone(), cx));
                raw.update(cx, |r, cx| r.set_text(xhtml.clone(), cx));
            }
        }
        for i in file_tabs {
            self.refresh_file_tab(i, cx);
        }
    }

    /// Closes the tabs of a chapter or asset that the script deleted.
    fn remove_tabs_for(&mut self, href: &str) {
        let file_path = file_path_of(href);
        let mut i = self.tabs.len();
        while i > 0 {
            i -= 1;
            let gone = match &self.tabs[i] {
                TabKind::Chapter { href: h, .. } => h == href,
                TabKind::File { path, .. } => *path == file_path,
                TabKind::Image { href: h, .. } => h == href,
                _ => false,
            };
            if gone {
                self.tabs.remove(i);
                self.active = match self.active {
                    _ if self.tabs.is_empty() => None,
                    Some(a) if a > i => Some(a - 1),
                    Some(a) if a == i => Some(i.min(self.tabs.len() - 1)),
                    other => other,
                };
            }
        }
    }

    /// Points open tabs at a chapter or asset the script renamed or moved.
    pub(super) fn rename_tabs_for(&mut self, from: &str, to: &str) {
        let from_path = file_path_of(from);
        for tab in &mut self.tabs {
            match tab {
                TabKind::Chapter { href, .. } if href == from => *href = to.to_string(),
                TabKind::Image { href, .. } if href == from => *href = to.to_string(),
                TabKind::File { path, .. } if *path == from_path => *path = file_path_of(to),
                _ => {}
            }
        }
    }

    /// The end of a run: a message in the status bar and the Output panel. The
    /// book stays unsaved whatever the outcome. A caller waiting for the run gets its summary.
    fn script_finished(&mut self, name: &str, result: Result<(), ScriptError>, cx: &mut Context<Self>) {
        let (waiter, output_start) = match self.script.take() {
            Some(run) => (run.waiter, run.output_start),
            None => (None, 0),
        };
        if let Some(waiter) = waiter {
            let output = self.output.get(output_start..).unwrap_or_default().to_vec();
            let _ = waiter.send(Ok(run_summary(name, &result, &output)));
        }
        match result {
            Ok(()) => {
                self.log(format!("{name} finished"));
                self.say(Level::Success, format!("{name} finished. The book has unsaved changes."));
            }
            Err(err) if err.message == "Stopped" => {
                self.log(format!("{name} stopped"));
                self.warn(format!("{name} stopped. The changes so far are unsaved."));
            }
            Err(err) => {
                self.log(format!("{name}: {err}"));
                self.fail(format!("{name} failed: {err}"));
            }
        }
        cx.notify();
    }

    // -- script files ------------------------------------------------------

    /// Writes a script tab's text to its file, if the user changed it.
    pub(super) fn save_script_tab(&mut self, i: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let TabKind::Script { path, raw, base } = &self.tabs[i] else {
            return Ok(());
        };
        let text = raw.read(cx).text().to_string();
        if text == *base {
            return Ok(());
        }
        std::fs::write(path, &text).map_err(|err| format!("Could not save {}: {err}", path.display()))?;
        if let TabKind::Script { base, .. } = &mut self.tabs[i] {
            *base = text;
        }
        Ok(())
    }

    /// Writes every changed script tab. Runs before a script starts.
    fn save_script_tabs(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        for i in 0..self.tabs.len() {
            self.save_script_tab(i, cx)?;
        }
        Ok(())
    }

    /// Ctrl+S in a script tab: saves that script. Returns false when the active tab is not a script.
    pub(super) fn save_active_script(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.active else {
            return false;
        };
        let Some(TabKind::Script { path, .. }) = self.tabs.get(i) else {
            return false;
        };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match self.save_script_tab(i, cx) {
            Ok(()) => self.say(Level::Success, format!("Saved {name}")),
            Err(err) => self.fail(err),
        }
        cx.notify();
        true
    }

    /// Creates a script from the template in the scripts folder, and opens it.
    pub(super) fn new_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = scripts::dir() else {
            return self.fail("There is no settings folder to create scripts in");
        };
        if let Err(err) = std::fs::create_dir_all(&dir) {
            return self.fail(format!("Could not create {}: {err}", dir.display()));
        }
        let name = scripts::new_name(&scripts::list(&dir));
        let path = dir.join(&name);
        if let Err(err) = std::fs::write(&path, scripts::TEMPLATE) {
            return self.fail(format!("Could not create {}: {err}", path.display()));
        }
        self.log(format!("Created {name}"));
        self.open_script(&name, window, cx);
        // Show the new script in the Scripts sidebar with its name ready to type over, as a new file in the tree.
        (self.rail, self.sidebar) = (Rail::Scripts, true);
        self.begin_script_rename(&name, window, cx);
    }

    /// Opens a script file in a source tab, or shows its tab if it is open.
    pub(super) fn open_script(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = scripts::dir() else {
            return self.fail("There is no settings folder to find scripts in");
        };
        let path: PathBuf = dir.join(name);
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(t, TabKind::Script { path: p, .. } if *p == path))
        {
            return self.activate(i, window, cx);
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => return self.fail(format!("Could not open {}: {err}", path.display())),
        };
        let raw = cx.new(|cx| RawEditor::new(cx, text.clone()));
        self.tabs.push(TabKind::Script { path, raw, base: text });
        let i = self.tabs.len() - 1;
        self.activate(i, window, cx);
    }

    /// Starts the inline rename of a script in the Scripts sidebar. Only the part before
    /// `.rhai` is selected and typed; the extension stays where it is.
    pub(super) fn begin_script_rename(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.script.as_ref().is_some_and(|run| run.name == name) {
            return self.warn("Stop the script before renaming it");
        }
        let stem = scripts::stem_of(name).to_string();
        let select = stem.len();
        self.begin_inline(InlineKind::RenameScript(name.to_string()), &stem, Some(select), "", window, cx);
    }

    /// Renames a script file and points its open tab at the new file. Unsaved text in the
    /// tab stays there; renaming does not save it.
    pub(super) fn rename_script(&mut self, old: &str, typed: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.script.as_ref().is_some_and(|run| run.name == old) {
            return Err("Stop the script before renaming it".into());
        }
        let dir = scripts::dir().ok_or("There is no settings folder to rename scripts in")?;
        let new = scripts::rename(&dir, old, typed)?;
        if new != old {
            let (from, to) = (dir.join(old), dir.join(&new));
            for tab in &mut self.tabs {
                if let TabKind::Script { path, .. } = tab {
                    if *path == from {
                        *path = to.clone();
                    }
                }
            }
            self.log(format!("Renamed {old} to {new}"));
            cx.notify();
        }
        Ok(())
    }

    // -- views ---------------------------------------------------------------

    /// The Scripts panel: the scripts in the folder. Clicking a name opens it; the running one
    /// is highlighted. Running is done from the tab bar (see `tab_actions`).
    pub(crate) fn scripts_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let dir = scripts::dir();
        let names = dir.as_deref().map(scripts::list).unwrap_or_default();
        let running = self.script.as_ref().map(|r| r.name.clone());
        // The script whose tab is active, so its row can be highlighted.
        let open_name = match self.active.and_then(|i| self.tabs.get(i)) {
            Some(TabKind::Script { path, .. }) => path.file_name().map(|n| n.to_string_lossy().to_string()),
            _ => None,
        };

        let new_button = ui::icon_button("scripts-new", "\u{E710}", "New script", false)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(Cmd::NewScript, window, cx)))
            .into_any_element();

        // Rows look like the explorer's: one 22px line per file, with the file name.
        let mut list = div()
            .id("scripts-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_1();
        for (i, name) in names.iter().enumerate() {
            // The script being renamed shows its name as a text box, with the extension after it.
            if let Some(edit) = self
                .inline
                .as_ref()
                .filter(|e| matches!(&e.kind, InlineKind::RenameScript(n) if n == name))
            {
                list = list.child(self.inline_row(i, 0, ("{}", 0xcca700), "", &edit.input, Some(scripts::EXTENSION), cx));
                continue;
            }
            let is_running = running.as_deref() == Some(name.as_str());
            let selected = open_name.as_deref() == Some(name.as_str());
            let open = Cmd::OpenScript(name.clone());
            let menu_name = name.clone();
            list = list.child(
                div()
                    .id(("script-name", i))
                    .h(px(22.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .pl(px(6.0))
                    .pr_2()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
                    .hover(|s| s.bg(rgb(theme::HOVER)))
                    .cursor_pointer()
                    .text_color(rgb(if is_running { theme::ACCENT } else { theme::TEXT }))
                    .child(
                        div()
                            .w(px(16.0))
                            .text_size(px(10.0))
                            .text_color(rgb(0xcca700))
                            .child("{}"),
                    )
                    .child(div().child(name.clone()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(open.clone(), window, cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            // The row handles the click; the empty space below must not reopen a menu.
                            cx.stop_propagation();
                            let items = vec![
                                (SharedString::from("Open"), Cmd::OpenScript(menu_name.clone())),
                                (SharedString::from("Rename\u{2026}"), Cmd::RenameScript(menu_name.clone())),
                            ];
                            this.open_menu(ev.position, items, cx);
                        }),
                    ),
            );
        }
        if names.is_empty() {
            let hint = match &dir {
                Some(dir) => format!(
                    "No scripts yet. Scripts are .rhai files kept in {}. Click + to write one.",
                    dir.display()
                ),
                None => "No settings folder was found to keep scripts in.".to_string(),
            };
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(12.0))
                    .text_color(rgb(theme::MUTED))
                    .child(hint),
            );
        }
        ui::sidebar_frame("SCRIPTS", Some(new_button))
            .child(list)
            .into_any_element()
    }

    /// Covers the editors while a script runs, so clicks cannot reach them. It takes
    /// the keyboard too, so typing goes nowhere; Escape stops the script.
    pub(crate) fn script_cover(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.script.as_ref()?;
        Some(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .size_full()
                .occlude()
                .track_focus(&self.confirm_focus)
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        this.run(Cmd::StopScript, window, cx);
                    }
                }))
                .into_any_element(),
        )
    }
}
