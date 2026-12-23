//! EPUB project, export, import and validation. UI-independent.

mod export;
mod import;
mod package_refs;
mod project;
mod validate;

use std::fmt;

pub use export::{
    check_href, commit_export, ensure_identifier, export_epub, export_to_temp, package_file, write_epub,
};
pub use import::{apply_package_file, import_epub, import_epub_bytes, ImportReport};
pub use package_refs::{forget_refs, retarget_refs};
pub use project::{
    Asset, AssetData, Chapter, DcAttrs, ItemLink, Landmark, MetaItem, Metadata, PackageExtras, PageTarget, Project,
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
    Io(std::io::Error),
    Zip(zip::result::ZipError),
}

impl fmt::Display for EpubError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EpubError::Invalid(msg) => write!(f, "cannot export EPUB: {msg}"),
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
