//! Text editors. [`rich::RichEditor`] is the WYSIWYG chapter editor and
//! [`raw::RawEditor`] edits the XHTML source. [`input::TextInput`] is a
//! single-line field used by dialogs.

pub mod history;
pub mod input;
pub mod raw;
pub mod rich;
pub mod syntax;
pub mod text_ops;

/// Emitted by an editor after its content changes (not for caret movement).
#[derive(Clone, Copy, Debug)]
pub struct EditorChanged;

/// Emitted when Ctrl+click lands on a link: the link's address.
#[derive(Clone, Debug)]
pub struct OpenLink(pub String);

/// Emitted when the link under the pointer changes; `None` when no link is under it.
#[derive(Clone, Debug)]
pub struct LinkHover(pub Option<String>);

/// Emitted when Ctrl+K asks for the link address at the caret.
#[derive(Clone, Copy, Debug)]
pub struct LinkRequest;
