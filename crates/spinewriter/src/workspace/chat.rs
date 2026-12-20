//! The chat with Claude on the Chat page. A message starts the Claude Code CLI on
//! first use and goes to it over stdin; its output comes back here and is shown as
//! it arrives. Stop ends the process, and the next message resumes the same
//! conversation with `--resume`.
//!
//! A chat with no book open is temporary: it is not saved. Once a book is open the chat
//! is filed under the book's identifier and listed in that book's sidebar. When the agent
//! opens another book mid-chat, the chat ends and a copy continues for that book; when the
//! agent later opens the first book again, the copy merges back into it.

use std::path::{Path, PathBuf};

use gpui::{px, App, AppContext, Context, Entity, ScrollHandle, Task, Window};

use super::Workspace;
use crate::chat::history::{self, BookChange, Conversation, Origin, Summary};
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
    /// The message the pointer is over. Its Copy button is shown and clickable only then.
    pub hovered: Option<usize>,
    /// The saved conversation on screen, by id. `None` until it is first saved.
    pub current: Option<String>,
    /// The `dc:identifier` of the open book the page is showing. `None` when no book has one.
    pub book: Option<String>,
    /// The book the on-screen conversation is filed under. Set once it is saved; it can
    /// differ from `book` when a merged conversation is opened from another book's list.
    pub record_book: Option<String>,
    /// Other books the on-screen conversation also shows under, after a merge.
    pub more_books: Vec<String>,
    /// Whether the next CLI process forks the resumed session, so a copy does not share turns with its origin.
    pub fork: bool,
    /// The conversation the on-screen one was forked from, when it is a copy.
    pub origin: Option<Origin>,
    /// Set when the agent opened or created a book, so the next book change is a fork or merge.
    pub agent_opened: bool,
    /// The saved conversations, newest first, for the sidebar.
    pub history: Vec<Summary>,
    /// The CLI process, while one is running.
    session: Option<Session>,
    /// The conversation's CLI session, so it can be resumed.
    session_id: Option<String>,
    /// Changes each time the process changes. Output from an older process is ignored.
    gen: u64,
    /// Reads the process's output into the transcript.
    task: Option<Task<()>>,
}

impl Chat {
    /// Notes that the pointer entered (`over`) or left message `i`. Returns whether anything changed.
    pub fn hover(&mut self, i: usize, over: bool) -> bool {
        set_hover(&mut self.hovered, i, over)
    }

    /// Forgets the message under the pointer. Used when the transcript scrolls under a still pointer.
    pub fn clear_hover(&mut self) -> bool {
        self.hovered.take().is_some()
    }

    pub fn new(cx: &mut App) -> Chat {
        let history = chat_store().map(|dir| history::list(&dir)).unwrap_or_default();
        Chat {
            transcript: Transcript::default(),
            input: cx.new(|cx| TextInput::new_multiline(cx, "Ask about your book, or ask for a change")),
            scroll: ScrollHandle::new(),
            busy: false,
            hovered: None,
            current: None,
            book: None,
            record_book: None,
            more_books: Vec::new(),
            fork: false,
            origin: None,
            agent_opened: false,
            history,
            session: None,
            session_id: None,
            gen: 0,
            task: None,
        }
    }

    /// Ends the process, if one is running. Its remaining output is ignored. The
    /// conversation's session id is kept, so the next message can resume it.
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

    /// Ends any reply and forgets the conversation on screen. Nothing is saved here.
    fn reset(&mut self) {
        self.end_process();
        self.current = None;
        self.record_book = None;
        self.more_books.clear();
        self.fork = false;
        self.origin = None;
        self.session_id = None;
        self.transcript = Transcript::default();
    }
}

/// The folder the saved conversations are in, if the settings folder is known.
fn chat_store() -> Option<PathBuf> {
    prefs::config_dir().map(|dir| history::folder(&dir))
}

impl Workspace {
    /// The identifier of the open book, if it has one. Chats are kept under it.
    pub(crate) fn book_key(&self) -> Option<String> {
        if !self.has_book {
            return None;
        }
        self.project.metadata.identifier.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// The book the on-screen conversation is filed under.
    fn shown_book(&self) -> Option<String> {
        self.chat.record_book.clone().or_else(|| self.chat.book.clone())
    }

    /// Records that the agent opened or created a book. The next book change then forks or merges the chat.
    pub(super) fn note_agent_opened_book(&mut self) {
        self.chat.agent_opened = true;
    }

    /// Brings the chat in line with the open book. Called before the page is drawn, and before a
    /// message is sent. See [`BookChange`] for what each change does to the chat on screen.
    pub(crate) fn sync_chat_book(&mut self) {
        let key = self.book_key();
        let agent = std::mem::take(&mut self.chat.agent_opened);
        let has_messages = !self.chat.transcript.items.is_empty();
        let merge_target = agent
            && has_messages
            && self.chat.book.is_some()
            && self.chat.book != key
            && self.origin_is_unchanged(key.as_deref());
        let plan = history::plan_book_change(
            self.chat.book.as_deref(),
            key.as_deref(),
            agent,
            has_messages,
            merge_target,
        );
        match plan {
            BookChange::Same => {}
            BookChange::Adopt => {
                self.chat.book = key;
                self.chat_save();
            }
            BookChange::Fork => {
                if let Some(key) = key {
                    self.fork_chat(key);
                }
            }
            BookChange::Merge => {
                if let Some(key) = key {
                    self.merge_chat(key);
                }
            }
            BookChange::Fresh => {
                self.chat_save();
                self.chat.reset();
                self.chat.book = key;
            }
        }
    }

    /// Whether the conversation this copy was forked from is still filed under `key` and has not
    /// changed since the fork. Only then can the copy merge back into it.
    fn origin_is_unchanged(&self, key: Option<&str>) -> bool {
        let (Some(key), Some(origin), Some(dir)) = (key, self.chat.origin.as_ref(), chat_store()) else {
            return false;
        };
        history::load(&dir, &origin.id)
            .map(|saved| saved.book == key && saved.transcript.items.len() == origin.len)
            .unwrap_or(false)
    }

    /// Gives the open book an identifier if it has none, the same one saving would give it, so its
    /// chats have a key. The book is marked changed, since the identifier is not on disk yet.
    fn ensure_book_identifier(&mut self) {
        if !self.has_book || self.book_key().is_some() {
            return;
        }
        self.project.metadata.identifier = None;
        spine_epub::ensure_identifier(&mut self.project);
        self.mark_changed();
        self.log("Gave the book an identifier, so its chats are kept with it");
    }

    /// The agent opened another book mid-chat. The conversation on screen ends with a notice and
    /// stays with its book. A copy, without the notice, continues for the new book, so the
    /// user can keep talking about it; the copy resumes the same session as a fork.
    fn fork_chat(&mut self, key: String) {
        let Some(dir) = chat_store() else {
            self.chat.reset();
            self.chat.book = Some(key);
            return;
        };
        let origin_id = self.chat.current.get_or_insert_with(history::new_id).clone();
        let shared = history::fork_snapshot(&self.chat.transcript);
        let mut ended = shared.clone();
        ended.push_notice(history::FORK_NOTICE);
        let origin_len = ended.items.len();
        let ended_record = Conversation {
            id: origin_id.clone(),
            book: self.shown_book().unwrap_or_default(),
            more_books: self.chat.more_books.clone(),
            updated: history::now_secs(),
            session_id: self.chat.session_id.clone(),
            fork: self.chat.fork,
            origin: self.chat.origin.clone(),
            transcript: ended,
        };
        self.store_record(&dir, ended_record);

        let copy = Conversation {
            id: history::new_id(),
            book: key.clone(),
            more_books: Vec::new(),
            updated: history::now_secs(),
            session_id: self.chat.session_id.clone(),
            fork: true,
            origin: Some(Origin { id: origin_id, len: origin_len }),
            transcript: shared,
        };
        self.store_record(&dir, copy.clone());
        self.chat.end_process();
        self.chat.book = Some(key);
        self.show_record(copy);
    }

    /// The agent opened the book the chat was forked from. The copy's transcript already starts
    /// with the shared part, so the origin takes it whole, and the copy's file is removed.
    fn merge_chat(&mut self, key: String) {
        let (Some(dir), Some(origin)) = (chat_store(), self.chat.origin.clone()) else {
            self.chat.reset();
            self.chat.book = Some(key);
            return;
        };
        let mut target = match history::load(&dir, &origin.id) {
            Ok(target) => target,
            Err(err) => return self.fail(format!("Could not merge the chat: {err}")),
        };
        let copy_id = self.chat.current.clone();
        let leaving = self.shown_book();
        // The open that caused the merge has succeeded, so a tool still running here counts as done.
        target.transcript = history::fork_snapshot(&self.chat.transcript);
        target.session_id = self.chat.session_id.clone();
        target.fork = self.chat.fork;
        target.updated = history::now_secs();
        if let Some(book) = leaving {
            if book != target.book && !target.more_books.contains(&book) {
                target.more_books.push(book);
            }
        }
        self.store_record(&dir, target.clone());
        if let Some(id) = copy_id.filter(|id| *id != target.id) {
            if let Err(err) = history::delete(&dir, &id) {
                self.log(format!("Could not remove the merged copy: {err}"));
            }
            self.chat.history.retain(|s| s.id != id);
        }
        self.chat.end_process();
        self.chat.book = Some(key);
        self.show_record(target);
    }

    /// Puts a saved conversation on screen, with the session it resumes.
    fn show_record(&mut self, conversation: Conversation) {
        self.chat.current = Some(conversation.id);
        self.chat.record_book = Some(conversation.book);
        self.chat.more_books = conversation.more_books;
        self.chat.fork = conversation.fork;
        self.chat.origin = conversation.origin;
        self.chat.session_id = conversation.session_id;
        self.chat.transcript = conversation.transcript;
        self.chat.scroll.scroll_to_bottom();
    }

    /// Writes a conversation and updates the sidebar list. Failures are logged, not shown.
    fn store_record(&mut self, dir: &Path, conversation: Conversation) {
        if let Err(err) = history::save(dir, &conversation) {
            self.log(format!("Could not save the chat: {err}"));
            return;
        }
        let id = conversation.id.clone();
        self.chat.history.retain(|s| s.id != id);
        self.chat.history.insert(0, conversation.summary());
    }

    /// Sends the text in the chat box. The first message starts the CLI; the MCP server
    /// starts too if it is off, so the chat can reach the book without the setting changing.
    /// With no book open the chat is temporary; it is filed once a book opens.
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
        self.ensure_book_identifier();
        self.sync_chat_book();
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
        self.chat_save();
        self.chat.input.update(cx, |input, cx| input.set_text("", cx));
        self.chat.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Starts the CLI for this conversation, resuming its session if it has one.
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
            fork: self.chat.fork,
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
        let mut turn_over = false;
        match out {
            Output::Line(line) => {
                for event in chat::events::parse(&line) {
                    match &event {
                        ChatEvent::Session(id) => {
                            self.chat.session_id = Some(id.clone());
                            // The process has its own session now, so it is no longer a fork to make.
                            self.chat.fork = false;
                        }
                        ChatEvent::Done { .. } => {
                            self.chat.busy = false;
                            turn_over = true;
                        }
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
                    turn_over = true;
                }
            }
        }
        if turn_over {
            self.chat_save();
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
        self.chat_save();
        cx.notify();
    }

    /// Saves the conversation on screen and starts a new one. The next message starts a new chat.
    pub(super) fn chat_new(&mut self, cx: &mut Context<Self>) {
        self.chat_save();
        self.clear_chat(cx);
    }

    /// Shows a saved conversation that belongs to the open book, or lists it there after a merge.
    /// The one on screen is saved first, and a reply still running there is stopped.
    pub(super) fn chat_open(&mut self, id: String, cx: &mut Context<Self>) {
        if self.chat.current.as_deref() == Some(id.as_str()) {
            return;
        }
        self.chat_save();
        let (Some(dir), Some(page)) = (chat_store(), self.chat.book.clone()) else {
            return self.fail("Open a book to see its chats");
        };
        let conversation = match history::load(&dir, &id) {
            Ok(conversation) => conversation,
            Err(err) => return self.fail(format!("Could not open the chat: {err}")),
        };
        if conversation.book != page && !conversation.more_books.contains(&page) {
            return self.fail("That chat belongs to another book");
        }
        self.chat.end_process();
        self.show_record(conversation);
        cx.notify();
    }

    /// Deletes a saved conversation. Deleting the one on screen clears the page too, without saving it again.
    pub(super) fn chat_delete(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(dir) = chat_store() {
            if let Err(err) = history::delete(&dir, &id) {
                return self.fail(format!("Could not delete the chat: {err}"));
            }
        }
        self.chat.history.retain(|s| s.id != id);
        if self.chat.current.as_deref() == Some(id.as_str()) {
            self.clear_chat(cx);
        }
        cx.notify();
    }

    /// Clears the page and forgets the conversation on screen. Nothing is saved.
    fn clear_chat(&mut self, cx: &mut Context<Self>) {
        self.chat.reset();
        self.chat.input.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Saves the conversation on screen under its book, if it has anything in it and has a book.
    /// A chat with no book is not saved. A reply still streaming is saved as far as it has got.
    fn chat_save(&mut self) {
        if self.chat.transcript.items.is_empty() {
            return;
        }
        let (Some(dir), Some(book)) = (chat_store(), self.shown_book()) else {
            return;
        };
        self.chat.record_book.get_or_insert_with(|| book.clone());
        let id = self.chat.current.get_or_insert_with(history::new_id).clone();
        let mut transcript = self.chat.transcript.clone();
        transcript.finish();
        let conversation = Conversation {
            id,
            book,
            more_books: self.chat.more_books.clone(),
            updated: history::now_secs(),
            session_id: self.chat.session_id.clone(),
            fork: self.chat.fork,
            origin: self.chat.origin.clone(),
            transcript,
        };
        self.store_record(&dir, conversation);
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

/// Records that the pointer entered (`over`) or left message `i`. Leaving clears only when
/// `i` is the message shown, so entering the next message before leaving this one is kept.
/// Returns whether the state changed.
pub fn set_hover(hovered: &mut Option<usize>, i: usize, over: bool) -> bool {
    if over {
        if *hovered == Some(i) {
            return false;
        }
        *hovered = Some(i);
        true
    } else if *hovered == Some(i) {
        *hovered = None;
        true
    } else {
        false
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

    #[test]
    fn entering_the_next_message_before_leaving_the_first_keeps_the_next() {
        let mut hovered = None;
        assert!(set_hover(&mut hovered, 2, true));
        assert!(set_hover(&mut hovered, 3, true));
        assert!(!set_hover(&mut hovered, 2, false));
        assert_eq!(hovered, Some(3));
        assert!(set_hover(&mut hovered, 3, false));
        assert_eq!(hovered, None);
    }

    #[test]
    fn repeated_enter_or_leave_reports_no_change() {
        let mut hovered = None;
        assert!(set_hover(&mut hovered, 1, true));
        assert!(!set_hover(&mut hovered, 1, true));
        assert!(!set_hover(&mut hovered, 4, false));
        assert_eq!(hovered, Some(1));
    }
}
