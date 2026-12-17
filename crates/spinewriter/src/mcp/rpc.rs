//! The JSON-RPC 2.0 side of MCP: `initialize`, `ping`, `tools/list` and `tools/call`.
//! It knows nothing about the window; tool calls go to a [`Backend`].

use serde_json::{json, Value};

use super::tools;

/// Protocol versions the server can speak, newest first. A client asking for one
/// of these gets it back; any other asks for the newest.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Shown to the client when it connects, next to the tool list.
const INSTRUCTIONS: &str = "Reads and changes the EPUB open in SpineWriter. Paths are relative to the \
book's OEBPS folder, for example text/chapter-1.xhtml. Changes stay unsaved in the app until save_book is \
called. Call scripting_reference before writing scripts.";

/// Runs tool calls for the server.
pub trait Backend {
    /// Runs the named tool. `Ok` is the text of the result; `Err` is shown to the
    /// client as a failed tool call, with the message as its text.
    fn call_tool(&self, name: &str, args: &Value) -> Result<String, String>;
}

/// Answers one JSON-RPC message. Returns the reply as JSON text, or `None` when the
/// message is a notification (it has no `id`) and needs no reply.
pub fn handle(body: &str, backend: &dyn Backend) -> Option<String> {
    let message: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(err) => return Some(error_reply(Value::Null, -32700, &format!("parse error: {err}"))),
    };
    let Some(object) = message.as_object() else {
        return Some(error_reply(Value::Null, -32600, "expected a JSON object"));
    };
    let Some(id) = object.get("id").cloned() else {
        // Notifications, such as notifications/initialized, are not answered.
        return None;
    };
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return Some(error_reply(id, -32600, "missing method"));
    };
    let params = object.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::list() })),
        "tools/call" => Ok(call(&params, backend)),
        other => Err((-32601, format!("method not found: {other}"))),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
        Err((code, message)) => error_reply(id, code, &message),
    })
}

fn error_reply(id: Value, code: i64, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

fn initialize(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
    let version = if PROTOCOL_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSIONS[0] };
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "SpineWriter", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

/// A tool call's result: the text, and whether it is an error.
fn call(params: &Value, backend: &dyn Backend) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let (text, is_error) = match backend.call_tool(name, &args) {
        Ok(text) => (text, false),
        Err(message) => (message, true),
    };
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;

    impl Backend for Fake {
        fn call_tool(&self, name: &str, args: &Value) -> Result<String, String> {
            match name {
                "echo" => Ok(args.to_string()),
                _ => Err(format!("no tool {name}")),
            }
        }
    }

    fn reply(body: &str) -> Value {
        serde_json::from_str(&handle(body, &Fake).expect("a reply")).expect("json")
    }

    #[test]
    fn initialize_echoes_a_known_version_and_offers_tools() {
        let r = reply(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#);
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        assert_eq!(r["result"]["serverInfo"]["name"], "SpineWriter");
    }

    #[test]
    fn an_unknown_version_gets_the_newest() {
        let r = reply(r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#);
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert_eq!(r["id"], "a");
    }

    #[test]
    fn notifications_get_no_reply() {
        assert!(handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &Fake).is_none());
    }

    #[test]
    fn ping_and_tools_list_have_results() {
        assert_eq!(reply(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#)["result"], json!({}));
        let list = reply(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#);
        assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "read_file"));
    }

    #[test]
    fn tool_calls_return_text_and_failures_are_marked() {
        let ok = reply(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"echo","arguments":{"a":1}}}"#);
        assert_eq!(ok["result"]["isError"], false);
        assert_eq!(ok["result"]["content"][0]["text"], r#"{"a":1}"#);
        let bad = reply(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"nope"}}"#);
        assert_eq!(bad["result"]["isError"], true);
        assert_eq!(bad["result"]["content"][0]["text"], "no tool nope");
    }

    #[test]
    fn protocol_errors_use_json_rpc_codes() {
        let parse = reply("{not json");
        assert_eq!(parse["error"]["code"], -32700);
        let unknown = reply(r#"{"jsonrpc":"2.0","id":6,"method":"nothing/here"}"#);
        assert_eq!(unknown["error"]["code"], -32601);
        assert_eq!(unknown["id"], 6);
    }
}
