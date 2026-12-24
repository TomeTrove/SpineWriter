//! Packages a [`Project`] as an EPUB 3 file (with an EPUB 2 NCX for older readers).

use crate::package_refs::export_refs;
use crate::project::{Asset, AssetData, Chapter, Landmark, PackageExtras, PageTarget, Project, TocEntry};
use crate::EpubError;
use quick_xml::escape::escape;
use spine_doc::{to_xhtml, Block};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const XHTML: &str = "application/xhtml+xml";
const NCX: &str = "application/x-dtbncx+xml";
/// Files the package generates at the root of `OEBPS/`; books may not use these names.
pub(crate) const RESERVED: [&str; 3] = ["content.opf", "nav.xhtml", "toc.ncx"];
const CONTAINER_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
<rootfiles>\n\
<rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n\
</rootfiles>\n\
</container>\n";

/// Writes the project to `path` atomically (via a temporary file).
pub fn export_epub(project: &Project, path: &Path) -> Result<(), EpubError> {
    let tmp = export_to_temp(project, path)?;
    commit_export(&tmp, path)
}

/// Writes the book to a temporary file beside `path` and returns that file's path. The
/// file at `path` is not touched, so this is safe to run while the book is still open
/// and being read. Pair it with [`commit_export`].
pub fn export_to_temp(project: &Project, path: &Path) -> Result<PathBuf, EpubError> {
    let tmp = path.with_extension("epub.tmp");
    let written = File::create(&tmp)
        .map_err(EpubError::from)
        .and_then(|file| write_epub(project, BufWriter::new(file)))
        .and_then(|mut out| {
            out.flush()?;
            Ok(())
        });
    if let Err(err) = written {
        // A failed export leaves no partial file behind.
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(tmp)
}

/// Puts a file written by [`export_to_temp`] in place of `path`. Must run after the
/// book has been saved, and before the book's lazy assets are re-pointed at `path`.
pub fn commit_export(tmp: &Path, path: &Path) -> Result<(), EpubError> {
    // The book may be saved over the .epub its lazy assets are read from, which must not be open.
    crate::project::release_open_source();
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Writes the project as an EPUB into any seekable writer and returns it.
pub fn write_epub<W: Write + Seek>(project: &Project, out: W) -> Result<W, EpubError> {
    check(project).map_err(EpubError::Invalid)?;

    let identifier = project
        .metadata
        .identifier
        .clone()
        .unwrap_or_else(|| format!("urn:uuid:{}", uuid::Uuid::new_v4()));
    let modified = format_utc(now_secs());

    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut zip = ZipWriter::new(out);

    // The spec requires `mimetype` to be the first entry and stored uncompressed.
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;

    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(CONTAINER_XML.as_bytes())?;

    let mut written: HashSet<String> =
        HashSet::from(["mimetype".to_string(), "META-INF/container.xml".to_string()]);
    for (path, text) in package_documents(project, &identifier, &modified) {
        let name = format!("OEBPS/{path}");
        written.insert(name.clone());
        zip.start_file(name, deflated)?;
        zip.write_all(text.as_bytes())?;
    }
    // Each source .epub is opened once, however many of its files are copied.
    let mut sources: HashMap<PathBuf, zip::ZipArchive<BufReader<File>>> = HashMap::new();
    for asset in &project.assets {
        let name = format!("OEBPS/{}", asset.href);
        written.insert(name.clone());
        write_file(&mut zip, &mut sources, name, &asset.data, is_compressed_media(&asset.href))?;
    }
    // Files the model keeps no other way go back as they were. A path the book writes
    // itself is left out, so no name is written twice.
    for extra in &project.metadata.package.files {
        if written.insert(extra.path.clone()) {
            write_file(&mut zip, &mut sources, extra.path.clone(), &extra.data, is_compressed_media(&extra.path))?;
        }
    }
    Ok(zip.finish()?)
}

/// The archive for an `.epub` the lazy assets are read from, opened on first use.
fn open_source<'a>(
    sources: &'a mut HashMap<PathBuf, zip::ZipArchive<BufReader<File>>>,
    path: &Path,
) -> Result<&'a mut zip::ZipArchive<BufReader<File>>, EpubError> {
    if !sources.contains_key(path) {
        let archive = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
        sources.insert(path.to_path_buf(), archive);
    }
    sources
        .get_mut(path)
        .ok_or_else(|| EpubError::Invalid("source file not open".into()))
}

/// Whether a file's format is already compressed, so it gains nothing from deflate.
fn is_compressed_media(href: &str) -> bool {
    let ext = href.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "woff" | "woff2" | "mp3" | "m4a" | "ogg" | "mp4"
    )
}

/// Writes one file of the book under `name`. A lazy file is copied as it is stored in its
/// source; anything else is streamed in, and stored rather than deflated when `compressed`.
fn write_file<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    sources: &mut HashMap<PathBuf, zip::ZipArchive<BufReader<File>>>,
    name: String,
    data: &AssetData,
    compressed: bool,
) -> Result<(), EpubError> {
    if let AssetData::Zipped { source, entry, .. } = data {
        // Still inside its .epub: the compressed bytes are copied as they are, so nothing
        // is inflated and deflated again.
        source.check()?;
        let archive = open_source(sources, &source.path)?;
        let index = archive.index_for_name(entry).ok_or_else(|| {
            EpubError::Invalid(format!("{entry} is missing from {}", source.path.display()))
        })?;
        zip.raw_copy_file_rename(archive.by_index_raw(index)?, name)?;
        return Ok(());
    }
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(name, if compressed { stored } else { deflated })?;
    copy_data(data, zip)
}

/// Streams an in-memory or spilled file's bytes into the book being written. Spilled
/// ones are read from their file, so they are not held in memory whole.
fn copy_data<W: Write>(data: &AssetData, out: &mut W) -> Result<(), EpubError> {
    match data {
        AssetData::Memory(bytes) => out.write_all(bytes)?,
        AssetData::Spilled { path, .. } => {
            std::io::copy(&mut File::open(path)?, out)?;
        }
        AssetData::Zipped { .. } => {
            return Err(EpubError::Invalid("a lazy file is copied from its source".into()));
        }
    }
    Ok(())
}

/// Gives the book a permanent identifier if it has none. Writing a book without
/// one makes up a new UUID each time, so an editor that saves in place should call
/// this first to keep the book's identity across saves.
pub fn ensure_identifier(project: &mut Project) {
    if project.metadata.identifier.is_none() {
        project.metadata.identifier = Some(format!("urn:uuid:{}", uuid::Uuid::new_v4()));
    }
}

/// Identifier shown in generated text while the book has none; the real one is
/// assigned at export. Importing text that still has it keeps the book without one.
pub(crate) const PENDING_ID: &str = "urn:uuid:assigned-at-export";

/// The text export would write for a generated file, given by its zip path
/// (e.g. `OEBPS/content.opf`). `None` for files the book does not generate.
pub fn package_file(project: &Project, path: &str) -> Option<String> {
    match path {
        "mimetype" => Some("application/epub+zip".into()),
        "META-INF/container.xml" => Some(CONTAINER_XML.into()),
        _ => {
            let name = path.strip_prefix("OEBPS/")?;
            if !RESERVED.contains(&name) {
                return None;
            }
            let identifier = project
                .metadata
                .identifier
                .clone()
                .unwrap_or_else(|| PENDING_ID.to_string());
            let modified = format_utc(now_secs());
            package_documents(project, &identifier, &modified)
                .into_iter()
                .find(|(p, _)| p == name)
                .map(|(_, text)| text)
        }
    }
}

// ---------------------------------------------------------------------------
// Package documents
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Item {
    id: String,
    href: String,
    media_type: String,
    /// Space-separated manifest `properties`, if any.
    properties: Option<String>,
    /// Spine only: `false` writes `linear="no"`.
    linear: bool,
}

impl Item {
    fn has_property(&self, name: &str) -> bool {
        self.properties
            .as_deref()
            .is_some_and(|p| p.split(' ').any(|x| x == name))
    }
}

/// `(path relative to OEBPS, contents)` for every generated XML document.
fn package_documents(project: &Project, identifier: &str, modified: &str) -> Vec<(String, String)> {
    let rendered: Vec<String> = project
        .chapters
        .iter()
        .map(|c| chapter_xhtml(project, c))
        .collect();

    let chapter_items: Vec<Item> = project
        .chapters
        .iter()
        .zip(&rendered)
        .enumerate()
        .map(|(i, (c, xhtml))| Item {
            id: format!("chapter-{}", i + 1),
            href: c.href.clone(),
            media_type: XHTML.into(),
            properties: properties_of(xhtml),
            linear: c.linear,
        })
        .collect();

    let cover = project.cover.as_deref();
    let asset_items: Vec<Item> = project
        .assets
        .iter()
        .enumerate()
        .map(|(i, a)| Item {
            id: format!("asset-{}", i + 1),
            href: a.href.clone(),
            media_type: asset_media_type(a),
            properties: (cover == Some(a.href.as_str())).then(|| "cover-image".to_string()),
            linear: true,
        })
        .collect();
    let spine = reading_order(project, &chapter_items, &asset_items);

    let mut manifest = vec![
        Item {
            id: "nav".into(),
            href: "nav.xhtml".into(),
            media_type: XHTML.into(),
            properties: Some("nav".into()),
            linear: true,
        },
        Item {
            id: "ncx".into(),
            href: "toc.ncx".into(),
            media_type: NCX.into(),
            properties: None,
            linear: true,
        },
    ];
    manifest.extend(chapter_items.iter().cloned());
    manifest.extend(asset_items);

    let mut docs = vec![
        (
            "content.opf".to_string(),
            content_opf(project, identifier, modified, &manifest, &spine),
        ),
        ("nav.xhtml".to_string(), nav_xhtml(project)),
        ("toc.ncx".to_string(), toc_ncx(project, identifier)),
    ];
    for (chapter, xhtml) in project.chapters.iter().zip(rendered) {
        docs.push((chapter.href.clone(), xhtml));
    }
    docs
}

/// The reading order: the chapters in their order, with each spine file placed after
/// the item it followed on import. A spine file whose anchor was removed goes at the end.
fn reading_order(project: &Project, chapter_items: &[Item], asset_items: &[Item]) -> Vec<Item> {
    // Spine files by the href of the item they follow (`None`: they come first).
    let mut after: HashMap<Option<&str>, Vec<usize>> = HashMap::new();
    for (i, asset) in project.assets.iter().enumerate() {
        if let Some(slot) = &asset.spine {
            after.entry(slot.after.as_deref()).or_default().push(i);
        }
    }
    let mut placed = vec![false; project.assets.len()];
    let mut order = Vec::new();
    place_after(None, project, &after, asset_items, &mut placed, &mut order);
    for (chapter, item) in project.chapters.iter().zip(chapter_items) {
        order.push(item.clone());
        place_after(Some(chapter.href.as_str()), project, &after, asset_items, &mut placed, &mut order);
    }
    for (i, asset) in project.assets.iter().enumerate() {
        if asset.spine.is_some() && !placed[i] {
            placed[i] = true;
            order.push(spine_item(asset, &asset_items[i]));
        }
    }
    order
}

/// Appends the spine files that follow `anchor`, and the files that follow each of them.
fn place_after<'p>(
    anchor: Option<&'p str>,
    project: &'p Project,
    after: &HashMap<Option<&'p str>, Vec<usize>>,
    asset_items: &[Item],
    placed: &mut [bool],
    order: &mut Vec<Item>,
) {
    let Some(indices) = after.get(&anchor) else {
        return;
    };
    for &i in indices {
        if placed[i] {
            continue;
        }
        placed[i] = true;
        let asset = &project.assets[i];
        order.push(spine_item(asset, &asset_items[i]));
        place_after(Some(asset.href.as_str()), project, after, asset_items, placed, order);
    }
}

/// The manifest item for a spine file, with its reading-flow flag from the spine slot.
fn spine_item(asset: &Asset, item: &Item) -> Item {
    Item {
        linear: asset.spine.as_ref().is_none_or(|s| s.linear),
        ..item.clone()
    }
}

/// The table of contents to publish: the book's own, or one entry per chapter.
fn toc_entries(project: &Project) -> Vec<TocEntry> {
    if !project.toc.is_empty() {
        return project.toc.clone();
    }
    project
        .chapters
        .iter()
        .enumerate()
        .map(|(i, c)| TocEntry {
            label: chapter_title(c, i),
            href: c.href.clone(),
            children: Vec::new(),
        })
        .collect()
}

/// Manifest properties a chapter needs, found by scanning its markup.
fn properties_of(xhtml: &str) -> Option<String> {
    let mut props = Vec::new();
    if xhtml.contains("<script") {
        props.push("scripted");
    }
    if xhtml.contains("<svg") {
        props.push("svg");
    }
    if xhtml.contains("<math") {
        props.push("mathml");
    }
    if xhtml.contains("src=\"http") || xhtml.contains("src='http") || has_remote_link(xhtml) {
        props.push("remote-resources");
    }
    (!props.is_empty()).then(|| props.join(" "))
}

/// A `<link>` whose `href` is remote (stylesheets, not hyperlinks).
fn has_remote_link(xhtml: &str) -> bool {
    xhtml
        .match_indices("<link")
        .any(|(i, _)| {
            let tag = &xhtml[i..];
            let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
            tag.contains("href=\"http") || tag.contains("href='http")
        })
}

fn asset_media_type(asset: &Asset) -> String {
    asset
        .media_type
        .clone()
        .unwrap_or_else(|| media_type(&asset.href).to_string())
}

fn content_opf(
    project: &Project,
    identifier: &str,
    modified: &str,
    manifest: &[Item],
    spine: &[Item],
) -> String {
    let m = &project.metadata;
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    let pkg = &m.package;
    let id = pkg.identifier_id.as_deref().unwrap_or("book-id");
    let prefix = m.prefix.as_ref().map(|p| format!(" prefix=\"{}\"", esc(p))).unwrap_or_default();
    let namespaces: String = pkg
        .namespaces
        .iter()
        .map(|(p, uri)| format!(" xmlns:{p}=\"{}\"", esc(uri)))
        .collect();
    s.push_str(&format!(
        "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"{id}\" xml:lang=\"{}\"{prefix}{namespaces}>\n",
        esc(&m.language)
    ));
    s.push_str("<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n");
    let id_attrs: String = pkg
        .identifier_attrs
        .iter()
        .map(|(k, v)| format!(" {k}=\"{}\"", esc(v)))
        .collect();
    s.push_str(&format!("<dc:identifier id=\"{id}\"{id_attrs}>{}</dc:identifier>\n", esc(identifier)));
    s.push_str(&format!("<dc:title{}>{}</dc:title>\n", dc_attrs_for(pkg, "title", 0, 1), esc(&m.title)));
    s.push_str(&format!(
        "<dc:language{}>{}</dc:language>\n",
        dc_attrs_for(pkg, "language", 0, 1),
        esc(&m.language)
    ));
    for (i, author) in m.authors.iter().enumerate() {
        s.push_str(&format!(
            "<dc:creator{}>{}</dc:creator>\n",
            dc_attrs_for(pkg, "creator", i, m.authors.len()),
            esc(author)
        ));
    }
    for (i, subject) in m.subjects.iter().enumerate() {
        s.push_str(&format!(
            "<dc:subject{}>{}</dc:subject>\n",
            dc_attrs_for(pkg, "subject", i, m.subjects.len()),
            esc(subject)
        ));
    }
    for (name, value) in [
        ("publisher", &m.publisher),
        ("date", &m.date),
        ("description", &m.description),
        ("rights", &m.rights),
    ] {
        if let Some(value) = value {
            s.push_str(&format!("<dc:{name}{}>{}</dc:{name}>\n", dc_attrs_for(pkg, name, 0, 1), esc(value)));
        }
    }
    for (name, text) in &m.extra {
        s.push_str(&format!("<{name}>{}</{name}>\n", esc(text)));
    }
    // Ids the written package has: manifest items, the identifier and the attributed dc elements.
    let mut written_ids: HashSet<&str> = manifest.iter().map(|i| i.id.as_str()).collect();
    written_ids.insert(id);
    for dc in &pkg.dc_attrs {
        written_ids.extend(dc.attrs.iter().filter(|(k, _)| k == "id").map(|(_, v)| v.as_str()));
    }
    for item in &m.other {
        written_ids.extend(item.attrs.iter().filter(|(k, _)| k == "id").map(|(_, v)| v.as_str()));
    }
    for item in &m.other {
        // An element that refines a file the book no longer has has nothing to point at, so
        // it is left out, and so is one that refines an id the package no longer has.
        let dangling = item
            .attrs
            .iter()
            .any(|(k, v)| k == "refines" && !written_ids.contains(v.trim_start_matches('#')));
        if dangling {
            continue;
        }
        let refines = match &item.refines {
            None => String::new(),
            Some(href) => match manifest.iter().find(|i| i.href == *href) {
                Some(target) => format!(" refines=\"#{}\"", target.id),
                None => continue,
            },
        };
        let attrs: String = item.attrs.iter().map(|(k, v)| format!(" {k}=\"{}\"", esc(v))).collect();
        if item.text.is_empty() {
            s.push_str(&format!("<{}{attrs}{refines}/>\n", item.name));
        } else {
            s.push_str(&format!("<{0}{attrs}{refines}>{1}</{0}>\n", item.name, esc(&item.text)));
        }
    }
    s.push_str(&format!(
        "<meta property=\"dcterms:modified\">{modified}</meta>\n"
    ));
    if let Some(cover) = manifest.iter().find(|i| i.has_property("cover-image")) {
        // EPUB 2 style cover pointer, still read by some older readers.
        s.push_str(&format!("<meta name=\"cover\" content=\"{}\"/>\n", cover.id));
    }
    let pkg = &m.package;
    s.push_str("</metadata>\n<manifest>\n");
    for item in manifest {
        let props = match &item.properties {
            Some(p) => format!(" properties=\"{p}\""),
            None => String::new(),
        };
        // Links name their target by its current manifest id, so they follow renumbering.
        let links: String = pkg
            .links
            .iter()
            .filter(|l| l.item == item.href)
            .filter_map(|l| {
                manifest
                    .iter()
                    .find(|t| t.href == l.target)
                    .map(|t| format!(" {}=\"{}\"", l.attr, t.id))
            })
            .collect();
        s.push_str(&format!(
            "<item id=\"{}\" href=\"{}\" media-type=\"{}\"{props}{links}/>\n",
            item.id,
            esc(&item.href),
            item.media_type
        ));
    }
    let direction = pkg
        .page_direction
        .as_ref()
        .map(|d| format!(" page-progression-direction=\"{}\"", esc(d)))
        .unwrap_or_default();
    s.push_str(&format!("</manifest>\n<spine toc=\"ncx\"{direction}>\n"));
    for item in spine {
        let linear = if item.linear { "" } else { " linear=\"no\"" };
        let props = pkg
            .spine_properties
            .iter()
            .find(|(href, _)| *href == item.href)
            .map(|(_, p)| format!(" properties=\"{}\"", esc(p)))
            .unwrap_or_default();
        s.push_str(&format!("<itemref idref=\"{}\"{props}{linear}/>\n", item.id));
    }
    s.push_str("</spine>\n");
    // The EPUB 2 guide carries the landmarks for older readers; the EPUB 3 nav has the same ones.
    if !pkg.landmarks.is_empty() {
        s.push_str("<guide>\n");
        for landmark in &pkg.landmarks {
            s.push_str(&format!(
                "<reference type=\"{}\" title=\"{}\" href=\"{}\"/>\n",
                guide_type(&landmark.kind),
                esc(&landmark.label),
                esc(&landmark.href)
            ));
        }
        s.push_str("</guide>\n");
    }
    // Kept as written, after the spine.
    let id_of_href = |href: &str| manifest.iter().find(|i| i.href == href).map(|i| i.id.clone());
    for raw in pkg.bindings.iter().chain(pkg.collections.iter()) {
        s.push_str(&export_refs(raw, &id_of_href));
        s.push('\n');
    }
    s.push_str("</package>\n");
    s
}

/// The EPUB 2 guide type for a landmark kind: the inverse of the import's mapping.
fn guide_type(kind: &str) -> &str {
    match kind {
        "bodymatter" => "text",
        "titlepage" => "title-page",
        other => other,
    }
}

/// The EPUB 3 landmarks nav, or nothing when there are no landmarks.
fn landmarks_nav(landmarks: &[Landmark]) -> String {
    if landmarks.is_empty() {
        return String::new();
    }
    let items: String = landmarks
        .iter()
        .map(|l| {
            format!(
                "<li><a epub:type=\"{}\" href=\"{}\">{}</a></li>\n",
                esc(&l.kind),
                esc(&l.href),
                esc(&l.label)
            )
        })
        .collect();
    format!("<nav epub:type=\"landmarks\" hidden=\"\">\n<h2>Landmarks</h2>\n<ol>\n{items}</ol>\n</nav>\n")
}

/// The EPUB 3 page-list nav, or nothing when there is no page list.
fn pages_nav(pages: &[PageTarget]) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let items: String = pages
        .iter()
        .map(|p| format!("<li><a href=\"{}\">{}</a></li>\n", esc(&p.href), esc(&p.label)))
        .collect();
    format!("<nav epub:type=\"page-list\" hidden=\"\">\n<ol>\n{items}</ol>\n</nav>\n")
}

/// The NCX `pageList`, or nothing when there is no page list.
fn page_list_ncx(pages: &[PageTarget]) -> String {
    if pages.is_empty() {
        return String::new();
    }
    let mut s = String::from("<pageList>\n");
    for (i, page) in pages.iter().enumerate() {
        s.push_str(&format!(
            "<pageTarget id=\"page-{n}\" type=\"normal\" value=\"{label}\"><navLabel><text>{label}</text></navLabel><content src=\"{href}\"/></pageTarget>\n",
            n = i + 1,
            label = esc(&page.label),
            href = esc(&page.href)
        ));
    }
    s.push_str("</pageList>\n");
    s
}

fn nav_xhtml(project: &Project) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n\
<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\">\n\
<head>\n<meta charset=\"utf-8\"/>\n<title>Contents</title>\n</head>\n\
<body>\n<nav epub:type=\"toc\" id=\"toc\">\n<h1>Contents</h1>\n{list}</nav>\n{landmarks}{pages}{extra}</body>\n</html>\n",
        lang = esc(&project.metadata.language),
        list = nav_list(&toc_entries(project)),
        landmarks = landmarks_nav(&project.metadata.package.landmarks),
        pages = pages_nav(&project.metadata.package.page_list),
        extra = project.metadata.package.nav_extra.iter().map(|n| format!("{n}\n")).collect::<String>(),
    )
}

/// A nested `<ol>` for the entries, or nothing when there are none.
fn nav_list(entries: &[TocEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut s = String::from("<ol>\n");
    for entry in entries {
        if entry.href.is_empty() {
            s.push_str(&format!(
                "<li><span>{}</span>{}</li>\n",
                esc(&entry.label),
                nav_list(&entry.children)
            ));
        } else {
            s.push_str(&format!(
                "<li><a href=\"{}\">{}</a>{}</li>\n",
                esc(&entry.href),
                esc(&entry.label),
                nav_list(&entry.children)
            ));
        }
    }
    s.push_str("</ol>\n");
    s
}

fn toc_ncx(project: &Project, identifier: &str) -> String {
    let entries = toc_entries(project);
    let mut points = String::new();
    let mut order = 0;
    ncx_points(&entries, &mut order, &mut points);
    let depth = toc_depth(&entries);
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\">\n\
<head>\n<meta name=\"dtb:uid\" content=\"{uid}\"/>\n<meta name=\"dtb:depth\" content=\"{depth}\"/>\n\
<meta name=\"dtb:totalPageCount\" content=\"0\"/>\n<meta name=\"dtb:maxPageNumber\" content=\"0\"/>\n</head>\n\
<docTitle><text>{title}</text></docTitle>\n{authors}<navMap>\n{points}</navMap>\n{pages}</ncx>\n",
        uid = esc(identifier),
        title = esc(&project.metadata.title),
        authors = project.metadata.package.ncx_doc_author.iter().map(|a| format!("{a}\n")).collect::<String>(),
        pages = page_list_ncx(&project.metadata.package.page_list),
    )
}

fn ncx_points(entries: &[TocEntry], order: &mut usize, out: &mut String) {
    for entry in entries {
        // An NCX point needs a target, so a section takes its first linked descendant's.
        // A section with no linked descendants has nowhere to point and is left out.
        let target = if entry.href.is_empty() {
            first_target(&entry.children)
        } else {
            Some(entry.href.as_str())
        };
        let Some(target) = target else { continue };
        *order += 1;
        let n = *order;
        out.push_str(&format!(
            "<navPoint id=\"navpoint-{n}\" playOrder=\"{n}\">\n<navLabel><text>{}</text></navLabel>\n<content src=\"{}\"/>\n",
            esc(&entry.label),
            esc(target)
        ));
        ncx_points(&entry.children, order, out);
        out.push_str("</navPoint>\n");
    }
}

/// The first chapter link found in these entries or their children, depth first.
fn first_target(entries: &[TocEntry]) -> Option<&str> {
    entries.iter().find_map(|e| {
        if e.href.is_empty() {
            first_target(&e.children)
        } else {
            Some(e.href.as_str())
        }
    })
}

fn toc_depth(entries: &[TocEntry]) -> usize {
    entries
        .iter()
        .map(|e| 1 + toc_depth(&e.children))
        .max()
        .unwrap_or(0)
}

/// The chapter's XHTML, with stylesheet links for the book's stylesheets added
/// to its `<head>` (those the chapter already links to are not repeated).
fn chapter_xhtml(project: &Project, chapter: &Chapter) -> String {
    let own: Vec<&str> = chapter
        .document
        .stylesheets
        .iter()
        .map(String::as_str)
        .collect();
    let links: String = project
        .stylesheets
        .iter()
        .map(|css| relative_href(&chapter.href, css))
        .filter(|href| !own.contains(&href.as_str()))
        .map(|href| {
            format!(
                "<link rel=\"stylesheet\" type=\"text/css\" href=\"{}\"/>\n",
                esc(&href)
            )
        })
        .collect();
    let xhtml = to_xhtml(&chapter.document);
    if links.is_empty() {
        xhtml
    } else {
        xhtml.replacen("</head>", &format!("{links}</head>"), 1)
    }
}

/// Path to `target` (relative to `OEBPS/`) as seen from the file `from`.
fn relative_href(from: &str, target: &str) -> String {
    format!("{}{target}", "../".repeat(from.matches('/').count()))
}

/// Navigation label: the first heading, else the title, else a numbered fallback.
fn chapter_title(chapter: &Chapter, index: usize) -> String {
    let heading = chapter.document.blocks.iter().find_map(|b| match b {
        Block::Heading { runs, .. } => Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()),
        _ => None,
    });
    heading
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| non_empty(chapter.document.title.trim()))
        .unwrap_or_else(|| format!("Chapter {}", index + 1))
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// The attributes a modelled `dc:` element was read with, when the book still has as many of that
/// element as it had. Otherwise they are dropped rather than put on the wrong element.
fn dc_attrs_for(pkg: &PackageExtras, name: &str, index: usize, count: usize) -> String {
    pkg.dc_attrs
        .iter()
        .find(|d| d.name == name && d.index == index && d.count == count)
        .map(|d| d.attrs.iter().map(|(k, v)| format!(" {k}=\"{}\"", esc(v))).collect())
        .unwrap_or_default()
}

fn esc(s: &str) -> String {
    escape(s).into_owned()
}

fn media_type(href: &str) -> &'static str {
    let ext = href
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "xhtml" | "html" => XHTML,
        "css" => "text/css",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "otf" => "font/otf",
        "ttf" => "font/ttf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn check(p: &Project) -> Result<(), String> {
    if p.metadata.title.trim().is_empty() {
        return Err("the book needs a title".into());
    }
    if p.metadata.language.trim().is_empty() {
        return Err("the book needs a language".into());
    }
    // A book may have no XHTML chapters if its reading order holds other files (a
    // video book, for example).
    if p.chapters.is_empty() && p.assets.iter().all(|a| a.spine.is_none()) {
        return Err("the book has no chapters".into());
    }

    for extra in &p.metadata.package.files {
        let path = extra.path.as_str();
        let unsafe_path = path.is_empty()
            || path.starts_with('/')
            || path.ends_with('/')
            || path.split('/').any(|part| part.is_empty() || part == "..")
            || path == "mimetype";
        if unsafe_path {
            return Err(format!("{path} cannot be written as a file of the book"));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let hrefs = p
        .chapters
        .iter()
        .map(|c| c.href.as_str())
        .chain(p.assets.iter().map(|a| a.href.as_str()));
    for href in hrefs {
        check_href(href)?;
        if RESERVED.contains(&href) || !seen.insert(href) {
            return Err(format!("duplicate or reserved file name: {href}"));
        }
    }
    for chapter in &p.chapters {
        if !chapter.href.ends_with(".xhtml") {
            return Err(format!("chapter files must end in .xhtml: {}", chapter.href));
        }
    }
    if let Some(cover) = &p.cover {
        if !p.assets.iter().any(|a| &a.href == cover) {
            return Err(format!("cover image is not in the book: {cover}"));
        }
        if !media_type(cover).starts_with("image/") {
            return Err(format!("cover must be an image: {cover}"));
        }
    }
    for css in &p.stylesheets {
        if !p.assets.iter().any(|a| &a.href == css) {
            return Err(format!("stylesheet is not in the book: {css}"));
        }
    }
    check_toc(&p.toc, p)?;
    for (name, _) in &p.metadata.extra {
        let local = name.strip_prefix("dc:").unwrap_or("");
        if local.is_empty() || !local.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("unsupported metadata element: {name}"));
        }
    }
    // Kept package elements are written back as they were read; each must still be XML.
    for raw in p.metadata.package.bindings.iter().chain(p.metadata.package.collections.iter()) {
        let mut reader = quick_xml::Reader::from_str(raw);
        loop {
            match reader.read_event() {
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(_) => {}
                Err(e) => return Err(format!("a kept package element is not well-formed: {e}")),
            }
        }
    }
    for link in &p.metadata.package.links {
        if link.attr != "media-overlay" && link.attr != "fallback" {
            return Err(format!("unsupported link attribute: {}", link.attr));
        }
    }
    // Kept metadata is written as markup, so its element and attribute names must be plain
    // XML names; anything else could break or inject into the package document.
    let plain_name = |n: &str| {
        n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    };
    for item in &p.metadata.other {
        if !plain_name(&item.name) || item.attrs.iter().any(|(k, _)| !plain_name(k)) {
            return Err(format!("unsupported metadata element: {}", item.name));
        }
    }
    // A kept attribute with a prefix, such as `opf:role`, needs that prefix declared on the package.
    let package = &p.metadata.package;
    let declared = |prefix: &str| {
        matches!(prefix, "xml" | "xmlns" | "dc") || package.namespaces.iter().any(|(d, _)| d == prefix)
    };
    let names = p
        .metadata
        .other
        .iter()
        .flat_map(|i| i.attrs.iter().map(|(k, _)| k.as_str()))
        .chain(package.dc_attrs.iter().flat_map(|d| d.attrs.iter().map(|(k, _)| k.as_str())))
        .chain(package.identifier_attrs.iter().map(|(k, _)| k.as_str()));
    for name in names {
        if let Some((prefix, _)) = name.split_once(':') {
            if !declared(prefix) {
                return Err(format!("metadata attribute {name} uses a prefix the package does not declare"));
            }
        }
    }
    Ok(())
}

/// Every table-of-contents entry must point at a file in the book: a chapter, or another
/// file the book keeps (a non-spine XHTML page imports as one).
fn check_toc(entries: &[TocEntry], p: &Project) -> Result<(), String> {
    for entry in entries {
        // A section has no target of its own, so there is nothing to check.
        if !entry.href.is_empty() {
            let file = entry.href.split('#').next().unwrap_or("");
            let kept = p.chapters.iter().any(|c| c.href == file) || p.assets.iter().any(|a| a.href == file);
            if !kept {
                return Err(format!("contents entry points outside the book: {}", entry.href));
            }
        }
        check_toc(&entry.children, p)?;
    }
    Ok(())
}

pub fn check_href(href: &str) -> Result<(), String> {
    const FORBIDDEN: &str = " ?#%\\\"<>";
    let bad = href.is_empty()
        || href.starts_with('/')
        || href.chars().any(|c| FORBIDDEN.contains(c))
        || href
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        Err(format!(
            "invalid file path {href:?}: use relative paths without spaces or special characters"
        ))
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Formats Unix seconds as `YYYY-MM-DDThh:mm:ssZ`.
fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Asset, Metadata, SpineSlot};
    use spine_doc::{Document, Run};
    use std::io::{Cursor, Read};

    fn chapter(href: &str, heading: &str) -> Chapter {
        Chapter::new(
            href,
            Document {
                title: String::new(),
                blocks: vec![
                    Block::Heading {
                        level: 1,
                        runs: vec![Run::plain(heading)],
                        attrs: Vec::new(),
                    },
                    Block::para(vec![Run::plain("Body text.")]),
                ],
                ..Default::default()
            },
        )
    }

    fn project() -> Project {
        Project {
            metadata: Metadata {
                title: "Sample & Co".into(),
                authors: vec!["A. Writer".into()],
                identifier: Some("urn:uuid:1234".into()),
                ..Default::default()
            },
            chapters: vec![
                chapter("text/chapter-1.xhtml", "One"),
                chapter("text/chapter-2.xhtml", "Two"),
            ],
            assets: vec![
                Asset::new(
                    "images/cover.svg",
                    b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
                ),
                Asset::new("styles/book.css", b"p { margin: 0; }".to_vec()),
            ],
            cover: Some("images/cover.svg".into()),
            stylesheets: vec!["styles/book.css".into()],
            toc: Vec::new(),
        }
    }

    fn read_entry(zip: &mut zip::ZipArchive<Cursor<Vec<u8>>>, name: &str) -> String {
        let mut s = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn package_has_required_structure() {
        let bytes = write_epub(&project(), Cursor::new(Vec::new()))
            .unwrap()
            .into_inner();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();

        let first = zip.by_index(0).unwrap();
        assert_eq!(first.name(), "mimetype");
        assert_eq!(first.compression(), CompressionMethod::Stored);
        drop(first);
        assert_eq!(read_entry(&mut zip, "mimetype"), "application/epub+zip");

        for name in [
            "META-INF/container.xml",
            "OEBPS/content.opf",
            "OEBPS/nav.xhtml",
            "OEBPS/toc.ncx",
            "OEBPS/text/chapter-1.xhtml",
            "OEBPS/text/chapter-2.xhtml",
            "OEBPS/images/cover.svg",
            "OEBPS/styles/book.css",
        ] {
            assert!(zip.by_name(name).is_ok(), "missing {name}");
        }

        let opf = read_entry(&mut zip, "OEBPS/content.opf");
        assert!(opf.contains("<dc:title>Sample &amp; Co</dc:title>"));
        assert!(opf.contains("<dc:identifier id=\"book-id\">urn:uuid:1234</dc:identifier>"));
        assert!(opf.contains("properties=\"cover-image\""));
        assert!(opf.contains("properties=\"nav\""));
        assert_eq!(opf.matches("<itemref ").count(), 2);
        assert!(opf.contains("<meta property=\"dcterms:modified\">"));

        let chapter = read_entry(&mut zip, "OEBPS/text/chapter-1.xhtml");
        assert!(chapter.contains("<link rel=\"stylesheet\" type=\"text/css\" href=\"../styles/book.css\"/>"));
    }

    #[test]
    fn rejects_invalid_projects() {
        let mut no_chapters = project();
        no_chapters.chapters.clear();
        assert!(write_epub(&no_chapters, Cursor::new(Vec::new())).is_err());

        let mut bad_href = project();
        bad_href.assets[0].href = "images/my cover.svg".into();
        assert!(write_epub(&bad_href, Cursor::new(Vec::new())).is_err());

        let mut reserved = project();
        reserved.assets[0].href = "toc.ncx".into();
        assert!(write_epub(&reserved, Cursor::new(Vec::new())).is_err());
    }

    #[test]
    fn publishes_toc_linear_flags_and_properties() {
        let mut p = project();
        p.metadata.rights = Some("Public domain".into());
        p.metadata.subjects = vec!["Essays".into()];
        p.metadata.extra = vec![("dc:source".into(), "Print".into())];
        p.chapters[1].linear = false;
        p.chapters[0]
            .document
            .blocks
            .push(Block::Raw("<svg xmlns=\"http://www.w3.org/2000/svg\"/>".into()));
        p.assets.push(Asset {
            media_type: Some("font/ttf".into()),
            ..Asset::new("fonts/body.bin", vec![0, 1])
        });
        p.toc = vec![TocEntry {
            label: "Part".into(),
            href: "text/chapter-1.xhtml".into(),
            children: vec![TocEntry {
                label: "Two".into(),
                href: "text/chapter-2.xhtml#x".into(),
                children: vec![],
            }],
        }];
        let bytes = write_epub(&p, Cursor::new(Vec::new())).unwrap().into_inner();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();

        let opf = read_entry(&mut zip, "OEBPS/content.opf");
        assert!(opf.contains("<dc:rights>Public domain</dc:rights>"));
        assert!(opf.contains("<dc:subject>Essays</dc:subject>"));
        assert!(opf.contains("<dc:source>Print</dc:source>"));
        assert!(opf.contains("<itemref idref=\"chapter-2\" linear=\"no\"/>"));
        assert!(opf.contains("<itemref idref=\"chapter-1\"/>"));
        assert!(opf.contains("id=\"chapter-1\" href=\"text/chapter-1.xhtml\" media-type=\"application/xhtml+xml\" properties=\"svg\""));
        assert!(opf.contains("media-type=\"font/ttf\""));

        let nav = read_entry(&mut zip, "OEBPS/nav.xhtml");
        assert!(nav.contains(
            "<a href=\"text/chapter-1.xhtml\">Part</a><ol>\n<li><a href=\"text/chapter-2.xhtml#x\">Two</a></li>"
        ));
        assert!(!nav.contains("Chapter 2"));

        let ncx = read_entry(&mut zip, "OEBPS/toc.ncx");
        assert!(ncx.contains("dtb:depth\" content=\"2\""));
        assert!(ncx.contains("playOrder=\"2\""));
    }

    #[test]
    fn sections_are_written_without_a_link_and_the_ncx_uses_their_first_chapter() {
        let mut p = project();
        p.toc = vec![
            TocEntry {
                label: "Part & One".into(),
                href: String::new(),
                children: vec![TocEntry {
                    label: "Two".into(),
                    href: "text/chapter-2.xhtml".into(),
                    children: vec![],
                }],
            },
            TocEntry {
                label: "Empty".into(),
                href: String::new(),
                children: vec![],
            },
        ];
        let bytes = write_epub(&p, Cursor::new(Vec::new())).unwrap().into_inner();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();

        let nav = read_entry(&mut zip, "OEBPS/nav.xhtml");
        assert!(nav.contains(
            "<li><span>Part &amp; One</span><ol>\n<li><a href=\"text/chapter-2.xhtml\">Two</a></li>"
        ));
        assert!(nav.contains("<li><span>Empty</span></li>"));

        let ncx = read_entry(&mut zip, "OEBPS/toc.ncx");
        assert!(ncx.contains(
            "<navLabel><text>Part &amp; One</text></navLabel>\n<content src=\"text/chapter-2.xhtml\"/>"
        ));
        assert!(!ncx.contains("Empty"));

        let mut bad = project();
        bad.toc = vec![TocEntry {
            label: "Nowhere".into(),
            href: "text/nowhere.xhtml".into(),
            children: vec![],
        }];
        assert!(write_epub(&bad, Cursor::new(Vec::new())).is_err());
    }

    #[test]
    fn contents_entries_must_name_a_file_in_the_book() {
        let mut p = project();
        p.toc = vec![TocEntry {
            label: "Missing".into(),
            href: "images/missing.svg".into(),
            children: vec![],
        }];
        assert!(write_epub(&p, Cursor::new(Vec::new())).is_err(), "no such file in the book");
        // A file the book keeps (not only a chapter) may be a contents target.
        p.toc[0].href = "images/cover.svg".into();
        assert!(write_epub(&p, Cursor::new(Vec::new())).is_ok(), "a kept file");
    }

    #[test]
    fn formats_utc_timestamps() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn saving_in_place_keeps_the_identifier() {
        let mut project = Project {
            metadata: Metadata {
                title: "Keep me".into(),
                ..Metadata::default()
            },
            ..Project::default()
        };
        assert!(project.metadata.identifier.is_none());
        ensure_identifier(&mut project);
        let first = project.metadata.identifier.clone().expect("identifier assigned");
        assert!(first.starts_with("urn:uuid:"));
        // A second call, and a second write, keep the same identifier.
        ensure_identifier(&mut project);
        assert_eq!(project.metadata.identifier.as_deref(), Some(first.as_str()));
    }

    /// A video (or other spine file) that follows `after`, or comes first with `None`.
    fn video(href: &str, after: Option<&str>) -> Asset {
        Asset {
            media_type: Some("video/mp4".into()),
            spine: Some(SpineSlot { linear: true, after: after.map(String::from) }),
            ..Asset::new(href, vec![0, 1, 2])
        }
    }

    fn epub_bytes(project: &Project) -> Vec<u8> {
        write_epub(project, Cursor::new(Vec::new())).unwrap().into_inner()
    }

    /// The hrefs of the spine items in `content.opf`, in reading order.
    fn spine_hrefs(project: &Project) -> Vec<String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(epub_bytes(project))).unwrap();
        let opf = read_entry(&mut zip, "OEBPS/content.opf");
        let spine = &opf[opf.find("<spine").unwrap()..];
        spine
            .split("idref=\"")
            .skip(1)
            .map(|rest| {
                let id = rest.split('"').next().unwrap();
                let item = opf
                    .split('<')
                    .find(|t| t.starts_with("item ") && t.contains(&format!("id=\"{id}\"")))
                    .unwrap();
                item.split("href=\"").nth(1).unwrap().split('"').next().unwrap().to_string()
            })
            .collect()
    }

    fn book_with(assets: Vec<Asset>) -> Project {
        Project {
            metadata: Metadata {
                title: "Videos".into(),
                language: "en".into(),
                identifier: Some("urn:uuid:9".into()),
                ..Default::default()
            },
            chapters: vec![
                chapter("text/chapter-1.xhtml", "One"),
                chapter("text/chapter-2.xhtml", "Two"),
            ],
            assets,
            ..Project::default()
        }
    }

    #[test]
    fn spine_files_stay_after_the_item_they_followed() {
        let project = book_with(vec![
            video("media/b.mp4", Some("media/a.mp4")),
            video("media/a.mp4", Some("text/chapter-1.xhtml")),
            video("media/first.mp4", None),
        ]);
        assert_eq!(
            spine_hrefs(&project),
            [
                "media/first.mp4",
                "text/chapter-1.xhtml",
                "media/a.mp4",
                "media/b.mp4",
                "text/chapter-2.xhtml",
            ]
        );

        // Importing the book again gives every spine file the same predecessor.
        let (back, _) = crate::import::import_epub_bytes(&epub_bytes(&project)).unwrap();
        let slot = |href: &str| {
            back.assets.iter().find(|a| a.href == href).unwrap().spine.clone().unwrap()
        };
        assert_eq!(slot("media/first.mp4").after, None);
        assert_eq!(slot("media/a.mp4").after.as_deref(), Some("text/chapter-1.xhtml"));
        assert_eq!(slot("media/b.mp4").after.as_deref(), Some("media/a.mp4"));
    }

    #[test]
    fn a_spine_file_whose_anchor_is_gone_goes_last() {
        let project = book_with(vec![video("media/a.mp4", Some("text/missing.xhtml"))]);
        assert_eq!(
            spine_hrefs(&project),
            ["text/chapter-1.xhtml", "text/chapter-2.xhtml", "media/a.mp4"]
        );
    }

    #[test]
    fn a_book_of_spine_files_alone_can_be_saved() {
        let mut project = book_with(vec![video("media/a.mp4", None)]);
        project.chapters.clear();
        assert!(check(&project).is_ok());
        assert_eq!(spine_hrefs(&project), ["media/a.mp4"]);

        project.assets[0].spine = None;
        assert_eq!(check(&project), Err("the book has no chapters".to_string()));
    }
}

#[cfg(test)]
mod meta_tests {
    use super::package_file;
    use crate::project::{Chapter, ItemLink, PackageExtras};
    use spine_doc::Document;
    use crate::project::{Asset, AssetData, MetaItem, Project};

    #[test]
    fn kept_metadata_points_at_its_file_with_the_current_id() {
        let mut project = Project::default();
        project.assets.push(Asset {
            href: "media/a.smil".into(),
            data: AssetData::Memory(Vec::new()),
            media_type: Some("application/smil+xml".into()),
            spine: None,
        });
        project.metadata.prefix = Some("calibre: http://calibre.example/".into());
        project.metadata.other = vec![
            MetaItem {
                name: "meta".into(),
                attrs: vec![("property".into(), "media:duration".into())],
                text: "0:01:00".into(),
                refines: Some("media/a.smil".into()),
            },
            MetaItem {
                name: "meta".into(),
                attrs: vec![("property".into(), "media:gone".into())],
                text: "x".into(),
                refines: Some("media/missing.smil".into()),
            },
            MetaItem {
                name: "link".into(),
                attrs: vec![("rel".into(), "record".into()), ("href".into(), "a&b.xml".into())],
                ..Default::default()
            },
        ];
        let opf = package_file(&project, "OEBPS/content.opf").unwrap();
        assert!(opf.contains(r#"prefix="calibre: http://calibre.example/""#), "{opf}");
        assert!(opf.contains(r##"<meta property="media:duration" refines="#asset-1">0:01:00</meta>"##), "{opf}");
        assert!(!opf.contains("media:gone"), "{opf}");
        assert!(opf.contains(r#"<link rel="record" href="a&amp;b.xml"/>"#), "{opf}");
    }

    #[test]
    fn package_structure_is_written_with_the_current_ids() {
        let mut project = Project::default();
        project.chapters.push(Chapter::new(
            "text/c1.xhtml",
            Document::default(),
        ));
        // The smil is listed first, so it becomes asset-1 whatever the order it was read in.
        for (href, media) in [("media/c1.smil", "application/smil+xml"), ("media/fallback.png", "image/png")] {
            project.assets.push(Asset {
                href: href.into(),
                data: AssetData::Memory(Vec::new()),
                media_type: Some(media.into()),
                spine: None,
            });
        }
        project.metadata.package = PackageExtras {
            page_direction: Some("rtl".into()),
            links: vec![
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
                ItemLink {
                    item: "media/c1.smil".into(),
                    attr: "fallback".into(),
                    target: "media/gone.png".into(),
                },
            ],
            spine_properties: vec![("text/c1.xhtml".into(), "page-spread-left".into())],
            bindings: Some("<bindings><mediaType media-type=\"x/y\" handler=\"text/c1.xhtml\"/></bindings>".into()),
            collections: vec!["<collection role=\"index\"/>".into()],
            ..Default::default()
        };
        let opf = package_file(&project, "OEBPS/content.opf").unwrap();
        assert!(opf.contains(r#"<item id="chapter-1" href="text/c1.xhtml" media-type="application/xhtml+xml" media-overlay="asset-1"/>"#), "{opf}");
        assert!(opf.contains(r#"<item id="asset-1" href="media/c1.smil" media-type="application/smil+xml" fallback="asset-2"/>"#), "{opf}");
        assert!(opf.contains(r#"<spine toc="ncx" page-progression-direction="rtl">"#), "{opf}");
        assert!(opf.contains(r#"<itemref idref="chapter-1" properties="page-spread-left"/>"#), "{opf}");
        assert!(opf.contains("<bindings><mediaType media-type=\"x/y\" handler=\"chapter-1\"/></bindings>"), "{opf}");
        assert!(opf.contains("<collection role=\"index\"/>"), "{opf}");
        assert!(!opf.contains("gone"), "a link to a missing file is left out: {opf}");
    }
}

