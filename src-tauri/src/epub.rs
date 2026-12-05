//! EPUB reading and writing, independent of Tauri so it can be unit tested.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer, XmlVersion};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Html,
    Css,
    Xml,
    Text,
    Image,
    Font,
    Audio,
    Video,
    Other,
}

impl Kind {
    pub fn from_name(name: &str) -> Kind {
        // `mimetype` has no extension but is plain ASCII text.
        let base = name.rsplit('/').next().unwrap_or(name);
        if base == "mimetype" {
            return Kind::Text;
        }
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "xhtml" | "html" | "htm" => Kind::Html,
            "css" => Kind::Css,
            "xml" | "opf" | "ncx" => Kind::Xml,
            "txt" | "md" | "json" | "smil" | "js" => Kind::Text,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => Kind::Image,
            "ttf" | "otf" | "woff" | "woff2" => Kind::Font,
            "mp3" | "m4a" | "m4b" | "wav" | "aac" | "ogg" | "oga" | "opus" | "flac" => Kind::Audio,
            "mp4" | "m4v" | "webm" | "ogv" | "mov" => Kind::Video,
            _ => Kind::Other,
        }
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct EntryInfo {
    pub name: String,
    pub size: u64,
    pub kind: Kind,
}

#[derive(Serialize, Debug)]
pub struct BookInfo {
    pub path: String,
    pub title: String,
    pub opf_path: String,
    /// Entry names of the spine, in reading order.
    pub spine: Vec<String>,
    pub entries: Vec<EntryInfo>,
    /// Chapter entry name -> its media overlay (SMIL) entry name. Only SMIL files that
    /// exist in the archive are listed.
    pub overlays: HashMap<String, String>,
    /// Book-defined class for the currently read sentence (`media:active-class`).
    pub media_active_class: Option<String>,
    /// Book-defined class while read-aloud plays (`media:playback-active-class`).
    pub media_playback_class: Option<String>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Reads the archive's table of contents and the OPF metadata. File contents are not read.
pub fn open(path: &Path) -> Result<BookInfo, String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;

    let container = read_raw(&mut zip, "META-INF/container.xml")?;
    let opf_path = find_opf_path(&utf8(container, "META-INF/container.xml")?)?;
    let opf_xml = utf8(read_raw(&mut zip, &opf_path)?, &opf_path)?;
    let opf = parse_opf(&opf_xml)?;

    let base_dir = match opf_path.rfind('/') {
        Some(i) => opf_path[..=i].to_string(),
        None => String::new(),
    };
    let spine = opf
        .spine
        .iter()
        .filter_map(|idref| opf.manifest.get(idref))
        .map(|href| resolve(&base_dir, href))
        .collect();

    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let file = zip.by_index(i).map_err(err)?;
        if file.is_dir() {
            continue;
        }
        let name = file.name().map_err(err)?.into_owned();
        entries.push(EntryInfo {
            kind: Kind::from_name(&name),
            size: file.size(),
            name,
        });
    }

    // Read-aloud: a chapter maps to its SMIL only when that SMIL file really exists.
    let overlays = {
        let names: HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        let mut overlays = HashMap::new();
        for idref in &opf.spine {
            let (Some(href), Some(smil_id)) = (opf.manifest.get(idref), opf.overlay_of.get(idref))
            else {
                continue;
            };
            let Some(smil_href) = opf.manifest.get(smil_id) else {
                continue;
            };
            let chapter = resolve(&base_dir, href);
            let smil = resolve(&base_dir, smil_href);
            if names.contains(smil.as_str()) {
                overlays.insert(chapter, smil);
            }
        }
        overlays
    };

    Ok(BookInfo {
        path: path.to_string_lossy().into_owned(),
        title: opf.title,
        opf_path,
        spine,
        entries,
        overlays,
        media_active_class: opf.active_class,
        media_playback_class: opf.playback_class,
    })
}

/// Reads one entry as UTF-8 text. Fails for binary or non-UTF-8 content.
pub fn read_text(path: &Path, name: &str) -> Result<String, String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;
    utf8(read_raw(&mut zip, name)?, name)
}

/// Reads one entry as raw bytes, for images and other binary content.
pub fn read_bytes(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    let mut zip = ZipArchive::new(File::open(path).map_err(err)?).map_err(err)?;
    read_raw(&mut zip, name)
}

/// Writes `src` to `dest` with the given text entries replaced (and new ones added).
///
/// The result is written to a temporary file and then renamed over `dest`, so a
/// failure never leaves a half-written book. `mimetype` is always first and
/// stored uncompressed. Unchanged entries are copied without recompressing.
/// `src` may equal `dest` (Save in place).
#[cfg(test)]
pub fn save(src: &Path, dest: &Path, changes: &HashMap<String, String>) -> Result<(), String> {
    let cancel = AtomicBool::new(false);
    save_with_progress(src, dest, changes, None, &cancel, &mut |_, _| {}).map_err(|e| match e {
        SaveError::Cancelled => "Save cancelled".to_string(),
        SaveError::Failed(message) => message,
    })
}

/// Why a save did not finish. In both cases the original file is untouched.
#[derive(Debug, PartialEq, Eq)]
pub enum SaveError {
    Cancelled,
    Failed(String),
}

/// Reports progress roughly once per megabyte written.
const PROGRESS_STEP: u64 = 1024 * 1024;

/// The temporary file. It counts bytes for progress and refuses to write once cancelled,
/// so a cancel takes effect within one write, even inside a large entry.
struct Tracked<'a> {
    file: File,
    done: u64,
    reported: u64,
    total: u64,
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(u64, u64),
}

impl Write for Tracked<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            // Not `Interrupted`: `write_all` retries that kind forever, which would hang the save.
            return Err(std::io::Error::other("save cancelled"));
        }
        let n = self.file.write(buf)?;
        self.done += n as u64;
        if self.done - self.reported >= PROGRESS_STEP {
            self.reported = self.done;
            (self.progress)(self.done.min(self.total), self.total);
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Tracked<'_> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(pos)
    }
}

/// Bytes the save will write: unchanged entries (compressed, as copied) plus new text.
fn expected_total(
    src: &Path,
    changes: &HashMap<String, String>,
    layout: Option<&[LayoutEntry]>,
) -> Result<u64, String> {
    if let Some(layout) = layout {
        return layout_total(src, changes, layout);
    }
    let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(err)?;
        let name = entry.name().map_err(err)?.into_owned();
        if name != "mimetype" && !changes.contains_key(&name) {
            total += entry.compressed_size();
        }
    }
    total += changes.values().map(|t| t.len() as u64).sum::<u64>();
    Ok(total)
}

/// Where an entry of the saved book gets its bytes from.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Source {
    /// Copied from the open book, under the entry's (possibly new) name.
    Archive { name: String },
    /// Text from the save's `changes`, keyed by the entry's name.
    Text,
    /// A file on disk (for example an image the user added). Copied in on save.
    Disk { path: String },
}

/// One entry of the saved book, in archive order. Entries that are not listed are removed.
#[derive(Deserialize, Clone, Debug)]
pub struct LayoutEntry {
    pub name: String,
    pub from: Source,
}

/// Formats that are already compressed: stored as they are, not deflated again.
fn is_precompressed(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "woff" | "woff2" | "mp3" | "m4a" | "m4b" | "aac"
            | "ogg" | "opus" | "flac" | "mp4" | "m4v" | "webm" | "mov" | "ogv"
    )
}

/// A name is a plain archive path: relative, no empty, "." or ".." parts, no backslashes.
fn check_entry_name(name: &str) -> Result<(), String> {
    let bad = name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.chars().any(|c| c.is_control())
        || name.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        Err(format!("\"{name}\" is not a valid file name in the book."))
    } else {
        Ok(())
    }
}

/// Checks a layout before anything is written: names, sources, and that the book stays readable.
fn validate_layout(
    src: &Path,
    changes: &HashMap<String, String>,
    layout: &[LayoutEntry],
) -> Result<(), String> {
    let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let container = utf8(
        read_raw(&mut archive, "META-INF/container.xml")?,
        "META-INF/container.xml",
    )?;
    let opf = find_opf_path(&container)?;

    let mut names = HashSet::new();
    for entry in layout {
        if entry.name == "mimetype" {
            continue;
        }
        check_entry_name(&entry.name)?;
        if !names.insert(entry.name.as_str()) {
            return Err(format!("Two files would be saved as \"{}\".", entry.name));
        }
        match &entry.from {
            Source::Archive { name } => {
                if archive.index_for_name(name).is_none() {
                    return Err(format!("\"{name}\" is no longer in the book."));
                }
            }
            Source::Text => {
                if !changes.contains_key(&entry.name) {
                    return Err(format!("No text was given for \"{}\".", entry.name));
                }
            }
            Source::Disk { path } => {
                if !Path::new(path).is_file() {
                    return Err(format!("The file \"{path}\" could not be read."));
                }
            }
        }
    }

    if let Some(clash) = names
        .iter()
        .find(|name| names.iter().any(|other| other.starts_with(&format!("{name}/"))))
    {
        return Err(format!("\"{clash}\" is both a file and a folder."));
    }
    if !names.contains(opf.as_str()) || !names.contains("META-INF/container.xml") {
        return Err("The package file and META-INF/container.xml must stay in the book.".to_string());
    }
    Ok(())
}

/// Bytes the layout will write (compressed size for copied entries, the length of the rest).
fn layout_total(
    src: &Path,
    changes: &HashMap<String, String>,
    layout: &[LayoutEntry],
) -> Result<u64, String> {
    let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let mut total = 0u64;
    for entry in layout {
        if entry.name == "mimetype" {
            continue;
        }
        total += match &entry.from {
            Source::Archive { name } => {
                let index = archive
                    .index_for_name(name)
                    .ok_or_else(|| format!("\"{name}\" is no longer in the book."))?;
                archive.by_index_raw(index).map_err(err)?.compressed_size()
            }
            Source::Text => changes.get(&entry.name).map_or(0, |t| t.len() as u64),
            Source::Disk { path } => fs::metadata(path).map_err(err)?.len(),
        };
    }
    Ok(total)
}

/// Writes the book described by `layout`: entries in that order, with `mimetype` first.
fn write_layout<W: Write + Seek>(
    src: &Path,
    sink: W,
    changes: &HashMap<String, String>,
    layout: &[LayoutEntry],
) -> Result<(), String> {
    let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let mut writer = ZipWriter::new(sink);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    writer.start_file("mimetype", stored).map_err(err)?;
    writer.write_all(b"application/epub+zip").map_err(err)?;

    for entry in layout {
        if entry.name == "mimetype" {
            continue;
        }
        match &entry.from {
            Source::Archive { name } => {
                // Copied as they are (no recompression), under the entry's new name.
                let index = archive
                    .index_for_name(name)
                    .ok_or_else(|| format!("\"{name}\" is no longer in the book."))?;
                let raw = archive.by_index_raw(index).map_err(err)?;
                writer.raw_copy_file_rename(raw, entry.name.as_str()).map_err(err)?;
            }
            Source::Text => {
                let text = changes
                    .get(&entry.name)
                    .ok_or_else(|| format!("No text was given for \"{}\".", entry.name))?;
                writer.start_file(&entry.name, deflated).map_err(err)?;
                writer.write_all(text.as_bytes()).map_err(err)?;
            }
            Source::Disk { path } => {
                let method = if is_precompressed(&entry.name) { stored } else { deflated };
                writer.start_file(&entry.name, method).map_err(err)?;
                let mut file = File::open(path).map_err(err)?;
                // Goes through the tracked sink, so progress and cancel apply to large files too.
                std::io::copy(&mut file, &mut writer).map_err(err)?;
            }
        }
    }

    writer.finish().map_err(err)?;
    Ok(())
}

/// Entry names that a save changes or removes: edited text, and archive entries that are removed
/// or renamed away. `UnpackCache::rebind` uses this so unchanged media stays unpacked.
pub fn changed_entries(
    src: &Path,
    changes: &HashMap<String, String>,
    layout: Option<&[LayoutEntry]>,
) -> Result<HashSet<String>, String> {
    let mut changed: HashSet<String> = changes.keys().cloned().collect();
    if let Some(layout) = layout {
        let kept: HashSet<&str> = layout
            .iter()
            .filter_map(|e| match &e.from {
                Source::Archive { name } if *name == e.name => Some(e.name.as_str()),
                _ => None,
            })
            .collect();
        let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
        for i in 0..archive.len() {
            let name = archive.by_index_raw(i).map_err(err)?.name().map_err(err)?.into_owned();
            if !kept.contains(name.as_str()) {
                changed.insert(name);
            }
        }
    }
    Ok(changed)
}

fn disk_message(e: &std::io::Error) -> String {
    format!(
        "Could not write the book. Check that there is enough free disk space and that the location is writable. ({e})"
    )
}

/// Like `save`, but reports `progress(done, total)` as it writes and stops early when
/// `cancel` is set. Used by the background save job.
pub fn save_with_progress(
    src: &Path,
    dest: &Path,
    changes: &HashMap<String, String>,
    layout: Option<&[LayoutEntry]>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), SaveError> {
    if let Some(layout) = layout {
        // Checked before anything is written, so a bad layout never touches the disk.
        validate_layout(src, changes, layout).map_err(SaveError::Failed)?;
    }
    let tmp = tmp_path(dest);
    let total = expected_total(src, changes, layout).map_err(SaveError::Failed)?;
    let file = File::create(&tmp).map_err(|e| SaveError::Failed(disk_message(&e)))?;
    let mut sink = Tracked {
        file,
        done: 0,
        reported: 0,
        total,
        cancel,
        progress,
    };

    let written = write_book(src, &mut sink, changes, layout).and_then(|_| {
        sink.file.flush().map_err(|e| e.to_string())
    });
    if written.is_ok() {
        (sink.progress)(total, total);
    }
    drop(sink);

    match written {
        Ok(()) => fs::rename(&tmp, dest).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            SaveError::Failed(disk_message(&e))
        }),
        Err(message) => {
            let _ = fs::remove_file(&tmp);
            if cancel.load(Ordering::Relaxed) {
                Err(SaveError::Cancelled)
            } else {
                Err(SaveError::Failed(message))
            }
        }
    }
}

fn write_book<W: Write + Seek>(
    src: &Path,
    sink: W,
    changes: &HashMap<String, String>,
    layout: Option<&[LayoutEntry]>,
) -> Result<(), String> {
    if let Some(layout) = layout {
        return write_layout(src, sink, changes, layout);
    }
    let mut archive = ZipArchive::new(File::open(src).map_err(err)?).map_err(err)?;
    let mut writer = ZipWriter::new(sink);

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    writer.start_file("mimetype", stored).map_err(err)?;
    writer.write_all(b"application/epub+zip").map_err(err)?;

    let mut written = HashSet::new();
    for i in 0..archive.len() {
        let name = archive
            .by_index_raw(i)
            .map_err(err)?
            .name()
            .map_err(err)?
            .into_owned();
        if name == "mimetype" {
            continue;
        }
        match changes.get(&name) {
            Some(text) => {
                writer.start_file(&name, deflated).map_err(err)?;
                writer.write_all(text.as_bytes()).map_err(err)?;
            }
            None => {
                let entry = archive.by_index_raw(i).map_err(err)?;
                writer.raw_copy_file(entry).map_err(err)?;
            }
        }
        written.insert(name);
    }

    for (name, text) in changes {
        if name != "mimetype" && !written.contains(name) {
            writer.start_file(name, deflated).map_err(err)?;
            writer.write_all(text.as_bytes()).map_err(err)?;
        }
    }

    writer.finish().map_err(err)?;
    Ok(())
}

const CONTAINER_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>
"#;

const STYLE_CSS: &str = "body {\n  font-family: serif;\n  line-height: 1.5;\n  margin: 5%;\n}\n";

/// Creates a new, valid EPUB 3 book with one empty chapter at `dest`. `language` (a language tag,
/// "en" when blank) and `rights` (left out when blank) are the defaults from the settings.
pub fn create(dest: &Path, title: &str, language: &str, rights: &str) -> Result<(), String> {
    let title = xml_escape(title);
    let language = match language.trim() {
        "" => "en".to_string(),
        tag => xml_escape(tag),
    };
    let rights_line = match rights.trim() {
        "" => String::new(),
        text => format!("\n    <dc:rights>{}</dc:rights>", xml_escape(text)),
    };
    let identifier = format!("urn:uuid:{}", uuid::Uuid::new_v4());
    let modified = iso_utc_now();

    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">{identifier}</dc:identifier>
    <dc:title>{title}</dc:title>
    <dc:language>{language}</dc:language>{rights_line}
    <meta property="dcterms:modified">{modified}</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="chapter1" href="text/chapter1.xhtml" media-type="application/xhtml+xml"/>
    <item id="style" href="style.css" media-type="text/css"/>
  </manifest>
  <spine>
    <itemref idref="chapter1"/>
  </spine>
</package>
"#
    );

    let nav = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
  <head><title>{title}</title></head>
  <body>
    <nav epub:type="toc">
      <ol><li><a href="text/chapter1.xhtml">Chapter 1</a></li></ol>
    </nav>
  </body>
</html>
"#
    );

    let chapter = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml">
  <head>
    <title>Chapter 1</title>
    <link rel="stylesheet" type="text/css" href="../style.css"/>
  </head>
  <body>
    <h1>Chapter 1</h1>
    <p></p>
  </body>
</html>
"#
    );

    let entries = [
        ("META-INF/container.xml", CONTAINER_XML.to_string()),
        ("OEBPS/content.opf", opf),
        ("OEBPS/nav.xhtml", nav),
        ("OEBPS/text/chapter1.xhtml", chapter),
        ("OEBPS/style.css", STYLE_CSS.to_string()),
    ];

    let tmp = tmp_path(dest);
    let result = write_new(&tmp, &entries).and_then(|_| fs::rename(&tmp, dest).map_err(err));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_new(path: &Path, entries: &[(&str, String)]) -> Result<(), String> {
    let mut writer = ZipWriter::new(File::create(path).map_err(err)?);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    writer.start_file("mimetype", stored).map_err(err)?;
    writer.write_all(b"application/epub+zip").map_err(err)?;
    for (name, text) in entries {
        writer.start_file(*name, deflated).map_err(err)?;
        writer.write_all(text.as_bytes()).map_err(err)?;
    }
    writer.finish().map_err(err)?;
    Ok(())
}

pub(crate) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Current UTC time as an ISO 8601 string, for dcterms:modified.
pub(crate) fn iso_utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

fn tmp_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

fn read_raw<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>, String> {
    let mut file = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let mut buf = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut buf).map_err(err)?;
    Ok(buf)
}

fn utf8(bytes: Vec<u8>, name: &str) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| format!("{name} is not valid UTF-8"))
}

fn find_opf_path(container_xml: &str) -> Result<String, String> {
    let mut reader = Reader::from_str(container_xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event().map_err(err)? {
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == "rootfile" => {
                if let Some(path) = attr(&e, "full-path")? {
                    return Ok(path);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Err("container.xml does not name an OPF file".into())
}

struct Opf {
    title: String,
    /// manifest item id -> href (relative to the OPF)
    manifest: HashMap<String, String>,
    /// itemref idrefs in reading order
    spine: Vec<String>,
    /// manifest item id -> id of its `media-overlay` (SMIL) item
    overlay_of: HashMap<String, String>,
    /// `media:active-class` and `media:playback-active-class` metadata
    active_class: Option<String>,
    playback_class: Option<String>,
}

const ACTIVE_CLASS: &str = "media:active-class";
const PLAYBACK_CLASS: &str = "media:playback-active-class";

fn parse_opf(xml: &str) -> Result<Opf, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut title = String::new();
    let mut manifest = HashMap::new();
    let mut spine = Vec::new();
    let mut overlay_of = HashMap::new();
    let mut active_class = None;
    let mut playback_class = None;

    loop {
        match reader.read_event().map_err(err)? {
            Event::Start(e) if e.local_name().as_ref() == "title" && title.is_empty() => {
                let raw = reader.read_text(e.name()).map_err(err)?.into_inner();
                title = quick_xml::escape::unescape(&raw)
                    .map_err(err)?
                    .into_owned();
            }
            Event::Start(e)
                if e.local_name().as_ref() == "meta"
                    && matches!(
                        attr(&e, "property").ok().flatten().as_deref(),
                        Some(ACTIVE_CLASS) | Some(PLAYBACK_CLASS)
                    ) =>
            {
                let property = attr(&e, "property")?.unwrap_or_default();
                let raw = reader.read_text(e.name()).map_err(err)?.into_inner();
                let value = quick_xml::escape::unescape(&raw)
                    .map_err(err)?
                    .trim()
                    .to_string();
                if !value.is_empty() {
                    if property == ACTIVE_CLASS {
                        active_class = Some(value);
                    } else {
                        playback_class = Some(value);
                    }
                }
            }
            Event::Empty(e) | Event::Start(e) => match e.local_name().as_ref() {
                "item" => {
                    if let (Some(id), Some(href)) = (attr(&e, "id")?, attr(&e, "href")?) {
                        if let Some(smil) = attr(&e, "media-overlay")? {
                            overlay_of.insert(id.clone(), smil);
                        }
                        manifest.insert(id, href);
                    }
                }
                "itemref" => {
                    if let Some(idref) = attr(&e, "idref")? {
                        spine.push(idref);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }

    Ok(Opf {
        title,
        manifest,
        spine,
        overlay_of,
        active_class,
        playback_class,
    })
}

pub(crate) fn attr(e: &BytesStart, key: &str) -> Result<Option<String>, String> {
    for a in e.attributes() {
        let a = a.map_err(err)?;
        if a.key.local_name().as_ref() == key {
            let value = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(err)?
                .into_owned();
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// Turns an OPF-relative href into a zip entry name, e.g. "OEBPS/" + "text/a%20b.xhtml#x".
pub(crate) fn resolve(base_dir: &str, href: &str) -> String {
    let path = href.split('#').next().unwrap_or("");
    let decoded = percent_decode(path);
    let joined = if decoded.starts_with('/') {
        decoded
    } else {
        format!("{base_dir}{decoded}")
    };

    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Content type for an entry served to the reader.
pub fn mime_for(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "xhtml" | "html" | "htm" => "application/xhtml+xml",
        "css" => "text/css",
        "xml" | "opf" | "ncx" => "application/xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mov" => "video/quicktime",
        "m4a" | "m4b" => "audio/mp4",
        "wav" => "audio/wav",
        "aac" => "audio/aac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// The most recently decompressed deflated entry. Ranged reads of compressed audio
/// would otherwise inflate the whole entry for every 2 MB chunk.
pub struct CachedEntry {
    pub book: PathBuf,
    pub name: String,
    pub bytes: Arc<Vec<u8>>,
}

/// The whole (decompressed) entry, kept in `cache` for later reads of the same entry.
pub fn entry_bytes_cached(
    book: &Path,
    name: &str,
    cache: &Mutex<Option<CachedEntry>>,
) -> Result<Arc<Vec<u8>>, String> {
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = guard
        .as_ref()
        .filter(|c| c.book == book && c.name == name)
    {
        return Ok(c.bytes.clone());
    }
    let mut zip = ZipArchive::new(File::open(book).map_err(err)?).map_err(err)?;
    let mut buf = Vec::new();
    zip.by_name(name)
        .map_err(|e| format!("{name}: {e}"))?
        .read_to_end(&mut buf)
        .map_err(err)?;
    let bytes = Arc::new(buf);
    *guard = Some(CachedEntry {
        book: book.to_path_buf(),
        name: name.to_string(),
        bytes: bytes.clone(),
    });
    Ok(bytes)
}

/// Uncompressed size of an entry.
pub fn entry_size(book: &Path, name: &str) -> Result<u64, String> {
    let mut zip = ZipArchive::new(File::open(book).map_err(err)?).map_err(err)?;
    let file = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    Ok(file.size())
}

/// Reads `len` bytes of an entry starting at `start`.
///
/// Stored entries are read by seeking, so only the requested bytes are read from disk.
/// Compressed entries are decompressed once and kept in `cache`.
pub fn read_range(
    book: &Path,
    name: &str,
    start: u64,
    len: u64,
    cache: &Mutex<Option<CachedEntry>>,
) -> Result<Vec<u8>, String> {
    let mut zip = ZipArchive::new(File::open(book).map_err(err)?).map_err(err)?;
    let stored = {
        let file = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
        file.compression() == CompressionMethod::Stored
    };

    if stored {
        let mut file = zip.by_name_seek(name).map_err(|e| format!("{name}: {e}"))?;
        let size = file.size();
        // Never read past the end of the entry.
        let len = len.min(size.saturating_sub(start));
        file.seek(SeekFrom::Start(start)).map_err(err)?;
        let mut buf = vec![0u8; len as usize];
        file.read_exact(&mut buf).map_err(err)?;
        return Ok(buf);
    }

    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let cached = guard
        .as_ref()
        .filter(|c| c.book == book && c.name == name)
        .map(|c| c.bytes.clone());
    let bytes = match cached {
        Some(bytes) => bytes,
        None => {
            let mut buf = Vec::new();
            zip.by_name(name)
                .map_err(|e| format!("{name}: {e}"))?
                .read_to_end(&mut buf)
                .map_err(err)?;
            let bytes = Arc::new(buf);
            *guard = Some(CachedEntry {
                book: book.to_path_buf(),
                name: name.to_string(),
                bytes: bytes.clone(),
            });
            bytes
        }
    };

    let from = (start as usize).min(bytes.len());
    let to = ((start + len) as usize).min(bytes.len());
    Ok(bytes[from..to].to_vec())
}

/// Dublin Core fields shown in the metadata form. Identifier is read-only.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub creators: Vec<String>,
    pub language: String,
    pub publisher: String,
    pub description: String,
    pub date: String,
    /// Subjects, each with its scheme and code when it has them (see `subjects`).
    pub subjects: Vec<crate::subjects::Subject>,
    pub rights: String,
    /// Series name and position, kept in the package file by `people`.
    pub series: String,
    pub series_index: String,
    /// Collections the book belongs to, other than its series (sets, for example).
    pub collections: Vec<crate::people::Collection>,
    /// People with a role other than author: narrators, translators, illustrators, editors, ….
    pub contributors: Vec<crate::people::Contributor>,
    /// Web pages related to the book, one `dc:relation` each.
    pub links: Vec<String>,
    /// Resources the book was derived from, one `dc:source` each.
    pub sources: Vec<String>,
    /// Read from the OPF, never written by `apply_metadata`.
    pub identifier: String,
    /// The ISBN as 10 or 13 characters (no hyphens); empty when the book has none.
    pub isbn: String,
}

impl Metadata {
    /// Trimmed values, with empty list entries removed. This is what gets written.
    fn writable(&self) -> Metadata {
        let clean = |v: &str| v.trim().to_string();
        let clean_list = |v: &[String]| {
            v.iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        Metadata {
            title: clean(&self.title),
            creators: clean_list(&self.creators),
            language: clean(&self.language),
            publisher: clean(&self.publisher),
            description: clean(&self.description),
            date: clean(&self.date),
            subjects: self.subjects.iter().filter_map(|s| s.cleaned()).collect(),
            rights: clean(&self.rights),
            series: clean(&self.series),
            series_index: clean(&self.series_index),
            collections: self
                .collections
                .iter()
                .map(|c| crate::people::Collection { name: clean(&c.name), kind: clean(&c.kind), position: clean(&c.position) })
                .filter(|c| !c.name.is_empty())
                .collect(),
            contributors: self
                .contributors
                .iter()
                .map(|c| crate::people::Contributor { name: clean(&c.name), role: clean(&c.role) })
                .filter(|c| !c.name.is_empty() && !c.role.is_empty())
                .collect(),
            links: clean_list(&self.links),
            sources: clean_list(&self.sources),
            identifier: String::new(),
            isbn: crate::identifiers::normalize(&self.isbn),
        }
    }
}

/// Dublin Core element local names that `apply_metadata` writes, in output order.
const FIELD_ORDER: [&str; 9] = [
    "title",
    "creator",
    "language",
    "publisher",
    "description",
    "date",
    "rights",
    "relation",
    "source",
];

fn field_key(local: &str) -> Option<&'static str> {
    FIELD_ORDER.iter().copied().find(|f| *f == local)
}

fn read_value(reader: &mut Reader<&[u8]>, e: &BytesStart) -> Result<String, String> {
    let raw = reader.read_text(e.name()).map_err(err)?.into_inner();
    let text = quick_xml::escape::unescape(&raw).map_err(err)?;
    Ok(tidy(&text))
}

/// Tidies a metadata value that a formatter has wrapped or indented in the OPF: each line is
/// trimmed, the lines of a paragraph are joined with spaces, and paragraphs (separated by blank
/// lines) are kept apart with one blank line between them.
fn tidy(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in normalized.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    paragraphs.join("\n\n")
}

pub fn parse_metadata(opf: &str) -> Result<Metadata, String> {
    let mut reader = Reader::from_str(opf);
    reader.config_mut().trim_text(true);

    let mut m = Metadata::default();
    let mut in_meta = false;
    let mut depth = 0usize;

    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            Event::Start(e) if !in_meta => {
                if e.local_name().as_ref() == "metadata" {
                    in_meta = true;
                }
            }
            Event::End(e) if in_meta && depth == 0 && e.local_name().as_ref() == "metadata" => {
                break;
            }
            Event::Start(e) if in_meta && depth == 0 => match e.local_name().as_ref() {
                "title" => m.title = read_value(&mut reader, &e)?,
                "creator" => m.creators.push(read_value(&mut reader, &e)?),
                "language" => m.language = read_value(&mut reader, &e)?,
                "publisher" => m.publisher = read_value(&mut reader, &e)?,
                "description" => m.description = read_value(&mut reader, &e)?,
                "date" => m.date = read_value(&mut reader, &e)?,
                "rights" => m.rights = read_value(&mut reader, &e)?,
                "relation" => m.links.push(read_value(&mut reader, &e)?),
                "source" => m.sources.push(read_value(&mut reader, &e)?),
                _ => depth += 1,
            },
            Event::Start(_) if in_meta => depth += 1,
            Event::End(_) if in_meta => depth = depth.saturating_sub(1),
            _ => {}
        }
    }

    m.subjects = crate::subjects::read(opf)?;
    let ids = crate::identifiers::read(opf)?;
    m.identifier = ids.book_id;
    m.isbn = ids.isbn;
    let people = crate::people::read(opf)?;
    m.series = people.series;
    m.series_index = people.series_index;
    m.contributors = people.contributors;
    m.collections = people.collections;
    Ok(m)
}

fn text_event(value: &str) -> Event<'static> {
    Event::Text(BytesText::from_escaped(quick_xml::escape::escape(value).into_owned()))
}

fn push_fresh(out: &mut Vec<Event<'static>>, prefix: &str, local: &str, value: &str) {
    let qname = format!("{prefix}:{local}");
    out.push(Event::Start(BytesStart::new(qname.clone())));
    out.push(text_event(value));
    out.push(Event::End(BytesEnd::new(qname)));
}

/// The prefix the OPF already uses for Dublin Core elements (usually "dc").
pub(crate) fn dc_prefix(events: &[Event<'static>]) -> String {
    for ev in events {
        if let Event::Start(e) | Event::Empty(e) = ev {
            if FIELD_ORDER.contains(&e.local_name().as_ref()) {
                let qname = e.name().as_ref().to_string();
                if let Some((prefix, _)) = qname.split_once(':') {
                    return prefix.to_string();
                }
            }
        }
    }
    "dc".to_string()
}

fn single(value: &str) -> VecDeque<String> {
    if value.is_empty() {
        VecDeque::new()
    } else {
        VecDeque::from([value.to_string()])
    }
}

/// Returns the OPF with its `<metadata>` block updated to match `m`.
///
/// Existing elements are updated in place, so their attributes (ids, `opf:role`, …)
/// and any unrelated `<meta>` elements are kept. Extra elements are removed and
/// missing ones are appended. `dcterms:modified` is set to now. If nothing
/// changed, the input is returned as-is.
pub fn apply_metadata(opf: &str, m: &Metadata) -> Result<String, String> {
    let wanted = m.writable();
    if !wanted.isbn.is_empty() && !crate::identifiers::is_valid_isbn(&wanted.isbn) {
        return Err(format!("\"{}\" is not a valid ISBN. Check the digits (ISBN-10 or ISBN-13).", m.isbn.trim()));
    }
    if parse_metadata(opf)?.writable() == wanted {
        return Ok(opf.to_string());
    }

    let mut reader = Reader::from_str(opf);
    let mut events: Vec<Event<'static>> = Vec::new();
    loop {
        match reader.read_event().map_err(err)? {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }

    let prefix = dc_prefix(&events);
    let now = iso_utc_now();

    // Values still waiting to be written, per element name. Each existing element
    // takes the next value; leftovers are appended before </metadata>.
    let mut queues: HashMap<&'static str, VecDeque<String>> = HashMap::new();
    queues.insert("title", single(&wanted.title));
    queues.insert("creator", wanted.creators.iter().cloned().collect());
    queues.insert("language", single(&wanted.language));
    queues.insert("publisher", single(&wanted.publisher));
    queues.insert("description", single(&wanted.description));
    queues.insert("date", single(&wanted.date));
    queues.insert("rights", single(&wanted.rights));
    queues.insert("relation", wanted.links.iter().cloned().collect());
    queues.insert("source", wanted.sources.iter().cloned().collect());

    let mut out: Vec<Event<'static>> = Vec::with_capacity(events.len());
    let mut in_meta = false;
    let mut depth = 0usize;
    // While > 0, events belong to an element being replaced or removed.
    let mut skip = 0usize;
    let mut modified_done = false;

    for ev in events {
        if skip > 0 {
            match ev {
                Event::Start(_) => skip += 1,
                Event::End(_) => skip -= 1,
                _ => {}
            }
            continue;
        }

        if !in_meta {
            if let Event::Start(e) = &ev {
                if e.local_name().as_ref() == "metadata" {
                    in_meta = true;
                }
            }
            out.push(ev);
            continue;
        }

        if depth == 0 {
            match &ev {
                Event::End(e) if e.local_name().as_ref() == "metadata" => {
                    for field in FIELD_ORDER {
                        if let Some(queue) = queues.get_mut(field) {
                            while let Some(value) = queue.pop_front() {
                                push_fresh(&mut out, &prefix, field, &value);
                            }
                        }
                    }
                    in_meta = false;
                    out.push(ev);
                    continue;
                }
                Event::Start(e) | Event::Empty(e) => {
                    let is_start = matches!(ev, Event::Start(_));
                    let local = e.local_name().as_ref().to_string();
                    let start = e.clone().into_owned();

                    if let Some(field) = field_key(&local) {
                        if let Some(value) = queues.get_mut(field).and_then(|q| q.pop_front()) {
                            out.push(Event::Start(start.clone()));
                            out.push(text_event(&value));
                            out.push(Event::End(start.to_end().into_owned()));
                        }
                        if is_start {
                            skip = 1;
                        }
                        continue;
                    }

                    let is_modified = local == "meta"
                        && !modified_done
                        && attr(e, "property").ok().flatten().as_deref()
                            == Some("dcterms:modified");
                    if is_modified {
                        modified_done = true;
                        out.push(Event::Start(start.clone()));
                        out.push(text_event(&now));
                        out.push(Event::End(start.to_end().into_owned()));
                        if is_start {
                            skip = 1;
                        }
                        continue;
                    }
                }
                _ => {}
            }
        }

        match &ev {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push(ev);
    }

    let mut writer = Writer::new(Vec::new());
    for ev in out {
        writer.write_event(ev).map_err(err)?;
    }
    let text = String::from_utf8(writer.into_inner()).map_err(err)?;
    let people = crate::people::People {
        series: wanted.series.clone(),
        series_index: wanted.series_index.clone(),
        contributors: wanted.contributors.clone(),
        collections: wanted.collections.clone(),
    };
    let text = crate::people::write(&text, &people)?;
    let text = crate::subjects::write(&text, &wanted.subjects)?;
    crate::identifiers::write(&text, &wanted.isbn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

    const OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Test Book</dc:title>
  </metadata>
  <manifest>
    <item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style.css" media-type="text/css"/>
    <item id="img" href="images/cover%20art.png" media-type="image/png"/>
  </manifest>
  <spine>
    <itemref idref="c1"/>
  </spine>
</package>"#;

    const CH1: &str = "<html><body>one</body></html>";
    const CSS: &str = "p { margin: 0; }";
    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0, 255];

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "epub-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Builds a valid EPUB like the spec wants: mimetype first and stored.
    fn make_epub(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = ZipWriter::new(File::create(path).unwrap());
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.start_file("mimetype", stored).unwrap();
        w.write_all(b"application/epub+zip").unwrap();
        for (name, bytes) in files {
            w.start_file(*name, deflated).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }

    fn sample(dir: &Path) -> PathBuf {
        let path = dir.join("book.epub");
        make_epub(
            &path,
            &[
                ("META-INF/container.xml", CONTAINER.as_bytes()),
                ("OEBPS/content.opf", OPF.as_bytes()),
                ("OEBPS/text/ch1.xhtml", CH1.as_bytes()),
                ("OEBPS/style.css", CSS.as_bytes()),
                ("OEBPS/images/cover art.png", PNG),
            ],
        );
        path
    }

    #[test]
    fn open_parses_title_spine_and_entries() {
        let dir = temp_dir("open");
        let book = open(&sample(&dir)).unwrap();

        assert_eq!(book.title, "Test Book");
        assert_eq!(book.opf_path, "OEBPS/content.opf");
        assert_eq!(book.spine, vec!["OEBPS/text/ch1.xhtml"]);

        let kind_of = |n: &str| book.entries.iter().find(|e| e.name == n).map(|e| e.kind);
        assert_eq!(kind_of("OEBPS/text/ch1.xhtml"), Some(Kind::Html));
        assert_eq!(kind_of("OEBPS/style.css"), Some(Kind::Css));
        assert_eq!(kind_of("OEBPS/images/cover art.png"), Some(Kind::Image));
        assert_eq!(kind_of("mimetype"), Some(Kind::Text));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_text_returns_content_and_rejects_binary() {
        let dir = temp_dir("read");
        let path = sample(&dir);

        assert_eq!(read_text(&path, "OEBPS/text/ch1.xhtml").unwrap(), CH1);
        assert_eq!(read_bytes(&path, "OEBPS/images/cover art.png").unwrap(), PNG);
        assert!(read_text(&path, "OEBPS/images/cover art.png").is_err());
        assert!(read_text(&path, "missing.xhtml").is_err());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolve_handles_relative_encoded_and_fragment_hrefs() {
        assert_eq!(resolve("OEBPS/", "text/a%20b.xhtml#frag"), "OEBPS/text/a b.xhtml");
        assert_eq!(resolve("OEBPS/", "../META-INF/x.xml"), "META-INF/x.xml");
        assert_eq!(resolve("", "ch.xhtml"), "ch.xhtml");
    }

    #[test]
    fn save_applies_changes_and_keeps_mimetype_first_and_stored() {
        let dir = temp_dir("save");
        let src = sample(&dir);
        let dest = dir.join("out.epub");

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "p { color: red; }".to_string());
        changes.insert("OEBPS/new.xhtml".to_string(), "<html>new</html>".to_string());
        save(&src, &dest, &changes).unwrap();

        assert_eq!(read_text(&dest, "OEBPS/style.css").unwrap(), "p { color: red; }");
        assert_eq!(read_text(&dest, "OEBPS/new.xhtml").unwrap(), "<html>new</html>");

        let mut zip = ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        drop(first);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_copies_unchanged_entries_byte_identical() {
        let dir = temp_dir("identical");
        let src = sample(&dir);
        let dest = dir.join("out.epub");

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "changed".to_string());
        save(&src, &dest, &changes).unwrap();

        assert_eq!(
            read_bytes(&src, "OEBPS/text/ch1.xhtml").unwrap(),
            read_bytes(&dest, "OEBPS/text/ch1.xhtml").unwrap()
        );
        assert_eq!(
            read_bytes(&src, "OEBPS/images/cover art.png").unwrap(),
            read_bytes(&dest, "OEBPS/images/cover art.png").unwrap()
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_leaves_original_untouched() {
        let dir = temp_dir("saveas");
        let src = sample(&dir);
        let before = fs::read(&src).unwrap();
        let dest = dir.join("copy.epub");

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "changed".to_string());
        save(&src, &dest, &changes).unwrap();

        assert_eq!(fs::read(&src).unwrap(), before);
        assert_eq!(read_text(&dest, "OEBPS/style.css").unwrap(), "changed");
        assert!(!tmp_path(&dest).exists());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn create_makes_a_valid_book_that_opens() {
        let dir = temp_dir("create");
        let path = dir.join("New Book.epub");

        create(&path, "Tom & Jerry <Vol. 1>", "", "").unwrap();
        let book = open(&path).unwrap();

        assert_eq!(book.title, "Tom & Jerry <Vol. 1>");
        assert_eq!(book.spine, vec!["OEBPS/text/chapter1.xhtml"]);
        assert!(read_text(&path, "OEBPS/nav.xhtml").unwrap().contains("Chapter 1"));

        let mut zip = ZipArchive::new(File::open(&path).unwrap()).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        drop(first);

        assert!(!tmp_path(&path).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn new_books_take_the_language_and_rights_given() {
        let dir = temp_dir("create-defaults");
        let path = dir.join("Defaults.epub");

        create(&path, "Book", "fr-CA", "CC BY 4.0 & more").unwrap();
        let back = parse_metadata(&read_text(&path, "OEBPS/content.opf").unwrap()).unwrap();
        assert_eq!(back.language, "fr-CA");
        assert_eq!(back.rights, "CC BY 4.0 & more");

        // Blank rights are left out, and a blank language falls back to English.
        create(&path, "Book", "  ", " ").unwrap();
        let back = parse_metadata(&read_text(&path, "OEBPS/content.opf").unwrap()).unwrap();
        assert_eq!(back.language, "en");
        assert_eq!(back.rights, "");
        fs::remove_dir_all(dir).unwrap();
    }

    fn entry(name: &str, from: Source) -> LayoutEntry {
        LayoutEntry {
            name: name.to_string(),
            from,
        }
    }

    fn archive(name: &str) -> Source {
        Source::Archive {
            name: name.to_string(),
        }
    }

    #[test]
    fn layout_renames_copy_bytes_unchanged_and_keep_mimetype_first() {
        let dir = temp_dir("layout-rename");
        let src = sample(&dir);
        let dest = dir.join("out.epub");
        let layout = vec![
            entry("META-INF/container.xml", archive("META-INF/container.xml")),
            entry("OEBPS/content.opf", archive("OEBPS/content.opf")),
            entry("OEBPS/text/intro.xhtml", archive("OEBPS/text/ch1.xhtml")),
            entry("OEBPS/style.css", archive("OEBPS/style.css")),
            entry("OEBPS/art/cover.png", archive("OEBPS/images/cover art.png")),
        ];
        let cancel = AtomicBool::new(false);
        save_with_progress(&src, &dest, &HashMap::new(), Some(&layout), &cancel, &mut |_, _| {}).unwrap();

        assert_eq!(read_text(&dest, "OEBPS/text/intro.xhtml").unwrap(), CH1);
        assert_eq!(read_bytes(&dest, "OEBPS/art/cover.png").unwrap(), PNG);
        assert!(read_text(&dest, "OEBPS/text/ch1.xhtml").is_err());

        let mut zip = ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name().unwrap(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);

        // Only the renamed and removed archive entries are reported as changed.
        let changed = changed_entries(&src, &HashMap::new(), Some(&layout)).unwrap();
        assert!(changed.contains("OEBPS/text/ch1.xhtml"));
        assert!(changed.contains("OEBPS/images/cover art.png"));
        assert!(!changed.contains("OEBPS/style.css"));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_copied_file_is_written_twice_from_the_same_archive_entry() {
        let dir = temp_dir("layout-copy");
        let src = sample(&dir);
        let dest = dir.join("out.epub");
        let layout = vec![
            entry("META-INF/container.xml", archive("META-INF/container.xml")),
            entry("OEBPS/content.opf", archive("OEBPS/content.opf")),
            entry("OEBPS/text/ch1.xhtml", archive("OEBPS/text/ch1.xhtml")),
            entry("OEBPS/text/ch1-copy.xhtml", archive("OEBPS/text/ch1.xhtml")),
            entry("OEBPS/style.css", archive("OEBPS/style.css")),
        ];
        let cancel = AtomicBool::new(false);
        save_with_progress(&src, &dest, &HashMap::new(), Some(&layout), &cancel, &mut |_, _| {}).unwrap();

        assert_eq!(read_text(&dest, "OEBPS/text/ch1.xhtml").unwrap(), CH1);
        assert_eq!(read_text(&dest, "OEBPS/text/ch1-copy.xhtml").unwrap(), CH1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn layout_delete_add_text_and_disk_file() {
        let dir = temp_dir("layout-add");
        let src = sample(&dir);
        let dest = dir.join("out.epub");
        let extra = dir.join("extra.bin");
        fs::write(&extra, [1u8, 2, 3]).unwrap();
        let layout = vec![
            entry("META-INF/container.xml", archive("META-INF/container.xml")),
            entry("OEBPS/content.opf", archive("OEBPS/content.opf")),
            entry("OEBPS/text/ch1.xhtml", archive("OEBPS/text/ch1.xhtml")),
            // OEBPS/style.css is left out, so it is deleted.
            entry("OEBPS/notes.txt", Source::Text),
            entry("OEBPS/extra.bin", Source::Disk { path: extra.to_string_lossy().into_owned() }),
        ];
        let changes = HashMap::from([("OEBPS/notes.txt".to_string(), "hello".to_string())]);
        let cancel = AtomicBool::new(false);
        save_with_progress(&src, &dest, &changes, Some(&layout), &cancel, &mut |_, _| {}).unwrap();

        assert!(read_text(&dest, "OEBPS/style.css").is_err());
        assert_eq!(read_text(&dest, "OEBPS/notes.txt").unwrap(), "hello");
        assert_eq!(read_bytes(&dest, "OEBPS/extra.bin").unwrap(), vec![1, 2, 3]);
        assert_eq!(read_text(&dest, "OEBPS/text/ch1.xhtml").unwrap(), CH1);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn layout_validation_refuses_bad_layouts_and_writes_nothing() {
        let dir = temp_dir("layout-bad");
        let src = sample(&dir);
        let dest = dir.join("out.epub");
        let core = |extra: Vec<LayoutEntry>| {
            let mut l = vec![
                entry("META-INF/container.xml", archive("META-INF/container.xml")),
                entry("OEBPS/content.opf", archive("OEBPS/content.opf")),
            ];
            l.extend(extra);
            l
        };
        let text = |n: &str| (n.to_string(), "x".to_string());
        let cases: Vec<(Vec<LayoutEntry>, HashMap<String, String>, &str)> = vec![
            (
                core(vec![entry("A.xhtml", archive("OEBPS/text/ch1.xhtml")), entry("A.xhtml", archive("OEBPS/style.css"))]),
                HashMap::new(),
                "Two files",
            ),
            (vec![entry("OEBPS/content.opf", archive("OEBPS/content.opf"))], HashMap::new(), "must stay"),
            (core(vec![entry("x.css", archive("gone.css"))]), HashMap::new(), "no longer in the book"),
            (core(vec![entry("../evil.css", archive("OEBPS/style.css"))]), HashMap::new(), "not a valid"),
            (
                core(vec![entry("OEBPS/a", Source::Text), entry("OEBPS/a/b", Source::Text)]),
                HashMap::from([text("OEBPS/a"), text("OEBPS/a/b")]),
                "both a file and a folder",
            ),
        ];
        let cancel = AtomicBool::new(false);
        for (layout, changes, expected) in cases {
            match save_with_progress(&src, &dest, &changes, Some(&layout), &cancel, &mut |_, _| {}) {
                Err(SaveError::Failed(message)) => assert!(message.contains(expected), "{message} vs {expected}"),
                other => panic!("expected a failure containing {expected:?}, got {other:?}"),
            }
            assert!(!dest.exists(), "a refused layout must not create the output");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancelling_while_copying_a_disk_file_leaves_the_original_untouched() {
        let dir = temp_dir("layout-cancel");
        let src = sample(&dir);
        let original = fs::read(&src).unwrap();
        let dest = src.clone();
        let big = dir.join("big.bin");
        fs::write(&big, incompressible(3 * 1024 * 1024)).unwrap();
        let layout = vec![
            entry("META-INF/container.xml", archive("META-INF/container.xml")),
            entry("OEBPS/content.opf", archive("OEBPS/content.opf")),
            entry("OEBPS/text/ch1.xhtml", archive("OEBPS/text/ch1.xhtml")),
            entry("OEBPS/style.css", archive("OEBPS/style.css")),
            entry("OEBPS/big.bin", Source::Disk { path: big.to_string_lossy().into_owned() }),
        ];
        let cancel = AtomicBool::new(false);
        let result = save_with_progress(&src, &dest, &HashMap::new(), Some(&layout), &cancel, &mut |_, _| {
            cancel.store(true, Ordering::Relaxed);
        });
        assert_eq!(result, Err(SaveError::Cancelled));
        assert_eq!(fs::read(&src).unwrap(), original);
        assert!(!tmp_path(&dest).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn civil_from_days_matches_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    const OPF_META: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
    <dc:identifier id="book-id">urn:uuid:1234</dc:identifier>
    <dc:title>Old Title</dc:title>
    <dc:creator id="c1" opf:role="aut">Ann Author</dc:creator>
    <dc:creator id="c2" opf:role="aut">Bob Writer</dc:creator>
    <dc:language>en</dc:language>
    <dc:subject>Fiction</dc:subject>
    <dc:description>Old description.</dc:description>
    <dc:rights>All rights reserved</dc:rights>
    <meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
    <meta property="belongs-to-collection" id="col">Series</meta>
  </metadata>
  <manifest></manifest>
  <spine></spine>
</package>"#;

    #[test]
    fn parse_metadata_reads_all_fields() {
        let m = parse_metadata(OPF_META).unwrap();
        assert_eq!(m.title, "Old Title");
        assert_eq!(m.creators, vec!["Ann Author", "Bob Writer"]);
        assert_eq!(m.language, "en");
        assert_eq!(m.subjects, vec![crate::subjects::Subject { label: "Fiction".into(), ..Default::default() }]);
        assert_eq!(m.description, "Old description.");
        assert_eq!(m.rights, "All rights reserved");
        assert_eq!(m.identifier, "urn:uuid:1234");
        assert_eq!(m.publisher, "");
        assert_eq!(m.date, "");
    }

    #[test]
    fn apply_metadata_updates_fields_and_keeps_attributes_and_other_meta() {
        let mut m = parse_metadata(OPF_META).unwrap();
        m.title = "New Title".to_string();
        m.creators = vec!["Ann Author".to_string(), "Cy Third".to_string()];
        m.publisher = "Acme Press".to_string();
        m.description = String::new();

        let out = apply_metadata(OPF_META, &m).unwrap();
        let back = parse_metadata(&out).unwrap();

        assert_eq!(back.title, "New Title");
        assert_eq!(back.creators, vec!["Ann Author", "Cy Third"]);
        assert_eq!(back.publisher, "Acme Press");
        assert_eq!(back.description, "");
        assert_eq!(back.subjects, vec![crate::subjects::Subject { label: "Fiction".into(), ..Default::default() }]);
        assert_eq!(back.identifier, "urn:uuid:1234");

        assert!(out.contains(r#"id="c1""#));
        assert!(out.contains(r#"opf:role="aut""#));
        assert!(out.contains("belongs-to-collection"));
        assert!(!out.contains("2020-01-01T00:00:00Z"));
    }

    #[test]
    fn parse_metadata_tidies_wrapped_and_indented_values() {
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
            <dc:title>\n      The Title\n    </dc:title>\n\
            <dc:description>\n      A keeper tends a lamp that\n      no ship needs.\n\n      Second paragraph.\n    </dc:description>\n\
            </metadata></package>";
        let m = parse_metadata(opf).unwrap();
        assert_eq!(m.title, "The Title");
        assert_eq!(m.description, "A keeper tends a lamp that no ship needs.\n\nSecond paragraph.");
    }

    #[test]
    fn people_and_series_round_trip() {
        let mut m = Metadata::default();
        m.title = "Book".into();
        m.series = "The Lantern Saga".into();
        m.series_index = "2".into();
        let person = |name: &str, role: &str| crate::people::Contributor { name: name.into(), role: role.into() };
        m.contributors = vec![
            person("Nora Voice", "nrt"),
            person("Tom Words", "trl"),
            person("Ida Ink", "ill"),
            person("Eve Editor", "edt"),
        ];
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>Book</dc:title></metadata></package>";
        let written = apply_metadata(opf, &m).unwrap();
        let back = parse_metadata(&written).unwrap();
        assert_eq!(back.series, "The Lantern Saga");
        assert_eq!(back.series_index, "2");
        assert_eq!(back.contributors, m.contributors, "every role round-trips, in order");
        // A second write with the same values changes nothing.
        assert_eq!(apply_metadata(&written, &m).unwrap(), written);
    }

    #[test]
    fn other_contributors_are_kept_when_people_are_rewritten() {
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">            <dc:title>Book</dc:title>            <dc:contributor id=\"ed\">Eve Editor</dc:contributor>            <meta refines=\"#ed\" property=\"role\" scheme=\"marc:relators\">edt</meta>            <dc:contributor id=\"old\">Old Narrator</dc:contributor>            <meta refines=\"#old\" property=\"role\" scheme=\"marc:relators\">nrt</meta>            </metadata></package>";
        let mut m = parse_metadata(opf).unwrap();
        assert!(m.contributors.iter().any(|c| c.name == "Old Narrator" && c.role == "nrt"));
        m.contributors.retain(|c| c.role != "nrt");
        m.contributors.push(crate::people::Contributor { name: "New Narrator".into(), role: "nrt".into() });
        let written = apply_metadata(opf, &m).unwrap();
        let back = parse_metadata(&written).unwrap();
        assert!(back.contributors.iter().any(|c| c.name == "New Narrator" && c.role == "nrt"));
        assert!(written.contains("Eve Editor"), "the editor credit is kept");
        assert!(!written.contains("Old Narrator"), "the replaced narrator is gone");
    }

    #[test]
    fn collections_are_kept_apart_from_the_series() {
        let mut m = Metadata::default();
        m.title = "Book".into();
        m.series = "The Lantern Saga".into();
        m.series_index = "2".into();
        m.collections = vec![
            crate::people::Collection { name: "Dark Fantasy Set".into(), kind: "set".into(), position: String::new() },
            crate::people::Collection { name: "Night Shelf".into(), kind: "series".into(), position: "1.5".into() },
        ];
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>Book</dc:title></metadata></package>";
        let written = apply_metadata(opf, &m).unwrap();
        let back = parse_metadata(&written).unwrap();
        assert_eq!(back.series, "The Lantern Saga");
        assert_eq!(back.series_index, "2");
        assert_eq!(back.collections, m.collections);
        assert!(written.contains(r#"property="collection-type">set</meta>"#));
        assert_eq!(apply_metadata(&written, &m).unwrap(), written);
    }

    #[test]
    fn links_and_sources_round_trip_as_dc_relation_and_dc_source() {
        let mut m = Metadata::default();
        m.title = "Book".into();
        m.links = vec!["https://example.com/book".into(), "https://example.com/author".into()];
        m.sources = vec!["https://example.com/original".into(), "Print edition, 1998".into()];
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>Book</dc:title></metadata></package>";
        let written = apply_metadata(opf, &m).unwrap();
        assert_eq!(written.matches("<dc:relation>").count(), 2);
        assert_eq!(written.matches("<dc:source>").count(), 2);
        let back = parse_metadata(&written).unwrap();
        assert_eq!(back.links, m.links);
        assert_eq!(back.sources, m.sources);
        assert_eq!(apply_metadata(&written, &m).unwrap(), written);
    }

    #[test]
    fn existing_links_and_sources_survive_an_unrelated_edit() {
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">            <dc:title>Book</dc:title>            <dc:relation>https://example.com/a</dc:relation>            <dc:source id=\"src\">https://example.com/original</dc:source>            </metadata></package>";
        let mut m = parse_metadata(opf).unwrap();
        assert_eq!(m.links, vec!["https://example.com/a"]);
        assert_eq!(m.sources, vec!["https://example.com/original"]);
        m.publisher = "Me".into();
        let written = apply_metadata(opf, &m).unwrap();
        assert!(written.contains("https://example.com/a"));
        assert!(written.contains(r#"id="src""#), "the source element keeps its attributes");
        assert_eq!(parse_metadata(&written).unwrap().links, m.links);
    }

    #[test]
    fn removing_a_link_removes_its_element() {
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">            <dc:title>Book</dc:title>            <dc:relation>https://example.com/a</dc:relation>            <dc:relation>https://example.com/b</dc:relation>            </metadata></package>";
        let mut m = parse_metadata(opf).unwrap();
        m.links.retain(|l| l != "https://example.com/a");
        let written = apply_metadata(opf, &m).unwrap();
        assert!(!written.contains("https://example.com/a"));
        assert_eq!(parse_metadata(&written).unwrap().links, vec!["https://example.com/b"]);
    }

    #[test]
    fn calibre_series_is_read_for_epub2_books() {
        let opf = "<package><metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">            <dc:title>Book</dc:title>            <meta name=\"calibre:series\" content=\"Old Saga\"/>            <meta name=\"calibre:series_index\" content=\"3\"/>            </metadata></package>";
        let m = parse_metadata(opf).unwrap();
        assert_eq!(m.series, "Old Saga");
        assert_eq!(m.series_index, "3");
    }

    #[test]
    fn apply_metadata_returns_input_unchanged_when_nothing_differs() {
        let m = parse_metadata(OPF_META).unwrap();
        assert_eq!(apply_metadata(OPF_META, &m).unwrap(), OPF_META);
    }

    #[test]
    fn apply_metadata_escapes_values() {
        let mut m = parse_metadata(OPF_META).unwrap();
        m.title = "Tom & Jerry <Vol. 2>".to_string();

        let out = apply_metadata(OPF_META, &m).unwrap();
        assert!(out.contains("Tom &amp; Jerry &lt;Vol. 2&gt;"));
        assert_eq!(parse_metadata(&out).unwrap().title, "Tom & Jerry <Vol. 2>");
    }

    #[test]
    fn audio_kinds_and_mime_types() {
        for (name, mime) in [
            ("a/clip.mp3", "audio/mpeg"),
            ("a/book.m4b", "audio/mp4"),
            ("a/song.M4A", "audio/mp4"),
            ("a/tone.wav", "audio/wav"),
        ] {
            assert_eq!(Kind::from_name(name), Kind::Audio, "{name}");
            assert_eq!(mime_for(name), mime, "{name}");
        }
    }

    #[test]
    fn video_kinds_and_mime_types() {
        for (name, mime) in [
            ("v/clip.mp4", "video/mp4"),
            ("v/lesson.M4V", "video/mp4"),
            ("v/talk.webm", "video/webm"),
            ("v/old.mov", "video/quicktime"),
        ] {
            assert_eq!(Kind::from_name(name), Kind::Video, "{name}");
            assert_eq!(mime_for(name), mime, "{name}");
        }
    }

    #[test]
    fn odd_video_names_from_real_books_resolve_and_range_read() {
        // Hrefs as written in OPF files: partly percent-encoded, with unicode and brackets.
        let href = "Video/01%20DIMS%20October%20A%26P%20-%20U2\u{ff1a}%20Intro%2C%2010\u{29f8}20\u{29f8}26%20%5B1238028967%5D.mp4";
        let entry = "OEBPS/Video/01 DIMS October A&P - U2\u{ff1a} Intro, 10\u{29f8}20\u{29f8}26 [1238028967].mp4";
        assert_eq!(resolve("OEBPS/", href), entry);

        let dir = temp_dir("odd-names");
        let path = dir.join("odd.epub");
        let video: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 256) as u8).collect();
        let mut w = ZipWriter::new(File::create(&path).unwrap());
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.start_file("mimetype", stored).unwrap();
        w.write_all(b"application/epub+zip").unwrap();
        w.start_file(entry, deflated).unwrap();
        w.write_all(&video).unwrap();
        w.finish().unwrap();

        let cache = Mutex::new(None);
        assert_eq!(entry_size(&path, entry).unwrap(), video.len() as u64);
        assert_eq!(
            read_range(&path, entry, 5_000, 1_000, &cache).unwrap(),
            video[5_000..6_000].to_vec()
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ranged_reads_match_for_stored_and_deflated_entries() {
        let dir = temp_dir("ranges");
        let path = dir.join("media.epub");
        // Deterministic bytes so the comparison is meaningful.
        let audio: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();

        let mut w = ZipWriter::new(File::create(&path).unwrap());
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        w.start_file("mimetype", stored).unwrap();
        w.write_all(b"application/epub+zip").unwrap();
        w.start_file("audio/stored.mp3", stored).unwrap();
        w.write_all(&audio).unwrap();
        w.start_file("audio/deflated.mp3", deflated).unwrap();
        w.write_all(&audio).unwrap();
        w.finish().unwrap();

        let cache = Mutex::new(None);
        for name in ["audio/stored.mp3", "audio/deflated.mp3"] {
            assert_eq!(entry_size(&path, name).unwrap(), audio.len() as u64);
            let got = read_range(&path, name, 1_000, 4_000, &cache).unwrap();
            assert_eq!(got, audio[1_000..5_000].to_vec(), "{name}");
            // Reading to the end must not run past the entry.
            let tail = read_range(&path, name, 49_990, 2_000, &cache).unwrap();
            assert_eq!(tail, audio[49_990..].to_vec(), "{name}");
        }

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mime_for_common_types() {
        assert_eq!(mime_for("OEBPS/ch1.xhtml"), "application/xhtml+xml");
        assert_eq!(mime_for("style.CSS"), "text/css");
        assert_eq!(mime_for("img/cover.png"), "image/png");
        assert_eq!(mime_for("fonts/a.woff2"), "font/woff2");
        assert_eq!(mime_for("blob.bin"), "application/octet-stream");
    }

    #[test]
    fn overlays_map_chapters_to_existing_smil_files_and_read_classes() {
        let dir = temp_dir("overlay");
        let path = dir.join("read.epub");
        let opf = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:title>Read Aloud</dc:title>
    <meta property="media:active-class">hl</meta>
    <meta property="media:playback-active-class">playing</meta>
  </metadata>
  <manifest>
    <item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml" media-overlay="s1"/>
    <item id="c2" href="text/c2.xhtml" media-type="application/xhtml+xml" media-overlay="s2"/>
    <item id="s1" href="smil/c1.smil" media-type="application/smil+xml"/>
    <item id="s2" href="smil/missing.smil" media-type="application/smil+xml"/>
  </manifest>
  <spine><itemref idref="c1"/><itemref idref="c2"/></spine>
</package>"#;
        let container = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
        make_epub(
            &path,
            &[
                ("META-INF/container.xml", container.as_bytes()),
                ("OEBPS/content.opf", opf.as_bytes()),
                ("OEBPS/text/c1.xhtml", b"<html/>"),
                ("OEBPS/text/c2.xhtml", b"<html/>"),
                ("OEBPS/smil/c1.smil", b"<smil/>"),
            ],
        );

        let book = open(&path).unwrap();
        assert_eq!(book.overlays.len(), 1, "missing SMIL must not be mapped");
        assert_eq!(
            book.overlays.get("OEBPS/text/c1.xhtml").map(String::as_str),
            Some("OEBPS/smil/c1.smil")
        );
        assert_eq!(book.media_active_class.as_deref(), Some("hl"));
        assert_eq!(book.media_playback_class.as_deref(), Some("playing"));

        fs::remove_dir_all(dir).unwrap();
    }

    /// Pseudo-random bytes, so deflate cannot shrink them and a save writes many chunks.
    fn incompressible(len: usize) -> Vec<u8> {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect()
    }

    #[test]
    fn save_with_progress_reports_increasing_progress_and_finishes_at_total() {
        let dir = temp_dir("progress");
        let src = dir.join("src.epub");
        let big = incompressible(3_000_000);
        make_epub(
            &src,
            &[
                ("META-INF/container.xml", b"<c/>"),
                ("OEBPS/big.bin", &big),
            ],
        );
        let dest = dir.join("out.epub");
        let cancel = AtomicBool::new(false);

        let mut reports: Vec<(u64, u64)> = Vec::new();
        save_with_progress(&src, &dest, &HashMap::new(), None, &cancel, &mut |done, total| {
            reports.push((done, total));
        })
        .unwrap();

        assert!(reports.len() > 1, "several progress reports for a 3 MB save");
        assert!(reports.windows(2).all(|w| w[0].0 <= w[1].0), "progress never goes back");
        let (last_done, last_total) = *reports.last().unwrap();
        assert_eq!(last_done, last_total);
        assert_eq!(read_bytes(&dest, "OEBPS/big.bin").unwrap(), big);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancelling_a_save_leaves_the_original_untouched() {
        let dir = temp_dir("cancel");
        let src = dir.join("src.epub");
        let big = incompressible(3_000_000);
        make_epub(&src, &[("OEBPS/big.bin", &big)]);
        let before = fs::read(&src).unwrap();
        let dest = dir.join("out.epub");

        let cancel = AtomicBool::new(false);
        let result = save_with_progress(&src, &dest, &HashMap::new(), None, &cancel, &mut |done, _| {
            if done > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        });

        assert_eq!(result, Err(SaveError::Cancelled));
        assert_eq!(fs::read(&src).unwrap(), before, "original unchanged");
        assert!(!dest.exists(), "no output written");
        assert!(!tmp_path(&dest).exists(), "temporary file removed");

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_in_place_replaces_the_book() {
        let dir = temp_dir("inplace");
        let path = sample(&dir);

        let mut changes = HashMap::new();
        changes.insert("OEBPS/style.css".to_string(), "in place".to_string());
        save(&path, &path, &changes).unwrap();

        assert_eq!(read_text(&path, "OEBPS/style.css").unwrap(), "in place");
        assert_eq!(read_text(&path, "OEBPS/text/ch1.xhtml").unwrap(), CH1);

        fs::remove_dir_all(dir).unwrap();
    }
}
