//! What a script can do to the book. Every operation works on a [`Project`] and
//! reports what changed, so the editor can update the tabs that show it.
//!
//! Hrefs are relative to `OEBPS/`, as in the file browser: `text/chapter-1.xhtml`,
//! `images/cover.png`.

use base64::engine::general_purpose::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::{alphabet, Engine as _};
use regex::Regex;
use spine_doc::{from_xhtml, to_xhtml, Block, Document, Run, ANCHOR_CHAR};
use spine_epub::{apply_package_file, check_href, package_file, Asset, Chapter, Project, TocEntry};

/// One call from a script, with its arguments.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Files,
    Exists(String),
    ReadText(String),
    /// Standard base64 of any file's bytes.
    ReadBase64(String),
    /// Chapters are parsed as XHTML; other files are stored as UTF-8 bytes.
    WriteText(String, String),
    /// Standard base64 in, bytes out. Works for any file, binary or text.
    WriteBase64(String, String),
    /// A `.xhtml` href makes a new chapter; anything else a new asset.
    Create(String, String),
    Copy(String, String),
    Move(String, String),
    Delete(String),
    MoveChapter(String, usize),
    Blocks(String),
    SetBlockText(String, usize, String),
    /// Kind is one of `paragraph`, `heading1`..`heading6`, `quote`, `code`.
    InsertBlock(String, usize, String, String),
    DeleteBlock(String, usize),
    ReplaceText(String, String, String),
    ReplaceRegex(String, String, String),
    Meta,
    SetMeta(String, String),
    Print(String),
    /// Asks the user for text, optionally with a suggested answer. Only the editor can
    /// answer; [`apply`] refuses it.
    Ask { question: String, default: Option<String> },
    /// Asks the user yes or no.
    Confirm(String),
    /// Asks the user to pick one of `options`; the reply is the picked text.
    Choose { question: String, options: Vec<String> },
    /// Asks the user for a number, with an optional suggested value.
    AskNumber { question: String, default: Option<f64> },
}

/// What a script call returns.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Unit,
    Bool(bool),
    Count(usize),
    Text(String),
    Files(Vec<FileEntry>),
    Blocks(Vec<BlockEntry>),
    Meta(Vec<(String, String)>),
    /// A whole number typed by the user.
    Int(i64),
    /// A number typed by the user that is not a whole number.
    Float(f64),
}

/// One file of the book: its href, and its kind. `"chapter"` and `"asset"` are stored
/// files; `"nav"` is nav.xhtml or toc.ncx and `"package"` is content.opf, which are
/// generated from the book.
#[derive(Debug, Clone, PartialEq)]
pub struct FileEntry {
    pub path: String,
    pub kind: &'static str,
}

/// One block of a chapter. `kind` is `paragraph`, `heading`, `quote`, `list`,
/// `image`, `rule`, `code`, `group` or `raw`.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockEntry {
    pub kind: String,
    /// Heading level (1..=6); 0 for other blocks.
    pub level: i64,
    pub text: String,
}

/// A change the editor should show. Every successful call also means the book is
/// dirty, which the caller records itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// A chapter or asset was created or its content changed.
    Changed(String),
    /// A chapter or asset was deleted.
    Removed(String),
    /// A chapter or asset was moved or renamed.
    Renamed { from: String, to: String },
    /// A chapter moved in reading order.
    Reordered,
    /// Metadata changed.
    Meta,
    /// A line for the Output panel.
    Log(String),
}

/// Runs one request against the book. On error nothing has changed.
pub fn apply(project: &mut Project, request: Request) -> Result<(Reply, Vec<Change>), String> {
    let mut changes = Vec::new();
    let reply = match request {
        Request::Files => Reply::Files(files(project)),
        Request::Exists(href) => Reply::Bool(taken(project, &href) || is_generated(&href)),
        Request::ReadText(href) => Reply::Text(read_text(project, &href)?),
        Request::ReadBase64(href) => Reply::Text(read_base64(project, &href)?),
        Request::WriteText(href, text) => {
            changes.extend(write_file(project, &href, text.into_bytes())?);
            Reply::Unit
        }
        Request::WriteBase64(href, data) => {
            let bytes = decode_base64(&href, &data)?;
            changes.extend(write_file(project, &href, bytes)?);
            Reply::Unit
        }
        Request::Create(href, text) => {
            create(project, &href, text)?;
            changes.push(Change::Changed(href));
            Reply::Unit
        }
        Request::Copy(from, to) => {
            copy(project, &from, &to)?;
            changes.push(Change::Changed(to));
            Reply::Unit
        }
        Request::Move(from, to) => {
            move_file(project, &from, &to)?;
            changes.push(Change::Renamed { from, to });
            Reply::Unit
        }
        Request::Delete(href) => {
            delete(project, &href)?;
            changes.push(Change::Removed(href));
            Reply::Unit
        }
        Request::MoveChapter(href, index) => {
            move_chapter(project, &href, index)?;
            changes.push(Change::Reordered);
            Reply::Unit
        }
        Request::Blocks(href) => Reply::Blocks(blocks(project, &href)?),
        Request::SetBlockText(href, index, text) => {
            set_block_text(project, &href, index, text)?;
            changes.push(Change::Changed(href));
            Reply::Unit
        }
        Request::InsertBlock(href, index, kind, text) => {
            insert_block(project, &href, index, &kind, text)?;
            changes.push(Change::Changed(href));
            Reply::Unit
        }
        Request::DeleteBlock(href, index) => {
            delete_block(project, &href, index)?;
            changes.push(Change::Changed(href));
            Reply::Unit
        }
        Request::ReplaceText(href, from, to) => {
            if from.is_empty() {
                return Err("replace_text needs text to look for".into());
            }
            let count = replace(project, &href, |s| {
                let n = s.matches(from.as_str()).count();
                (n > 0).then(|| (s.replace(from.as_str(), &to), n))
            })?;
            if count > 0 {
                changes.push(Change::Changed(href));
            }
            Reply::Count(count)
        }
        Request::ReplaceRegex(href, pattern, to) => {
            let re = Regex::new(&pattern).map_err(|e| format!("bad pattern: {e}"))?;
            let count = replace(project, &href, |s| {
                let n = re.find_iter(s).count();
                (n > 0).then(|| (re.replace_all(s, to.as_str()).into_owned(), n))
            })?;
            if count > 0 {
                changes.push(Change::Changed(href));
            }
            Reply::Count(count)
        }
        Request::Meta => Reply::Meta(meta(project)),
        Request::SetMeta(field, value) => {
            set_meta(project, &field, &value)?;
            changes.push(Change::Meta);
            Reply::Unit
        }
        Request::Print(text) => {
            changes.push(Change::Log(text));
            Reply::Unit
        }
        Request::Ask { .. } | Request::Confirm(_) | Request::Choose { .. } | Request::AskNumber { .. } => {
            return Err("prompts need the editor".into());
        }
    };
    Ok((reply, changes))
}

// -- lookup ---------------------------------------------------------------

fn chapter_index(project: &Project, href: &str) -> Option<usize> {
    project.chapters.iter().position(|c| c.href == href)
}

fn asset_index(project: &Project, href: &str) -> Option<usize> {
    project.assets.iter().position(|a| a.href == href)
}

fn taken(project: &Project, href: &str) -> bool {
    chapter_index(project, href).is_some() || asset_index(project, href).is_some()
}

fn no_such(href: &str) -> String {
    format!("No file named {href} in the book")
}

/// A new href must be valid and unused.
fn free_href(project: &Project, href: &str) -> Result<(), String> {
    check_href(href)?;
    forbid_generated(href)?;
    if taken(project, href) {
        return Err(format!("{href} already exists"));
    }
    Ok(())
}

fn is_chapter_href(href: &str) -> bool {
    href.ends_with(".xhtml")
}

/// The package files export generates at the root of `OEBPS/`. They have no stored
/// bytes: they are read as the text export would write, and written through the model.
const PACKAGE_FILE: &str = "content.opf";

fn is_generated(href: &str) -> bool {
    matches!(href, "content.opf" | "nav.xhtml" | "toc.ncx")
}

fn forbid_generated(href: &str) -> Result<(), String> {
    if is_generated(href) {
        Err(format!(
            "{href} is generated from the book, so it cannot be created, copied, moved or deleted; read or write it instead"
        ))
    } else {
        Ok(())
    }
}

// -- files ----------------------------------------------------------------

fn files(project: &Project) -> Vec<FileEntry> {
    let chapters = project.chapters.iter().map(|c| FileEntry { path: c.href.clone(), kind: "chapter" });
    let assets = project.assets.iter().map(|a| FileEntry { path: a.href.clone(), kind: "asset" });
    let generated = ["nav.xhtml", "toc.ncx", PACKAGE_FILE].into_iter().map(|href| FileEntry {
        path: href.to_string(),
        kind: if href == PACKAGE_FILE { "package" } else { "nav" },
    });
    chapters.chain(assets).chain(generated).collect()
}

fn generated_text(project: &Project, href: &str) -> Result<String, String> {
    package_file(project, &format!("OEBPS/{href}")).ok_or_else(|| no_such(href))
}

fn read_text(project: &Project, href: &str) -> Result<String, String> {
    if is_generated(href) {
        return generated_text(project, href);
    }
    if let Some(i) = chapter_index(project, href) {
        return Ok(to_xhtml(&project.chapters[i].document));
    }
    let i = asset_index(project, href).ok_or_else(|| no_such(href))?;
    let bytes = project.assets[i].bytes().map_err(|e| format!("{href}: {e}"))?.into_owned();
    String::from_utf8(bytes).map_err(|_| format!("{href} is not a text file"))
}

/// The bytes a file holds: a chapter's XHTML, a package file's generated text, or an asset.
fn read_bytes(project: &Project, href: &str) -> Result<Vec<u8>, String> {
    if is_generated(href) {
        return generated_text(project, href).map(String::into_bytes);
    }
    if let Some(i) = chapter_index(project, href) {
        return Ok(to_xhtml(&project.chapters[i].document).into_bytes());
    }
    let i = asset_index(project, href).ok_or_else(|| no_such(href))?;
    Ok(project.assets[i].bytes().map_err(|e| format!("{href}: {e}"))?.into_owned())
}

fn read_base64(project: &Project, href: &str) -> Result<String, String> {
    Ok(STANDARD.encode(read_bytes(project, href)?))
}

/// Largest file a script may write, in decoded bytes.
const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;

/// Decodes standard base64. Whitespace such as line breaks and missing padding are accepted.
fn decode_base64(href: &str, data: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if cleaned.len() / 4 * 3 > MAX_FILE_BYTES {
        return Err(format!("{href}: more than 64 MiB of data"));
    }
    lenient_engine()
        .decode(cleaned)
        .map_err(|e| format!("{href}: not valid base64 ({e})"))
}

fn lenient_engine() -> GeneralPurpose {
    let config = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
    GeneralPurpose::new(&alphabet::STANDARD, config)
}

fn utf8_text(href: &str, bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| format!("{href} must be text (UTF-8), not binary data"))
}

/// Replaces a file's content with `bytes` and says what changed. Nothing changes on error.
fn write_file(project: &mut Project, href: &str, bytes: Vec<u8>) -> Result<Vec<Change>, String> {
    if is_generated(href) {
        let text = utf8_text(href, bytes)?;
        apply_package_file(project, &format!("OEBPS/{href}"), &text).map_err(|e| format!("{href}: {e}"))?;
        return Ok(generated_changes(href));
    }
    if let Some(i) = chapter_index(project, href) {
        let text = utf8_text(href, bytes)?;
        project.chapters[i].document = parse_chapter(href, &text)?;
        return Ok(vec![Change::Changed(href.to_string())]);
    }
    let i = asset_index(project, href).ok_or_else(|| no_such(href))?;
    project.assets[i].set_bytes(bytes);
    Ok(vec![Change::Changed(href.to_string())])
}

/// nav.xhtml and toc.ncx both show the one contents list, so both open tabs follow
/// a change to either. The OPF can change metadata and reading order.
fn generated_changes(href: &str) -> Vec<Change> {
    if href == PACKAGE_FILE {
        vec![Change::Changed(href.to_string()), Change::Meta, Change::Reordered]
    } else {
        vec![Change::Changed("nav.xhtml".into()), Change::Changed("toc.ncx".into())]
    }
}

fn parse_chapter(href: &str, text: &str) -> Result<Document, String> {
    from_xhtml(text).map_err(|e| format!("{href}: {e}"))
}

fn create(project: &mut Project, href: &str, text: String) -> Result<(), String> {
    free_href(project, href)?;
    if is_chapter_href(href) {
        let doc = parse_chapter(href, &text)?;
        project.chapters.push(Chapter::new(href, doc));
    } else {
        project.assets.push(Asset::new(href, text.into_bytes()));
    }
    Ok(())
}

fn copy(project: &mut Project, from: &str, to: &str) -> Result<(), String> {
    forbid_generated(from)?;
    free_href(project, to)?;
    if let Some(i) = chapter_index(project, from) {
        let mut copy = project.chapters[i].clone();
        copy.href = to.to_string();
        project.chapters.push(copy);
        return Ok(());
    }
    let i = asset_index(project, from).ok_or_else(|| no_such(from))?;
    let mut copy = project.assets[i].clone();
    copy.href = to.to_string();
    project.assets.push(copy);
    Ok(())
}

/// Renames a chapter or asset, and the references the package keeps to it: the
/// cover, the stylesheets and the table of contents. Links inside other chapters
/// are not rewritten; a script can use `replace_text` for that.
fn move_file(project: &mut Project, from: &str, to: &str) -> Result<(), String> {
    forbid_generated(from)?;
    if from == to {
        return Ok(());
    }
    free_href(project, to)?;
    if let Some(i) = chapter_index(project, from) {
        project.chapters[i].href = to.to_string();
    } else if let Some(i) = asset_index(project, from) {
        project.assets[i].href = to.to_string();
    } else {
        return Err(no_such(from));
    }
    if project.cover.as_deref() == Some(from) {
        project.cover = Some(to.to_string());
    }
    for sheet in &mut project.stylesheets {
        if sheet == from {
            *sheet = to.to_string();
        }
    }
    // A spine file placed after the moved item keeps its place.
    for asset in &mut project.assets {
        if let Some(slot) = &mut asset.spine {
            if slot.after.as_deref() == Some(from) {
                slot.after = Some(to.to_string());
            }
        }
    }
    // Package links and spine properties name their files by href.
    let package = &mut project.metadata.package;
    for link in &mut package.links {
        if link.item == from {
            link.item = to.to_string();
        }
        if link.target == from {
            link.target = to.to_string();
        }
    }
    for (href, _) in &mut package.spine_properties {
        if href.as_str() == from {
            *href = to.to_string();
        }
    }
    // Landmarks and page targets name files by href, with an optional fragment.
    for landmark in &mut package.landmarks {
        retarget_href(&mut landmark.href, from, to);
    }
    for page in &mut package.page_list {
        retarget_href(&mut page.href, from, to);
    }
    // Bindings and collections name files by href inside the kept markup.
    if let Some(raw) = &mut package.bindings {
        *raw = spine_epub::retarget_refs(raw, from, to);
    }
    for raw in &mut package.collections {
        *raw = spine_epub::retarget_refs(raw, from, to);
    }
    for raw in &mut package.nav_extra {
        *raw = spine_epub::retarget_hrefs(raw, from, to);
    }
    // Metadata links name files by href.
    for item in project.metadata.other.iter_mut().filter(|i| i.name == "link") {
        for (key, value) in item.attrs.iter_mut() {
            if key == "href" {
                retarget_href(value, from, to);
            }
        }
    }
    retarget_toc(&mut project.toc, from, to);
    spine_epub::retarget_encryption(project, from, to);
    Ok(())
}

/// Moves an href (with an optional `#fragment`) from `from` to `to`.
fn retarget_href(href: &mut String, from: &str, to: &str) {
    if let Some(rest) = href.strip_prefix(from) {
        if rest.is_empty() || rest.starts_with('#') {
            *href = format!("{to}{rest}");
        }
    }
}

/// Whether an href (with an optional `#fragment`) points at `file`.
fn names_file(href: &str, file: &str) -> bool {
    href == file || href.strip_prefix(file).is_some_and(|rest| rest.starts_with('#'))
}

fn retarget_toc(entries: &mut [TocEntry], from: &str, to: &str) {
    for entry in entries {
        if let Some(rest) = entry.href.strip_prefix(from) {
            if rest.is_empty() || rest.starts_with('#') {
                entry.href = format!("{to}{rest}");
            }
        }
        retarget_toc(&mut entry.children, from, to);
    }
}

fn delete(project: &mut Project, href: &str) -> Result<(), String> {
    forbid_generated(href)?;
    if let Some(i) = chapter_index(project, href) {
        project.chapters.remove(i);
    } else if let Some(i) = asset_index(project, href) {
        project.assets.remove(i);
    } else {
        return Err(no_such(href));
    }
    if project.cover.as_deref() == Some(href) {
        project.cover = None;
    }
    project.stylesheets.retain(|s| s != href);
    // Links to or from a deleted file, and its spine properties, go with it.
    let package = &mut project.metadata.package;
    package.links.retain(|l| l.item != href && l.target != href);
    package.spine_properties.retain(|(h, _)| h.as_str() != href);
    package.landmarks.retain(|l| !names_file(&l.href, href));
    package.page_list.retain(|p| !names_file(&p.href, href));
    if let Some(raw) = &mut package.bindings {
        *raw = spine_epub::forget_refs(raw, href);
    }
    for raw in &mut package.collections {
        *raw = spine_epub::forget_refs(raw, href);
    }
    // A contents section that links to a deleted file goes with it.
    package.nav_extra.retain(|raw| !spine_epub::refers_to_href(raw, href));
    // A metadata link to a deleted file goes with it.
    project.metadata.other.retain(|item| {
        !(item.name == "link" && item.attrs.iter().any(|(k, v)| k == "href" && names_file(v, href)))
    });
    prune_toc(&mut project.toc, href);
    spine_epub::forget_encryption(project, href);
    Ok(())
}

/// Drops table-of-contents entries that point into a deleted file, with their children.
fn prune_toc(entries: &mut Vec<TocEntry>, href: &str) {
    entries.retain(|e| {
        let base = e.href.split('#').next().unwrap_or("");
        base != href
    });
    for entry in entries {
        prune_toc(&mut entry.children, href);
    }
}

fn move_chapter(project: &mut Project, href: &str, index: usize) -> Result<(), String> {
    let from = chapter_index(project, href).ok_or_else(|| format!("{href} is not a chapter"))?;
    if index >= project.chapters.len() {
        return Err(format!("reading position {index} is past the last chapter ({})", project.chapters.len() - 1));
    }
    let chapter = project.chapters.remove(from);
    project.chapters.insert(index, chapter);
    Ok(())
}

// -- blocks ---------------------------------------------------------------

/// The text of some runs. Anchor placeholders are not text, so they are left out.
fn runs_text(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.replace(ANCHOR_CHAR, "")).collect()
}

/// The text a block shows, for blocks that have text.
fn block_text(block: &Block) -> Option<String> {
    match block {
        Block::Paragraph { runs, .. }
        | Block::Heading { runs, .. }
        | Block::Quote { runs, .. }
        | Block::ListItem { runs, .. }
        | Block::Cell { runs, .. } => Some(runs_text(runs)),
        Block::CodeBlock(code) => Some(code.clone()),
        _ => None,
    }
}

fn describe(block: &Block) -> BlockEntry {
    let (kind, level) = match block {
        Block::Paragraph { .. } => ("paragraph", 0),
        Block::Heading { level, .. } => ("heading", i64::from(*level)),
        Block::Quote { .. } => ("quote", 0),
        Block::ListItem { .. } => ("list", 0),
        Block::Image { .. } => ("image", 0),
        Block::HorizontalRule => ("rule", 0),
        Block::CodeBlock(_) => ("code", 0),
        Block::GroupStart { .. } | Block::GroupEnd { .. } => ("group", 0),
        Block::Cell { .. } => ("cell", 0),
        Block::Raw(_) => ("raw", 0),
    };
    let text = match block {
        Block::Image { alt, .. } => alt.clone(),
        other => block_text(other).unwrap_or_default(),
    };
    BlockEntry { kind: kind.to_string(), level, text }
}

fn blocks(project: &Project, href: &str) -> Result<Vec<BlockEntry>, String> {
    let i = chapter_index(project, href).ok_or_else(|| format!("{href} is not a chapter"))?;
    Ok(project.chapters[i].document.blocks.iter().map(describe).collect())
}

fn chapter_doc<'a>(project: &'a mut Project, href: &str) -> Result<&'a mut Document, String> {
    let i = chapter_index(project, href).ok_or_else(|| format!("{href} is not a chapter"))?;
    Ok(&mut project.chapters[i].document)
}

fn block_at<'a>(doc: &'a mut Document, index: usize) -> Result<&'a mut Block, String> {
    let len = doc.blocks.len();
    doc.blocks
        .get_mut(index)
        .ok_or_else(|| format!("block {index} does not exist (the chapter has {len})"))
}

fn set_block_text(project: &mut Project, href: &str, index: usize, text: String) -> Result<(), String> {
    let block = block_at(chapter_doc(project, href)?, index)?;
    match block {
        Block::Paragraph { runs, .. }
        | Block::Heading { runs, .. }
        | Block::Quote { runs, .. }
        | Block::ListItem { runs, .. }
        | Block::Cell { runs, .. } => {
            // Inline formatting in the block is replaced with the text.
            *runs = vec![Run::plain(text)];
            Ok(())
        }
        Block::CodeBlock(code) => {
            *code = text;
            Ok(())
        }
        _ => Err(format!("block {index} has no text to set")),
    }
}

fn insert_block(project: &mut Project, href: &str, index: usize, kind: &str, text: String) -> Result<(), String> {
    let block = match kind {
        "paragraph" => Block::para(vec![Run::plain(text)]),
        "quote" => Block::quote(vec![Run::plain(text)]),
        "code" => Block::CodeBlock(text),
        k => match k.strip_prefix("heading").and_then(|n| n.parse::<u8>().ok()) {
            Some(level @ 1..=6) => Block::Heading { level, runs: vec![Run::plain(text)], attrs: Vec::new() },
            _ => return Err(format!("unknown block kind {kind:?}; use paragraph, heading1-heading6, quote or code")),
        },
    };
    let doc = chapter_doc(project, href)?;
    let at = index.min(doc.blocks.len());
    doc.blocks.insert(at, block);
    Ok(())
}

fn delete_block(project: &mut Project, href: &str, index: usize) -> Result<(), String> {
    let doc = chapter_doc(project, href)?;
    block_at(doc, index)?;
    doc.blocks.remove(index);
    Ok(())
}

/// Applies `edit` to every piece of text in the chapter's blocks. `edit` returns
/// the new text and the number of matches, or `None` when there are none. A
/// match is found inside one run, so text split across formatting is not matched.
fn replace(project: &mut Project, href: &str, edit: impl Fn(&str) -> Option<(String, usize)>) -> Result<usize, String> {
    let doc = chapter_doc(project, href)?;
    let mut total = 0;
    for block in &mut doc.blocks {
        match block {
            Block::Paragraph { runs, .. }
            | Block::Heading { runs, .. }
            | Block::Quote { runs, .. }
            | Block::ListItem { runs, .. }
            | Block::Cell { runs, .. } => {
                for run in runs {
                    if let Some((text, n)) = edit(&run.text) {
                        run.text = text;
                        total += n;
                    }
                }
            }
            Block::CodeBlock(code) => {
                if let Some((text, n)) = edit(code) {
                    *code = text;
                    total += n;
                }
            }
            _ => {}
        }
    }
    Ok(total)
}

// -- metadata -------------------------------------------------------------

const META_FIELDS: [&str; 8] = ["title", "authors", "language", "publisher", "description", "date", "rights", "identifier"];

fn meta(project: &Project) -> Vec<(String, String)> {
    let m = &project.metadata;
    vec![
        ("title".into(), m.title.clone()),
        ("authors".into(), m.authors.join("; ")),
        ("language".into(), m.language.clone()),
        ("publisher".into(), m.publisher.clone().unwrap_or_default()),
        ("description".into(), m.description.clone().unwrap_or_default()),
        ("date".into(), m.date.clone().unwrap_or_default()),
        ("rights".into(), m.rights.clone().unwrap_or_default()),
        ("identifier".into(), m.identifier.clone().unwrap_or_default()),
    ]
}

fn set_meta(project: &mut Project, field: &str, value: &str) -> Result<(), String> {
    let m = &mut project.metadata;
    let value = value.trim();
    let optional = || (!value.is_empty()).then(|| value.to_string());
    match field {
        "title" => m.title = value.to_string(),
        "authors" => {
            m.authors = value.split(';').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect()
        }
        "language" => {
            if value.is_empty() {
                return Err("language cannot be empty".into());
            }
            m.language = value.to_string();
        }
        "publisher" => m.publisher = optional(),
        "description" => m.description = optional(),
        "date" => m.date = optional(),
        "rights" => m.rights = optional(),
        "identifier" => m.identifier = optional(),
        other => {
            return Err(format!("unknown metadata field {other:?}; use one of {}", META_FIELDS.join(", ")));
        }
    }
    Ok(())
}
