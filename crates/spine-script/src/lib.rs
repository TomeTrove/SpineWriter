//! Scripts that change an open book. The scripting language is Rhai; the book
//! logic lives in [`api`] and works without any UI, so it can be tested directly.
//! A script runs with [`spawn`]: each book operation comes back as an
//! [`Event::Call`] for the caller to answer.

mod api;
mod engine;
mod library;

pub use api::{apply, BlockEntry, Change, FileEntry, Reply, Request};
pub use engine::{check, spawn, spawn_in, Event, ScriptError};
pub use library::Library;

#[cfg(test)]
mod tests;
