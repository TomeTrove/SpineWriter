//! Runs a script on a background thread. Every book operation the script calls is
//! sent to the caller as an [`Event::Call`]; the caller answers it, so the book is
//! only ever changed on the caller's thread.
//!
//! The engine is Rhai with its standard functions (arithmetic, strings, arrays,
//! maps) and nothing else added: no files, no network, no processes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use rhai::{Array, Dynamic, Engine, EvalAltResult, Map, Scope};

use crate::api::{BlockEntry, FileEntry, Reply, Request};
use crate::library::{Library, Resolver};

/// What the script thread tells its caller.
#[derive(Debug)]
pub enum Event {
    /// The script wants the book changed or read. Answer on the sender.
    Call(Request, Sender<Result<Reply, String>>),
    /// The script ended, normally or with an error.
    Finished(Result<(), ScriptError>),
}

/// Why a script stopped: what went wrong and on which line, when known.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptError {
    pub message: String,
    pub line: Option<usize>,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// Starts `source` on a new thread, with no scripts to import. The returned receiver
/// gets every call the script makes and finally [`Event::Finished`]. Setting `cancel`
/// stops the script at its next operation.
pub fn spawn(source: String, cancel: Arc<AtomicBool>) -> Receiver<Event> {
    spawn_in(source, "inline script".into(), Library::default(), cancel)
}

/// Starts the script `source`, whose id in the library is `id`, with `library` as the
/// scripts it may import. See [`spawn`].
pub fn spawn_in(source: String, id: String, library: Library, cancel: Arc<AtomicBool>) -> Receiver<Event> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let result = execute(&source, &id, library, &tx, &cancel);
        let _ = tx.send_blocking(Event::Finished(result));
    });
    rx
}

/// Whether `source` is a valid script. Nothing runs.
pub fn check(source: &str) -> Result<(), ScriptError> {
    Engine::new().compile(source).map(|_| ()).map_err(|e| ScriptError {
        message: e.to_string(),
        line: e.position().line(),
    })
}

/// Most modules one run may load.
const MAX_MODULES: usize = 64;

fn execute(
    source: &str,
    id: &str,
    library: Library,
    tx: &Sender<Event>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), ScriptError> {
    let mut engine = Engine::new();
    register(&mut engine, tx, cancel);
    engine.set_module_resolver(Resolver::new(library, id));
    engine.set_max_modules(MAX_MODULES);

    let mut ast = engine.compile(source).map_err(|e| ScriptError {
        message: e.to_string(),
        line: e.position().line(),
    })?;
    // The name the script's imports are resolved from (its folder, for `./` paths).
    ast.set_source(id);
    let mut scope = Scope::new();
    scope.push_constant("IMPORTED", false);
    let result = engine.run_ast_with_scope(&mut scope, &ast).map_err(to_error);
    if cancel.load(Ordering::Relaxed) && result.is_ok() {
        return Err(ScriptError { message: "Stopped".into(), line: None });
    }
    result
}

fn to_error(err: Box<EvalAltResult>) -> ScriptError {
    let inner = err.unwrap_inner();
    let message = match inner {
        EvalAltResult::ErrorTerminated(..) => "Stopped".to_string(),
        // Errors the editor raised carry their text as the value; show that, not "Runtime error: …".
        EvalAltResult::ErrorRuntime(value, _) if !value.is_unit() => value.to_string(),
        other => other.to_string(),
    };
    ScriptError { message, line: inner.position().line() }
}

/// Sends one request and waits for the answer.
fn call(tx: &Sender<Event>, request: Request) -> Result<Reply, Box<EvalAltResult>> {
    let (reply_tx, reply_rx) = async_channel::bounded(1);
    tx.send_blocking(Event::Call(request, reply_tx))
        .map_err(|_| Box::<EvalAltResult>::from("the editor is no longer running"))?;
    match reply_rx.recv_blocking() {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(message)) => Err(message.into()),
        Err(_) => Err("the editor is no longer running".into()),
    }
}

/// A call that must answer with nothing.
fn call_unit(tx: &Sender<Event>, request: Request) -> Result<(), Box<EvalAltResult>> {
    call(tx, request).map(|_| ())
}

fn call_count(tx: &Sender<Event>, request: Request) -> Result<i64, Box<EvalAltResult>> {
    match call(tx, request)? {
        Reply::Count(n) => Ok(n as i64),
        other => Err(format!("unexpected reply {other:?}").into()),
    }
}

fn call_text(tx: &Sender<Event>, request: Request) -> Result<String, Box<EvalAltResult>> {
    match call(tx, request)? {
        Reply::Text(text) => Ok(text),
        other => Err(format!("unexpected reply {other:?}").into()),
    }
}

fn call_bool(tx: &Sender<Event>, request: Request) -> Result<bool, Box<EvalAltResult>> {
    match call(tx, request)? {
        Reply::Bool(b) => Ok(b),
        other => Err(format!("unexpected reply {other:?}").into()),
    }
}

/// A position in a list. Negative numbers are an error, not wrapped around.
fn index(i: i64) -> Result<usize, Box<EvalAltResult>> {
    usize::try_from(i).map_err(|_| format!("position {i} is negative").into())
}

fn map(pairs: Vec<(&str, Dynamic)>) -> Dynamic {
    let mut m = Map::new();
    for (key, value) in pairs {
        m.insert(key.into(), value);
    }
    Dynamic::from(m)
}

fn file_value(f: FileEntry) -> Dynamic {
    map(vec![("path", Dynamic::from(f.path)), ("kind", Dynamic::from(f.kind))])
}

fn block_value(b: BlockEntry) -> Dynamic {
    map(vec![
        ("kind", Dynamic::from(b.kind)),
        ("level", Dynamic::from(b.level)),
        ("text", Dynamic::from(b.text)),
    ])
}

/// Longest a single `sleep` call may wait, in milliseconds.
const MAX_SLEEP_MS: i64 = 60_000;

/// Longest question a prompt may show, in characters.
const MAX_QUESTION: usize = 2_000;

/// Most choices `choose` may offer.
const MAX_CHOICES: usize = 200;

fn question(text: &str) -> Result<String, Box<EvalAltResult>> {
    if text.chars().count() > MAX_QUESTION {
        return Err(format!("a question can be at most {MAX_QUESTION} characters").into());
    }
    Ok(text.to_string())
}

fn number_reply(tx: &Sender<Event>, request: Request) -> Result<Dynamic, Box<EvalAltResult>> {
    match call(tx, request)? {
        Reply::Int(n) => Ok(Dynamic::from(n)),
        Reply::Float(x) => Ok(Dynamic::from(x)),
        other => Err(format!("unexpected reply {other:?}").into()),
    }
}

fn register(engine: &mut Engine, tx: &Sender<Event>, cancel: &Arc<AtomicBool>) {
    // print and debug go to the Output panel.
    let t = tx.clone();
    engine.on_print(move |s| {
        let _ = call_unit(&t, Request::Print(s.to_string()));
    });
    let t = tx.clone();
    engine.on_debug(move |s, _, _| {
        let _ = call_unit(&t, Request::Print(s.to_string()));
    });

    // Stop as soon as the editor asks: every operation checks the flag.
    let c = cancel.clone();
    engine.on_progress(move |_| c.load(Ordering::Relaxed).then(|| Dynamic::from("stopped")));

    let c = cancel.clone();
    engine.register_fn("sleep", move |ms: i64| -> Result<(), Box<EvalAltResult>> {
        let end = Instant::now() + Duration::from_millis(ms.clamp(0, MAX_SLEEP_MS) as u64);
        loop {
            if c.load(Ordering::Relaxed) {
                return Err("Stopped".into());
            }
            let now = Instant::now();
            if now >= end {
                return Ok(());
            }
            std::thread::sleep((end - now).min(Duration::from_millis(20)));
        }
    });

    let t = tx.clone();
    engine.register_fn("files", move || -> Result<Array, Box<EvalAltResult>> {
        match call(&t, Request::Files)? {
            Reply::Files(list) => Ok(list.into_iter().map(file_value).collect()),
            other => Err(format!("unexpected reply {other:?}").into()),
        }
    });

    let t = tx.clone();
    engine.register_fn("exists", move |path: &str| call_bool(&t, Request::Exists(path.into())));

    let t = tx.clone();
    engine.register_fn("read_text", move |path: &str| call_text(&t, Request::ReadText(path.into())));

    let t = tx.clone();
    engine.register_fn("write_text", move |path: &str, text: &str| {
        call_unit(&t, Request::WriteText(path.into(), text.into()))
    });

    let t = tx.clone();
    engine.register_fn("read_base64", move |path: &str| call_text(&t, Request::ReadBase64(path.into())));

    let t = tx.clone();
    engine.register_fn("write_base64", move |path: &str, data: &str| {
        call_unit(&t, Request::WriteBase64(path.into(), data.into()))
    });

    let t = tx.clone();
    engine.register_fn("create", move |path: &str, text: &str| {
        call_unit(&t, Request::Create(path.into(), text.into()))
    });

    let t = tx.clone();
    engine.register_fn("copy", move |from: &str, to: &str| call_unit(&t, Request::Copy(from.into(), to.into())));

    let t = tx.clone();
    engine.register_fn("move", move |from: &str, to: &str| call_unit(&t, Request::Move(from.into(), to.into())));

    let t = tx.clone();
    engine.register_fn("delete", move |path: &str| call_unit(&t, Request::Delete(path.into())));

    let t = tx.clone();
    engine.register_fn("move_chapter", move |path: &str, position: i64| {
        call_unit(&t, Request::MoveChapter(path.into(), index(position)?))
    });

    let t = tx.clone();
    engine.register_fn("blocks", move |path: &str| -> Result<Array, Box<EvalAltResult>> {
        match call(&t, Request::Blocks(path.into()))? {
            Reply::Blocks(list) => Ok(list.into_iter().map(block_value).collect()),
            other => Err(format!("unexpected reply {other:?}").into()),
        }
    });

    let t = tx.clone();
    engine.register_fn("set_block_text", move |path: &str, at: i64, text: &str| {
        call_unit(&t, Request::SetBlockText(path.into(), index(at)?, text.into()))
    });

    let t = tx.clone();
    engine.register_fn("insert_block", move |path: &str, at: i64, kind: &str, text: &str| {
        call_unit(&t, Request::InsertBlock(path.into(), index(at)?, kind.into(), text.into()))
    });

    let t = tx.clone();
    engine.register_fn("delete_block", move |path: &str, at: i64| {
        call_unit(&t, Request::DeleteBlock(path.into(), index(at)?))
    });

    let t = tx.clone();
    engine.register_fn("replace_text", move |path: &str, from: &str, to: &str| {
        call_count(&t, Request::ReplaceText(path.into(), from.into(), to.into()))
    });

    let t = tx.clone();
    engine.register_fn("replace_regex", move |path: &str, pattern: &str, to: &str| {
        call_count(&t, Request::ReplaceRegex(path.into(), pattern.into(), to.into()))
    });

    let t = tx.clone();
    engine.register_fn("meta", move || -> Result<Map, Box<EvalAltResult>> {
        match call(&t, Request::Meta)? {
            Reply::Meta(pairs) => Ok(pairs.into_iter().map(|(k, v)| (k.into(), Dynamic::from(v))).collect()),
            other => Err(format!("unexpected reply {other:?}").into()),
        }
    });

    let t = tx.clone();
    engine.register_fn("set_meta", move |field: &str, value: &str| {
        call_unit(&t, Request::SetMeta(field.into(), value.into()))
    });

    // Prompts. The user answers in the editor; cancelling stops the script.
    let t = tx.clone();
    engine.register_fn("ask", move |text: &str| -> Result<String, Box<EvalAltResult>> {
        call_text(&t, Request::Ask { question: question(text)?, default: None })
    });
    let t = tx.clone();
    engine.register_fn("ask", move |text: &str, default: &str| -> Result<String, Box<EvalAltResult>> {
        call_text(&t, Request::Ask { question: question(text)?, default: Some(default.into()) })
    });
    let t = tx.clone();
    engine.register_fn("confirm", move |text: &str| -> Result<bool, Box<EvalAltResult>> {
        call_bool(&t, Request::Confirm(question(text)?))
    });
    let t = tx.clone();
    engine.register_fn("choose", move |text: &str, options: Array| -> Result<String, Box<EvalAltResult>> {
        if options.is_empty() || options.len() > MAX_CHOICES {
            return Err(format!("choose needs from 1 to {MAX_CHOICES} options").into());
        }
        let options = options
            .into_iter()
            .map(|v| v.into_string().map_err(|_| Box::<EvalAltResult>::from("every choice must be text")))
            .collect::<Result<Vec<String>, _>>()?;
        call_text(&t, Request::Choose { question: question(text)?, options })
    });
    let t = tx.clone();
    engine.register_fn("ask_number", move |text: &str| -> Result<Dynamic, Box<EvalAltResult>> {
        number_reply(&t, Request::AskNumber { question: question(text)?, default: None })
    });
    let t = tx.clone();
    engine.register_fn("ask_number", move |text: &str, default: i64| -> Result<Dynamic, Box<EvalAltResult>> {
        number_reply(&t, Request::AskNumber { question: question(text)?, default: Some(default as f64) })
    });
    let t = tx.clone();
    engine.register_fn("ask_number", move |text: &str, default: f64| -> Result<Dynamic, Box<EvalAltResult>> {
        number_reply(&t, Request::AskNumber { question: question(text)?, default: Some(default) })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_positions_are_rejected() {
        assert!(index(-1).is_err());
        assert_eq!(index(3).unwrap(), 3);
    }

    #[test]
    fn stopped_runs_report_stopped() {
        let err = ScriptError { message: "Stopped".into(), line: None };
        assert_eq!(err.to_string(), "Stopped");
        let err = ScriptError { message: "boom".into(), line: Some(4) };
        assert_eq!(err.to_string(), "line 4: boom");
    }
}
