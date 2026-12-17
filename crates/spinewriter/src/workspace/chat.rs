//! The chat with Claude on the Chat page. A message starts the Claude Code CLI on
//! first use and goes to it over stdin; its output comes back here and is shown as
//! it arrives. Stop ends the process, and the next message resumes the same
//! conversation with `--resume`.

use gpui::{px, App, AppContext, Context, Entity, ScrollHandle, Task, Window};

use super::Workspace;
use crate::chat::transcript::Transcript;
use crate::chat::{self, events::ChatEvent, Launch, Output, Session};
use crate::editor::input::TextInput;
use crate::prefs::{self, ChatModel};

const NOT_FOUND: &str = "Claude Code was not found. Install it (npm install -g @anthropic-ai/claude-code), run `claude` once to sign in, then send again.";

/// The chat's state. The process, its session and the transcript all belong to the window.
pub struct Chat {
    pub transcript: Transcript,
    /// The message box at the foot of the page.
    pub input: Entity<TextInput>,
    /// Scroll position of the transcript. It follows new text while at the bottom.
    pub scroll: ScrollHandle,
    /// Whether a reply is being written.
    pub busy: bool,
    /// The CLI process, while one is running.
    session: Option<Session>,
    /// The conversation's id, so a stopped chat can be resumed.
    session_id: Option<String>,
    /// Changes each time the process changes. Output from an older process is ignored.
    gen: u64,
    /// Reads the process's output into the transcript.
    task: Option<Task<()>>,
}

impl Chat {
    pub fn new(cx: &mut App) -> Chat {
        Chat {
            transcript: Transcript::default(),
            input: cx.new(|cx| TextInput::new(cx, "Ask about your book, or ask for a change")),
            scroll: ScrollHandle::new(),
            busy: false,
            session: None,
            session_id: None,
            gen: 0,
            task: None,
        }
    }

    /// Ends the process, if one is running. Its remaining output is ignored. The
    /// conversation id is kept, so the next message can resume it.
    fn end_process(&mut self) {
        self.gen += 1;
        self.session = None;
        self.task = None;
        self.busy = false;
    }

    /// Whether the transcript is scrolled to its end. New text follows only then, so a
    /// reader scrolled up to earlier messages is not pulled away.
    fn at_bottom(&self) -> bool {
        let max = self.scroll.max_offset().height;
        let shown = -self.scroll.offset().y;
        shown >= max - px(1.0)
    }
}

impl Workspace {
    /// Sends the text in the chat box. The first message starts the CLI; the MCP server
    /// starts too if it is off, so the chat can reach the book without the setting changing.
    pub(super) fn chat_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.chat.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.chat.busy {
            self.chat.transcript.push_notice("Wait for the reply to finish, or press Stop.");
            cx.notify();
            return;
        }
        let Some(program) = chat::find_installed() else {
            self.chat.transcript.push_error(NOT_FOUND);
            cx.notify();
            return;
        };
        if self.mcp.is_none() {
            self.start_mcp(window, cx);
        }
        let Some((port, token)) = self.mcp.as_ref().map(|s| (s.port(), s.token().to_string())) else {
            self.chat.transcript.push_error("The SpineWriter tools did not start, so the chat cannot reach the book. See the Output panel.");
            cx.notify();
            return;
        };
        if self.chat.session.is_none() {
            if let Err(err) = self.start_chat_process(&program, port, &token, window, cx) {
                self.chat.transcript.push_error(err);
                cx.notify();
                return;
            }
        }
        let sent = match self.chat.session.as_mut() {
            Some(session) => session.send(&text),
            None => return,
        };
        if let Err(err) = sent {
            self.chat.end_process();
            self.chat.transcript.push_error(format!("Could not send to Claude Code: {err}"));
            cx.notify();
            return;
        }
        self.chat.transcript.push_user(text);
        self.chat.busy = true;
        self.chat.input.update(cx, |input, cx| input.set_text("", cx));
        self.chat.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Starts the CLI for this conversation, resuming the last one if there is one.
    fn start_chat_process(
        &mut self,
        program: &chat::Program,
        port: u16,
        token: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let settings = prefs::config_dir().ok_or("There is no settings folder to keep the chat's connection in")?;
        let config = chat::write_mcp_config(&settings, port, token)
            .map_err(|err| format!("Could not write the chat's connection file: {err}"))?;
        let cwd = chat::work_dir().map_err(|err| format!("Could not make a folder for the chat: {err}"))?;
        let args = chat::launch_args(&Launch {
            mcp_config: &config,
            model: prefs::current().chat_model,
            resume: self.chat.session_id.as_deref(),
        });
        self.chat.gen += 1;
        let gen = self.chat.gen;
        let (out_tx, out_rx) = async_channel::unbounded::<Output>();
        let session = Session::spawn(program, &args, &cwd, out_tx)
            .map_err(|err| format!("Could not start Claude Code: {err}"))?;
        let task = cx.spawn_in(window, async move |this, cx| {
            while let Ok(out) = out_rx.recv().await {
                let closed = out == Output::Closed;
                if this.update_in(cx, |ws, _window, cx| ws.chat_output(gen, out, cx)).is_err() {
                    break;
                }
                if closed {
                    break;
                }
            }
        });
        self.chat.session = Some(session);
        self.chat.task = Some(task);
        Ok(())
    }

    /// Applies one line of output, or the end of it, from the process with generation `gen`.
    fn chat_output(&mut self, gen: u64, out: Output, cx: &mut Context<Self>) {
        if gen != self.chat.gen {
            return;
        }
        let follow = self.chat.at_bottom();
        match out {
            Output::Line(line) => {
                for event in chat::events::parse(&line) {
                    match &event {
                        ChatEvent::Session(id) => self.chat.session_id = Some(id.clone()),
                        ChatEvent::Done { .. } => self.chat.busy = false,
                        _ => {}
                    }
                    self.chat.transcript.apply(event);
                }
            }
            Output::Closed => {
                // The process ended. Anything it said last is in its stderr.
                let tail = self.chat.session.take().map(|s| s.stderr_tail()).unwrap_or_default();
                if self.chat.busy {
                    self.chat.busy = false;
                    self.chat.transcript.finish();
                    self.chat.transcript.push_error(explain_exit(&tail));
                }
            }
        }
        if follow {
            self.chat.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    /// Stops the reply in progress. The process is killed; the conversation stays and the next message resumes it.
    pub(super) fn chat_stop(&mut self, cx: &mut Context<Self>) {
        if !self.chat.busy {
            return;
        }
        self.chat.end_process();
        self.chat.transcript.finish();
        self.chat.transcript.push_notice("Stopped. The next message continues this conversation.");
        cx.notify();
    }

    /// Clears the transcript and forgets the conversation, so the next message starts a new one.
    pub(super) fn chat_new(&mut self, cx: &mut Context<Self>) {
        self.chat.end_process();
        self.chat.session_id = None;
        self.chat.transcript = Transcript::default();
        self.chat.input.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Saves the model. A running process was started with the old one, so it ends here
    /// and the next message resumes the conversation with the new model.
    pub(super) fn set_chat_model(&mut self, model: ChatModel, cx: &mut Context<Self>) {
        prefs::update(|p| p.chat_model = model);
        self.chat.end_process();
        cx.notify();
    }
}

/// The message for a process that ended while a reply was due.
fn explain_exit(tail: &str) -> String {
    let lower = tail.to_ascii_lowercase();
    if lower.contains("log in") || lower.contains("login") || lower.contains("authenticat") || lower.contains("api key") {
        return "Claude Code is not signed in. Run `claude` in a terminal to sign in, then send again.".into();
    }
    match tail.lines().rev().find(|line| !line.trim().is_empty()) {
        Some(last) => format!("Claude Code stopped: {}", last.trim()),
        None => "Claude Code stopped without a reply.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_problem_gets_a_clear_message() {
        assert!(explain_exit("Error: Not logged in. Run /login").starts_with("Claude Code is not signed in"));
        assert_eq!(explain_exit("  \n"), "Claude Code stopped without a reply.");
        assert_eq!(explain_exit("warning\nboom happened\n"), "Claude Code stopped: boom happened");
    }
}
