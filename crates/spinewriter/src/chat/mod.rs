//! The chat: a conversation with Claude, run by the Claude Code CLI. SpineWriter starts
//! `claude` in print mode, talks to it in stream-JSON over stdin and stdout, and the CLI
//! reaches the open book through the SpineWriter MCP server. The CLI is given book tools
//! only: no shell, no file access and no web.
//!
//! Nothing here touches the window. The workspace owns the [`Session`] and the
//! transcript and feeds them the lines this module reads.

pub mod events;
pub mod history;
pub mod markdown;
pub mod transcript;

use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::json;

use crate::mcp::discovery;
use crate::prefs::ChatModel;

/// The name the MCP server goes by in the CLI's config. Tool names start with `mcp__spinewriter__`.
pub const SERVER_NAME: &str = "spinewriter";

/// The file in the settings folder that tells the CLI where the MCP server is.
pub const MCP_CONFIG_FILE: &str = "chat-mcp.json";

/// The folder the CLI runs in. It is a private temp folder, so the CLI reads nothing from the user's projects.
pub const WORK_DIR_NAME: &str = "spinewriter-chat";

const SYSTEM_PROMPT: &str = "You are the assistant inside SpineWriter, an EPUB editor. Use the spinewriter tools to read and change the open book. Make the change the user asks for, then say briefly what you did.";

/// The windows flag that stops a console window opening for the child process.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How to start the CLI: a program and the arguments that come before the CLI's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub program: PathBuf,
    pub prefix: Vec<OsString>,
}

/// The names the CLI's launcher goes by in a folder on the search path.
fn launcher_names() -> &'static [&'static str] {
    if cfg!(windows) {
        // The npm install makes a `.cmd` shim; the plain `claude` next to it is a shell script.
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    }
}

/// Finds the `claude` CLI on this machine: the search path, then `~/.local/bin`.
pub fn find_installed() -> Option<Program> {
    let path = std::env::var_os("PATH");
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    find_claude(path.as_deref(), home.as_deref())
}

/// Finds the `claude` CLI in the folders of `path_var`, then in `home/.local/bin`.
/// The inputs are passed in so tests can use a temp folder.
pub fn find_claude(path_var: Option<&OsStr>, home: Option<&Path>) -> Option<Program> {
    let mut dirs: Vec<PathBuf> = path_var.map(|p| std::env::split_paths(p).collect()).unwrap_or_default();
    if let Some(home) = home {
        dirs.push(home.join(".local").join("bin"));
    }
    for dir in dirs {
        for name in launcher_names() {
            let file = dir.join(name);
            if file.is_file() {
                return Some(program_for(&file));
            }
        }
    }
    None
}

/// The program to run for a launcher. The Windows `.cmd` shim is a batch file, and
/// running it through `cmd` would mangle the arguments; the script it wraps is run with
/// node instead when it can be found beside the shim.
fn program_for(file: &Path) -> Program {
    if file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cmd")) {
        if let Some(dir) = file.parent() {
            let cli = dir.join("node_modules").join("@anthropic-ai").join("claude-code").join("cli.js");
            if cli.is_file() {
                let node = dir.join("node.exe");
                let program = if node.is_file() { node } else { PathBuf::from("node") };
                return Program { program, prefix: vec![cli.into_os_string()] };
            }
        }
    }
    Program { program: file.to_path_buf(), prefix: Vec::new() }
}

/// What one CLI process is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch<'a> {
    pub mcp_config: &'a Path,
    pub model: ChatModel,
    /// The session to continue, when the chat was stopped and is starting again.
    pub resume: Option<&'a str>,
    /// Whether the resumed session is forked, so the new process starts its own copy of it.
    pub fork: bool,
}

/// The arguments for the CLI. Print mode with stream-JSON in and out, every built-in
/// tool turned off, the MCP server's tools allowed and nothing else, and no prompts
/// that would wait for a click. No secret goes on the command line: the token is in
/// the config file.
pub fn launch_args(launch: &Launch) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        "",
        "--strict-mcp-config",
        "--mcp-config",
    ]
    .map(String::from)
    .to_vec();
    args.push(launch.mcp_config.display().to_string());
    args.extend(
        [
            "--allowedTools",
            "mcp__spinewriter",
            "--permission-mode",
            "dontAsk",
            "--setting-sources=",
            "--disable-slash-commands",
            "--append-system-prompt",
            SYSTEM_PROMPT,
        ]
        .map(String::from),
    );
    if let Some(alias) = launch.model.alias() {
        args.push("--model".into());
        args.push(alias.into());
    }
    if let Some(id) = launch.resume {
        args.push("--resume".into());
        args.push(id.into());
        if launch.fork {
            args.push("--fork-session".into());
        }
    }
    args
}

/// The CLI's config for the MCP server: the server's address and its token as a bearer header.
pub fn mcp_config_text(port: u16, token: &str) -> String {
    json!({
        "mcpServers": {
            SERVER_NAME: {
                "type": "http",
                "url": format!("http://127.0.0.1:{port}/mcp"),
                "headers": { "Authorization": format!("Bearer {token}") },
            }
        }
    })
    .to_string()
}

/// Writes the MCP config into `dir`, readable by its owner only, and returns its path.
pub fn write_mcp_config(dir: &Path, port: u16, token: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let file = dir.join(MCP_CONFIG_FILE);
    std::fs::write(&file, mcp_config_text(port, token))?;
    discovery::restrict(&file)?;
    Ok(file)
}

/// The folder the CLI runs in, created if needed.
pub fn work_dir() -> io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(WORK_DIR_NAME);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// One user message in the stream-JSON input format, as a single line.
pub fn user_line(text: &str) -> String {
    json!({ "type": "user", "message": { "role": "user", "content": text } }).to_string() + "\n"
}

/// What the reader threads send back: one line of the CLI's output, or the end of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    Line(String),
    Closed,
}

/// Lines of stderr kept for the error message when the CLI stops.
const STDERR_LINES: usize = 20;

/// A running CLI process. Its output goes to the channel given to [`Session::spawn`].
/// Dropping the session kills the process.
pub struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stderr: Arc<Mutex<VecDeque<String>>>,
}

impl Session {
    pub fn spawn(
        program: &Program,
        args: &[String],
        cwd: &Path,
        out: async_channel::Sender<Output>,
    ) -> io::Result<Session> {
        let mut command = Command::new(&program.program);
        command
            .args(&program.prefix)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or_else(|| io::Error::other("no stdout"))?;
        let stderr_pipe = child.stderr.take().ok_or_else(|| io::Error::other("no stderr"))?;

        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if out.send_blocking(Output::Line(line)).is_err() {
                    return;
                }
            }
            let _ = out.send_blocking(Output::Closed);
        });

        let stderr = Arc::new(Mutex::new(VecDeque::new()));
        let kept = stderr.clone();
        thread::spawn(move || {
            for line in BufReader::new(stderr_pipe).lines() {
                let Ok(line) = line else { break };
                let mut lines = kept.lock().unwrap_or_else(|e| e.into_inner());
                if lines.len() == STDERR_LINES {
                    lines.pop_front();
                }
                lines.push_back(line);
            }
        });

        Ok(Session { child, stdin, stderr })
    }

    /// Sends one user message.
    pub fn send(&mut self, text: &str) -> io::Result<()> {
        let stdin = self.stdin.as_mut().ok_or_else(|| io::Error::other("the input is closed"))?;
        stdin.write_all(user_line(text).as_bytes())?;
        stdin.flush()
    }

    /// The last lines the CLI wrote to stderr, joined.
    pub fn stderr_tail(&self) -> String {
        let lines = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        lines.iter().map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spinewriter-chat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn launch_args_turn_off_built_ins_and_allow_only_book_tools() {
        let config = Path::new("chat-mcp.json");
        let args = launch_args(&Launch { mcp_config: config, model: ChatModel::Default, resume: None, fork: false });
        let pos = |flag: &str| args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("missing {flag}"));
        assert_eq!(args[pos("--tools") + 1], "");
        assert!(args.contains(&"--strict-mcp-config".to_string()));
        assert_eq!(args[pos("--mcp-config") + 1], "chat-mcp.json");
        assert_eq!(args[pos("--allowedTools") + 1], "mcp__spinewriter");
        assert_eq!(args[pos("--permission-mode") + 1], "dontAsk");
        assert!(args.contains(&"--setting-sources=".to_string()));
        assert!(!args.iter().any(|a| a == "--bare" || a == "--model" || a == "--resume"));
        assert!(!args.iter().any(|a| a.contains("Bearer")));
    }

    #[test]
    fn model_and_resume_are_added_when_chosen() {
        let config = Path::new("c.json");
        let args = launch_args(&Launch { mcp_config: config, model: ChatModel::Haiku, resume: Some("abc"), fork: false });
        let pos = |flag: &str| args.iter().position(|a| a == flag).unwrap();
        assert_eq!(args[pos("--model") + 1], "haiku");
        assert_eq!(args[pos("--resume") + 1], "abc");
        assert!(!args.contains(&"--fork-session".to_string()));
    }

    #[test]
    fn a_fork_resumes_with_its_own_session() {
        let config = Path::new("c.json");
        let args = launch_args(&Launch { mcp_config: config, model: ChatModel::Default, resume: Some("abc"), fork: true });
        assert!(args.contains(&"--fork-session".to_string()));
        let fresh = launch_args(&Launch { mcp_config: config, model: ChatModel::Default, resume: None, fork: true });
        assert!(!fresh.contains(&"--fork-session".to_string()), "a fork needs a session to fork from");
    }

    #[test]
    fn mcp_config_points_at_the_server_with_the_token() {
        let value: Value = serde_json::from_str(&mcp_config_text(7842, "tok")).unwrap();
        let server = &value["mcpServers"]["spinewriter"];
        assert_eq!(server["type"], "http");
        assert_eq!(server["url"], "http://127.0.0.1:7842/mcp");
        assert_eq!(server["headers"]["Authorization"], "Bearer tok");
    }

    #[test]
    fn the_config_file_is_written_and_read_back() {
        let dir = temp_dir("config");
        let file = write_mcp_config(&dir, 9001, "secret").unwrap();
        assert_eq!(file.file_name().unwrap(), MCP_CONFIG_FILE);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, mcp_config_text(9001, "secret"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_user_message_is_one_stream_json_line() {
        let line = user_line("add a heading \"quoted\"");
        assert!(line.ends_with('\n'));
        let value: Value = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(value["type"], "user");
        assert_eq!(value["message"]["role"], "user");
        assert_eq!(value["message"]["content"], "add a heading \"quoted\"");
    }

    #[test]
    fn find_claude_searches_the_path_and_the_setting() {
        let dir = temp_dir("find");
        let name = launcher_names()[0];
        let file = dir.join(name);
        std::fs::write(&file, "").unwrap();
        let path = std::env::join_paths([dir.clone()]).unwrap();

        let found = find_claude(Some(path.as_os_str()), None).expect("found on the path");
        assert_eq!(found.program, file);
        assert!(found.prefix.is_empty());
        assert_eq!(find_claude(Some(OsStr::new("")), None), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cmd_shim_runs_the_cli_script_with_node() {
        let dir = temp_dir("shim");
        let script = dir.join("node_modules").join("@anthropic-ai").join("claude-code").join("cli.js");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(&script, "").unwrap();
        let shim = dir.join("claude.cmd");
        std::fs::write(&shim, "").unwrap();
        let program = program_for(&shim);
        assert_eq!(program.prefix, vec![script.clone().into_os_string()]);
        assert_eq!(program.program, PathBuf::from("node"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_claude_is_none() {
        let dir = temp_dir("missing");
        let path = std::env::join_paths([dir.clone()]).unwrap();
        assert_eq!(find_claude(Some(path.as_os_str()), Some(&dir)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
