//! The MCP server in the window: turning it on and off, and carrying out the calls
//! its clients make. Calls run on the window's thread, as script calls do, so open
//! tabs follow the book while a client changes it. The book is left unsaved unless
//! the client calls `save_book`.

use std::path::PathBuf;
use std::sync::mpsc;

use gpui::{Context, Window};
use serde_json::json;
use spine_script::Request;

use super::script::Origin;
use super::{TabKind, Workspace};
use crate::mcp::discovery;
use crate::mcp::tools::{self, Op};
use crate::mcp::{Job, Server, REFERENCE};
use crate::prefs;
use crate::scripts;

impl Workspace {
    /// Starts the MCP server at launch, when the setting is on.
    pub fn start_mcp_if_enabled(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if prefs::current().mcp {
            self.start_mcp(window, cx);
        }
    }

    /// Turns the server on or off, and saves the setting.
    pub(super) fn set_mcp(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        prefs::update(|p| p.mcp = on);
        if on {
            self.start_mcp(window, cx);
        } else {
            self.stop_mcp();
        }
        cx.notify();
    }

    /// Makes a new token and writes it to the discovery file. A running server is
    /// restarted with it, so the old token stops working at once.
    pub(super) fn regenerate_mcp_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = prefs::config_dir() else {
            return self.fail("There is no settings folder to keep the MCP connection in");
        };
        let was_on = self.mcp.is_some();
        self.stop_mcp();
        let token = match discovery::new_token() {
            Ok(token) => token,
            Err(err) => return self.fail(err),
        };
        let mut found = discovery::read(&dir);
        found.token = Some(token);
        if let Err(err) = discovery::write(&dir, &found) {
            return self.fail(format!("Could not save the new token: {err}"));
        }
        self.log("MCP token replaced. Clients need the new token.");
        if was_on {
            self.start_mcp(window, cx);
        }
        cx.notify();
    }

    fn stop_mcp(&mut self) {
        if self.mcp.take().is_some() {
            self.log("MCP server stopped");
        }
        self.mcp_task = None;
    }

    /// Starts the server, and the task that brings its calls to this window.
    pub(super) fn start_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp.is_some() {
            return;
        }
        let Some(dir) = prefs::config_dir() else {
            return self.fail("There is no settings folder to keep the MCP connection in");
        };
        let (jobs_tx, jobs_rx) = async_channel::unbounded::<Job>();
        let server = match Server::start(&dir, jobs_tx) {
            Ok(server) => server,
            Err(err) => return self.fail(format!("The MCP server did not start: {err}")),
        };
        self.log(format!("MCP server listening on 127.0.0.1:{}", server.port()));
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(job) = jobs_rx.recv().await {
                if this.update_in(cx, |ws, window, cx| ws.mcp_job(job, window, cx)).is_err() {
                    break;
                }
            }
        });
        self.mcp = Some(server);
        self.mcp_task = Some(task);
    }

    /// Carries out one call and sends its answer back to the server. Runs that take
    /// time send their answer when the script ends.
    fn mcp_job(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let Job { op, reply } = job;
        if self.script.is_some() && op.changes() {
            let _ = reply.send(Err("A script is running. Wait for it to finish, or call stop_script first.".into()));
            return;
        }
        let op = match op {
            Op::RunScript { name, source, .. } => {
                self.mcp_run(name, source, reply, cx);
                return;
            }
            other => other,
        };
        let result = self.mcp_answer(op, window, cx);
        let _ = reply.send(result);
        cx.notify();
    }

    fn mcp_run(
        &mut self,
        name: Option<String>,
        source: Option<String>,
        reply: mpsc::Sender<Result<String, String>>,
        cx: &mut Context<Self>,
    ) {
        let origin = match (name, source) {
            (Some(name), None) => Origin::File(scripts::resolve_run(&name)),
            (None, Some(source)) => Origin::Inline(source),
            _ => {
                let _ = reply.send(Err("run_script needs exactly one of name or source".into()));
                return;
            }
        };
        // The run keeps its own copy of the sender and answers when the script ends; a failure to start is answered here.
        if let Err(err) = self.start_run(origin, Some(reply.clone()), cx) {
            let _ = reply.send(Err(err));
        }
    }

    fn mcp_answer(&mut self, op: Op, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        match op {
            Op::GetBook => Ok(json!({
                "title": self.title(),
                "file": self.file.as_ref().map(|p| p.display().to_string()),
                "has_book": self.has_book,
                "dirty": self.dirty,
                "chapters": self.project.chapters.len(),
                "running_script": self.script.as_ref().map(|r| r.name.clone()),
            })
            .to_string()),
            Op::Output { lines } => {
                let start = self.output.len().saturating_sub(lines);
                Ok(self.output[start..].join("\n"))
            }
            Op::Apply(request) => self.mcp_apply(request, cx),
            Op::ListScripts => {
                let names = scripts::dir().map(|dir| scripts::list(&dir)).unwrap_or_default();
                Ok(json!(names).to_string())
            }
            Op::ReadScript(name) => {
                let path = script_path(&name)?;
                std::fs::read_to_string(&path).map_err(|err| format!("Could not read {name}: {err}"))
            }
            Op::WriteScript { name, source } => self.mcp_write_script(&name, &source, cx),
            Op::CheckScript(source) => match spine_script::check(&source) {
                Ok(()) => Ok("The script compiles.".into()),
                Err(err) => Err(err.to_string()),
            },
            Op::StopScript => {
                let running = self.script.as_ref().map(|r| r.name.clone());
                self.stop_script(cx);
                Ok(match running {
                    Some(name) => format!("Stopping {name}. Changes made so far stay unsaved."),
                    None => "No script is running.".into(),
                })
            }
            Op::Reference => Ok(REFERENCE.to_string()),
            Op::SaveBook { path, overwrite } => self.mcp_save(path, overwrite, cx),
            Op::OpenBook { path, discard } => self.mcp_open(path, discard, window, cx),
            Op::NewBook { discard } => {
                self.check_discard(discard)?;
                self.dirty = false;
                self.new_epub(window, cx);
                self.note_agent_opened_book();
                Ok("Started a new book.".into())
            }
            Op::ValidateBook => {
                self.validate(cx);
                let problems: Vec<_> = self
                    .problems
                    .iter()
                    .map(|p| json!({ "error": p.error, "message": p.message, "file": p.target }))
                    .collect();
                Ok(json!(problems).to_string())
            }
            Op::RunScript { .. } => Err("run_script is answered separately".into()),
        }
    }

    /// A book request: the editors' text is brought into the book first, so a read sees
    /// what the user sees and a write is not overwritten by a stale editor later.
    fn mcp_apply(&mut self, request: Request, cx: &mut Context<Self>) -> Result<String, String> {
        if self.script.is_none() {
            self.sync_all(cx)?;
        }
        let note = (!tools::is_read(&request)).then(|| tools::describe(&request));
        let reply = self.apply_request(request, cx)?;
        if let Some(note) = note {
            self.log(format!("MCP: {note}"));
        }
        Ok(tools::reply_text(reply))
    }

    fn mcp_write_script(&mut self, name: &str, source: &str, cx: &mut Context<Self>) -> Result<String, String> {
        if !scripts::is_script_id(name) {
            return Err(format!(
                "{name:?} is not a script name. Use a name ending in .rhai, such as tidy.rhai or tidy/util.rhai."
            ));
        }
        let dir = scripts::dir().ok_or("There is no settings folder to keep scripts in")?;
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
        }
        let tab = self.tabs.iter().position(|t| matches!(t, TabKind::Script { path: p, .. } if *p == path));
        // Text the user typed in the script's tab is not replaced silently.
        if let Some(i) = tab {
            if let TabKind::Script { raw, base, .. } = &self.tabs[i] {
                if raw.read(cx).text() != base.as_str() {
                    return Err(format!("{name} has unsaved edits in its tab. Save or discard them in the editor first."));
                }
            }
        }
        std::fs::write(&path, source).map_err(|err| format!("Could not save {name}: {err}"))?;
        if let Some(i) = tab {
            if let TabKind::Script { raw, base, .. } = &mut self.tabs[i] {
                let text = source.to_string();
                raw.update(cx, |r, cx| r.set_text(text.clone(), cx));
                *base = text;
            }
        }
        self.log(format!("MCP: wrote script {name}"));
        Ok(match spine_script::check(source) {
            Ok(()) => format!("Saved {name}. It compiles."),
            Err(err) => format!("Saved {name}, but it does not compile: {err}"),
        })
    }

    fn mcp_save(&mut self, path: Option<String>, overwrite: bool, cx: &mut Context<Self>) -> Result<String, String> {
        let target = match path {
            Some(path) => PathBuf::from(path),
            None => self
                .file
                .clone()
                .ok_or("The book has no file yet. Give a path ending in .epub.")?,
        };
        if !target.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("epub")) {
            return Err(format!("{} does not end in .epub", target.display()));
        }
        if self.file.as_ref() != Some(&target) && target.exists() && !overwrite {
            return Err(format!("{} already exists. Pass overwrite:true to replace it.", target.display()));
        }
        self.write_book(target.clone(), cx)?;
        Ok(format!("Saved {}", target.display()))
    }

    fn mcp_open(
        &mut self,
        path: String,
        discard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        self.check_discard(discard)?;
        let target = PathBuf::from(path);
        // Read it once here so a bad file is reported to the caller; the window then opens it as usual.
        spine_epub::import_epub(&target).map_err(|err| format!("Could not open {}: {err}", target.display()))?;
        self.dirty = false;
        self.open_epub_path(target.clone(), window, cx);
        self.note_agent_opened_book();
        Ok(format!("Opened {}", target.display()))
    }

    /// Refuses to replace the open book when it has unsaved changes, unless the caller
    /// has said the changes may be discarded.
    fn check_discard(&self, discard: bool) -> Result<(), String> {
        if self.dirty && !discard {
            return Err(
                "The book has unsaved changes. Save it first, or pass discard_changes:true to replace it anyway.".into(),
            );
        }
        Ok(())
    }
}

/// The path of a script in the scripts folder, checked to be a script id.
fn script_path(name: &str) -> Result<PathBuf, String> {
    if !scripts::is_script_id(name) {
        return Err(format!("{name:?} is not a script name"));
    }
    let dir = scripts::dir().ok_or("There is no settings folder to find scripts in")?;
    Ok(dir.join(name))
}
