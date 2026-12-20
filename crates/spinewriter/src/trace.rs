//! Startup timing for finding slow opens. Set `SPINEWRITER_TRACE=1` and each
//! mark is printed to stderr with the time since the process started.

use std::sync::OnceLock;
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();
static ON: OnceLock<bool> = OnceLock::new();

/// Records the process start time. Call once, first thing in `main`.
pub fn start() {
    START.get_or_init(Instant::now);
}

fn enabled() -> bool {
    *ON.get_or_init(|| std::env::var_os("SPINEWRITER_TRACE").is_some())
}

/// Prints `label` with the milliseconds elapsed since `start`, if tracing is on.
pub fn mark(label: &str) {
    if !enabled() {
        return;
    }
    let ms = START.get_or_init(Instant::now).elapsed().as_millis();
    eprintln!("[trace] {ms:>7} ms  {label}");
}
