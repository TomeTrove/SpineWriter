//! EPUB project, export, import and validation. UI-independent.
//!
//! # What opening and saving a book keeps
//!
//! Import reads the book into a [`Project`]; export writes it back. Opening and saving should
//! not change what the book says, so the things the editor does not model are kept:
//!
//! - **Chapters and other files** keep their text and bytes. Chapter markup the editor does not
//!   model is kept as raw XML, and unchanged chapters are written back as they were read.
//! - **Chapter `<head>`**: the title, stylesheets and attributes are modelled; other head
//!   elements (such as `<meta http-equiv>` or `<style>`) are kept as written.
//! - **Package metadata**: `dc:` attributes, extra `dc:` elements, identifiers, namespaces and
//!   unmodelled `<meta>`/`<link>` items are kept. A `<link>` href follows renamed files.
//! - **Package structure**: read-aloud and fallback links, spine properties, `<bindings>`,
//!   `<collection>`, landmarks, page list and the EPUB 2 `<guide>` are kept, with their file
//!   references kept in project form.
//! - **Contents**: the nav and NCX are rebuilt from the model. The NCX `<docAuthor>` and any
//!   navigation sections other than the contents, landmarks and page list are kept.
//! - **Other zip entries** that are not part of the model (for example
//!   `META-INF/encryption.xml`, or a file the manifest does not list) are written back under their
//!   own paths. `META-INF/signatures.xml` is dropped, since a signature no longer matches once
//!   the book is edited, and an encryption declaration is dropped if a file it names is renamed.
//!
//! Regenerated rather than kept: the navigation document's and NCX's layout and identifiers, the
//! `mimetype` and `container.xml`, manifest ids (`chapter-N`, `asset-N`), and manifest
//! `properties` other than the cover and nav (chapters' are re-derived from their markup).
//! Manifest items that point outside the book are skipped with a warning.
//!
//! Every import reports what was kept, dropped or changed in its [`ImportReport`].

mod export;
mod import;
mod obfuscation;
mod package_refs;
mod project;
mod validate;

use std::fmt;

pub use export::{
    check_href, commit_export, ensure_identifier, export_epub, export_to_temp, package_file, write_epub,
};
pub use import::{apply_package_file, import_epub, import_epub_bytes, ImportReport};
pub use package_refs::{
    forget_encryption, forget_refs, refers_to_href, retarget_encryption, retarget_hrefs, retarget_refs,
};
pub use project::{
    Asset, AssetData, Chapter, DcAttrs, ExtraFile, ItemLink, Landmark, MetaItem, Metadata, PackageExtras, PageTarget, Project,
    Source, SpineSlot, TocEntry,
    SPILL_THRESHOLD,
};
pub use validate::{parse_line, validate_epub, Issue, Severity, ValidationReport};

#[cfg(test)]
mod lazy_tests;

#[derive(Debug)]
pub enum EpubError {
    /// The project cannot be exported as it stands; the message says why.
    Invalid(String),
    /// The book cannot be opened for editing; the message says why (for example DRM).
    Unsupported(String),
    Io(std::io::Error),
    Zip(zip::result::ZipError),
}

impl fmt::Display for EpubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EpubError::Invalid(msg) => write!(f, "cannot export EPUB: {msg}"),
            EpubError::Unsupported(msg) => write!(f, "cannot open EPUB: {msg}"),
            EpubError::Io(e) => write!(f, "I/O error: {e}"),
            EpubError::Zip(e) => write!(f, "zip error: {e}"),
        }
    }
}

impl std::error::Error for EpubError {}

impl From<std::io::Error> for EpubError {
    fn from(e: std::io::Error) -> Self {
        EpubError::Io(e)
    }
}

impl From<zip::result::ZipError> for EpubError {
    fn from(e: zip::result::ZipError) -> Self {
        EpubError::Zip(e)
    }
}
