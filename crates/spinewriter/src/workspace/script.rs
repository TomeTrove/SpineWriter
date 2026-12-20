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
    deferred, div, prelude::*, px, rgb, rgba, AnyElement, App, ClickEvent, Context, Entity, KeyDownEvent, MouseButton,
    MouseDownEvent, SharedString, Task, Window,
};
use serde_json::json;
use spine_doc::to_xhtml;
use spine_script::{Change, Event, Reply, Request, ScriptError};

use super::{Cmd, InlineKind, PanelTab, Rail, TabKind, Workspace};
use crate::editor::input::TextInput;
use crate::editor::raw::RawEditor;
use crate::scripts;
use crate::toast::Level;
use crate::ui::{self, theme};

/// A question a running script asked and is waiting on. The dialog shows it; the answer
/// goes back to the script through `reply`.
pub struct ScriptPrompt {
    /// The call the script made: one of the four questions.
    pub request: Request,
    /// Where the answer goes. The script waits until it gets one.
    pub reply: async_channel::Sender<Result<Reply, String>>,
    /// The text box of `ask` and `ask_number`.
    pub input: Option<Entity<TextInput>>,
    /// The highlighted choice of `choose`.
    pub selected: usize,
    /// Why the last answer was refused, shown under the text box.
    pub error: Option<&'static str>,
}

/// Whether a script call is a question for the user, rather than a change to the book.
pub(crate) fn is_prompt(request: &Request) -> bool {
    matches!(
        request,
        Request::Ask { .. } | Request::Confirm(_) | Request::Choose { .. } | Request::AskNumber { .. }
    )
}

/// The question a prompt asks.
fn question_of(request: &Request) -> &str {
    match request {
        Request::Ask { question, .. }
        | Request::Choose { question, .. }
        | Request::AskNumber { question, .. } => question,
        Request::Confirm(question) => question,
        _ => "",
    }
}

/// A number typed by the user: a whole number is an integer, anything else a float.
pub(crate) fn parse_number(text: &str) -> Result<Reply, &'static str> {
    let text = text.trim();
    if let Ok(n) = text.parse::<i64>() {
        return Ok(Reply::Int(n));
    }
    match text.parse::<f64>() {
        Ok(x) if x.is_finite() => Ok(Reply::Float(x)),
        _ => Err("Enter a number"),
    }
}

/// How an answer reads in the Output panel.
fn answer_text(answer: &Result<Reply, String>) -> String {
    match answer {
        Ok(Reply::Text(text)) => text.clone(),
        Ok(Reply::Bool(true)) => "yes".into(),
        Ok(Reply::Bool(false)) => "no".into(),
        Ok(Reply::Int(n)) => n.to_string(),
        Ok(Reply::Float(x)) => x.to_string(),
        Ok(_) => String::new(),
        Err(_) => "(cancelled)".into(),
    }
}

/// A text box for a question, holding `initial`.
fn prompt_input<T: 'static>(initial: &str, cx: &mut Context<T>) -> Entity<TextInput> {
    let input = cx.new(|cx| TextInput::new(cx, "Type here"));
    input.update(cx, |i, cx| i.set_text(initial, cx));
    input
}

/// A number as the text box shows it: `3` for 3, and `2.5` for 2.5.
fn number_text(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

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
        let (name, source, library) = match origin {
            Origin::File(id) => {
                if !scripts::is_script_id(&id) {
                    return Err(format!("{id:?} is not a script name"));
                }
                let dir = scripts::dir().ok_or("There is no settings folder to find scripts in")?;
                let path = dir.join(&id);
                let source = std::fs::read_to_string(&path)
                    .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
                let library = scripts::snapshot(&dir);
                (id, source, library)
            }
            Origin::Inline(source) => {
                let library = scripts::dir().map(|dir| scripts::snapshot(&dir)).unwrap_or_default();
                ("inline script".to_string(), source, library)
            }
        };
        self.panel = true;
        self.panel_tab = PanelTab::Output;
        self.output_view.read(cx).scroll_to_end();
        let output_start = self.output.len();
        self.log(format!("Running {name}"));

        let cancel = Arc::new(AtomicBool::new(false));
        let events = spine_script::spawn_in(source, name.clone(), library, cancel.clone());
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
        // A question the script is waiting on ends with it.
        if let Some(prompt) = self.script_prompt.take() {
            let _ = prompt.reply.try_send(Err("Stopped".into()));
        }
        if let Some(run) = &self.script {
            run.cancel.store(true, Ordering::Relaxed);
            self.message = Some(format!("Stopping {}", run.name).into());
        }
        cx.notify();
    }

    /// Drops the running script, if any, without waiting for it.
    pub(super) fn abandon_script(&mut self) {
        if let Some(prompt) = self.script_prompt.take() {
            let _ = prompt.reply.try_send(Err("Stopped".into()));
        }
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
        if is_prompt(&request) {
            return self.ask_script(request, reply, cx);
        }
        let answer = self.apply_request(request, cx);
        // If the script is gone, the answer has nowhere to go and is dropped.
        let _ = reply.try_send(answer);
    }

    // -- questions for the user ----------------------------------------------

    /// Shows a question a script asked. A script waits on one question at a time, so a
    /// question still open (from a run that was abandoned) is answered as stopped.
    fn ask_script(
        &mut self,
        request: Request,
        reply: async_channel::Sender<Result<Reply, String>>,
        cx: &mut Context<Self>,
    ) {
        if let Some(old) = self.script_prompt.take() {
            let _ = old.reply.try_send(Err("Stopped".into()));
        }
        let input = match &request {
            Request::Ask { default, .. } => Some(prompt_input(default.as_deref().unwrap_or(""), cx)),
            Request::AskNumber { default, .. } => {
                Some(prompt_input(&default.map(number_text).unwrap_or_default(), cx))
            }
            _ => None,
        };
        self.script_prompt = Some(ScriptPrompt { request, reply, input, selected: 0, error: None });
        cx.notify();
    }

    /// Sends the text, number or choice in the dialog to the script. A number that is
    /// not one is refused and the dialog stays open.
    pub(crate) fn submit_script_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = self.script_prompt.as_mut() else {
            return;
        };
        let typed = prompt.input.as_ref().map(|i| i.read(cx).text().to_string()).unwrap_or_default();
        let answer = match &prompt.request {
            Request::Ask { .. } => Ok(Reply::Text(typed)),
            Request::AskNumber { .. } => match parse_number(&typed) {
                Ok(reply) => Ok(reply),
                Err(message) => {
                    prompt.error = Some(message);
                    cx.notify();
                    return;
                }
            },
            Request::Choose { options, .. } => Ok(Reply::Text(options[prompt.selected].clone())),
            // Confirm has its own buttons.
            _ => return,
        };
        self.answer_script_prompt(answer, cx);
    }

    /// Answers a yes or no question.
    pub(crate) fn answer_script_bool(&mut self, value: bool, cx: &mut Context<Self>) {
        self.answer_script_prompt(Ok(Reply::Bool(value)), cx);
    }

    /// Cancels the question: the script stops, as Stop does.
    pub(crate) fn cancel_script_prompt(&mut self, cx: &mut Context<Self>) {
        self.answer_script_prompt(Err("Stopped".into()), cx);
    }

    /// Moves the highlighted choice of `choose` by `delta`, within the list.
    pub(crate) fn move_choice(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(prompt) = self.script_prompt.as_mut() else {
            return;
        };
        if let Request::Choose { options, .. } = &prompt.request {
            let last = options.len().saturating_sub(1) as isize;
            prompt.selected = (prompt.selected as isize + delta).clamp(0, last) as usize;
            cx.notify();
        }
    }

    /// Highlights one choice of `choose`.
    pub(crate) fn select_choice(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(prompt) = self.script_prompt.as_mut() {
            prompt.selected = index;
            cx.notify();
        }
    }

    /// Sends the answer to the script, closes the dialog, and logs the question and answer.
    fn answer_script_prompt(&mut self, answer: Result<Reply, String>, cx: &mut Context<Self>) {
        let Some(prompt) = self.script_prompt.take() else {
            return;
        };
        self.log(format!("? {} -> {}", question_of(&prompt.request), answer_text(&answer)));
        let _ = prompt.reply.try_send(answer);
        cx.notify();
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

    // -- packages ------------------------------------------------------------

    /// Makes a new package with a main file and a helper, opens its main file, and starts
    /// the inline rename of the package's name.
    pub(super) fn new_script_package(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = scripts::dir() else {
            return self.fail("There is no settings folder to create scripts in");
        };
        if let Err(err) = std::fs::create_dir_all(&dir) {
            return self.fail(format!("Could not create {}: {err}", dir.display()));
        }
        let name = match scripts::new_package(&dir) {
            Ok(name) => name,
            Err(err) => return self.fail(err),
        };
        self.log(format!("Created package {name}"));
        self.open_script(&format!("{name}/{}", scripts::MAIN), window, cx);
        (self.rail, self.sidebar) = (Rail::Scripts, true);
        self.begin_script_package_rename(&name, window, cx);
    }

    /// Makes a new file in a package, and opens it.
    pub(super) fn new_script_file(&mut self, package: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = scripts::dir() else {
            return self.fail("There is no settings folder to create scripts in");
        };
        match scripts::new_package_file(&dir, package) {
            Ok(id) => {
                self.log(format!("Created {id}"));
                (self.rail, self.sidebar) = (Rail::Scripts, true);
                self.open_script(&id, window, cx);
            }
            Err(err) => self.fail(err),
        }
    }

    /// Starts the inline rename of a package folder in the Scripts sidebar.
    pub(super) fn begin_script_package_rename(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let running = self.script.as_ref().is_some_and(|run| run.name.starts_with(&format!("{name}/")));
        if running {
            return self.warn("Stop the script before renaming it");
        }
        let select = name.len();
        self.begin_inline(InlineKind::RenameScriptPackage(name.to_string()), name, Some(select), "", window, cx);
    }

    /// Renames a package folder and points its open tabs and its panel state at the new name.
    pub(super) fn rename_script_package(&mut self, old: &str, typed: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let running = self.script.as_ref().is_some_and(|run| run.name.starts_with(&format!("{old}/")));
        if running {
            return Err("Stop the script before renaming it".into());
        }
        let dir = scripts::dir().ok_or("There is no settings folder to rename scripts in")?;
        let new = scripts::rename_package(&dir, old, typed)?;
        if new != old {
            let (from, to) = (dir.join(old), dir.join(&new));
            for tab in &mut self.tabs {
                if let TabKind::Script { path, .. } = tab {
                    if let Ok(rest) = path.strip_prefix(&from) {
                        *path = to.join(rest);
                    }
                }
            }
            if self.script_packages_closed.remove(old) {
                self.script_packages_closed.insert(new.clone());
            }
            self.log(format!("Renamed package {old} to {new}"));
            cx.notify();
        }
        Ok(())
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
        let raw = cx.new(|cx| {
            let mut raw = RawEditor::new(cx, text.clone());
            raw.set_syntax(crate::editor::syntax::Syntax::Rhai);
            raw
        });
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

    /// The Scripts panel: single scripts, and packages with their files under them. A
    /// package's row opens and closes its files; clicking a file opens it. The running
    /// script is highlighted in accent colour.
    pub(crate) fn scripts_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let dir = scripts::dir();
        let items = dir.as_deref().map(scripts::tree).unwrap_or_default();
        let running = self.script.as_ref().map(|r| r.name.clone());
        // The script whose tab is active, so its row can be highlighted.
        let open_name = match self.active.and_then(|i| self.tabs.get(i)) {
            Some(TabKind::Script { path, .. }) => scripts::id_of(path),
            _ => None,
        };

        let new_button = div()
            .flex()
            .flex_row()
            .child(
                ui::icon_button("scripts-new", "\u{E710}", "New script", false)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(Cmd::NewScript, window, cx)))
                    .into_any_element(),
            )
            .child(
                ui::icon_button("scripts-new-package", "\u{E8B7}", "New package", false)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.run(Cmd::NewScriptPackage, window, cx)
                    }))
                    .into_any_element(),
            )
            .into_any_element();

        // Rows look like the explorer's: one 22px line per file, with the file name.
        let mut list = div()
            .id("scripts-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_1();
        let mut row = 0usize;
        for item in &items {
            row += 1;
            match item {
                scripts::Item::Script(id) => {
                    list = list.child(self.script_row(row, id, id, 0, running.as_deref(), open_name.as_deref(), cx));
                }
                scripts::Item::Package { name, files } => {
                    list = list.child(self.package_row(row, name, running.as_deref(), cx));
                    if self.script_packages_closed.contains(name) {
                        continue;
                    }
                    for id in files {
                        row += 1;
                        let label = id.strip_prefix(&format!("{name}/")).unwrap_or(id);
                        list = list.child(self.script_row(
                            row,
                            id,
                            label,
                            1,
                            running.as_deref(),
                            open_name.as_deref(),
                            cx,
                        ));
                    }
                }
            }
        }
        if items.is_empty() {
            let hint = match &dir {
                Some(dir) => format!(
                    "No scripts yet. Scripts are .rhai files kept in {}. Click + to write one, or the folder button for a package.",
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

    /// One script file: a single script (`depth` 0) or a file of a package (`depth` 1).
    /// The row is a text box while its script is being renamed.
    #[allow(clippy::too_many_arguments)]
    fn script_row(
        &self,
        index: usize,
        id: &str,
        label: &str,
        depth: usize,
        running: Option<&str>,
        open_name: Option<&str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(edit) = self
            .inline
            .as_ref()
            .filter(|e| matches!(&e.kind, InlineKind::RenameScript(n) if n == id))
        {
            return self
                .inline_row(index, depth, ("{}", 0xcca700), "", &edit.input, Some(scripts::EXTENSION), cx)
                .into_any_element();
        }
        let is_running = running == Some(id);
        let selected = open_name == Some(id);
        let open = Cmd::OpenScript(id.to_string());
        let menu_items = vec![
            (SharedString::from("Open"), Cmd::OpenScript(id.to_string())),
            (SharedString::from("Rename\u{2026}"), Cmd::RenameScript(id.to_string())),
        ];
        div()
            .id(("script-name", index))
            .h(px(22.0))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .pl(px(6.0 + 12.0 * depth as f32))
            .pr_2()
            .overflow_hidden()
            .whitespace_nowrap()
            .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
            .hover(|s| s.bg(rgb(theme::HOVER)))
            .cursor_pointer()
            .text_color(rgb(if is_running { theme::ACCENT } else { theme::TEXT }))
            .child(div().w(px(16.0)).text_size(px(10.0)).text_color(rgb(0xcca700)).child("{}"))
            .child(div().child(label.to_string()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.run(open.clone(), window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    // The row handles the click; the empty space below must not reopen a menu.
                    cx.stop_propagation();
                    this.open_menu(ev.position, menu_items.clone(), cx);
                }),
            )
            .into_any_element()
    }

    /// A package's folder row: a caret that opens and closes its files, and the name.
    fn package_row(&self, index: usize, name: &str, running: Option<&str>, cx: &mut Context<Self>) -> AnyElement {
        if let Some(edit) = self
            .inline
            .as_ref()
            .filter(|e| matches!(&e.kind, InlineKind::RenameScriptPackage(n) if n == name))
        {
            return self
                .inline_row(index, 0, ("{}", 0xcca700), "\u{25BE}", &edit.input, None, cx)
                .into_any_element();
        }
        let open = !self.script_packages_closed.contains(name);
        let caret = if open { "\u{25BE}" } else { "\u{25B8}" };
        let is_running = running.is_some_and(|r| r.starts_with(&format!("{name}/")));
        let toggle = Cmd::ToggleScriptPackage(name.to_string());
        let menu_items = vec![
            (SharedString::from("New File"), Cmd::NewScriptFile(name.to_string())),
            (SharedString::from("Rename\u{2026}"), Cmd::RenameScriptPackage(name.to_string())),
        ];
        div()
            .id(("script-package", index))
            .h(px(22.0))
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .pl(px(6.0))
            .pr_2()
            .overflow_hidden()
            .whitespace_nowrap()
            .bg(rgb(theme::BAR))
            .hover(|s| s.bg(rgb(theme::HOVER)))
            .cursor_pointer()
            .text_color(rgb(if is_running { theme::ACCENT } else { theme::TEXT }))
            .child(div().w(px(16.0)).text_size(px(10.0)).text_color(rgb(theme::MUTED)).child(caret))
            .child(div().child(name.to_string()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.run(toggle.clone(), window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_menu(ev.position, menu_items.clone(), cx);
                }),
            )
            .into_any_element()
    }

    /// The dialog for a question a script asked. It covers the window, so the editors
    /// cannot be reached; it takes the keyboard: Enter answers, Escape cancels, and the
    /// arrow keys move through a list of choices.
    pub(crate) fn script_prompt_view(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let prompt = self.script_prompt.as_ref()?;
        let title = self.script.as_ref().map(|r| r.name.clone()).unwrap_or_else(|| "Script".into());
        let mut card = div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(440.0))
            .p_4()
            .bg(rgb(theme::BAR))
            .border_1()
            .border_color(rgb(theme::MENU_BORDER))
            .rounded_sm()
            .child(div().text_size(px(12.0)).text_color(rgb(theme::MUTED)).child(title))
            .child(div().text_size(px(15.0)).child(question_of(&prompt.request).to_string()));
        let cancel = ui::button("script-cancel", "Cancel", false)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_script_prompt(cx)));
        let mut buttons = div().flex().flex_row().justify_end().gap_2();
        match &prompt.request {
            Request::Confirm(_) => {
                buttons = buttons
                    .child(cancel)
                    .child(ui::button("script-no", "No", false).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.answer_script_bool(false, cx)),
                    ))
                    .child(ui::button("script-yes", "Yes", true).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.answer_script_bool(true, cx)),
                    ));
            }
            Request::Choose { options, .. } => {
                let mut list = div().flex().flex_col().max_h(px(240.0)).overflow_hidden();
                for (i, option) in options.iter().enumerate() {
                    let selected = i == prompt.selected;
                    list = list.child(
                        div()
                            .id(("script-choice", i))
                            .h(px(22.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .bg(rgb(if selected { theme::SELECTED } else { theme::BAR }))
                            .hover(|s| s.bg(rgb(theme::HOVER)))
                            .cursor_pointer()
                            .child(option.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_choice(i, cx))),
                    );
                }
                card = card.child(list);
                buttons = buttons.child(cancel).child(
                    ui::button("script-ok", "OK", true)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_script_prompt(cx))),
                );
            }
            Request::Ask { .. } | Request::AskNumber { .. } => {
                if let Some(input) = &prompt.input {
                    card = card.child(input.clone());
                }
                if let Some(message) = prompt.error {
                    card = card.child(div().text_color(rgb(theme::ERROR)).child(message));
                }
                buttons = buttons.child(cancel).child(
                    ui::button("script-ok", "OK", true)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_script_prompt(cx))),
                );
            }
            _ => {}
        }
        card = card.child(buttons);
        Some(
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
                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                        match ev.keystroke.key.as_str() {
                            "enter" => this.submit_script_prompt(cx),
                            "escape" => this.cancel_script_prompt(cx),
                            "up" => this.move_choice(-1, cx),
                            "down" => this.move_choice(1, cx),
                            _ => {}
                        }
                    }))
                    .child(card),
            )
            .into_any_element(),
        )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_number_is_an_int_and_anything_else_a_float() {
        assert_eq!(parse_number(" 42 "), Ok(Reply::Int(42)));
        assert_eq!(parse_number("-3"), Ok(Reply::Int(-3)));
        assert_eq!(parse_number("2.5"), Ok(Reply::Float(2.5)));
        assert!(parse_number("two").is_err());
        assert!(parse_number("inf").is_err(), "infinity is not a number a script can use");
        assert!(parse_number("").is_err());
    }

    #[test]
    fn defaults_read_back_as_typed() {
        assert_eq!(number_text(3.0), "3");
        assert_eq!(number_text(2.5), "2.5");
    }
}

