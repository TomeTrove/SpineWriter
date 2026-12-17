//! The Model Context Protocol server. An assistant connects over HTTP to a
//! localhost port, or through the `spinewriter-mcp` bridge over stdio, and calls
//! tools that read and change the open book and its scripts.
//!
//! The server runs on its own threads. The book belongs to the window, so each tool
//! call that needs it is sent to the window as a [`Job`] and answered from there.

pub mod discovery;
pub mod http;
pub mod rpc;
pub mod tools;

use std::io::BufReader;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use serde_json::{json, Value};
use tools::Op;

/// The scripting guide, returned by `scripting_reference`.
pub const REFERENCE: &str = include_str!("../../../../docs/scripting.md");

/// A tool call on its way to the window, and the channel its answer goes back on.
pub struct Job {
    pub op: Op,
    pub reply: mpsc::Sender<Result<String, String>>,
}

/// What every connection shares: the address check, the token, and the way to the window.
struct Ctx {
    port: u16,
    token: String,
    jobs: async_channel::Sender<Job>,
}

impl rpc::Backend for Ctx {
    fn call_tool(&self, name: &str, args: &Value) -> Result<String, String> {
        let op = tools::parse(name, args)?;
        if op == Op::Reference {
            return Ok(REFERENCE.to_string());
        }
        // A script run can take as long as its timeout; other calls get a fixed wait.
        let (wait, is_run) = match &op {
            Op::RunScript { timeout_s, .. } => (Duration::from_secs(*timeout_s), true),
            _ => (Duration::from_secs(60), false),
        };
        let (reply, answer) = mpsc::channel();
        self.jobs
            .try_send(Job { op, reply })
            .map_err(|_| "SpineWriter is closing the MCP server".to_string())?;
        match answer.recv_timeout(wait) {
            Ok(result) => result,
            Err(mpsc::RecvTimeoutError::Timeout) if is_run => Ok(json!({
                "status": "running",
                "note": "The script is still running. Call get_output for its output, or stop_script to stop it.",
            })
            .to_string()),
            Err(mpsc::RecvTimeoutError::Timeout) => Err("SpineWriter did not answer in time".into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("SpineWriter did not answer; the script may have been stopped or the window closed".into())
            }
        }
    }
}

/// A running server. Dropping it stops listening.
pub struct Server {
    port: u16,
    token: String,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Starts listening on localhost. The port and token are kept in the discovery
    /// file in `dir`, and the token is created on first use.
    pub fn start(dir: &Path, jobs: async_channel::Sender<Job>) -> Result<Server, String> {
        let mut found = discovery::read(dir);
        let token = match found.token.clone() {
            Some(token) if token.len() >= 32 => token,
            _ => discovery::new_token()?,
        };
        let listener = bind(found.port)?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        found = discovery::Discovery { port: Some(addr.port()), token: Some(token.clone()) };
        discovery::write(dir, &found).map_err(|e| format!("could not write {}: {e}", discovery::path(dir).display()))?;

        let stop = Arc::new(AtomicBool::new(false));
        let ctx = Arc::new(Ctx { port: addr.port(), token: token.clone(), jobs });
        let stop_flag = stop.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                if let Ok(stream) = stream {
                    let ctx = ctx.clone();
                    std::thread::spawn(move || {
                        let _ = serve(stream, &ctx);
                    });
                }
            }
        });
        Ok(Server { port: addr.port(), token, addr, stop })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The listener is blocked in accept; one connection wakes it so it sees the flag.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
    }
}

/// Binds the preferred port, then the default, then any free port.
fn bind(preferred: Option<u16>) -> Result<TcpListener, String> {
    let candidates = [preferred.unwrap_or(discovery::DEFAULT_PORT), discovery::DEFAULT_PORT, 0];
    let mut last = String::new();
    for port in candidates {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => return Ok(listener),
            Err(err) => last = err.to_string(),
        }
    }
    Err(format!("no port free on 127.0.0.1: {last}"))
}

/// Answers one connection: one request, one response.
fn serve(stream: TcpStream, ctx: &Ctx) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let response = match http::read_request(&mut reader) {
        Ok(request) => http::route(&request, ctx.port, &ctx.token, &|body| rpc::handle(body, ctx)),
        Err(http::ReadError::TooLarge) => http::Response::text(413, "The request is too large."),
        Err(http::ReadError::Malformed) => http::Response::text(400, "The request is not valid HTTP."),
    };
    response.write_to(&mut writer)
}
