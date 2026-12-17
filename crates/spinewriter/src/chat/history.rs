//! Saved conversations. Each one is a JSON file in the `chats` folder of the settings
//! folder, named by its id. A conversation belongs to a book (its `dc:identifier`) and
//! shows in that book's sidebar list. When the agent opens another book mid-chat the
//! conversation ends where it was, and a copy continues for the new book (a fork). When
//! the chat later returns to the first book, the copy is merged back into the original.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::transcript::{Item, Transcript, ToolStatus};

const FOLDER: &str = "chats";
/// How many characters of the first message the title keeps.
const TITLE_CHARS: usize = 48;
/// The notice left at the end of a conversation when the agent opens another book.
pub const FORK_NOTICE: &str = "Another book was opened, so this chat ended here.";

/// The conversation a copy was forked from, and how many items that conversation had
/// when the copy was made (the shared part, plus the notice that ended it). A copy's transcript
/// starts with the shared part, so merging back stores the copy's transcript as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub id: String,
    pub len: usize,
}

/// One saved conversation, as it is written to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    /// The `dc:identifier` of the book the conversation belongs to.
    /// Conversations saved before books were tracked have none, and show for no book.
    #[serde(default)]
    pub book: String,
    /// Other books the conversation also shows under, after a merge.
    #[serde(default)]
    pub more_books: Vec<String>,
    /// Seconds since the Unix epoch, when the conversation last changed.
    pub updated: u64,
    /// The CLI's session for this conversation, so it can be resumed.
    pub session_id: Option<String>,
    /// Whether the next CLI process resumes `session_id` as a fork, so the copy and its origin do not share turns.
    #[serde(default)]
    pub fork: bool,
    /// The conversation this one was forked from, if it is a copy.
    #[serde(default)]
    pub origin: Option<Origin>,
    pub transcript: Transcript,
}

/// What the sidebar shows for a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub book: String,
    /// Every book the conversation shows under: its own, then any it was merged into.
    pub books: Vec<String>,
    pub title: String,
    pub updated: u64,
}

impl Conversation {
    pub fn summary(&self) -> Summary {
        let mut books = vec![self.book.clone()];
        for book in &self.more_books {
            if !books.contains(book) {
                books.push(book.clone());
            }
        }
        Summary {
            id: self.id.clone(),
            book: self.book.clone(),
            books,
            title: title_of(&self.transcript),
            updated: self.updated,
        }
    }
}

/// The title: the first message, on one line and cut short.
pub fn title_of(transcript: &Transcript) -> String {
    let first = transcript.items.iter().find_map(|item| match item {
        Item::User(text) => Some(text.as_str()),
        _ => None,
    });
    let text = first.map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    if text.is_empty() {
        "New chat".into()
    } else if text.chars().count() <= TITLE_CHARS {
        text
    } else {
        let cut: String = text.chars().take(TITLE_CHARS).collect();
        format!("{cut}\u{2026}")
    }
}

/// The conversations that show under one book, in the order given.
pub fn for_book<'a>(all: &'a [Summary], book: &str) -> Vec<&'a Summary> {
    all.iter().filter(|s| s.books.iter().any(|b| b == book)).collect()
}

/// What happens to the chat on screen when the open book's identifier changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookChange {
    /// The same book (or still none): nothing changes.
    Same,
    /// The chat had no book and now has one: it stays on screen and is filed under it.
    Adopt,
    /// The agent opened the book its copy was forked from: the copy merges back into it.
    Merge,
    /// The agent opened another book mid-chat: the chat ends here and a copy continues for the new book.
    Fork,
    /// The user opened or closed a book: the chat is saved under its own book and the page is cleared.
    Fresh,
}

/// Decides what a change of book does. `merge_target` is true when the chat is a copy whose
/// origin is still unchanged and is filed under the book now open.
pub fn plan_book_change(
    chat_book: Option<&str>,
    key: Option<&str>,
    agent_opened: bool,
    has_messages: bool,
    merge_target: bool,
) -> BookChange {
    if chat_book == key {
        return BookChange::Same;
    }
    match (chat_book, key) {
        (None, Some(_)) => BookChange::Adopt,
        (Some(_), Some(_)) if agent_opened && has_messages => {
            if merge_target {
                BookChange::Merge
            } else {
                BookChange::Fork
            }
        }
        _ => BookChange::Fresh,
    }
}

/// The transcript as a copy starts with it: tools that were running count as done, and the
/// reply in progress is closed. The notice that ends the original is not included.
pub fn fork_snapshot(transcript: &Transcript) -> Transcript {
    let mut copy = transcript.clone();
    for item in &mut copy.items {
        if let Item::Tool { status, .. } = item {
            if *status == ToolStatus::Running {
                *status = ToolStatus::Done;
            }
        }
    }
    copy.finish();
    copy
}

/// The chats folder inside the settings folder.
pub fn folder(config: &Path) -> PathBuf {
    config.join(FOLDER)
}

/// A new conversation id: the time in nanoseconds. Ids are digits only, so they are safe in file names.
pub fn new_id() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    nanos.to_string()
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn file_for(dir: &Path, id: &str) -> io::Result<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a conversation id"));
    }
    Ok(dir.join(format!("{id}.json")))
}

/// Writes the conversation to the folder, creating the folder if needed.
pub fn save(dir: &Path, conversation: &Conversation) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let file = file_for(dir, &conversation.id)?;
    let text = serde_json::to_string_pretty(conversation).map_err(io::Error::other)?;
    fs::write(file, text)
}

/// Reads one conversation.
pub fn load(dir: &Path, id: &str) -> io::Result<Conversation> {
    let text = fs::read_to_string(file_for(dir, id)?)?;
    serde_json::from_str(&text).map_err(io::Error::other)
}

/// Lists every readable conversation, newest first. Files that do not read are skipped.
pub fn list(dir: &Path) -> Vec<Summary> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<Summary> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            let conversation: Conversation = serde_json::from_str(&text).ok()?;
            Some(conversation.summary())
        })
        .collect();
    found.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
    found
}

/// Removes a conversation's file. A file that is already gone is not an error.
pub fn delete(dir: &Path, id: &str) -> io::Result<()> {
    match fs::remove_file(file_for(dir, id)?) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spinewriter-history-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn conversation(id: &str, updated: u64, first: &str) -> Conversation {
        let mut transcript = Transcript::default();
        transcript.push_user(first);
        transcript.push_notice("reply");
        Conversation {
            id: id.into(),
            book: "urn:book:a".into(),
            more_books: Vec::new(),
            updated,
            session_id: Some("sess".into()),
            fork: false,
            origin: None,
            transcript,
        }
    }

    #[test]
    fn only_the_chats_of_the_given_book_are_picked() {
        let mut other = conversation("3", 30, "other book");
        other.book = "urn:book:b".into();
        let all = vec![conversation("2", 20, "mine").summary(), other.summary()];
        let mine: Vec<String> = for_book(&all, "urn:book:a").into_iter().map(|s| s.id.clone()).collect();
        assert_eq!(mine, vec!["2".to_string()]);
        assert!(for_book(&all, "urn:book:none").is_empty());
    }

    #[test]
    fn a_merged_conversation_shows_under_every_book_it_touched() {
        let mut merged = conversation("4", 40, "shared");
        merged.more_books = vec!["urn:book:b".into()];
        let all = vec![merged.summary()];
        assert_eq!(for_book(&all, "urn:book:a").len(), 1);
        assert_eq!(for_book(&all, "urn:book:b").len(), 1);
        assert!(for_book(&all, "urn:book:c").is_empty());
    }

    #[test]
    fn the_planner_covers_every_kind_of_book_change() {
        use BookChange::*;
        // Same book, or still none.
        assert_eq!(plan_book_change(Some("a"), Some("a"), true, true, true), Same);
        assert_eq!(plan_book_change(None, None, false, true, false), Same);
        // An unfiled chat gets a book.
        assert_eq!(plan_book_change(None, Some("a"), false, true, false), Adopt);
        // The agent opens another book: copy, or merge back into the origin.
        assert_eq!(plan_book_change(Some("a"), Some("b"), true, true, false), Fork);
        assert_eq!(plan_book_change(Some("a"), Some("b"), true, true, true), Merge);
        // The user opens a book, or the book is closed: fresh page.
        assert_eq!(plan_book_change(Some("a"), Some("b"), false, true, true), Fresh);
        assert_eq!(plan_book_change(Some("a"), None, true, true, false), Fresh);
        // Nothing to fork when the chat is empty.
        assert_eq!(plan_book_change(Some("a"), Some("b"), true, false, false), Fresh);
    }

    #[test]
    fn a_fork_keeps_the_shared_part_and_marks_running_tools_done() {
        let mut t = Transcript::default();
        t.push_user("add a heading");
        t.apply(crate::chat::events::ChatEvent::ToolCall { id: "t1".into(), name: "open_book".into(), summary: String::new() });
        let copy = fork_snapshot(&t);
        assert_eq!(copy.items.len(), 2);
        assert!(matches!(copy.items[1], Item::Tool { status: ToolStatus::Done, .. }));
    }

    #[test]
    fn a_conversation_round_trips_through_its_file() {
        let dir = temp_dir("round");
        let mut original = conversation("100", 5, "hello there");
        original.fork = true;
        original.origin = Some(Origin { id: "99".into(), len: 3 });
        original.more_books = vec!["urn:book:b".into()];
        save(&dir, &original).unwrap();
        assert_eq!(load(&dir, "100").unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_saved_before_forks_and_books_load_with_defaults() {
        let dir = temp_dir("old");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("5.json"),
            r#"{"id":"5","updated":1,"session_id":null,"transcript":{"items":[]}}"#,
        )
        .unwrap();
        let loaded = load(&dir, "5").unwrap();
        assert_eq!(loaded.book, "");
        assert!(!loaded.fork);
        assert!(loaded.origin.is_none());
        assert!(loaded.more_books.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_list_is_newest_first_and_skips_bad_files() {
        let dir = temp_dir("list");
        save(&dir, &conversation("1", 10, "older")).unwrap();
        save(&dir, &conversation("2", 20, "newer")).unwrap();
        fs::write(dir.join("broken.json"), "{ not json").unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();
        let ids: Vec<String> = list(&dir).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["2".to_string(), "1".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_lists_nothing() {
        assert!(list(&temp_dir("missing")).is_empty());
    }

    #[test]
    fn delete_removes_the_file_and_tolerates_a_missing_one() {
        let dir = temp_dir("delete");
        save(&dir, &conversation("7", 1, "bye")).unwrap();
        delete(&dir, "7").unwrap();
        assert!(load(&dir, "7").is_err());
        delete(&dir, "7").unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ids_that_are_not_digits_are_refused() {
        let dir = temp_dir("ids");
        assert!(load(&dir, "../escape").is_err());
        assert!(delete(&dir, "a/b").is_err());
        assert!(save(&dir, &conversation("", 0, "x")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn titles_use_the_first_message_and_are_cut_short() {
        assert_eq!(title_of(&Transcript::default()), "New chat");
        let mut t = Transcript::default();
        t.push_user("  add   a\nheading  ");
        assert_eq!(title_of(&t), "add a heading");
        let mut long = Transcript::default();
        long.push_user("x".repeat(100));
        let title = title_of(&long);
        assert_eq!(title.chars().count(), TITLE_CHARS + 1);
        assert!(title.ends_with('\u{2026}'));
    }
}
