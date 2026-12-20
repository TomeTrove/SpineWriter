//! Reads an EPUB 2 or EPUB 3 file into a [`Project`] in the EPUB 3 model.
//!
//! Spine items become chapters, every other file becomes an asset, and the
//! book's own contents (EPUB 3 `nav` or EPUB 2 NCX, nested) becomes the project's
//! table of contents. File names the exporter cannot write are renamed and every
//! reference to them is updated. Anything that cannot be carried over is listed
//! in the [`ImportReport`] rather than dropped silently.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;
use std::sync::Arc;

use quick_xml::events::{BytesStart, Event};
use quick_xml::name::ResolveResult;
use quick_xml::{NsReader, Reader};
use spine_doc::{from_xhtml, Block, Document};

use crate::export::{PENDING_ID, RESERVED};
use crate::project::{
    Asset, AssetData, Chapter, ItemLink, MetaItem, Metadata, PackageExtras, Project, Source, SpineSlot, TocEntry,
};
use crate::EpubError;

const OPF_NS: &str = "http://www.idpf.org/2007/opf";
const DC_NS: &str = "http://purl.org/dc/elements/1.1/";
const NCX_MEDIA: &str = "application/x-dtbncx+xml";
const XHTML_MEDIA: &str = "application/xhtml+xml";

/// What an import did, for the user to read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportReport {
    /// The OPF version the file declared, e.g. `2.0` or `3.0`.
    pub source_version: String,
    /// Conversions made, for information.
    pub notes: Vec<String>,
    /// Content that was changed, dropped or may need attention.
    pub warnings: Vec<String>,
}

/// Imports the EPUB at `path`. Binary files (images, fonts, audio) are not read
/// here: they stay in the file and are read when the book needs them.
pub fn import_epub(path: &Path) -> Result<(Project, ImportReport), EpubError> {
    let source = Arc::new(Source::of(path)?);
    // Not a larger buffer: the import seeks to thousands of small entry headers, and a
    // seek discards the buffer, so a big buffer is refilled in full for each one.
    let file = BufReader::new(File::open(path)?);
    import_archive(Box::new(file), Some(source))
}

/// Imports an EPUB held in memory. Every file is kept in memory.
pub fn import_epub_bytes(bytes: &[u8]) -> Result<(Project, ImportReport), EpubError> {
    import_archive(Box::new(Cursor::new(bytes.to_vec())), None)
}

/// Either a file or an in-memory buffer; both can be read and seeked.
trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

fn import_archive(
    reader: Box<dyn ReadSeek>,
    source: Option<Arc<Source>>,
) -> Result<(Project, ImportReport), EpubError> {
    let mut files = Archive::new(reader)?;
    let mut report = ImportReport::default();

    let opf_path = find_opf(&mut files)?;
    let opf = parse_opf(&text_of(&mut files, &opf_path, &mut report)?)?;
    report.source_version = if opf.version.is_empty() {
        "unknown".into()
    } else {
        opf.version.clone()
    };
    let opf_dir = dir_of(&opf_path);

    // 1. Manifest, resolved to archive paths.
    let mut items: Vec<Resolved> = Vec::new();
    for item in &opf.manifest {
        let Some(path) = normalize(&opf_dir, &percent_decode(&item.href)) else {
            report
                .warnings
                .push(format!("{} points outside the book and was skipped", item.href));
            continue;
        };
        if !files.has(&path) {
            report.warnings.push(format!(
                "{} is listed in the manifest but missing from the file",
                item.href
            ));
            continue;
        }
        items.push(Resolved {
            id: item.id.clone(),
            path,
            media_type: item.media_type.clone(),
            properties: item.properties.clone(),
        });
    }
    let by_id: HashMap<&str, &Resolved> = items.iter().map(|i| (i.id.as_str(), i)).collect();

    // Contents and cover are consumed, not kept as files.
    let nav = items.iter().find(|i| has_prop(&i.properties, "nav"));
    let ncx = items
        .iter()
        .find(|i| i.media_type == NCX_MEDIA || Some(i.id.as_str()) == opf.spine_toc.as_deref());
    let mut consumed: HashSet<String> = HashSet::new();
    consumed.extend(nav.map(|i| i.path.clone()));
    consumed.extend(ncx.map(|i| i.path.clone()));

    let cover_zip = items
        .iter()
        .find(|i| has_prop(&i.properties, "cover-image"))
        .or_else(|| {
            opf.cover_meta
                .as_deref()
                .and_then(|id| by_id.get(id).copied())
        })
        .map(|i| i.path.clone())
        .or_else(|| {
            opf.guide_cover
                .as_deref()
                .and_then(|h| normalize(&opf_dir, &percent_decode(split_fragment(h).0)))
        });

    // 2. Spine: XHTML items are chapters. Other spine items (videos, audio) are files
    // that keep their place in the reading order: each records the spine item before
    // it, so the writer can put it back after that item.
    let mut chapter_entries: Vec<(String, bool)> = Vec::new();
    let mut media_slots: HashMap<String, (Option<String>, bool)> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut prev: Option<String> = None;
    for (idref, linear) in &opf.spine {
        let Some(item) = by_id.get(idref.as_str()) else {
            report
                .warnings
                .push(format!("spine item {idref} is not in the manifest"));
            continue;
        };
        if consumed.contains(&item.path) || !seen.insert(item.path.clone()) {
            continue;
        }
        if is_xhtml(&item.media_type) {
            chapter_entries.push((item.path.clone(), *linear));
        } else {
            media_slots.insert(item.path.clone(), (prev.clone(), *linear));
        }
        prev = Some(item.path.clone());
    }
    let chapter_set: HashSet<String> = chapter_entries.iter().map(|(p, _)| p.clone()).collect();

    let mut asset_entries: Vec<(String, String)> = Vec::new();
    let mut listed: HashSet<String> = HashSet::new();
    for item in &items {
        if chapter_set.contains(&item.path) || consumed.contains(&item.path) {
            continue;
        }
        if listed.insert(item.path.clone()) {
            asset_entries.push((item.path.clone(), item.media_type.clone()));
        }
    }

    // 3. Re-root: the OPF folder, widened only if some file lies outside it.
    let mut root = opf_dir.clone();
    for path in chapter_entries
        .iter()
        .map(|(p, _)| p)
        .chain(asset_entries.iter().map(|(p, _)| p))
    {
        if !is_under(path, &root) {
            root = common_dir(&root, &dir_of(path));
        }
    }

    // 4. Final names: keep names the writer accepts, rename the rest uniquely.
    let mut taken: HashSet<String> = HashSet::new();
    let mut final_of: HashMap<String, String> = HashMap::new();
    let mut pending: Vec<(String, String, String, bool)> = Vec::new();
    let all: Vec<(String, bool)> = chapter_entries
        .iter()
        .map(|(p, _)| (p.clone(), true))
        .chain(asset_entries.iter().map(|(p, _)| (p.clone(), false)))
        .collect();
    for (zip, is_chapter) in &all {
        let original = strip_root(zip, &root);
        let desired = sanitize(&original, *is_chapter);
        if desired == original && !is_taken(&desired, &taken) {
            taken.insert(desired.clone());
            final_of.insert(zip.clone(), desired);
        } else {
            pending.push((zip.clone(), original, desired, *is_chapter));
        }
    }
    let mut renamed: Vec<String> = Vec::new();
    for (zip, original, desired, _) in pending {
        let final_name = unique_name(&desired, &taken);
        taken.insert(final_name.clone());
        if final_name != original {
            renamed.push(format!("{original} → {final_name}"));
        }
        final_of.insert(zip, final_name);
    }
    if !renamed.is_empty() {
        report.notes.push(format!(
            "Renamed {} file(s) to names the writer accepts: {}",
            renamed.len(),
            renamed.join(", ")
        ));
    }

    // 5. Chapters, with every reference rewritten to the final names. The zip is read
    // in order on this thread; parsing each chapter is independent work, so it is
    // spread across the available cores.
    let mut inputs = Vec::with_capacity(chapter_entries.len());
    for (zip, linear) in &chapter_entries {
        let href = final_of[zip].clone();
        let xml = text_of(&mut files, zip, &mut report)?;
        inputs.push(ChapterInput {
            zip: zip.clone(),
            href,
            linear: *linear,
            xml,
        });
    }
    let mut chapters = Vec::with_capacity(inputs.len());
    for (chapter, warning) in parse_chapters(&inputs, &final_of) {
        report.warnings.extend(warning);
        chapters.push(chapter);
    }

    // 6. Other files. Stylesheets and markup have their references rewritten.
    let mut assets = Vec::with_capacity(asset_entries.len());
    for (zip, media) in &asset_entries {
        let href = final_of[zip].clone();
        let is_text = media == "text/css" || is_markup(media);
        let data = match &source {
            // Binary data stays in the .epub until it is needed.
            Some(source) if !is_text => {
                let (entry, size) = files.entry(zip)?;
                AssetData::Zipped { source: source.clone(), entry, size }
            }
            _ => {
                let bytes = files.read(zip)?;
                AssetData::Memory(if media == "text/css" {
                    rewrite_bytes(bytes, |t| rewrite_css(t, &|r| fix_ref(&final_of, zip, &href, r)))
                } else if is_markup(media) {
                    rewrite_bytes(bytes, |t| rewrite_attrs(t, &|r| fix_ref(&final_of, zip, &href, r)))
                } else {
                    bytes
                })
            }
        };
        // A spine item's predecessor is a chapter or another spine file, both of which
        // have final names by now.
        let spine = media_slots.get(zip).map(|(before, linear)| SpineSlot {
            linear: *linear,
            after: before.as_ref().and_then(|z| final_of.get(z).cloned()),
        });
        assets.push(Asset {
            href,
            data,
            media_type: normalize_media(media),
            spine,
        });
    }

    // 7. Cover: must be one of the image files.
    let cover = match &cover_zip {
        None => None,
        Some(zip) => match asset_entries.iter().find(|(p, _)| p == zip) {
            Some((_, media)) if media.starts_with("image/") => final_of.get(zip).cloned(),
            _ => {
                report.warnings.push(format!(
                    "the cover {} is not an image in the book; no cover was set",
                    strip_root(zip, &root)
                ));
                None
            }
        },
    };

    // 8. Contents: nav (EPUB 3) or NCX (EPUB 2), nested.
    let chapter_final: HashMap<String, String> = chapter_entries
        .iter()
        .map(|(p, _)| (p.clone(), final_of[p].clone()))
        .collect();
    let mut dropped = 0;
    let toc = match (nav, ncx) {
        (Some(nav), _) => {
            let raw = parse_nav(&text_of(&mut files, &nav.path, &mut report)?);
            convert_toc(raw, &dir_of(&nav.path), &chapter_final, &mut dropped)
        }
        (None, Some(ncx)) => {
            report.notes.push("Contents read from the EPUB 2 NCX".into());
            let raw = parse_ncx(&text_of(&mut files, &ncx.path, &mut report)?);
            convert_toc(raw, &dir_of(&ncx.path), &chapter_final, &mut dropped)
        }
        _ => Vec::new(),
    };
    if dropped > 0 {
        report.warnings.push(format!(
            "{dropped} contents entr{} pointed at files that are not chapters and were dropped",
            if dropped == 1 { "y" } else { "ies" }
        ));
    }
    if toc.is_empty() {
        report
            .notes
            .push("No contents were found; the contents will be generated from headings".into());
    }

    // 9. Metadata.
    let mut warnings_meta = Vec::new();
    let title = match opf.title.clone() {
        Some(title) => title,
        None => {
            warnings_meta.push("the book has no title; it was set to Untitled".to_string());
            "Untitled".into()
        }
    };
    let language = match opf.language.clone() {
        Some(language) => language,
        None => {
            warnings_meta.push("the book has no language; it was set to en".to_string());
            "en".into()
        }
    };
    let identifier = opf
        .identifiers
        .iter()
        .find(|(id, _)| *id == opf.unique_id)
        .or(opf.identifiers.first())
        .map(|(_, text)| text.clone());
    report.warnings.extend(warnings_meta);

    let final_by_id: HashMap<&str, &str> = items
        .iter()
        .filter_map(|i| final_of.get(&i.path).map(|f| (i.id.as_str(), f.as_str())))
        .collect();
    let href_of = |id: &str| final_by_id.get(id).map(|h| h.to_string());
    let (package, missing) = package_from(&opf, &href_of);
    let links_kept = package.links.len();
    let mut other = opf.other;
    link_refines(&mut other, &href_of);
    let kept = other.len();

    let metadata = Metadata {
        title,
        authors: opf.authors,
        language,
        identifier,
        publisher: opf.publisher,
        description: opf.description,
        date: opf.date,
        rights: opf.rights,
        subjects: opf.subjects,
        extra: opf.extra,
        other,
        prefix: opf.prefix,
        package,
    };

    // 10. Notes and warnings about what the report must say.
    if opf.version.starts_with('2') {
        report.notes.push(format!(
            "Upgraded from EPUB {}: contents rebuilt as an EPUB 3 nav; an NCX is still written for older readers",
            opf.version
        ));
    }
    report.notes.push(format!(
        "{} chapter(s) and {} other file(s) imported",
        chapters.len(),
        assets.len()
    ));
    if opf.guide_other > 0 {
        report.notes.push(format!(
            "The EPUB 2 guide was dropped ({} entr{} other than the cover)",
            opf.guide_other,
            if opf.guide_other == 1 { "y" } else { "ies" }
        ));
    }
    if links_kept > 0 {
        report.notes.push(format!(
            "{links_kept} link(s) between files kept (read-aloud timing and fallbacks)"
        ));
    }
    if missing > 0 {
        report.warnings.push(format!(
            "{missing} read-aloud or fallback link(s) named a file that is not in the book and were dropped"
        ));
    }
    if kept > 0 {
        report.notes.push(format!(
            "{kept} other package metadata entr{} kept; {} edited in the package source",
            if kept == 1 { "y" } else { "ies" },
            if kept == 1 { "it is" } else { "they are" }
        ));
    }
    if opf.fixed_layout {
        report.warnings.push(
            "this is a fixed-layout book: page layout settings are kept as files but not edited"
                .into(),
        );
    }

    let project = Project {
        metadata,
        chapters,
        assets,
        cover,
        stylesheets: Vec::new(),
        toc,
    };
    Ok((project, report))
}

// ---------------------------------------------------------------------------
// Archive and package
// ---------------------------------------------------------------------------

struct Resolved {
    id: String,
    /// Path inside the archive.
    path: String,
    media_type: String,
    properties: String,
}

/// A chapter whose bytes have been read, waiting to be parsed.
struct ChapterInput {
    /// The entry name in the zip (the key into the final names).
    zip: String,
    /// The name the chapter has in the saved book.
    href: String,
    linear: bool,
    xml: String,
}

/// Parses and rewrites each chapter, in order. The work is split across the available
/// cores in contiguous runs, so the output keeps the spine order and the warnings keep
/// their order too. A chapter that is not well-formed becomes one raw block, with a
/// warning.
fn parse_chapters(
    inputs: &[ChapterInput],
    final_of: &HashMap<String, String>,
) -> Vec<(Chapter, Option<String>)> {
    fn parse_one(input: &ChapterInput, final_of: &HashMap<String, String>) -> (Chapter, Option<String>) {
        let (mut doc, warning) = match from_xhtml(&input.xml) {
            Ok(doc) => (doc, None),
            Err(err) => (
                Document {
                    blocks: vec![Block::Raw(body_of(&input.xml))],
                    ..Default::default()
                },
                Some(format!(
                    "{} is not well-formed XHTML ({}); its body is kept as one raw block",
                    input.href, err.0
                )),
            ),
        };
        rewrite_document(&mut doc, final_of, &input.zip, &input.href);
        let chapter = Chapter {
            href: input.href.clone(),
            document: doc,
            linear: input.linear,
        };
        (chapter, warning)
    }

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(inputs.len());
    if threads <= 1 {
        return inputs.iter().map(|input| parse_one(input, final_of)).collect();
    }
    let run = inputs.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let handles: Vec<_> = inputs
            .chunks(run)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|input| parse_one(input, final_of))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("a chapter parser thread panicked"))
            .collect()
    })
}

/// The files of an EPUB, read on demand. Only the entries the import asks for are
/// inflated, so a book's images are not read unless they are used.
struct Archive {
    zip: zip::ZipArchive<Box<dyn ReadSeek>>,
    /// Entry name (with `/` separators) to its index in the zip.
    index: HashMap<String, usize>,
}

impl Archive {
    fn new(reader: Box<dyn ReadSeek>) -> Result<Archive, EpubError> {
        let zip = zip::ZipArchive::new(reader)?;
        // The names and positions come from the central directory, which is already
        // in memory. Opening each entry (`by_index`) would seek to its header on disk,
        // which is slow for a book with thousands of files.
        let mut index = HashMap::new();
        for name in zip.file_names() {
            if name.ends_with('/') {
                continue;
            }
            if let Some(i) = zip.index_for_name(name) {
                index.insert(name.replace('\\', "/"), i);
            }
        }
        Ok(Archive { zip, index })
    }

    fn has(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }

    fn index_of(&self, name: &str) -> Result<usize, EpubError> {
        self.index
            .get(name)
            .copied()
            .ok_or_else(|| EpubError::Invalid(format!("missing file {name}")))
    }

    /// The file's bytes, inflated now.
    fn read(&mut self, name: &str) -> Result<Vec<u8>, EpubError> {
        let i = self.index_of(name)?;
        let mut entry = self.zip.by_index(i)?;
        let mut data = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut data)?;
        Ok(data)
    }

    /// The name the entry is stored under in the zip, and its size, without reading it.
    fn entry(&mut self, name: &str) -> Result<(String, u64), EpubError> {
        let i = self.index_of(name)?;
        let entry = self.zip.by_index(i)?;
        Ok((entry.name().to_string(), entry.size()))
    }
}

/// The package document: the `container.xml` rootfile, else the first `.opf`.
fn find_opf(files: &mut Archive) -> Result<String, EpubError> {
    if files.has("META-INF/container.xml") {
        let container = files.read("META-INF/container.xml")?;
        let xml = String::from_utf8_lossy(&container);
        let mut reader = Reader::from_str(&xml);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) if local_is(&e, "rootfile") => {
                    if let Some(path) = attr(&e, "full-path")
                        .and_then(|p| normalize("", &percent_decode(&p)))
                    {
                        if files.has(&path) {
                            return Ok(path);
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }
    let mut opfs: Vec<&String> = files
        .index
        .keys()
        .filter(|k| k.to_ascii_lowercase().ends_with(".opf"))
        .collect();
    opfs.sort();
    opfs.first()
        .map(|p| (*p).clone())
        .ok_or_else(|| EpubError::Invalid("the file has no package document (.opf)".into()))
}

#[derive(Default)]
struct Opf {
    version: String,
    unique_id: String,
    identifiers: Vec<(String, String)>,
    title: Option<String>,
    authors: Vec<String>,
    language: Option<String>,
    publisher: Option<String>,
    date: Option<String>,
    description: Option<String>,
    rights: Option<String>,
    subjects: Vec<String>,
    extra: Vec<(String, String)>,
    other: Vec<MetaItem>,
    prefix: Option<String>,
    page_direction: Option<String>,
    spine_props: Vec<(String, String)>,
    bindings: Option<String>,
    collections: Vec<String>,
    fixed_layout: bool,
    manifest: Vec<ManifestItem>,
    spine: Vec<(String, bool)>,
    spine_toc: Option<String>,
    cover_meta: Option<String>,
    guide_cover: Option<String>,
    guide_other: usize,
}

struct ManifestItem {
    id: String,
    href: String,
    media_type: String,
    properties: String,
    overlay: Option<String>,
    fallback: Option<String>,
}

/// A `<bindings>` or `<collection>` element being read, kept as written.
struct RawOpen {
    name: String,
    start: usize,
    depth: usize,
}

/// A metadata element whose text is still being read.
enum Capture {
    Dc { name: String, id: String },
    Meta(MetaItem),
}

/// A metadata element as written. Its `refines` is kept as the id it names until the
/// manifest is known; a `refines` that is not an `#id` reference stays among the attributes.
fn meta_item(name: &str, e: &BytesStart) -> MetaItem {
    let mut item = MetaItem { name: name.to_string(), ..Default::default() };
    for a in e.attributes().flatten() {
        let key = String::from_utf8_lossy(a.key.as_ref()).into_owned();
        let value = a.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
        match (key.as_str(), value.strip_prefix('#')) {
            ("refines", Some(id)) => item.refines = Some(id.to_string()),
            _ => item.attrs.push((key, value)),
        }
    }
    item
}

/// The package structure beyond the model, with every file named by its href. `href_of`
/// gives the href of a manifest id, or `None` when the book does not have that file. Also
/// returns how many links named a file the book does not have.
fn package_from(opf: &Opf, href_of: &dyn Fn(&str) -> Option<String>) -> (PackageExtras, usize) {
    let mut links = Vec::new();
    let mut missing = 0;
    for item in &opf.manifest {
        let Some(item_href) = href_of(&item.id) else {
            continue;
        };
        for (attr, target) in [("media-overlay", &item.overlay), ("fallback", &item.fallback)] {
            let Some(target_id) = target else {
                continue;
            };
            match href_of(target_id) {
                Some(target) => links.push(ItemLink { item: item_href.clone(), attr: attr.into(), target }),
                None => missing += 1,
            }
        }
    }
    let spine_properties = opf
        .spine_props
        .iter()
        .filter_map(|(idref, props)| href_of(idref).map(|href| (href, props.clone())))
        .collect();
    let package = PackageExtras {
        page_direction: opf.page_direction.clone(),
        links,
        spine_properties,
        bindings: opf.bindings.clone(),
        collections: opf.collections.clone(),
    };
    (package, missing)
}

/// Turns each `refines` id in `other` into the href `href_of` gives it. An id that has no
/// href stays in the attributes as written, so the element is kept even then.
fn link_refines(other: &mut [MetaItem], href_of: &dyn Fn(&str) -> Option<String>) {
    for item in other.iter_mut() {
        if let Some(id) = item.refines.take() {
            match href_of(&id) {
                Some(href) => item.refines = Some(href),
                None => item.attrs.push(("refines".into(), format!("#{id}"))),
            }
        }
    }
}

fn parse_opf(xml: &str) -> Result<Opf, EpubError> {
    let mut opf = Opf::default();
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut in_metadata = false;
    let mut capture: Option<(Capture, String, String)> = None;
    let mut raw: Option<RawOpen> = None;
    loop {
        let before = reader.buffer_position() as usize;
        let (ns, event) = reader
            .read_resolved_event()
            .map_err(|e| EpubError::Invalid(format!("package document is not well-formed: {e}")))?;
        if matches!(event, Event::Eof) {
            break;
        }
        // Inside a kept element, only its depth is tracked; the element is kept as written.
        if let Some(open_raw) = raw.as_mut() {
            match event {
                Event::Start(_) => open_raw.depth += 1,
                Event::End(_) => {
                    open_raw.depth -= 1;
                    if open_raw.depth == 0 {
                        let done = raw.take().expect("a kept element is open");
                        keep_raw(&mut opf, &done.name, &xml[done.start..reader.buffer_position() as usize]);
                    }
                }
                _ => {}
            }
            continue;
        }
        // A `<bindings>` or `<collection>` directly in the package.
        if let Event::Start(e) | Event::Empty(e) = &event {
            let local = e.local_name();
            let kept_name = matches!(local.as_ref(), b"bindings" | b"collection");
            if kept_name && (ns_is(&ns, OPF_NS) || matches!(ns, ResolveResult::Unbound)) {
                let name = String::from_utf8_lossy(local.as_ref()).into_owned();
                if matches!(event, Event::Empty(_)) {
                    keep_raw(&mut opf, &name, &xml[before..reader.buffer_position() as usize]);
                } else {
                    raw = Some(RawOpen { name, start: before, depth: 1 });
                }
                continue;
            }
        }
        match event {
            Event::Start(e) => open(&e, &ns, &mut opf, &mut in_metadata, &mut capture, true),
            Event::Empty(e) => open(&e, &ns, &mut opf, &mut in_metadata, &mut capture, false),
            Event::Text(t) => {
                if let (Some((_, _, buf)), Ok(text)) = (capture.as_mut(), t.unescape()) {
                    buf.push_str(&text);
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if capture.as_ref().is_some_and(|(_, elem, _)| *elem == name) {
                    if let Some((kind, _, text)) = capture.take() {
                        finish(kind, text.trim(), &mut opf);
                    }
                }
                if name == "metadata" {
                    in_metadata = false;
                }
            }
            _ => {}
        }
    }
    Ok(opf)
}

/// Keeps a `<bindings>` or `<collection>` element as the text it was written as.
fn keep_raw(opf: &mut Opf, name: &str, text: &str) {
    // The text is kept from the element's own start, so the whitespace before it is dropped.
    let text = text.trim().to_string();
    if name == "bindings" {
        opf.bindings = Some(text);
    } else {
        opf.collections.push(text);
    }
}

fn open(
    e: &BytesStart,
    ns: &ResolveResult,
    opf: &mut Opf,
    in_metadata: &mut bool,
    capture: &mut Option<(Capture, String, String)>,
    start: bool,
) {
    let local = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
    if ns_is(ns, DC_NS) {
        if *in_metadata && start {
            let id = attr(e, "id").unwrap_or_default();
            *capture = Some((
                Capture::Dc {
                    name: local.clone(),
                    id,
                },
                local,
                String::new(),
            ));
        }
        return;
    }
    // Some files leave the OPF namespace unbound; accept those too.
    if !(ns_is(ns, OPF_NS) || matches!(ns, ResolveResult::Unbound)) {
        return;
    }
    match local.as_str() {
        "package" => {
            opf.version = attr(e, "version").unwrap_or_default();
            opf.unique_id = attr(e, "unique-identifier").unwrap_or_default();
            opf.prefix = attr(e, "prefix");
        }
        "metadata" if start => *in_metadata = true,
        "meta" if *in_metadata => {
            if let Some(name) = attr(e, "name") {
                if name == "cover" {
                    opf.cover_meta = attr(e, "content");
                } else {
                    opf.other.push(meta_item("meta", e));
                }
            } else if attr(e, "property").is_some() {
                let item = meta_item("meta", e);
                if start {
                    *capture = Some((Capture::Meta(item), local, String::new()));
                } else {
                    finish(Capture::Meta(item), "", opf);
                }
            }
        }
        "link" if *in_metadata => opf.other.push(meta_item("link", e)),
        "item" => opf.manifest.push(ManifestItem {
            id: attr(e, "id").unwrap_or_default(),
            href: attr(e, "href").unwrap_or_default(),
            media_type: attr(e, "media-type").unwrap_or_default(),
            properties: attr(e, "properties").unwrap_or_default(),
            overlay: attr(e, "media-overlay"),
            fallback: attr(e, "fallback"),
        }),
        "itemref" => {
            let idref = attr(e, "idref").unwrap_or_default();
            if let Some(props) = attr(e, "properties") {
                opf.spine_props.push((idref.clone(), props));
            }
            opf.spine.push((idref, attr(e, "linear").as_deref() != Some("no")));
        }
        "spine" => {
            opf.spine_toc = attr(e, "toc");
            opf.page_direction = attr(e, "page-progression-direction");
        }
        "reference" => {
            if attr(e, "type").as_deref() == Some("cover") {
                opf.guide_cover = attr(e, "href");
            } else {
                opf.guide_other += 1;
            }
        }
        _ => {}
    }
}

fn finish(kind: Capture, text: &str, opf: &mut Opf) {
    match kind {
        Capture::Dc { name, id } => {
            if text.is_empty() {
                return;
            }
            let text = text.to_string();
            match name.as_str() {
                "title" => set_first(&mut opf.title, text),
                "creator" => opf.authors.push(text),
                "language" => set_first(&mut opf.language, text),
                "identifier" => opf.identifiers.push((id, text)),
                "publisher" => set_first(&mut opf.publisher, text),
                "date" => set_first(&mut opf.date, text),
                "description" => set_first(&mut opf.description, text),
                "rights" => set_first(&mut opf.rights, text),
                "subject" => opf.subjects.push(text),
                other => {
                    if other.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                        opf.extra.push((format!("dc:{other}"), text));
                    } else {
                        opf.other.push(MetaItem {
                            name: format!("dc:{other}"),
                            text,
                            ..Default::default()
                        });
                    }
                }
            }
        }
        Capture::Meta(mut item) => {
            let prop = item.attrs.iter().find(|(k, _)| k == "property").map(|(_, v)| v.as_str());
            // The modified date is written again on every export, so it is not kept.
            if prop == Some("dcterms:modified") {
                return;
            }
            if prop == Some("rendition:layout") {
                opf.fixed_layout |= text == "pre-paginated";
            }
            item.text = text.to_string();
            opf.other.push(item);
        }
    }
}

fn set_first(slot: &mut Option<String>, text: String) {
    if slot.is_none() {
        *slot = Some(text);
    }
}

// ---------------------------------------------------------------------------
// Contents
// ---------------------------------------------------------------------------

#[derive(Default)]
struct RawToc {
    label: String,
    href: String,
    children: Vec<RawToc>,
}

/// EPUB 3 `<nav epub:type="toc">`, nested `<ol>`/`<li>`/`<a>`. An item with text
/// but no link takes that text as its label, so it becomes a section.
fn parse_nav(xml: &str) -> Vec<RawToc> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut root = Vec::new();
    let mut stack: Vec<RawToc> = Vec::new();
    // The text directly inside each open item, outside any link or heading.
    let mut bare: Vec<String> = Vec::new();
    let mut in_toc = false;
    let mut label: Option<String> = None;
    loop {
        let Ok(event) = reader.read_event() else { break };
        match &event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => {
                let start = matches!(event, Event::Start(_));
                match e.local_name().as_ref() {
                    b"nav" if start => {
                        in_toc = attr(e, "epub:type")
                            .is_some_and(|t| t.split_whitespace().any(|x| x == "toc"));
                    }
                    b"li" if in_toc && start => {
                        stack.push(RawToc::default());
                        bare.push(String::new());
                    }
                    b"a" if in_toc && start => {
                        if let Some(top) = stack.last_mut() {
                            top.href = attr(e, "href").unwrap_or_default();
                        }
                        label = Some(String::new());
                    }
                    // A heading with no link: a section grouping the entries under it.
                    b"span" if in_toc && start => label = Some(String::new()),
                    _ => {}
                }
            }
            Event::Text(t) => {
                if let Ok(text) = t.unescape() {
                    match label.as_mut() {
                        Some(buf) => buf.push_str(&text),
                        None => {
                            // Text in an item with no link. Pieces are joined with a space,
                            // since trimming removed the spaces around them.
                            let text = text.trim();
                            if let (Some(buf), false) = (bare.last_mut(), text.is_empty()) {
                                if !buf.is_empty() {
                                    buf.push(' ');
                                }
                                buf.push_str(text);
                            }
                        }
                    }
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"a" | b"span" => {
                    if let Some(text) = label.take() {
                        if let Some(top) = stack.last_mut() {
                            top.label = collapse(&text);
                        }
                    }
                }
                b"li" if in_toc => {
                    let text = bare.pop().unwrap_or_default();
                    if let Some(mut done) = stack.pop() {
                        if done.label.is_empty() {
                            done.label = collapse(&text);
                        }
                        attach(&mut stack, &mut root, done);
                    }
                }
                b"nav" => in_toc = false,
                _ => {}
            },
            _ => {}
        }
    }
    root
}

/// EPUB 2 NCX: nested `navPoint`s with `navLabel/text` and `content/@src`.
fn parse_ncx(xml: &str) -> Vec<RawToc> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut root = Vec::new();
    let mut stack: Vec<RawToc> = Vec::new();
    let mut text: Option<String> = None;
    loop {
        let Ok(event) = reader.read_event() else { break };
        match &event {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"navPoint" if matches!(event, Event::Start(_)) => stack.push(RawToc::default()),
                b"content" => {
                    if let Some(top) = stack.last_mut() {
                        top.href = attr(e, "src").unwrap_or_default();
                    }
                }
                b"text" if matches!(event, Event::Start(_)) => text = Some(String::new()),
                _ => {}
            },
            Event::Text(t) => {
                if let (Some(buf), Ok(s)) = (text.as_mut(), t.unescape()) {
                    buf.push_str(&s);
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"text" => {
                    if let Some(s) = text.take() {
                        if let Some(top) = stack.last_mut() {
                            if top.label.is_empty() {
                                top.label = collapse(&s);
                            }
                        }
                    }
                }
                b"navPoint" => {
                    if let Some(done) = stack.pop() {
                        attach(&mut stack, &mut root, done);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    root
}

fn attach(stack: &mut [RawToc], root: &mut Vec<RawToc>, done: RawToc) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(done),
        None => root.push(done),
    }
}

/// Maps raw contents entries onto chapters. Entries that point at anything else
/// are dropped, keeping their children, and counted in `dropped`. Entries with no
/// link are sections: they are kept, even with no label, with their children.
fn convert_toc(
    entries: Vec<RawToc>,
    base: &str,
    chapters: &HashMap<String, String>,
    dropped: &mut usize,
) -> Vec<TocEntry> {
    let mut out = Vec::new();
    for entry in entries {
        let children = convert_toc(entry.children, base, chapters, dropped);
        if entry.href.is_empty() {
            // A section: it has no target, but keeps its label and entries.
            out.push(TocEntry {
                label: entry.label,
                href: String::new(),
                children,
            });
            continue;
        }
        match resolve_toc_href(&entry.href, base, chapters) {
            Some(href) => {
                let label = if entry.label.is_empty() {
                    href.clone()
                } else {
                    entry.label
                };
                out.push(TocEntry {
                    label,
                    href,
                    children,
                });
            }
            None => {
                if !entry.href.is_empty() {
                    *dropped += 1;
                }
                out.extend(children);
            }
        }
    }
    out
}

fn resolve_toc_href(href: &str, base: &str, chapters: &HashMap<String, String>) -> Option<String> {
    if href.is_empty() {
        return None;
    }
    let (path, fragment) = split_fragment(href);
    let zip = normalize(base, &percent_decode(path))?;
    let proj = chapters.get(&zip)?;
    Some(format!("{proj}{fragment}"))
}

// ---------------------------------------------------------------------------
// Names and references
// ---------------------------------------------------------------------------

/// Rewrites a reference in a file to the final name of its target, when the
/// target is part of the book. Other references are returned unchanged.
fn fix_ref(
    final_of: &HashMap<String, String>,
    from_zip: &str,
    from_proj: &str,
    reference: &str,
) -> String {
    if reference.is_empty() || reference.starts_with('#') || is_external(reference) {
        return reference.to_string();
    }
    let (path, fragment) = split_fragment(reference);
    let Some(target_zip) = normalize(&dir_of(from_zip), &percent_decode(path)) else {
        return reference.to_string();
    };
    match final_of.get(&target_zip) {
        Some(target) => format!("{}{fragment}", relative_path(&dir_of(from_proj), target)),
        None => reference.to_string(),
    }
}

fn rewrite_document(
    doc: &mut Document,
    final_of: &HashMap<String, String>,
    from_zip: &str,
    from_proj: &str,
) {
    let fix = |r: &str| fix_ref(final_of, from_zip, from_proj, r);
    for css in &mut doc.stylesheets {
        *css = fix(css.as_str());
    }
    for block in &mut doc.blocks {
        match block {
            Block::Image { src, .. } => *src = fix(src.as_str()),
            Block::Paragraph { runs, .. }
            | Block::Heading { runs, .. }
            | Block::Quote { runs, .. }
            | Block::ListItem { runs, .. }
            | Block::Cell { runs, .. } => {
                for run in runs {
                    if let Some(link) = run.marks.link.as_mut() {
                        *link = fix(link.as_str());
                    }
                }
            }
            Block::Raw(xml) => *xml = rewrite_attrs(xml, &fix),
            _ => {}
        }
    }
}

/// Rewrites `href`, `src`, `data`, `poster` and `xlink:href` values.
fn rewrite_attrs(xml: &str, f: &impl Fn(&str) -> String) -> String {
    const ATTRS: [&str; 5] = ["href", "src", "data", "poster", "xlink:href"];
    let bytes = xml.as_bytes();
    let mut out = String::with_capacity(xml.len());
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'=' && i + 1 < bytes.len() && (bytes[i + 1] == b'"' || bytes[i + 1] == b'\'')
        {
            let quote = bytes[i + 1];
            let mut s = i;
            while s > 0
                && (bytes[s - 1].is_ascii_alphanumeric() || matches!(bytes[s - 1], b':' | b'-' | b'_'))
            {
                s -= 1;
            }
            if ATTRS.contains(&&xml[s..i]) {
                if let Some(len) = bytes[i + 2..].iter().position(|&b| b == quote) {
                    let start = i + 2;
                    let end = start + len;
                    out.push_str(&xml[last..start]);
                    out.push_str(&f(&xml[start..end]));
                    last = end;
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&xml[last..]);
    out
}

/// Rewrites `url(...)` and `@import "..."` in a stylesheet.
fn rewrite_css(css: &str, f: &impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("url(") {
        out.push_str(&rest[..i + 4]);
        rest = &rest[i + 4..];
        let end = rest.find(')').unwrap_or(rest.len());
        let inner = rest[..end].trim();
        let (quote, value) = match inner.chars().next() {
            Some(q @ ('"' | '\'')) if inner.len() >= 2 && inner.ends_with(q) => {
                (&inner[..1], &inner[1..inner.len() - 1])
            }
            _ => ("", inner),
        };
        if value.starts_with("data:") {
            out.push_str(&rest[..end]);
        } else {
            out.push_str(quote);
            out.push_str(&f(value));
            out.push_str(quote);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);

    let mut rewritten = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(i) = rest.find("@import") {
        rewritten.push_str(&rest[..i + 7]);
        rest = &rest[i + 7..];
        let trimmed = rest.trim_start();
        let gap = rest.len() - trimmed.len();
        rewritten.push_str(&rest[..gap]);
        rest = trimmed;
        if let Some(q @ ('"' | '\'')) = rest.chars().next() {
            if let Some(len) = rest[1..].find(q) {
                rewritten.push(q);
                rewritten.push_str(&f(&rest[1..1 + len]));
                rewritten.push(q);
                rest = &rest[len + 2..];
            }
        }
    }
    rewritten.push_str(rest);
    rewritten
}

/// Applies a text rewrite to a file, keeping the original bytes when nothing changed.
fn rewrite_bytes(bytes: Vec<u8>, f: impl Fn(&str) -> String) -> Vec<u8> {
    let text = decode_text(&bytes).0;
    let rewritten = f(&text);
    if rewritten == text {
        bytes
    } else {
        rewritten.into_bytes()
    }
}

/// The body of a document, used when its markup cannot be read as XHTML.
fn body_of(xml: &str) -> String {
    let Some(start) = xml.find("<body") else {
        return String::new();
    };
    let Some(open_end) = xml[start..].find('>') else {
        return String::new();
    };
    let inner = start + open_end + 1;
    let end = xml[inner..].rfind("</body>").map_or(xml.len(), |e| inner + e);
    xml[inner..end].to_string()
}

/// A file name the writer accepts: no spaces or reserved characters; chapters
/// end in `.xhtml`.
fn sanitize(path: &str, chapter: bool) -> String {
    let mut parts: Vec<String> = path
        .split('/')
        .map(|seg| {
            seg.chars()
                .map(|c| {
                    if c.is_control() || " ?#%\\\"<>".contains(c) {
                        '-'
                    } else {
                        c
                    }
                })
                .collect()
        })
        .collect();
    if let Some(last) = parts.last_mut() {
        if chapter {
            let stem = match last.rfind('.') {
                Some(i) if matches!(last[i..].to_ascii_lowercase().as_str(), ".xhtml" | ".html" | ".htm") => {
                    last[..i].to_string()
                }
                _ => last.clone(),
            };
            *last = format!("{stem}.xhtml");
        }
        if last.is_empty() {
            *last = "file".into();
        }
    }
    parts.join("/")
}

fn is_taken(name: &str, taken: &HashSet<String>) -> bool {
    taken.contains(name) || (!name.contains('/') && RESERVED.contains(&name))
}

/// `name` if free, else `stem-2.ext`, `stem-3.ext`, ...
fn unique_name(name: &str, taken: &HashSet<String>) -> String {
    if !is_taken(name, taken) {
        return name.to_string();
    }
    let file_start = name.rfind('/').map_or(0, |s| s + 1);
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > file_start => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..)
        .map(|n| format!("{stem}-{n}{ext}"))
        .find(|candidate| !is_taken(candidate, taken))
        .expect("an unused name exists")
}

// ---------------------------------------------------------------------------
// Paths and text
// ---------------------------------------------------------------------------

/// Resolves `href` against `base_dir` (both archive-relative, `/`-separated).
fn normalize(base_dir: &str, href: &str) -> Option<String> {
    let mut parts: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in href.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn dir_of(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_default()
}

fn is_under(path: &str, root: &str) -> bool {
    root.is_empty() || path.starts_with(&format!("{root}/"))
}

fn common_dir(a: &str, b: &str) -> String {
    a.split('/')
        .filter(|s| !s.is_empty())
        .zip(b.split('/').filter(|s| !s.is_empty()))
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect::<Vec<_>>()
        .join("/")
}

fn strip_root(path: &str, root: &str) -> String {
    if root.is_empty() {
        path.to_string()
    } else {
        path[root.len() + 1..].to_string()
    }
}

/// `target` as seen from the folder `from_dir`.
fn relative_path(from_dir: &str, target: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let to: Vec<&str> = target.split('/').filter(|s| !s.is_empty()).collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out = "../".repeat(from.len() - common);
    out.push_str(&to[common..].join("/"));
    out
}

fn split_fragment(href: &str) -> (&str, &str) {
    match href.find('#') {
        Some(i) => (&href[..i], &href[i..]),
        None => (href, ""),
    }
}

fn is_external(reference: &str) -> bool {
    match reference.find(':') {
        Some(i) if i > 0 => {
            reference[..i]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && !reference[..i].contains('/')
        }
        _ => false,
    }
}

fn is_xhtml(media: &str) -> bool {
    media == XHTML_MEDIA || media == "text/html"
}

fn is_markup(media: &str) -> bool {
    is_xhtml(media) || media == "image/svg+xml"
}

/// Legacy and vendor media types, mapped to the ones EPUB 3 uses.
fn normalize_media(media: &str) -> Option<String> {
    let mapped = match media {
        "" | "application/octet-stream" => return None,
        "application/x-font-ttf" | "application/x-font-truetype" => "font/ttf",
        "application/vnd.ms-opentype" | "application/x-font-opentype" => "font/otf",
        "application/font-woff" => "font/woff",
        other => other,
    };
    Some(mapped.to_string())
}

fn has_prop(properties: &str, name: &str) -> bool {
    properties.split_whitespace().any(|p| p == name)
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|d| d as u8)
}

/// Decodes an archive file, reporting a conversion when it was not UTF-8.
fn text_of(files: &mut Archive, path: &str, report: &mut ImportReport) -> Result<String, EpubError> {
    let bytes = files.read(path)?;
    let (text, converted) = decode_text(&bytes);
    if let Some(encoding) = converted {
        report
            .notes
            .push(format!("{path} was converted from {encoding} to UTF-8"));
    }
    Ok(text)
}

/// Text from bytes. Returns the encoding name when it was not UTF-8.
fn decode_text(bytes: &[u8]) -> (String, Option<&'static str>) {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(bytes);
        let converted = (encoding != encoding_rs::UTF_8).then(|| encoding.name());
        return (text.into_owned(), converted);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.to_string(), None);
    }
    // Legacy 8-bit text: use the declared encoding, else Windows-1252 (what old books usually are).
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).into_owned();
    let declared = ["encoding=", "charset="].iter().find_map(|key| {
        let at = head.find(key)? + key.len();
        let rest = head[at..].trim_start_matches(['"', '\'', ' ']);
        let end = rest.find(['"', '\'', ' ', '>', ';', '/'])?;
        encoding_rs::Encoding::for_label(rest[..end].as_bytes())
    });
    let encoding = declared.unwrap_or(encoding_rs::WINDOWS_1252);
    let (text, _, _) = encoding.decode(bytes);
    (text.into_owned(), Some(encoding.name()))
}

fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name.as_bytes())
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

fn local_is(e: &BytesStart, name: &str) -> bool {
    e.local_name().as_ref() == name.as_bytes()
}

fn ns_is(ns: &ResolveResult, uri: &str) -> bool {
    matches!(ns, ResolveResult::Bound(n) if n.as_ref() == uri.as_bytes())
}

// ---------------------------------------------------------------------------
// Editing generated files
// ---------------------------------------------------------------------------

/// Applies edited text of a generated file (zip path, e.g. `OEBPS/content.opf`)
/// to `project`. The project is changed only when the whole text is accepted.
///
/// Parts of the package the model does not hold (EPUB 3 `meta` properties,
/// manifest entries for files that are not in the book) are not carried over;
/// the next export writes the package again from the model.
pub fn apply_package_file(project: &mut Project, path: &str, text: &str) -> Result<(), EpubError> {
    match path {
        "mimetype" => {
            if text.trim() != "application/epub+zip" {
                return Err(EpubError::Invalid(
                    "mimetype must be exactly application/epub+zip".into(),
                ));
            }
            Ok(())
        }
        "META-INF/container.xml" => {
            check_xml(text, "container.xml")?;
            if text.contains("full-path=\"OEBPS/content.opf\"") {
                Ok(())
            } else {
                Err(EpubError::Invalid(
                    "container.xml must point its rootfile at OEBPS/content.opf".into(),
                ))
            }
        }
        "OEBPS/content.opf" => {
            let opf = parse_opf(text)?;
            apply_opf(project, opf)
        }
        "OEBPS/nav.xhtml" => {
            check_xml(text, "nav.xhtml")?;
            project.toc = toc_from_book(project, parse_nav(text));
            Ok(())
        }
        "OEBPS/toc.ncx" => {
            check_xml(text, "toc.ncx")?;
            project.toc = toc_from_book(project, parse_ncx(text));
            Ok(())
        }
        other => Err(EpubError::Invalid(format!("{other} is not a generated file"))),
    }
}

fn check_xml(text: &str, what: &str) -> Result<(), EpubError> {
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => {
                return Err(EpubError::Invalid(format!("{what} is not well-formed: {e}")));
            }
        }
    }
}

/// Maps contents entries onto the book's chapters, dropping entries that point elsewhere.
fn toc_from_book(project: &Project, raw: Vec<RawToc>) -> Vec<TocEntry> {
    let chapters: HashMap<String, String> = project
        .chapters
        .iter()
        .map(|c| (c.href.clone(), c.href.clone()))
        .collect();
    let mut dropped = 0;
    convert_toc(raw, "", &chapters, &mut dropped)
}

/// Copies the package's metadata, cover and spine (order and `linear`) into `project`.
fn apply_opf(project: &mut Project, opf: Opf) -> Result<(), EpubError> {
    let title = opf.title.clone().unwrap_or_default();
    if title.is_empty() {
        return Err(EpubError::Invalid("dc:title is missing or empty".into()));
    }
    let identifier = opf
        .identifiers
        .iter()
        .find(|(id, _)| *id == opf.unique_id)
        .or_else(|| opf.identifiers.first())
        .map(|(_, text)| text.clone())
        .filter(|text| text.as_str() != PENDING_ID);

    let manifest_href: HashMap<&str, &str> = opf
        .manifest
        .iter()
        .map(|item| (item.id.as_str(), item.href.as_str()))
        .collect();
    let mut other = opf.other.clone();
    link_refines(&mut other, &|id| manifest_href.get(id).map(|h| h.to_string()));

    let m = &mut project.metadata;
    m.title = title;
    m.language = opf.language.clone().unwrap_or_else(|| m.language.clone());
    m.authors = opf.authors.clone();
    m.identifier = identifier;
    m.publisher = opf.publisher.clone();
    m.date = opf.date.clone();
    m.description = opf.description.clone();
    m.rights = opf.rights.clone();
    m.subjects = opf.subjects.clone();
    m.extra = opf.extra.clone();
    m.other = other;
    m.prefix = opf.prefix.clone();
    m.package = package_from(&opf, &|id| manifest_href.get(id).map(|h| h.to_string())).0;

    let cover = opf
        .manifest
        .iter()
        .find(|item| item.properties.split(' ').any(|p| p == "cover-image"))
        .map(|item| item.href.clone());
    project.cover = cover.filter(|href| project.assets.iter().any(|a| &a.href == href));

    let href_of: HashMap<&str, &str> = opf
        .manifest
        .iter()
        .map(|item| (item.id.as_str(), item.href.as_str()))
        .collect();
    let mut chapters = std::mem::take(&mut project.chapters);
    let mut reordered = Vec::with_capacity(chapters.len());
    for (idref, linear) in &opf.spine {
        let Some(href) = href_of.get(idref.as_str()) else {
            continue;
        };
        if let Some(at) = chapters.iter().position(|c| c.href == *href) {
            let mut chapter = chapters.remove(at);
            chapter.linear = *linear;
            reordered.push(chapter);
        }
    }
    // Chapters left out of the spine keep their place after the spine.
    reordered.append(&mut chapters);
    project.chapters = reordered;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::write_epub;
    use std::io::{Read, Write};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn make_epub(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    const CONTAINER_OEBPS: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

    const EPUB2_OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="BookId">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf">
<dc:title>Old &amp; New</dc:title>
<dc:creator opf:role="aut" opf:file-as="Writer, A.">A. Writer</dc:creator>
<dc:language>en-GB</dc:language>
<dc:identifier id="BookId" opf:scheme="UUID">urn:uuid:abc-123</dc:identifier>
<dc:subject>History</dc:subject>
<dc:rights>Public domain</dc:rights>
<dc:source>Original print</dc:source>
<meta name="cover" content="cover-img"/>
</metadata>
<manifest>
<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
<item id="cover-img" href="images/cover%20art.jpg" media-type="image/jpeg"/>
<item id="css" href="styles/site.css" media-type="text/css"/>
<item id="ch1" href="text/chapter%201.xhtml" media-type="application/xhtml+xml"/>
<item id="ch2" href="text/chapter2.html" media-type="application/xhtml+xml"/>
<item id="font" href="fonts/body.ttf" media-type="application/x-font-ttf"/>
</manifest>
<spine toc="ncx">
<itemref idref="ch1"/>
<itemref idref="ch2" linear="no"/>
</spine>
<guide><reference type="cover" title="Cover" href="text/chapter%201.xhtml"/><reference type="text" title="Start" href="text/chapter%201.xhtml"/></guide>
</package>"#;

    const EPUB2_NCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1">
<head><meta name="dtb:uid" content="BookId"/></head>
<docTitle><text>Old &amp; New</text></docTitle>
<navMap>
<navPoint id="p1" playOrder="1"><navLabel><text>Part One</text></navLabel><content src="text/chapter%201.xhtml#start"/>
<navPoint id="p2" playOrder="2"><navLabel><text>Notes</text></navLabel><content src="text/chapter2.html"/></navPoint>
</navPoint>
</navMap>
</ncx>"#;

    const CHAPTER_1: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title>
<link rel="stylesheet" type="text/css" href="../styles/site.css"/></head>
<body><h1 class="title" id="start">One &amp; Two&nbsp;Plus</h1>
<p class="lead">Hello&mdash;world <img src="../images/cover%20art.jpg" alt="Cover"/></p>
<p><a href="chapter2.html">Next</a></p></body></html>"#;

    const CHAPTER_2: &str = r#"<html><head><title>Notes</title></head><body><p>Note with &copy; and <br>break</p></body></html>"#;

    fn epub2() -> Vec<u8> {
        make_epub(&[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", CONTAINER_OEBPS.as_bytes()),
            ("OEBPS/content.opf", EPUB2_OPF.as_bytes()),
            ("OEBPS/toc.ncx", EPUB2_NCX.as_bytes()),
            ("OEBPS/images/cover art.jpg", b"\xff\xd8jpeg"),
            (
                "OEBPS/styles/site.css",
                b".x { background: url(../images/cover%20art.jpg); }",
            ),
            ("OEBPS/text/chapter 1.xhtml", CHAPTER_1.as_bytes()),
            ("OEBPS/text/chapter2.html", CHAPTER_2.as_bytes()),
            ("OEBPS/fonts/body.ttf", b"\x00\x01\x00\x00font"),
        ])
    }

    const EPUB3_OPF: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="uid" xml:lang="fr">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="uid">urn:isbn:123</dc:identifier>
<dc:title>Trois</dc:title>
<dc:language>fr</dc:language>
<meta property="dcterms:modified">2020-01-01T00:00:00Z</meta>
<meta property="rendition:layout">reflowable</meta>
</metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml"/>
<item id="logo" href="../shared/logo.png" media-type="image/png"/>
</manifest>
<spine><itemref idref="c1"/></spine>
</package>"#;

    const EPUB3_NAV: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<body>
<nav epub:type="toc"><ol>
<li><a href="text/c1.xhtml">Intro</a>
<ol><li><a href="text/c1.xhtml#sec">Sub</a></li></ol></li>
</ol></nav>
<nav epub:type="landmarks"><ol><li><a epub:type="cover" href="text/c1.xhtml">Start</a></li></ol></nav>
</body></html>"#;

    const EPUB3_CHAPTER: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>C1</title></head>
<body><section epub:type="chapter" class="intro"><h1>Intro</h1>
<p>Text <span class="smallcaps">caps</span></p>
<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle r="5"/></svg>
<script>alert(1)</script>
<img src="../../shared/logo.png" alt="logo"/>
</section></body></html>"#;

    fn epub3() -> Vec<u8> {
        make_epub(&[
            ("mimetype", b"application/epub+zip"),
            (
                "META-INF/container.xml",
                br#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("EPUB/package.opf", EPUB3_OPF.as_bytes()),
            ("EPUB/nav.xhtml", EPUB3_NAV.as_bytes()),
            ("EPUB/text/c1.xhtml", EPUB3_CHAPTER.as_bytes()),
            ("shared/logo.png", b"\x89PNG"),
        ])
    }

    #[test]
    fn nav_sections_are_kept_and_stray_links_are_dropped() {
        let nav = r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<body>
<h1>Contents</h1>
<nav epub:type="toc"><ol>
<li><span>Part One</span><ol><li><a href="text/c1.xhtml">Sub</a></li></ol></li>
<li><a href="styles/site.css">Stray</a><ol><li><a href="text/c1.xhtml">Kept</a></li></ol></li>
<li><span></span></li>
</ol></nav>
</body></html>"#;
        let bytes = make_epub(&[
            ("mimetype", b"application/epub+zip"),
            (
                "META-INF/container.xml",
                br#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            ),
            ("EPUB/package.opf", EPUB3_OPF.as_bytes()),
            ("EPUB/nav.xhtml", nav.as_bytes()),
            ("EPUB/text/c1.xhtml", EPUB3_CHAPTER.as_bytes()),
            ("shared/logo.png", b"\x89PNG"),
        ]);
        let (project, report) = import_epub_bytes(&bytes).unwrap();
        assert_eq!(
            project.toc,
            [
                TocEntry {
                    label: "Part One".into(),
                    href: String::new(),
                    children: vec![TocEntry {
                        label: "Sub".into(),
                        href: "EPUB/text/c1.xhtml".into(),
                        children: vec![],
                    }],
                },
                TocEntry {
                    label: "Kept".into(),
                    href: "EPUB/text/c1.xhtml".into(),
                    children: vec![],
                },
                TocEntry {
                    label: String::new(),
                    href: String::new(),
                    children: vec![],
                },
            ]
        );
        assert!(report.warnings.iter().any(|w| w.starts_with("1 contents entry")));
    }

    #[test]
    fn bare_list_items_are_kept_as_sections() {
        let (mut project, _) = import_epub_bytes(&epub3()).unwrap();
        let chapter = project.chapters[0].href.clone();
        let nav = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol>
<li>Part Two<ol><li><a href="{chapter}">Start</a></li></ol></li>
<li><b>Bold</b> heading</li>
<li></li>
<li><ol></ol></li>
</ol></nav></body></html>"#
        );
        apply_package_file(&mut project, "OEBPS/nav.xhtml", &nav).unwrap();
        assert_eq!(
            project.toc,
            [
                TocEntry {
                    label: "Part Two".into(),
                    href: String::new(),
                    children: vec![TocEntry {
                        label: "Start".into(),
                        href: chapter,
                        children: vec![],
                    }],
                },
                TocEntry {
                    label: "Bold heading".into(),
                    href: String::new(),
                    children: vec![],
                },
                TocEntry {
                    label: String::new(),
                    href: String::new(),
                    children: vec![],
                },
                TocEntry {
                    label: String::new(),
                    href: String::new(),
                    children: vec![],
                },
            ]
        );

        let bytes = write_epub(&project, std::io::Cursor::new(Vec::new())).unwrap().into_inner();
        let (back, _) = import_epub_bytes(&bytes).unwrap();
        assert_eq!(back.toc, project.toc);
    }

    #[test]
    fn sections_survive_a_write_and_read_back() {
        let (mut project, _) = import_epub_bytes(&epub3()).unwrap();
        let chapter = project.chapters[0].href.clone();
        project.toc = vec![TocEntry {
            label: "Part One".into(),
            href: String::new(),
            children: vec![TocEntry {
                label: "Intro".into(),
                href: chapter,
                children: vec![],
            }],
        }];
        let bytes = write_epub(&project, std::io::Cursor::new(Vec::new())).unwrap().into_inner();
        let (back, _) = import_epub_bytes(&bytes).unwrap();
        assert_eq!(back.toc, project.toc);
    }

    #[test]
    fn imports_epub2_and_upgrades_it() {
        let (project, report) = import_epub_bytes(&epub2()).unwrap();
        assert_eq!(report.source_version, "2.0");

        let m = &project.metadata;
        assert_eq!(m.title, "Old & New");
        assert_eq!(m.authors, ["A. Writer"]);
        assert_eq!(m.language, "en-GB");
        assert_eq!(m.identifier.as_deref(), Some("urn:uuid:abc-123"));
        assert_eq!(m.subjects, ["History"]);
        assert_eq!(m.rights.as_deref(), Some("Public domain"));
        assert_eq!(m.extra, [("dc:source".to_string(), "Original print".to_string())]);

        let hrefs: Vec<&str> = project.chapters.iter().map(|c| c.href.as_str()).collect();
        assert_eq!(hrefs, ["text/chapter-1.xhtml", "text/chapter2.xhtml"]);
        assert!(!project.chapters[1].linear);
        assert_eq!(project.cover.as_deref(), Some("images/cover-art.jpg"));

        let asset_hrefs: Vec<&str> = project.assets.iter().map(|a| a.href.as_str()).collect();
        assert_eq!(
            asset_hrefs,
            ["images/cover-art.jpg", "styles/site.css", "fonts/body.ttf"]
        );
        assert_eq!(project.assets[2].media_type.as_deref(), Some("font/ttf"));

        assert_eq!(
            project.toc,
            [TocEntry {
                label: "Part One".into(),
                href: "text/chapter-1.xhtml#start".into(),
                children: vec![TocEntry {
                    label: "Notes".into(),
                    href: "text/chapter2.xhtml".into(),
                    children: vec![],
                }],
            }]
        );

        let css = project.assets.iter().find(|a| a.href == "styles/site.css").unwrap();
        assert!(String::from_utf8_lossy(&css.bytes().unwrap()).contains("url(../images/cover-art.jpg)"));

        let chapter = &project.chapters[0].document;
        assert_eq!(chapter.stylesheets, ["../styles/site.css"]);
        assert_eq!(chapter.title, "One");
        let texts: Vec<String> = chapter
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Heading { runs, .. } | Block::Paragraph { runs, .. } => {
                    Some(runs.iter().map(|r| r.text.as_str()).collect())
                }
                _ => None,
            })
            .collect();
        assert!(texts[0].starts_with("One & Two"));
        // The image sits inside a paragraph, which the model keeps as raw markup.
        let dump = format!("{:?}", chapter.blocks);
        assert!(dump.contains("../images/cover-art.jpg") && !dump.contains("cover%20art"));
        let link = chapter
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Paragraph { runs, .. } => runs.iter().find_map(|r| r.marks.link.clone()),
                _ => None,
            })
            .next();
        assert_eq!(link.as_deref(), Some("chapter2.xhtml"));

        assert!(report.notes.iter().any(|n| n.contains("Renamed")));
        assert!(report.notes.iter().any(|n| n.contains("Upgraded from EPUB 2.0")));
    }

    #[test]
    fn epub2_survives_export_and_import_unchanged() {
        let (first, _) = import_epub_bytes(&epub2()).unwrap();
        let bytes = write_epub(&first, Cursor::new(Vec::new())).unwrap().into_inner();
        let (second, _) = import_epub_bytes(&bytes).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn imports_epub3_with_nav_and_reroots_the_book() {
        let (project, report) = import_epub_bytes(&epub3()).unwrap();
        assert_eq!(report.source_version, "3.0");
        assert_eq!(project.metadata.title, "Trois");
        assert_eq!(project.metadata.language, "fr");

        // The OPF folder is EPUB/, but the image lives outside it, so the book is rooted at the archive top.
        assert_eq!(project.chapters[0].href, "EPUB/text/c1.xhtml");
        let assets: Vec<&str> = project.assets.iter().map(|a| a.href.as_str()).collect();
        assert_eq!(assets, ["shared/logo.png"]);
        assert!(project.chapters[0].document.blocks.iter().any(|b| matches!(
            b,
            Block::Image { src, .. } if src == "../../shared/logo.png"
        )));

        assert_eq!(
            project.toc,
            [TocEntry {
                label: "Intro".into(),
                href: "EPUB/text/c1.xhtml".into(),
                children: vec![TocEntry {
                    label: "Sub".into(),
                    href: "EPUB/text/c1.xhtml#sec".into(),
                    children: vec![],
                }],
            }]
        );
        assert!(!report.notes.iter().any(|n| n.contains("NCX")));
    }

    #[test]
    fn exported_epub3_marks_scripted_and_svg_chapters() {
        let (project, _) = import_epub_bytes(&epub3()).unwrap();
        let bytes = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut opf = String::new();
        zip.by_name("OEBPS/content.opf").unwrap().read_to_string(&mut opf).unwrap();
        assert!(opf.contains("id=\"chapter-1\" href=\"EPUB/text/c1.xhtml\""));
        assert!(opf.contains("properties=\"scripted svg\""));
    }

    #[test]
    fn rejects_files_without_a_package() {
        assert!(import_epub_bytes(b"not a zip").is_err());
        assert!(import_epub_bytes(&make_epub(&[("a.txt", b"x")])).is_err());
    }

}

#[cfg(test)]
mod meta_tests {
    use super::*;

    const OPF: &str = r##"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id" prefix="calibre: http://calibre.example/">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:title>T</dc:title>
<dc:source>Print</dc:source>
<meta property="media:duration" refines="#s1">0:01:00</meta>
<meta property="media:narrator">Ann</meta>
<meta property="calibre:series_index">2.0</meta>
<meta property="dcterms:modified">2024-01-01T00:00:00Z</meta>
<meta name="cover" content="c"/>
<meta name="custom" content="x"/>
<link rel="record" href="x.xml"/>
</metadata>
<manifest><item id="s1" href="media/a.smil" media-type="application/smil+xml"/></manifest>
<spine><itemref idref="s1"/></spine>
</package>"##;

    #[test]
    fn unmodelled_metadata_is_kept_with_its_attributes() {
        let opf = parse_opf(OPF).unwrap();
        assert_eq!(opf.prefix.as_deref(), Some("calibre: http://calibre.example/"));
        let names: Vec<&str> = opf.other.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["meta", "meta", "meta", "meta", "link"]);
        assert_eq!(opf.extra, [("dc:source".to_string(), "Print".to_string())]);
        let duration = &opf.other[0];
        assert_eq!(duration.refines.as_deref(), Some("s1"));
        assert_eq!(duration.text, "0:01:00");
        assert!(duration.attrs.iter().any(|(k, v)| k == "property" && v == "media:duration"));
        assert_eq!(
            opf.other[3].attrs,
            vec![("name".to_string(), "custom".to_string()), ("content".to_string(), "x".to_string())]
        );
    }

    #[test]
    fn refines_becomes_the_file_href_or_stays_verbatim() {
        let mut other = parse_opf(OPF).unwrap().other;
        link_refines(&mut other, &|id| (id == "s1").then(|| "media/a.smil".to_string()));
        assert_eq!(other[0].refines.as_deref(), Some("media/a.smil"));

        let mut dangling = vec![MetaItem { name: "meta".into(), refines: Some("gone".into()), ..Default::default() }];
        link_refines(&mut dangling, &|_| None);
        assert_eq!(dangling[0].refines, None);
        assert_eq!(dangling[0].attrs, vec![("refines".to_string(), "#gone".to_string())]);
    }

    const PACKAGE: &str = r##"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>T</dc:title></metadata>
<manifest>
<item id="c1" href="text/c1.xhtml" media-type="application/xhtml+xml" media-overlay="s1"/>
<item id="s1" href="media/c1.smil" media-type="application/smil+xml" fallback="f1"/>
<item id="f1" href="media/fallback.png" media-type="image/png"/>
</manifest>
<spine page-progression-direction="rtl"><itemref idref="c1" properties="page-spread-left"/></spine>
<collection role="index"><metadata><link rel="x" href="a.xhtml"/></metadata><collection role="inner"><link/></collection></collection>
<bindings><mediaType media-type="x/y" handler="h"/></bindings>
</package>"##;

    #[test]
    fn package_structure_is_kept_by_href() {
        let opf = parse_opf(PACKAGE).unwrap();
        assert_eq!(opf.page_direction.as_deref(), Some("rtl"));
        assert_eq!(opf.spine_props, [("c1".to_string(), "page-spread-left".to_string())]);
        assert_eq!(opf.collections.len(), 1);
        assert!(opf.collections[0].starts_with("<collection role=\"index\">"), "{:?}", opf.collections);
        assert!(opf.collections[0].ends_with("</collection>"));
        assert!(opf.collections[0].contains("<collection role=\"inner\">"));
        assert_eq!(
            opf.bindings.as_deref(),
            Some("<bindings><mediaType media-type=\"x/y\" handler=\"h\"/></bindings>")
        );

        let href_of = |id: &str| opf.manifest.iter().find(|i| i.id == id).map(|i| i.href.clone());
        let (package, missing) = package_from(&opf, &href_of);
        assert_eq!(missing, 0);
        assert_eq!(
            package.links,
            vec![
                ItemLink {
                    item: "text/c1.xhtml".into(),
                    attr: "media-overlay".into(),
                    target: "media/c1.smil".into(),
                },
                ItemLink {
                    item: "media/c1.smil".into(),
                    attr: "fallback".into(),
                    target: "media/fallback.png".into(),
                },
            ]
        );
        assert_eq!(package.spine_properties, [("text/c1.xhtml".to_string(), "page-spread-left".to_string())]);
        assert_eq!(package.page_direction.as_deref(), Some("rtl"));

        // A link whose target the book does not have is counted, not kept.
        let (package, missing) = package_from(&opf, &|id: &str| (id != "f1").then(|| id.to_string()));
        assert_eq!(missing, 1);
        assert_eq!(package.links.len(), 1);
    }
}

