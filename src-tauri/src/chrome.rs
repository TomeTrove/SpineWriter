//! Chrome driven over the DevTools Protocol, for scripts that scrape web pages. Scripts only send
//! requests (see src/lib/scripts/chrome.ts); the browser is started or reached from here. One
//! browser session is open at a time, and every connection is to 127.0.0.1 (no TLS).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{connect, Message, WebSocket};

/// How long to wait for Chrome to write its DevTools port after launch.
const LAUNCH_WAIT: Duration = Duration::from_secs(15);

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// One page (a DevTools target) and its socket.
struct Page {
    /// The DevTools target id, used to close the page over HTTP.
    target_id: String,
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

impl Page {
    /// Sends one command and waits for its reply. Events that arrive meanwhile are skipped.
    fn call(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.socket
            .send(Message::Text(json!({ "id": id, "method": method, "params": params }).to_string().into()))
            .map_err(err)?;
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() > deadline {
                return Err(format!("{method} did not finish in time"));
            }
            match self.socket.read() {
                Ok(Message::Text(text)) => {
                    let reply: Value = serde_json::from_str(text.as_str()).map_err(err)?;
                    if reply["id"].as_u64() != Some(id) {
                        continue;
                    }
                    if let Some(error) = reply.get("error") {
                        let message = error["message"].as_str().unwrap_or("Chrome returned an error");
                        return Err(format!("{method}: {message}"));
                    }
                    return Ok(reply.get("result").cloned().unwrap_or(Value::Null));
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(e) => return Err(err(e)),
            }
        }
    }
}

/// The browser session: the port it listens on, the process and profile when this app started it,
/// and the pages opened in it.
pub struct Session {
    port: u16,
    child: Option<Child>,
    profile: Option<PathBuf>,
    /// A named profile is kept when the browser closes; a temporary one is removed.
    persistent: bool,
    pages: HashMap<String, Page>,
    next_page: u64,
}

/// The one open session, if any.
#[derive(Default)]
pub struct ChromeState(pub Mutex<Option<Session>>);

/// The text of the request body from a raw HTTP reply, when Chrome answered with 200.
pub fn parse_http_body(raw: &str) -> Result<String, String> {
    let (head, body) = raw.split_once("\r\n\r\n").ok_or("Chrome sent an incomplete reply")?;
    let status = head.lines().next().unwrap_or("");
    if !status.contains(" 200") {
        return Err(format!("Chrome refused the request: {status}"));
    }
    Ok(body.to_string())
}

/// The DevTools port from the file Chrome writes when it starts (its first line).
pub fn parse_active_port(text: &str) -> Option<u16> {
    text.lines().next()?.trim().parse().ok()
}

/// Escapes a URL for the query part of a DevTools request, leaving URL punctuation as it is.
pub fn encode_query(url: &str) -> String {
    url.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~:/?#&=%+@".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Where Chrome may be installed, most preferred first. A custom path, when given, comes first.
pub fn chrome_candidates(custom: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !custom.trim().is_empty() {
        out.push(PathBuf::from(custom.trim()));
    }
    let env = |name: &str| std::env::var(name).ok().map(PathBuf::from);
    if cfg!(target_os = "windows") {
        for base in [env("ProgramFiles"), env("ProgramFiles(x86)"), env("LOCALAPPDATA")].into_iter().flatten() {
            out.push(base.join(r"Google\Chrome\Application\chrome.exe"));
        }
        for base in [env("ProgramFiles"), env("ProgramFiles(x86)")].into_iter().flatten() {
            out.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
        }
    } else if cfg!(target_os = "macos") {
        out.push(PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"));
    } else {
        for name in ["google-chrome", "chromium"] {
            if let Some(found) = on_path(name) {
                out.push(found);
            }
        }
    }
    out
}

/// The full path of a program on the PATH, if there is one.
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths).map(|dir| dir.join(name)).find(|p| p.is_file())
    })
}

/// The browser to start: the first candidate that exists.
fn find_chrome(custom: &str) -> Result<PathBuf, String> {
    if !custom.trim().is_empty() {
        let path = PathBuf::from(custom.trim());
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!("The Chrome path in Settings does not exist: {}", path.display()))
        };
    }
    chrome_candidates("")
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| "Chrome was not found. Set its location in Settings > General.".to_string())
}

/// One request to Chrome's HTTP endpoint on loopback, returning the body.
fn http(port: u16, method: &str, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("Chrome is not answering on port {port}: {e}"))?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).map_err(err)?;
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").map_err(err)?;
    let raw = read_reply(&mut stream)?;
    parse_http_body(&raw)
}

/// Whether the reply in `buf` is complete: its body has arrived by Content-Length, or its last
/// chunk has. A reply with neither is complete when the connection closes.
pub fn reply_complete(buf: &[u8]) -> bool {
    let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
    let body = &buf[pos + 4..];
    if head.contains("transfer-encoding: chunked") {
        return body.ends_with(b"0\r\n\r\n");
    }
    match head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        Some(length) => body.len() >= length,
        None => false,
    }
}

/// The data of a chunked body (the sizes and framing removed).
pub fn dechunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(line_end) = rest.windows(2).position(|w| w == b"\r\n") {
        let size_text = String::from_utf8_lossy(&rest[..line_end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        let start = line_end + 2;
        let end = (start + size).min(rest.len());
        out.extend_from_slice(&rest[start..end]);
        rest = &rest[(end + 2).min(rest.len())..];
    }
    out
}

/// Reads one whole HTTP reply, stopping when it is complete rather than waiting for the connection
/// to close. Returns the headers, a blank line, and the body with any chunking removed.
fn read_reply(stream: &mut TcpStream) -> Result<String, String> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    while !reply_complete(&buf) {
        let n = stream.read(&mut chunk).map_err(err)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or("Chrome sent an incomplete reply")?;
    let head = String::from_utf8_lossy(&buf[..split]).into_owned();
    let body = &buf[split + 4..];
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        dechunk(body)
    } else {
        body.to_vec()
    };
    Ok(format!("{head}\r\n\r\n{}", String::from_utf8_lossy(&body)))
}

fn open_socket(url: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let (mut socket, _) = connect(url).map_err(err)?;
    if let MaybeTlsStream::Plain(stream) = socket.get_mut() {
        stream.set_read_timeout(Some(Duration::from_millis(100))).map_err(err)?;
    }
    Ok(socket)
}

/// Makes a new page in a session at `url` and returns its page id.
fn new_page(session: &mut Session, url: &str) -> Result<String, String> {
    let body = http(session.port, "PUT", &format!("/json/new?{}", encode_query(url)))?;
    let target: Value = serde_json::from_str(&body).map_err(err)?;
    let ws = target["webSocketDebuggerUrl"].as_str().ok_or("Chrome did not give a page connection")?;
    let target_id = target["id"].as_str().unwrap_or("").to_string();
    let socket = open_socket(ws)?;
    session.next_page += 1;
    let id = format!("p{}", session.next_page);
    session.pages.insert(id.clone(), Page { target_id, socket, next_id: 1 });
    Ok(id)
}

/// A profile name for a persistent Chrome profile: letters, digits, '-' and '_', up to 40 characters.
pub fn valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Removes the DevToolsActivePort file a previous Chrome left in the profile, so a port from an
/// old run is never mistaken for the new one.
fn remove_stale_port_file(profile: &Path) {
    let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
}

/// Starts Chrome and waits until it answers on its DevTools port. With `port` the port is fixed;
/// without it Chrome picks one and writes it to the profile. With `profile` the profile is kept
/// after the browser closes; without it a temporary profile is used and removed.
fn launch_at(custom: &str, headless: bool, port: Option<u16>, profile: Option<PathBuf>) -> Result<Session, String> {
    let exe = find_chrome(custom)?;
    let persistent = profile.is_some();
    let profile = profile.unwrap_or_else(|| {
        std::env::temp_dir().join(format!("spinewriter-chrome-{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()))
    });
    std::fs::create_dir_all(&profile).map_err(err)?;
    remove_stale_port_file(&profile);

    let mut args = vec![
        format!("--remote-debugging-port={}", port.unwrap_or(0)),
        format!("--user-data-dir={}", profile.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
    ];
    if headless {
        args.push("--headless=new".to_string());
    }
    let mut child = Command::new(&exe)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start Chrome: {e}"))?;

    let deadline = Instant::now() + LAUNCH_WAIT;
    let port_file = profile.join("DevToolsActivePort");
    loop {
        // Chrome that exits straight away usually means this profile is open in another window.
        if let Ok(Some(_)) = child.try_wait() {
            if !persistent {
                let _ = std::fs::remove_dir_all(&profile);
            }
            return Err("Chrome closed before it was ready. Its profile may already be open in another Chrome window.".into());
        }
        let found = match port {
            Some(p) => http(p, "GET", "/json/version").ok().map(|_| p),
            None => std::fs::read_to_string(&port_file).ok().and_then(|t| parse_active_port(&t)),
        };
        if let Some(port) = found {
            return Ok(Session { port, child: Some(child), profile: Some(profile), persistent, pages: HashMap::new(), next_page: 0 });
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            if !persistent {
                let _ = std::fs::remove_dir_all(&profile);
            }
            return Err("Chrome started but did not open its debugging port in time.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Starts Chrome with its own temporary profile and a port Chrome chooses.
fn launch(custom: &str, headless: bool) -> Result<Session, String> {
    launch_at(custom, headless, None, None)
}

/// Ends the session: closes its pages, stops Chrome when this app started it, and removes its
/// temporary profile (a persistent profile is kept). A browser the user started is left running.
fn close_session(session: Session) {
    let Session { port, mut child, profile, persistent, pages, .. } = session;
    for page in pages.values() {
        let _ = http(port, "GET", &format!("/json/close/{}", page.target_id));
    }
    if let Some(child) = child.as_mut() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(profile) = profile.filter(|_| !persistent) {
        let _ = std::fs::remove_dir_all(profile);
    }
}

/// The browser that `chrome_open` settled on: its port, and whether this app started it.
#[derive(serde::Serialize)]
pub struct OpenedBrowser {
    pub port: u16,
    pub launched: bool,
}

/// Uses the Chrome already listening on `port` when there is one; otherwise starts Chrome on that
/// port with the named persistent profile (or a temporary one when no name is given).
#[tauri::command]
pub async fn chrome_open(
    port: u16,
    custom_path: String,
    headless: bool,
    profile: String,
    app: tauri::AppHandle,
) -> Result<OpenedBrowser, String> {
    if !(1024..=65535).contains(&port) {
        return Err("The debugging port must be between 1024 and 65535.".into());
    }
    let profile_dir = if profile.trim().is_empty() {
        None
    } else {
        if !valid_profile_name(profile.trim()) {
            return Err("A profile name may use letters, digits, '-' and '_' (up to 40 characters).".into());
        }
        let root = tauri::Manager::path(&app).app_data_dir().map_err(err)?;
        Some(root.join("chrome-profiles").join(profile.trim()))
    };
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        // Attach when Chrome is already answering on this port (it stays open when the run ends).
        if http(port, "GET", "/json/version").is_ok() {
            let session = Session { port, child: None, profile: None, persistent: false, pages: HashMap::new(), next_page: 0 };
            replace_session(&state, session)?;
            return Ok(OpenedBrowser { port, launched: false });
        }
        let session = launch_at(&custom_path, headless, Some(port), profile_dir)?;
        replace_session(&state, session)?;
        Ok(OpenedBrowser { port, launched: true })
    })
    .await
}

/// Runs `f` against the open session, or fails when none is open.
fn with_session<T>(state: &ChromeState, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    let mut guard = state.0.lock().map_err(err)?;
    let session = guard.as_mut().ok_or("No browser is open. Call launch() or connect() first.")?;
    f(session)
}

/// Replaces any open session with `new`, closing the old one first.
fn replace_session(state: &ChromeState, new: Session) -> Result<u16, String> {
    let port = new.port;
    let old = state.0.lock().map_err(err)?.replace(new);
    if let Some(old) = old {
        close_session(old);
    }
    Ok(port)
}

/// Stops any open session. Called when the app exits, so no browser is left behind.
pub fn shutdown(state: &ChromeState) {
    if let Ok(mut guard) = state.0.lock() {
        if let Some(session) = guard.take() {
            close_session(session);
        }
    }
}

#[tauri::command]
pub async fn chrome_launch(
    custom_path: String,
    headless: bool,
    app: tauri::AppHandle,
) -> Result<u16, String> {
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        let session = launch(&custom_path, headless)?;
        replace_session(&state, session)
    })
    .await
}

#[tauri::command]
pub async fn chrome_connect(port: u16, app: tauri::AppHandle) -> Result<u16, String> {
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        // Check the port answers before it is kept as the session.
        http(port, "GET", "/json/version")?;
        replace_session(&state, Session { port, child: None, profile: None, persistent: false, pages: HashMap::new(), next_page: 0 })
    })
    .await
}

#[tauri::command]
pub async fn chrome_new_page(url: String, app: tauri::AppHandle) -> Result<String, String> {
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        with_session(&state, |session| new_page(session, if url.trim().is_empty() { "about:blank" } else { &url }))
    })
    .await
}

#[tauri::command]
pub async fn chrome_send(
    page_id: String,
    method: String,
    params: Value,
    timeout_ms: u64,
    app: tauri::AppHandle,
) -> Result<Value, String> {
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        with_session(&state, |session| {
            let page = session.pages.get_mut(&page_id).ok_or("That page is closed.")?;
            page.call(&method, params, Duration::from_millis(timeout_ms))
        })
    })
    .await
}

#[tauri::command]
pub async fn chrome_close_page(page_id: String, app: tauri::AppHandle) -> Result<(), String> {
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        with_session(&state, |session| {
            if let Some(page) = session.pages.remove(&page_id) {
                http(session.port, "GET", &format!("/json/close/{}", page.target_id))?;
            }
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub async fn chrome_close(app: tauri::AppHandle) -> Result<(), String> {
    crate::blocking(move || {
        let state = tauri::Manager::state::<ChromeState>(&app);
        let session = state.0.lock().map_err(err)?.take();
        if let Some(session) = session {
            close_session(session);
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_port_comes_from_the_first_line_of_the_port_file() {
        assert_eq!(parse_active_port("9222\n/devtools/browser/abc\n"), Some(9222));
        assert_eq!(parse_active_port("not a port"), None);
        assert_eq!(parse_active_port(""), None);
    }

    #[test]
    fn a_200_reply_gives_its_body_and_anything_else_is_an_error() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"id\":\"x\"}";
        assert_eq!(parse_http_body(ok).unwrap(), "{\"id\":\"x\"}");
        assert!(parse_http_body("HTTP/1.1 404 Not Found\r\n\r\nno").is_err());
        assert!(parse_http_body("garbage").is_err());
    }

    #[test]
    fn a_reply_is_complete_by_its_length_not_by_the_connection_closing() {
        assert!(reply_complete(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"));
        assert!(!reply_complete(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhel"));
        assert!(reply_complete(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n"));
        assert!(!reply_complete(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel"));
    }

    #[test]
    fn chunked_bodies_are_joined_without_their_framing() {
        assert_eq!(dechunk(b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"), b"hello world");
    }

    #[test]
    fn spaces_and_quotes_in_a_url_are_escaped_but_the_url_is_kept() {
        assert_eq!(encode_query("https://ex.com/a b?q=1"), "https://ex.com/a%20b?q=1");
        assert_eq!(encode_query("https://ex.com/\"x\""), "https://ex.com/%22x%22");
    }

    #[test]
    fn a_custom_path_is_tried_first() {
        let candidates = chrome_candidates("D:\\Apps\\chrome.exe");
        assert_eq!(candidates[0], PathBuf::from("D:\\Apps\\chrome.exe"));
    }

    #[test]
    fn a_profile_name_is_a_plain_word_and_a_stale_port_file_is_removed() {
        assert!(valid_profile_name("web-scraper"));
        assert!(valid_profile_name("a_1"));
        assert!(!valid_profile_name(""));
        assert!(!valid_profile_name("../x"));
        assert!(!valid_profile_name("a b"));
        assert!(!valid_profile_name(&"x".repeat(41)));

        let dir = std::env::temp_dir().join(format!("chrome-stale-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("DevToolsActivePort"), "9222\n/devtools/browser/x").unwrap();
        remove_stale_port_file(&dir);
        assert!(!dir.join("DevToolsActivePort").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_custom_path_that_does_not_exist_is_reported() {
        let err = find_chrome("Z:\\no-such-dir\\chrome.exe").unwrap_err();
        assert!(err.contains("does not exist"));
    }
}
