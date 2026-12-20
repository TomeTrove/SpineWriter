//! The tools the MCP server offers: their names and schemas, how a call's
//! arguments become an [`Op`], and how a reply is written as text. Book tools map
//! straight onto the script API's requests, so an assistant and a script change
//! the book in the same way.

use serde_json::{json, Map, Value};
use spine_script::{Reply, Request};

/// A tool call, parsed. The window carries out everything except `Reference`,
/// which the server answers itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    GetBook,
    /// The last `lines` lines of the Output panel.
    Output { lines: usize },
    /// A book request: reading or changing files, blocks, or metadata.
    Apply(Request),
    ListScripts,
    ReadScript(String),
    WriteScript { name: String, source: String },
    CheckScript(String),
    /// Runs a script from the scripts folder (`name`) or the given source. `timeout_s`
    /// is how long the call waits before it reports the script as still running.
    RunScript { name: Option<String>, source: Option<String>, timeout_s: u64 },
    StopScript,
    /// The scripting guide.
    Reference,
    SaveBook { path: Option<String>, overwrite: bool },
    OpenBook { path: String, discard: bool },
    NewBook { discard: bool },
    ValidateBook,
}

impl Op {
    /// Whether the call changes the book or the scripts. Such calls are refused while a
    /// script runs, because the script is changing the book.
    pub fn changes(&self) -> bool {
        match self {
            Op::Apply(request) => !is_read(request),
            Op::WriteScript { .. } | Op::SaveBook { .. } | Op::OpenBook { .. } | Op::NewBook { .. } => true,
            Op::ValidateBook => true,
            _ => false,
        }
    }
}

/// Requests that only read the book.
pub fn is_read(request: &Request) -> bool {
    matches!(
        request,
        Request::Files | Request::Exists(_) | Request::ReadText(_) | Request::Blocks(_) | Request::Meta
    )
}

/// A short line for the Output panel that says what a change did.
pub fn describe(request: &Request) -> String {
    match request {
        Request::WriteText(h, _) => format!("write_file {h}"),
        Request::Create(h, _) => format!("create_file {h}"),
        Request::Copy(from, to) => format!("copy_file {from} -> {to}"),
        Request::Move(from, to) => format!("move_file {from} -> {to}"),
        Request::Delete(h) => format!("delete_file {h}"),
        Request::MoveChapter(h, at) => format!("move_chapter {h} to {at}"),
        Request::SetBlockText(h, at, _) => format!("set_block_text {h} block {at}"),
        Request::InsertBlock(h, at, kind, _) => format!("insert_block {h} block {at} ({kind})"),
        Request::DeleteBlock(h, at) => format!("delete_block {h} block {at}"),
        Request::ReplaceText(h, from, to) => format!("replace_text {h}: {from:?} -> {to:?}"),
        Request::ReplaceRegex(h, pattern, to) => format!("replace_regex {h}: {pattern:?} -> {to:?}"),
        Request::SetMeta(field, _) => format!("set_metadata {field}"),
        other => format!("{other:?}"),
    }
}

/// The reply as the text a tool returns. Text and file contents come back as they are;
/// lists and maps come back as JSON.
pub fn reply_text(reply: Reply) -> String {
    match reply {
        Reply::Unit => "ok".into(),
        Reply::Bool(b) => b.to_string(),
        Reply::Count(n) => json!({ "count": n }).to_string(),
        Reply::Text(text) => text,
        Reply::Files(files) => Value::Array(
            files.iter().map(|f| json!({ "path": f.path, "kind": f.kind })).collect(),
        )
        .to_string(),
        Reply::Blocks(blocks) => Value::Array(
            blocks.iter().map(|b| json!({ "kind": b.kind, "level": b.level, "text": b.text })).collect(),
        )
        .to_string(),
        Reply::Meta(pairs) => {
            let map: Map<String, Value> = pairs.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
            Value::Object(map).to_string()
        }
        Reply::Int(n) => n.to_string(),
        Reply::Float(x) => x.to_string(),
    }
}

// -- parsing ----------------------------------------------------------------

fn text_arg(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{key} is required and must be text"))
}

fn optional_text(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn index_arg(args: &Value, key: &str) -> Result<usize, String> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| format!("{key} is required and must be a whole number, counting from 0"))
}

fn flag(args: &Value, key: &str) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// Turns a tool name and its arguments into an [`Op`].
pub fn parse(name: &str, args: &Value) -> Result<Op, String> {
    let op = match name {
        "get_book" => Op::GetBook,
        "get_output" => Op::Output {
            lines: args.get("lines").and_then(Value::as_u64).map_or(50, |n| n.clamp(1, 1000) as usize),
        },
        "list_files" => Op::Apply(Request::Files),
        "read_file" => Op::Apply(Request::ReadText(text_arg(args, "path")?)),
        "get_blocks" => Op::Apply(Request::Blocks(text_arg(args, "path")?)),
        "get_metadata" => Op::Apply(Request::Meta),
        "write_file" => Op::Apply(Request::WriteText(text_arg(args, "path")?, text_arg(args, "text")?)),
        "create_file" => Op::Apply(Request::Create(text_arg(args, "path")?, text_arg(args, "text")?)),
        "copy_file" => Op::Apply(Request::Copy(text_arg(args, "from")?, text_arg(args, "to")?)),
        "move_file" => Op::Apply(Request::Move(text_arg(args, "from")?, text_arg(args, "to")?)),
        "delete_file" => Op::Apply(Request::Delete(text_arg(args, "path")?)),
        "move_chapter" => Op::Apply(Request::MoveChapter(text_arg(args, "path")?, index_arg(args, "position")?)),
        "set_block_text" => Op::Apply(Request::SetBlockText(
            text_arg(args, "path")?,
            index_arg(args, "index")?,
            text_arg(args, "text")?,
        )),
        "insert_block" => Op::Apply(Request::InsertBlock(
            text_arg(args, "path")?,
            index_arg(args, "index")?,
            text_arg(args, "kind")?,
            text_arg(args, "text")?,
        )),
        "delete_block" => Op::Apply(Request::DeleteBlock(text_arg(args, "path")?, index_arg(args, "index")?)),
        "replace_text" => Op::Apply(Request::ReplaceText(
            text_arg(args, "path")?,
            text_arg(args, "from")?,
            text_arg(args, "to")?,
        )),
        "replace_regex" => Op::Apply(Request::ReplaceRegex(
            text_arg(args, "path")?,
            text_arg(args, "pattern")?,
            text_arg(args, "replacement")?,
        )),
        "set_metadata" => Op::Apply(Request::SetMeta(text_arg(args, "field")?, text_arg(args, "value")?)),
        "scripting_reference" => Op::Reference,
        "list_scripts" => Op::ListScripts,
        "read_script" => Op::ReadScript(text_arg(args, "name")?),
        "write_script" => Op::WriteScript {
            name: text_arg(args, "name")?,
            source: text_arg(args, "source")?,
        },
        "check_script" => Op::CheckScript(text_arg(args, "source")?),
        "run_script" => {
            let name = optional_text(args, "name");
            let source = optional_text(args, "source");
            if name.is_some() == source.is_some() {
                return Err("run_script needs exactly one of name or source".into());
            }
            let timeout_s = args.get("timeout_s").and_then(Value::as_u64).unwrap_or(60).clamp(1, 600);
            Op::RunScript { name, source, timeout_s }
        }
        "stop_script" => Op::StopScript,
        "save_book" => Op::SaveBook {
            path: optional_text(args, "path"),
            overwrite: flag(args, "overwrite"),
        },
        "open_book" => Op::OpenBook {
            path: text_arg(args, "path")?,
            discard: flag(args, "discard_changes"),
        },
        "new_book" => Op::NewBook { discard: flag(args, "discard_changes") },
        "validate_book" => Op::ValidateBook,
        other => return Err(format!("unknown tool {other}")),
    };
    Ok(op)
}

// -- the tool list ----------------------------------------------------------

fn string(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn number(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "description": description })
}

fn boolean(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

/// One tool's entry in `tools/list`.
fn tool(name: &str, description: &str, fields: Vec<(&str, Value)>, required: &[&str], read_only: bool) -> Value {
    let properties: Map<String, Value> = fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
        "annotations": { "readOnlyHint": read_only },
    })
}

const PATH: &str = "Path of a chapter or file, relative to the book's OEBPS folder, for example text/chapter-1.xhtml.";

/// Every tool, for `tools/list`.
pub fn list() -> Vec<Value> {
    vec![
        tool("get_book", "The open book: title, file, whether it has unsaved changes, and the running script.", vec![], &[], true),
        tool(
            "get_output",
            "The last lines of the Output panel: script output and messages.",
            vec![("lines", number("How many lines, up to 1000. Default 50."))],
            &[],
            true,
        ),
        tool("list_files", "Every chapter and asset in the book, as {path, kind}.", vec![], &[], true),
        tool("read_file", "The text of a file. A chapter is returned as its XHTML.", vec![("path", string(PATH))], &["path"], true),
        tool(
            "get_blocks",
            "The blocks of a chapter in order, as {kind, level, text}. Block numbers start at 0 and are used by the block tools.",
            vec![("path", string(PATH))],
            &["path"],
            true,
        ),
        tool("get_metadata", "The book's metadata: title, authors, language, publisher, description, date, rights, identifier.", vec![], &[], true),
        tool(
            "write_file",
            "Replaces a file's content. A chapter's text must be XHTML; other files are stored as written. Changes stay unsaved.",
            vec![("path", string(PATH)), ("text", string("The new content."))],
            &["path", "text"],
            false,
        ),
        tool(
            "create_file",
            "Creates a file. A path ending in .xhtml makes a chapter (its text must be XHTML); anything else an asset.",
            vec![("path", string(PATH)), ("text", string("The content."))],
            &["path", "text"],
            false,
        ),
        tool(
            "copy_file",
            "Copies a chapter or asset to a new path.",
            vec![("from", string(PATH)), ("to", string("The new path."))],
            &["from", "to"],
            false,
        ),
        tool(
            "move_file",
            "Renames or moves a chapter or asset, and updates the cover, stylesheets and table of contents. Links inside other chapters are not rewritten; use replace_text for those.",
            vec![("from", string(PATH)), ("to", string("The new path."))],
            &["from", "to"],
            false,
        ),
        tool("delete_file", "Deletes a chapter or asset.", vec![("path", string(PATH))], &["path"], false),
        tool(
            "move_chapter",
            "Moves a chapter to a new place in reading order.",
            vec![("path", string(PATH)), ("position", number("The new place, counting from 0."))],
            &["path", "position"],
            false,
        ),
        tool(
            "set_block_text",
            "Replaces the text of a paragraph, heading, quote, list item or code block. Inline formatting in that block is removed.",
            vec![("path", string(PATH)), ("index", number("Block number, from get_blocks.")), ("text", string("The new text."))],
            &["path", "index", "text"],
            false,
        ),
        tool(
            "insert_block",
            "Inserts a block into a chapter.",
            vec![
                ("path", string(PATH)),
                ("index", number("Where to insert it. Blocks after it move down.")),
                ("kind", string("paragraph, heading1 to heading6, quote or code")),
                ("text", string("The text.")),
            ],
            &["path", "index", "kind", "text"],
            false,
        ),
        tool(
            "delete_block",
            "Removes a block from a chapter.",
            vec![("path", string(PATH)), ("index", number("Block number, from get_blocks."))],
            &["path", "index"],
            false,
        ),
        tool(
            "replace_text",
            "Replaces every match of a text in a chapter. Matches are found within one run of text, so text split by formatting is not matched. Returns the count.",
            vec![("path", string(PATH)), ("from", string("Text to find.")), ("to", string("Replacement text."))],
            &["path", "from", "to"],
            false,
        ),
        tool(
            "replace_regex",
            "Replaces every match of a regular expression in a chapter. The replacement may use $1 and so on. Returns the count.",
            vec![
                ("path", string(PATH)),
                ("pattern", string("Regular expression (Rust regex syntax).")),
                ("replacement", string("Replacement text; $1 refers to the first group.")),
            ],
            &["path", "pattern", "replacement"],
            false,
        ),
        tool(
            "set_metadata",
            "Sets one metadata field. Authors are separated by semicolons. Empty clears an optional field.",
            vec![
                ("field", string("title, authors, language, publisher, description, date, rights or identifier.")),
                ("value", string("The new value.")),
            ],
            &["field", "value"],
            false,
        ),
        tool(
            "scripting_reference",
            "The guide to writing SpineWriter scripts: the functions available, their arguments, and an example. Read it before writing a script.",
            vec![],
            &[],
            true,
        ),
        tool("list_scripts", "The scripts in the scripts folder.", vec![], &[], true),
        tool("read_script", "The source of a script.", vec![("name", string("Script id: a file name such as tidy.rhai, or a file in a package such as tidy/util.rhai."))], &["name"], true),
        tool(
            "write_script",
            "Saves a script (creates or replaces it). Refused if the script has unsaved edits in the editor. Reports whether the script compiles.",
            vec![("name", string("Script id ending in .rhai: tidy.rhai, or tidy/util.rhai for a file in package tidy. Folders are created as needed.")), ("source", string("The script source."))],
            &["name", "source"],
            false,
        ),
        tool("check_script", "Checks that a script compiles, without running it.", vec![("source", string("The script source."))], &["source"], true),
        tool(
            "run_script",
            "Runs a script against the open book, given by name or as source. A package name (tidy) runs its main file. Changes are left unsaved. Waits up to timeout_s seconds for it to finish, then reports it as running; use get_output and stop_script for those.",
            vec![
                ("name", string("A script id in the scripts folder, or a package name.")),
                ("source", string("Script source to run without saving it.")),
                ("timeout_s", number("How long to wait, 1 to 600 seconds. Default 60.")),
            ],
            &[],
            false,
        ),
        tool("stop_script", "Stops the running script at its next step. Changes made so far stay unsaved.", vec![], &[], false),
        tool(
            "save_book",
            "Saves the book to an .epub file. Without a path it saves to the file the book was opened from. Writing over another existing file needs overwrite:true.",
            vec![("path", string("Path ending in .epub. Optional when the book has a file.")), ("overwrite", boolean("Allow replacing an existing file."))],
            &[],
            false,
        ),
        tool(
            "open_book",
            "Opens an .epub file in place of the current book. Refused if the current book has unsaved changes, unless discard_changes is true.",
            vec![("path", string("Path of the .epub file.")), ("discard_changes", boolean("Open even though the current book has unsaved changes."))],
            &["path"],
            false,
        ),
        tool(
            "new_book",
            "Starts a new, untitled book in place of the current one. Refused if the current book has unsaved changes, unless discard_changes is true.",
            vec![("discard_changes", boolean("Start even though the current book has unsaved changes."))],
            &[],
            false,
        ),
        tool("validate_book", "Checks the book with epubcheck and returns the problems found. Needs epubcheck to be installed.", vec![], &[], true),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use spine_script::{BlockEntry, FileEntry};

    #[test]
    fn book_tools_map_onto_script_requests() {
        assert_eq!(
            parse("write_file", &json!({"path": "text/a.xhtml", "text": "<p/>"})),
            Ok(Op::Apply(Request::WriteText("text/a.xhtml".into(), "<p/>".into())))
        );
        assert_eq!(
            parse("insert_block", &json!({"path": "p", "index": 2, "kind": "quote", "text": "t"})),
            Ok(Op::Apply(Request::InsertBlock("p".into(), 2, "quote".into(), "t".into())))
        );
        assert_eq!(parse("list_files", &json!({})), Ok(Op::Apply(Request::Files)));
    }

    #[test]
    fn missing_or_mistyped_arguments_are_named() {
        assert_eq!(parse("read_file", &json!({})), Err("path is required and must be text".into()));
        assert!(parse("delete_block", &json!({"path": "p", "index": -1})).is_err());
        assert!(parse("move_chapter", &json!({"path": "p", "position": "2"})).is_err());
    }

    #[test]
    fn run_script_takes_exactly_one_of_name_or_source() {
        assert!(parse("run_script", &json!({})).is_err());
        assert!(parse("run_script", &json!({"name": "a.rhai", "source": "print(1);"})).is_err());
        assert_eq!(
            parse("run_script", &json!({"name": "a.rhai"})),
            Ok(Op::RunScript { name: Some("a.rhai".into()), source: None, timeout_s: 60 })
        );
    }

    #[test]
    fn run_script_timeout_is_clamped() {
        let op = parse("run_script", &json!({"source": "x", "timeout_s": 99999})).unwrap();
        assert_eq!(op, Op::RunScript { name: None, source: Some("x".into()), timeout_s: 600 });
    }

    #[test]
    fn unknown_tools_are_refused() {
        assert_eq!(parse("launch_missiles", &json!({})), Err("unknown tool launch_missiles".into()));
    }

    #[test]
    fn reads_and_writes_are_told_apart() {
        assert!(!Op::Apply(Request::ReadText("a".into())).changes());
        assert!(Op::Apply(Request::Delete("a".into())).changes());
        assert!(!Op::GetBook.changes());
        assert!(Op::SaveBook { path: None, overwrite: false }.changes());
        assert!(!Op::StopScript.changes());
    }

    #[test]
    fn replies_read_as_text_or_json() {
        assert_eq!(reply_text(Reply::Unit), "ok");
        assert_eq!(reply_text(Reply::Count(3)), r#"{"count":3}"#);
        assert_eq!(reply_text(Reply::Text("<p/>".into())), "<p/>");
        let files = Reply::Files(vec![FileEntry { path: "text/a.xhtml".into(), kind: "chapter" }]);
        // Compared as parsed JSON, so the order of keys does not matter.
        let parsed = |reply| -> Value { serde_json::from_str(&reply_text(reply)).unwrap() };
        assert_eq!(parsed(files), json!([{"kind": "chapter", "path": "text/a.xhtml"}]));
        let blocks = Reply::Blocks(vec![BlockEntry { kind: "heading".into(), level: 1, text: "Hi".into() }]);
        assert_eq!(parsed(blocks), json!([{"kind": "heading", "level": 1, "text": "Hi"}]));
    }

    #[test]
    fn every_listed_tool_parses_by_name() {
        // Each listed tool must be known to parse, so the list and the parser cannot drift apart.
        for entry in list() {
            let name = entry["name"].as_str().unwrap();
            let result = parse(name, &json!({}));
            if let Err(err) = result {
                assert!(!err.starts_with("unknown tool"), "{name} is listed but not parsed: {err}");
            }
        }
    }
}
