//! The book being edited: metadata, chapters in reading order, and binary assets.

use spine_doc::Document;
use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub authors: Vec<String>,
    /// BCP 47 language tag, e.g. `en`.
    pub language: String,
    /// Stable unique identifier, e.g. `urn:uuid:…`. A random one is generated
    /// at export time when this is `None`, so set it once and keep it.
    pub identifier: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
    /// `YYYY`, `YYYY-MM-DD`, or a full ISO 8601 timestamp.
    pub date: Option<String>,
    pub rights: Option<String>,
    pub subjects: Vec<String>,
    /// Dublin Core elements this editor does not model (e.g. `dc:source`),
    /// kept as `(element name, text)` so importing a book loses nothing.
    pub extra: Vec<(String, String)>,
    /// Other package metadata this editor does not model, such as
    /// `<meta property="media:duration">`. Kept so it survives import and export.
    pub other: Vec<MetaItem>,
    /// The `prefix` attribute of the package element, which declares the
    /// property prefixes that `other` may use.
    pub prefix: Option<String>,
    /// Package structure beyond the model: reading direction, read-aloud and fallback
    /// links, spine properties, `<bindings>` and `<collection>`.
    pub package: PackageExtras,
}

/// What the package says beyond the model. Every file is named by its href, never by its
/// manifest id, because export renumbers the ids.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PackageExtras {
    /// The spine's `page-progression-direction`, e.g. `rtl`.
    pub page_direction: Option<String>,
    /// A manifest item's `media-overlay` or `fallback`, linking it to another file.
    pub links: Vec<ItemLink>,
    /// Each spine file's `properties` (e.g. `page-spread-left`), by href.
    pub spine_properties: Vec<(String, String)>,
    /// The `<bindings>` element as written, if the book has one.
    pub bindings: Option<String>,
    /// Each `<collection>` element as written.
    pub collections: Vec<String>,
    /// Landmarks: the EPUB 3 `landmarks` nav, or the EPUB 2 `<guide>` entries it does not have.
    pub landmarks: Vec<Landmark>,
    /// The page list: the nav with `epub:type="page-list"`, or the NCX `pageList`.
    pub page_list: Vec<PageTarget>,
    /// Attributes of the modelled `dc:` elements (other than their text), e.g. `id`,
    /// `opf:role` or `xml:lang`. Written back only while the book has as many of that element.
    pub dc_attrs: Vec<DcAttrs>,
    /// The `id` of the identifier the book names as unique, if it has one.
    pub identifier_id: Option<String>,
    /// The attributes of that identifier, other than its `id`.
    pub identifier_attrs: Vec<(String, String)>,
    /// Namespace prefixes declared on the package (other than `dc`), so kept attributes such as
    /// `opf:role` keep their meaning.
    pub namespaces: Vec<(String, String)>,
    /// Files of the original `.epub` the model keeps no other way (for example
    /// `META-INF/encryption.xml`, or a file the manifest does not list). Written back under
    /// the same path, as they were.
    pub files: Vec<ExtraFile>,
    /// The NCX's `<docAuthor>` elements as written.
    pub ncx_doc_author: Vec<String>,
    /// Navigation sections other than the contents, landmarks and page list (for example
    /// `epub:type="lot"`), as written, with their links in project form.
    pub nav_extra: Vec<String>,
}

/// A file of the original `.epub` that is written back under its own path.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraFile {
    /// Path inside the `.epub`, e.g. `META-INF/encryption.xml`.
    pub path: String,
    pub data: AssetData,
}

/// The attributes of one modelled `dc:` element.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DcAttrs {
    /// The element name without its `dc:` prefix, e.g. `creator`.
    pub name: String,
    /// Which element of that name this is, in reading order.
    pub index: usize,
    /// How many elements of that name the book had when it was read.
    pub count: usize,
    pub attrs: Vec<(String, String)>,
}

/// A structural point in the book, such as its cover or where the body text starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Landmark {
    /// The EPUB 3 `epub:type`, e.g. `cover`, `bodymatter`, `toc`. EPUB 2 guide types are mapped to these.
    pub kind: String,
    pub label: String,
    /// Href of the file, with any `#fragment`.
    pub href: String,
}

/// One entry of the page list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageTarget {
    pub label: String,
    /// Href of the file, with any `#fragment`.
    pub href: String,
}

/// One manifest attribute that names another manifest item.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemLink {
    /// Href of the file that carries the attribute.
    pub item: String,
    /// `media-overlay` or `fallback`.
    pub attr: String,
    /// Href of the file it names.
    pub target: String,
}

/// One package metadata element the editor does not model, kept as written.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MetaItem {
    /// The element name, e.g. `meta` or `link`.
    pub name: String,
    /// Attributes other than `refines`, in order.
    pub attrs: Vec<(String, String)>,
    /// The text inside the element, if any.
    pub text: String,
    /// The href of the manifest item this element refines (`refines="#id"`). An href
    /// rather than an id, so it still points at the right file after ids are renumbered.
    pub refines: Option<String>,
}

impl Default for Metadata {
    fn default() -> Self {
        Metadata {
            title: String::new(),
            authors: Vec::new(),
            language: "en".into(),
            identifier: None,
            publisher: None,
            description: None,
            date: None,
            rights: None,
            subjects: Vec::new(),
            extra: Vec::new(),
            other: Vec::new(),
            prefix: None,
            package: PackageExtras::default(),
        }
    }
}

/// One entry of the table of contents. Entries nest; `href` may carry a
/// `#fragment` that points inside a chapter. An empty `href` makes a section:
/// a heading with no target of its own that groups the entries under it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TocEntry {
    pub label: String,
    pub href: String,
    pub children: Vec<TocEntry>,
}

/// One XHTML content file. `href` is relative to the package's `OEBPS/` folder,
/// e.g. `text/chapter-1.xhtml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub href: String,
    pub document: Document,
    /// `false` for spine items marked `linear="no"` (auxiliary content such as
    /// footnote pages that readers may skip).
    pub linear: bool,
}

impl Chapter {
    pub fn new(href: impl Into<String>, document: Document) -> Self {
        Chapter { href: href.into(), document, linear: true }
    }
}

/// Any non-XHTML file shipped in the book: image, stylesheet, font, ...
/// `href` is relative to `OEBPS/`, e.g. `images/cover.jpg`.
///
/// Links inside chapters are relative to the chapter's own folder, so a chapter
/// in `text/` refers to `images/cover.jpg` as `../images/cover.jpg`.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub href: String,
    pub data: AssetData,
    /// Media type to declare in the manifest. `None` guesses from the extension.
    pub media_type: Option<String>,
    /// Where the file sits in the reading order. `None` keeps it out of the spine.
    pub spine: Option<SpineSlot>,
}

/// A file that is in the reading order but is not a chapter (a video, audio file, or
/// other spine item). It is written back after the item it followed on import.
#[derive(Debug, Clone, PartialEq)]
pub struct SpineSlot {
    /// Whether the item is in the linear reading flow (`linear="no"` otherwise).
    pub linear: bool,
    /// Href of the spine item before this one, or `None` when it came first.
    pub after: Option<String>,
}

/// Binary data at or above this size that is edited is written to a file instead of
/// being kept in memory (see [`Asset::spill`]).
pub const SPILL_THRESHOLD: usize = 1 << 20;

/// Where an asset's bytes are kept. Only what has to be in memory is: a book's
/// images and fonts stay in the `.epub` until they are needed.
#[derive(Debug, Clone, PartialEq)]
pub enum AssetData {
    /// In memory: text, small files, and anything new or edited.
    Memory(Vec<u8>),
    /// Still inside the `.epub` the book was opened from; read when needed.
    Zipped { source: Arc<Source>, entry: String, size: u64 },
    /// Edited binary data moved out of memory into a file (see [`Asset::spill`]).
    Spilled { path: PathBuf, size: u64 },
}

/// The `.epub` file a [`AssetData::Zipped`] asset is read from, with what the file
/// looked like when the book was opened. A file that has changed since is not read.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub path: PathBuf,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl Source {
    /// The source as the file at `path` is now.
    pub fn of(path: &Path) -> io::Result<Source> {
        let meta = std::fs::metadata(path)?;
        Ok(Source { path: path.to_path_buf(), len: meta.len(), modified: meta.modified().ok() })
    }

    /// Fails when the file is no longer the one the book was opened from.
    pub fn check(&self) -> io::Result<()> {
        let now = Source::of(&self.path)?;
        if now.len != self.len || now.modified != self.modified {
            return Err(io::Error::other(
                "the EPUB file changed since the book was opened; reopen the book",
            ));
        }
        Ok(())
    }
}

static NEXT_SPILL: AtomicU64 = AtomicU64::new(0);

/// The bytes of a file's data. Data still inside the `.epub` is read from it now.
fn data_bytes(data: &AssetData) -> io::Result<Cow<'_, [u8]>> {
    match data {
        AssetData::Memory(bytes) => Ok(Cow::Borrowed(bytes)),
        AssetData::Zipped { source, entry, .. } => Ok(Cow::Owned(read_zipped(source, entry)?)),
        AssetData::Spilled { path, .. } => Ok(Cow::Owned(std::fs::read(path)?)),
    }
}

impl ExtraFile {
    /// The file's bytes. A file still inside the `.epub` is read from it now.
    pub fn bytes(&self) -> io::Result<Cow<'_, [u8]>> {
        data_bytes(&self.data)
    }
}

impl Asset {
    pub fn new(href: impl Into<String>, data: Vec<u8>) -> Self {
        Asset { href: href.into(), data: AssetData::Memory(data), media_type: None, spine: None }
    }

    /// The file's bytes. A file still inside the `.epub` is read from it now.
    pub fn bytes(&self) -> io::Result<Cow<'_, [u8]>> {
        data_bytes(&self.data)
    }

    /// The size in bytes, without reading the file.
    pub fn len(&self) -> u64 {
        match &self.data {
            AssetData::Memory(bytes) => bytes.len() as u64,
            AssetData::Zipped { size, .. } | AssetData::Spilled { size, .. } => *size,
        }
    }

    /// Replaces the file's bytes. The new data is kept in memory until [`Asset::spill`].
    pub fn set_bytes(&mut self, bytes: Vec<u8>) {
        self.data = AssetData::Memory(bytes);
    }

    /// Moves large in-memory data into a new file in `dir`, so an edited image does
    /// not stay in memory. Small data and data that is already elsewhere is left as is.
    pub fn spill(&mut self, dir: &Path) -> io::Result<()> {
        let AssetData::Memory(bytes) = &self.data else {
            return Ok(());
        };
        if bytes.len() < SPILL_THRESHOLD {
            return Ok(());
        }
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{}.bin", NEXT_SPILL.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, bytes)?;
        let size = bytes.len() as u64;
        self.data = AssetData::Spilled { path, size };
        Ok(())
    }
}

/// The `.epub` that lazy assets were last read from, kept open. Each read used to
/// reopen the file and parse its whole directory (thousands of entries) again. It is
/// released before a save, because Windows cannot replace a file that is open.
static OPEN_SOURCE: Mutex<Option<(PathBuf, zip::ZipArchive<BufReader<File>>)>> = Mutex::new(None);

/// Closes the `.epub` held open for lazy reads. Called before a save replaces it.
pub fn release_open_source() {
    *OPEN_SOURCE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// One entry of a `.epub`, read from its file.
pub(crate) fn read_zipped(source: &Source, entry: &str) -> io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind};
    source.check()?;
    let mut open = OPEN_SOURCE.lock().unwrap_or_else(|e| e.into_inner());
    let reuse = matches!(open.as_ref(), Some((path, _)) if *path == source.path);
    if !reuse {
        let file = BufReader::new(File::open(&source.path)?);
        let zip = zip::ZipArchive::new(file).map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
        *open = Some((source.path.clone(), zip));
    }
    let Some((_, zip)) = open.as_mut() else {
        return Err(Error::other("source file not open"));
    };
    let mut item = zip.by_name(entry).map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    let mut out = Vec::with_capacity(item.size() as usize);
    item.read_to_end(&mut out)?;
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    pub metadata: Metadata,
    /// Chapters in reading (spine) order.
    pub chapters: Vec<Chapter>,
    pub assets: Vec<Asset>,
    /// `href` of the asset used as the cover image.
    pub cover: Option<String>,
    /// `href`s of CSS assets linked from every chapter.
    pub stylesheets: Vec<String>,
    /// Table of contents as the book defines it. Empty means "one entry per
    /// chapter", generated from headings at export time.
    pub toc: Vec<TocEntry>,
}

impl Project {
    /// Called after the book has been saved to `path`. Assets that were still inside
    /// the `.epub` it was opened from now come from the saved file, so the old file
    /// can be replaced or moved without losing them.
    pub fn saved_to(&mut self, path: &Path) -> io::Result<()> {
        let source = Arc::new(Source::of(path)?);
        for asset in &mut self.assets {
            if let AssetData::Zipped { source: from, entry, .. } = &mut asset.data {
                *from = source.clone();
                *entry = format!("OEBPS/{}", asset.href);
            }
        }
        // An extra file keeps its path in the saved book, so only its source changes.
        for extra in &mut self.metadata.package.files {
            if let AssetData::Zipped { source: from, .. } = &mut extra.data {
                *from = source.clone();
            }
        }
        Ok(())
    }
}
