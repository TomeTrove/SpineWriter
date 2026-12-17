//! A stdio bridge to SpineWriter's MCP server. Clients that start a program and talk
//! to it over stdin and stdout (Claude Desktop, for one) run this. It reads each
//! message from stdin, sends it to the running app over localhost, and prints the
//! app's reply on stdout. The app's address and token come from `mcp.txt` in the
//! settings folder, which the app writes.

use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

/// Shown when the app cannot be reached.
const NOT_RUNNING: &str =
    "SpineWriter is not running, or its MCP server is off. Turn it on in Settings > MCP server, then try again.";

fn main() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = forward(&line) {
            if writeln!(stdout, "{reply}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
}

/// Sends one message and returns the reply to print, if the message gets one.
fn forward(message: &str) -> Option<String> {
    match post(message) {
        // Notifications are answered with 202 and no body.
        Ok((202, _)) => None,
        Ok((status, body)) if (200..300).contains(&status) => {
            (!body.trim().is_empty()).then_some(body)
        }
        Ok((status, body)) => failure(message, &format!("HTTP {status}: {}", body.trim())),
        Err(err) => failure(message, &err),
    }
}

/// A JSON-RPC error for a request that could not be carried out. A notification gets no reply.
fn failure(message: &str, detail: &str) -> Option<String> {
    let id = serde_json::from_str::<Value>(message).ok()?.get("id")?.clone();
    Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": detail } }).to_string())
}

/// Posts one message to the app. Returns the status and the body.
fn post(message: &str) -> Result<(u16, String), String> {
    let (port, token) = read_discovery()?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|_| NOT_RUNNING.to_string())?;
    // A script run can take up to ten minutes before the app answers.
    stream
        .set_read_timeout(Some(Duration::from_secs(15 * 60)))
        .map_err(|e| e.to_string())?;
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    );
    stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    parse_response(&raw)
}

/// Splits a raw HTTP response into its status and body.
fn parse_response(raw: &str) -> Result<(u16, String), String> {
    let (head, body) = raw.split_once("\r\n\r\n").ok_or("the app sent an incomplete reply")?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("the app sent a reply that is not HTTP")?;
    Ok((status, body.to_string()))
}

/// The port and token the app wrote to `mcp.txt`.
fn read_discovery() -> Result<(u16, String), String> {
    let dir = config_dir().ok_or("there is no settings folder")?;
    let text = fs::read_to_string(dir.join("mcp.txt")).map_err(|_| NOT_RUNNING.to_string())?;
    let mut port = None;
    let mut token = None;
    for line in text.lines() {
        match line.trim().split_once('=') {
            Some(("port", value)) => port = value.trim().parse::<u16>().ok(),
            Some(("token", value)) if !value.trim().is_empty() => token = Some(value.trim().to_string()),
            _ => {}
        }
    }
    match (port, token) {
        (Some(port), Some(token)) => Ok((port, token)),
        _ => Err(NOT_RUNNING.to_string()),
    }
}

/// The settings folder: the same place the app uses. `SPINEWRITER_CONFIG_DIR` overrides it.
fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SPINEWRITER_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("SpineWriter"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support/SpineWriter"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|dir| dir.join("spinewriter"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_splits_into_status_and_body() {
        let raw = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(parse_response(raw), Ok((200, "{}".to_string())));
        assert_eq!(parse_response("HTTP/1.1 202 Accepted\r\n\r\n"), Ok((202, String::new())));
    }

    #[test]
    fn a_broken_reply_is_an_error() {
        assert!(parse_response("nothing here").is_err());
    }

    #[test]
    fn a_failed_request_with_an_id_gets_an_error_reply() {
        let reply = failure(r#"{"jsonrpc":"2.0","id":7,"method":"tools/list"}"#, "down").unwrap();
        let value: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(value["id"], 7);
        assert_eq!(value["error"]["code"], -32000);
    }

    #[test]
    fn a_failed_notification_gets_no_reply() {
        assert!(failure(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, "down").is_none());
    }
}
