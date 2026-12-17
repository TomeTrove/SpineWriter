//! Reads the CLI's stream-JSON output. Only the parts the chat shows are kept: the
//! session id, streamed text, tool calls and their results, and how a turn ended.
//! Everything else (thinking, rate limits, status lines, unknown types) is skipped,
//! so a newer CLI that adds events does not break the chat.

use serde_json::Value;

/// One thing the chat shows, read from a line of output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatEvent {
    /// The session the conversation is in. Sent once per process, and again when it is resumed.
    Session(String),
    /// A piece of text as it streams in.
    TextDelta(String),
    /// A whole text block, sent when the message is complete. It replaces any streamed text.
    Text(String),
    /// The model called a tool.
    ToolCall { id: String, name: String, summary: String },
    /// A tool finished.
    ToolResult { id: String, ok: bool, text: String },
    /// The turn ended. `error` is set when it failed.
    Done { error: Option<String> },
}

/// The events in one line of output. A line that is not JSON gives none.
pub fn parse(line: &str) -> Vec<ChatEvent> {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    match str_at(&value, "type") {
        Some("system") => match (str_at(&value, "subtype"), str_at(&value, "session_id")) {
            (Some("init"), Some(id)) => vec![ChatEvent::Session(id.to_string())],
            _ => Vec::new(),
        },
        Some("stream_event") => stream_event(&value["event"]),
        Some("assistant") => assistant(&value["message"]["content"]),
        Some("user") => tool_results(&value["message"]["content"]),
        Some("result") => {
            let error = value["is_error"].as_bool().unwrap_or(false).then(|| {
                str_at(&value, "result")
                    .filter(|text| !text.is_empty())
                    .unwrap_or("The turn ended with an error.")
                    .to_string()
            });
            vec![ChatEvent::Done { error }]
        }
        _ => Vec::new(),
    }
}

fn stream_event(event: &Value) -> Vec<ChatEvent> {
    if str_at(event, "type") != Some("content_block_delta") {
        return Vec::new();
    }
    let delta = &event["delta"];
    match (str_at(delta, "type"), str_at(delta, "text")) {
        (Some("text_delta"), Some(text)) if !text.is_empty() => vec![ChatEvent::TextDelta(text.to_string())],
        _ => Vec::new(),
    }
}

fn assistant(content: &Value) -> Vec<ChatEvent> {
    let mut events = Vec::new();
    for block in content.as_array().into_iter().flatten() {
        match str_at(block, "type") {
            Some("text") => {
                if let Some(text) = str_at(block, "text").filter(|t| !t.is_empty()) {
                    events.push(ChatEvent::Text(text.to_string()));
                }
            }
            Some("tool_use") => events.push(ChatEvent::ToolCall {
                id: str_at(block, "id").unwrap_or_default().to_string(),
                name: short_name(str_at(block, "name").unwrap_or("tool")),
                summary: summarize(&block["input"]),
            }),
            _ => {}
        }
    }
    events
}

fn tool_results(content: &Value) -> Vec<ChatEvent> {
    let mut events = Vec::new();
    for block in content.as_array().into_iter().flatten() {
        if str_at(block, "type") != Some("tool_result") {
            continue;
        }
        events.push(ChatEvent::ToolResult {
            id: str_at(block, "tool_use_id").unwrap_or_default().to_string(),
            ok: !block["is_error"].as_bool().unwrap_or(false),
            text: result_text(&block["content"]),
        });
    }
    events
}

/// A tool result's text. MCP results are a list of text blocks; a denial is a plain string.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks.iter().filter_map(|b| str_at(b, "text")).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// The tool's name without the server prefix: `mcp__spinewriter__get_book` is `get_book`.
pub fn short_name(name: &str) -> String {
    name.rsplit("__").next().unwrap_or(name).to_string()
}

/// A tool call's input on one short line, cut to a length the chat can show.
pub fn summarize(input: &Value) -> String {
    const LIMIT: usize = 80;
    let text = match input {
        Value::Null => String::new(),
        Value::Object(map) if map.is_empty() => String::new(),
        other => other.to_string(),
    };
    if text.chars().count() <= LIMIT {
        text
    } else {
        let cut: String = text.chars().take(LIMIT).collect();
        format!("{cut}\u{2026}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DELTA: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Calling both"}},"session_id":"s1"}"#;
    const THINKING: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}},"session_id":"s1"}"#;
    const INIT: &str = r#"{"type":"system","subtype":"init","cwd":"/tmp","session_id":"s1","tools":["Read"]}"#;
    const TOOL_USE: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"mcp__spinewriter__get_book","input":{}}]},"session_id":"s1"}"#;
    const TOOL_RESULT: &str = r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":[{"type":"text","text":"{\"title\":\"The Sample Book\"}"}]}]},"session_id":"s1"}"#;
    const DENIED: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"Permission to use mcp__claude_ai_Docs__guide has been denied.","is_error":true,"tool_use_id":"toolu_2"}]}}"#;
    const RESULT_OK: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"Done.","session_id":"s1","num_turns":1}"#;
    const RESULT_ERR: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Not logged in.","session_id":"s1"}"#;

    #[test]
    fn the_session_id_comes_from_init() {
        assert_eq!(parse(INIT), vec![ChatEvent::Session("s1".into())]);
    }

    #[test]
    fn streamed_text_is_a_delta_and_thinking_is_ignored() {
        assert_eq!(parse(DELTA), vec![ChatEvent::TextDelta("Calling both".into())]);
        assert!(parse(THINKING).is_empty());
    }

    #[test]
    fn a_tool_call_shows_its_short_name() {
        assert_eq!(
            parse(TOOL_USE),
            vec![ChatEvent::ToolCall { id: "toolu_1".into(), name: "get_book".into(), summary: String::new() }]
        );
    }

    #[test]
    fn a_tool_result_carries_its_text_from_either_content_form() {
        assert_eq!(
            parse(TOOL_RESULT),
            vec![ChatEvent::ToolResult { id: "toolu_1".into(), ok: true, text: "{\"title\":\"The Sample Book\"}".into() }]
        );
        assert_eq!(
            parse(DENIED),
            vec![ChatEvent::ToolResult {
                id: "toolu_2".into(),
                ok: false,
                text: "Permission to use mcp__claude_ai_Docs__guide has been denied.".into(),
            }]
        );
    }

    #[test]
    fn a_turn_ends_with_a_result() {
        assert_eq!(parse(RESULT_OK), vec![ChatEvent::Done { error: None }]);
        assert_eq!(parse(RESULT_ERR), vec![ChatEvent::Done { error: Some("Not logged in.".into()) }]);
    }

    #[test]
    fn unknown_and_broken_lines_are_ignored() {
        assert!(parse("").is_empty());
        assert!(parse("not json at all").is_empty());
        assert!(parse(r#"{"type":"rate_limit_event","rate_limit_info":{}}"#).is_empty());
        assert!(parse(r#"{"type":"future_thing","x":1}"#).is_empty());
        assert!(parse(r#"{"type":"assistant"}"#).is_empty());
    }

    #[test]
    fn long_tool_input_is_cut_for_display() {
        let long = serde_json::json!({ "text": "x".repeat(200) });
        let shown = summarize(&long);
        assert!(shown.ends_with('\u{2026}'));
        assert!(shown.chars().count() <= 81);
    }

    #[test]
    fn captured_output_parses_in_order() {
        // A tool turn as the CLI wrote it: thinking, text, a tool call, its result, a final text and the result.
        let lines = [INIT, THINKING, DELTA, TOOL_USE, TOOL_RESULT, RESULT_OK];
        let events: Vec<ChatEvent> = lines.iter().flat_map(|l| parse(l)).collect();
        assert_eq!(events.len(), 5);
        assert!(matches!(events[0], ChatEvent::Session(_)));
        assert!(matches!(events[1], ChatEvent::TextDelta(_)));
        assert!(matches!(events[2], ChatEvent::ToolCall { .. }));
        assert!(matches!(events[3], ChatEvent::ToolResult { ok: true, .. }));
        assert_eq!(events[4], ChatEvent::Done { error: None });
    }
}
