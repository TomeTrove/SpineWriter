//! What the chat page shows: the messages, tool calls and errors of the conversation,
//! built up from the events the CLI sends.

use serde::{Deserialize, Serialize};

use super::events::ChatEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    /// A message the user sent.
    User(String),
    /// The assistant's reply. `streaming` is set while its text is still arriving.
    Assistant { text: String, streaming: bool },
    /// A tool the assistant called.
    Tool { id: String, name: String, summary: String, status: ToolStatus },
    /// Something that failed, shown in red.
    Error(String),
    /// Something to know that is not an error, such as a stopped reply.
    Notice(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub items: Vec<Item>,
}

impl Transcript {
    pub fn push_user(&mut self, text: impl Into<String>) {
        self.finish_reply();
        self.items.push(Item::User(text.into()));
    }

    pub fn push_error(&mut self, text: impl Into<String>) {
        self.finish_reply();
        self.items.push(Item::Error(text.into()));
    }

    pub fn push_notice(&mut self, text: impl Into<String>) {
        self.finish_reply();
        self.items.push(Item::Notice(text.into()));
    }

    /// Applies one event from the CLI. A session id is for the caller to keep, so it changes nothing here.
    pub fn apply(&mut self, event: ChatEvent) {
        match event {
            ChatEvent::Session(_) => {}
            ChatEvent::TextDelta(text) => {
                if self.streaming() {
                    if let Some(Item::Assistant { text: shown, .. }) = self.items.last_mut() {
                        shown.push_str(&text);
                    }
                } else {
                    self.items.push(Item::Assistant { text, streaming: true });
                }
            }
            ChatEvent::Text(full) => {
                if self.streaming() {
                    // The text streamed in: the complete block replaces it.
                    if let Some(Item::Assistant { text, .. }) = self.items.last_mut() {
                        *text = full;
                    }
                    self.finish_reply();
                } else if !self.last_reply_is(&full) {
                    // Not streamed: show it, unless it is the same reply again.
                    self.items.push(Item::Assistant { text: full, streaming: false });
                }
            }
            ChatEvent::ToolCall { id, name, summary } => {
                self.finish_reply();
                self.items.push(Item::Tool { id, name, summary, status: ToolStatus::Running });
            }
            ChatEvent::ToolResult { id, ok, .. } => {
                let found = self.items.iter_mut().rev().find_map(|item| match item {
                    Item::Tool { id: tool_id, status, .. } if *tool_id == id => Some(status),
                    _ => None,
                });
                if let Some(status) = found {
                    *status = if ok { ToolStatus::Done } else { ToolStatus::Failed };
                }
            }
            ChatEvent::Done { error } => {
                self.finish_reply();
                if let Some(message) = error {
                    self.items.push(Item::Error(message));
                }
            }
        }
    }

    /// Ends the reply in progress, and marks tools still running as failed. Used when the chat stops.
    pub fn finish(&mut self) {
        self.finish_reply();
        for item in &mut self.items {
            if let Item::Tool { status, .. } = item {
                if *status == ToolStatus::Running {
                    *status = ToolStatus::Failed;
                }
            }
        }
    }

    /// Whether the newest reply already has this text, so a whole block is not shown twice.
    fn last_reply_is(&self, text: &str) -> bool {
        match self.items.last() {
            Some(Item::Assistant { text: shown, .. }) => shown == text,
            _ => false,
        }
    }

    /// Closes the streamed reply, if one is open.
    fn finish_reply(&mut self) {
        if let Some(Item::Assistant { streaming, .. }) = self.items.last_mut() {
            *streaming = false;
        }
    }

    /// Whether the newest item is a reply still streaming in.
    pub fn streaming(&self) -> bool {
        matches!(self.items.last(), Some(Item::Assistant { streaming: true, .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(text: &str, streaming: bool) -> Item {
        Item::Assistant { text: text.into(), streaming }
    }

    #[test]
    fn deltas_build_one_streaming_reply_that_the_full_text_completes() {
        let mut t = Transcript::default();
        t.push_user("hi");
        t.apply(ChatEvent::TextDelta("Hel".into()));
        t.apply(ChatEvent::TextDelta("lo".into()));
        assert_eq!(t.items.last(), Some(&reply("Hello", true)));
        assert!(t.streaming());
        t.apply(ChatEvent::Text("Hello".into()));
        assert_eq!(t.items.last(), Some(&reply("Hello", false)));
        assert!(!t.streaming());
    }

    #[test]
    fn a_full_block_without_deltas_is_shown_once() {
        let mut t = Transcript::default();
        t.apply(ChatEvent::Text("Done.".into()));
        t.apply(ChatEvent::Text("Done.".into()));
        assert_eq!(t.items, vec![reply("Done.", false)]);
    }

    #[test]
    fn a_tool_call_is_paired_with_its_result() {
        let mut t = Transcript::default();
        t.apply(ChatEvent::TextDelta("Looking.".into()));
        t.apply(ChatEvent::ToolCall { id: "t1".into(), name: "get_book".into(), summary: "{}".into() });
        assert_eq!(t.items[1], Item::Tool { id: "t1".into(), name: "get_book".into(), summary: "{}".into(), status: ToolStatus::Running });
        assert!(!t.streaming(), "a tool closes the reply before it");
        t.apply(ChatEvent::ToolResult { id: "t1".into(), ok: true, text: "{}".into() });
        assert!(matches!(t.items[1], Item::Tool { status: ToolStatus::Done, .. }));
    }

    #[test]
    fn a_denied_tool_is_marked_failed() {
        let mut t = Transcript::default();
        t.apply(ChatEvent::ToolCall { id: "t2".into(), name: "guide".into(), summary: String::new() });
        t.apply(ChatEvent::ToolResult { id: "t2".into(), ok: false, text: "denied".into() });
        assert!(matches!(t.items[0], Item::Tool { status: ToolStatus::Failed, .. }));
    }

    #[test]
    fn a_result_error_shows_in_red_and_ends_the_reply() {
        let mut t = Transcript::default();
        t.apply(ChatEvent::TextDelta("partial".into()));
        t.apply(ChatEvent::Done { error: Some("Not logged in.".into()) });
        assert_eq!(t.items, vec![reply("partial", false), Item::Error("Not logged in.".into())]);
    }

    #[test]
    fn stopping_closes_the_reply_and_fails_running_tools() {
        let mut t = Transcript::default();
        t.apply(ChatEvent::ToolCall { id: "t3".into(), name: "insert_block".into(), summary: String::new() });
        t.apply(ChatEvent::TextDelta("Work".into()));
        t.finish();
        assert!(!t.streaming());
        assert!(matches!(t.items[0], Item::Tool { status: ToolStatus::Failed, .. }));
    }

    #[test]
    fn session_events_change_nothing_here() {
        let mut t = Transcript::default();
        t.apply(ChatEvent::Session("s".into()));
        assert!(t.items.is_empty());
    }
}
