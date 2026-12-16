//! Text editors. [`rich::RichEditor`] is the WYSIWYG chapter editor and
//! [`raw::RawEditor`] edits the XHTML source. [`input::TextInput`] is a
//! single-line field used by dialogs.

pub mod input;
pub mod raw;
pub mod rich;

/// Emitted by an editor after its content changes (not for caret movement).
#[derive(Clone, Copy, Debug)]
pub struct EditorChanged;
