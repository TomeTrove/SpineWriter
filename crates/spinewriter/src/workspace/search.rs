//! The Search rail: find and replace across the book's source, as VS Code does.
//!
//! Matches are found in the raw source of every file, tags included, and the
//! sidebar lists them grouped by file. A replacement goes into the file's open
//! source editor when there is one (so Ctrl+Z works), and into the book
//! otherwise. Anything that would stop a chapter or package file from parsing is
//! refused, and that file is left as it was.

use std::collections::HashSet;

use gpui::{App, AppContext, Context, Entity, Subscription, Window};
use spine_doc::{from_xhtml, to_xhtml};
use spine_epub::apply_package_file;

use super::{MetaView, TabKind, View, Workspace, OPF};
use crate::editor::input::{InputChanged, TextInput};
use crate::editor::raw::RawEditor;
use crate::preview::{self, Shows};
use crate::search::{self as matching, Hit, Query};
use crate::toast::Level;

/// The generated package files, by zip path. They are searched after the chapters.
const PACKAGE_FILES: [&str; 3] = [OPF, "OEBPS/nav.xhtml", "OEBPS/toc.ncx"];

/// One file the search covers.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A chapter, by its href inside OEBPS.
    Chapter(String),
    /// A text asset, by its href inside OEBPS.
    Asset(String),
    /// A generated package file, by zip path (`OEBPS/content.opf`, ...).
    Package(String),
}

impl Target {
    /// The name the list shows: the path inside the book's OEBPS folder.
    pub fn shown(&self) -> String {
        match self {
            Target::Chapter(href) | Target::Asset(href) => href.clone(),
            Target::Package(path) => path.strip_prefix("OEBPS/").unwrap_or(path).to_string(),
        }
    }
}

/// A switch in the Search rail that changes how matches are found or replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    Case,
    Word,
    Regex,
    Preserve,
}

/// The matches in one file, as the list shows them.
pub struct FileHits {
    pub target: Target,
    pub hits: Vec<Hit>,
}

/// The Search rail's state: the two boxes, the switches, and the last results.
pub struct SearchState {
    pub find: Entity<TextInput>,
    pub replace: Entity<TextInput>,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub preserve: bool,
    pub files: Vec<FileHits>,
    /// Matches listed across all files, at most [`matching::LIMIT`].
    pub total: usize,
    /// Whether more matches exist than the list shows.
    pub truncated: bool,
    /// Why the Find text is not a valid pattern, when regex mode is on.
    pub error: Option<String>,
    /// Files whose matches are hidden, by shown name.
    pub collapsed: HashSet<String>,
    _subs: Vec<Subscription>,
}

impl SearchState {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let find = cx.new(|cx| TextInput::new_compact(cx, "Find"));
        let replace = cx.new(|cx| TextInput::new_compact(cx, "Replace"));
        // Typing in Find searches again. The Replace text is read only when a replace runs.
        let subs = vec![cx.subscribe(&find, |this: &mut Workspace, _, _: &InputChanged, cx| {
            this.search_debounced(cx)
        })];
        SearchState {
            find,
            replace,
            case: false,
            word: false,
            regex: false,
            preserve: false,
            files: Vec::new(),
            total: 0,
            truncated: false,
            error: None,
            collapsed: HashSet::new(),
            _subs: subs,
        }
    }
}

/// The text of one file that the search covers.
pub struct Source {
    pub target: Target,
    pub text: String,
}

/// The text of a text asset, or `None` for binary data (anything not UTF-8, or with NUL bytes).
/// Whether a file name is that of a text format, so a file still in the `.epub` is worth reading.
pub(super) fn text_named(href: &str) -> bool {
    let ext = href.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(
        ext.as_str(),
        "css" | "txt" | "md" | "markdown" | "js" | "json" | "svg" | "xml" | "html" | "htm"
            | "xhtml" | "opf" | "ncx" | "smil" | "vtt" | "csv"
    )
}

fn text_of(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?;
    (!text.contains('\0')).then(|| text.to_string())
}

impl Workspace {
    /// The Find and Replace boxes and the switches, as one query.
    fn search_query(&self, cx: &App) -> Query {
        let s = &self.search;
        Query {
            find: s.find.read(cx).text().to_string(),
            replace: s.replace.read(cx).text().to_string(),
            case: s.case,
            word: s.word,
            regex: s.regex,
            preserve: s.preserve,
        }
    }

    /// Searches again once typing has paused for a moment. Each keystroke used to search
    /// the whole book at once; now a burst of typing searches once, at the end.
    pub(super) fn search_debounced(&mut self, cx: &mut Context<Self>) {
        self.search_pending = Some(cx.spawn(async move |this, cx| {
            gpui::Timer::after(std::time::Duration::from_millis(150)).await;
            let _ = this.update(cx, |ws, cx| ws.search_refresh(cx));
        }));
    }

    /// Searches every file again and rebuilds the list. A bad pattern is shown under
    /// the Find box instead of results.
    pub(super) fn search_refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query(cx);
        let mut files = Vec::new();
        let mut total = 0;
        let mut truncated = false;
        let mut error = None;
        match matching::compile(&query) {
            Err(err) => error = Some(err),
            Ok(None) => {}
            Ok(Some(re)) => {
                for source in self.search_sources(cx) {
                    // Once the limit is reached, the search still runs with a limit of 0,
                    // which only reports whether more matches exist.
                    let (hits, more) = matching::find_all(&re, &source.text, matching::LIMIT - total);
                    total += hits.len();
                    truncated |= more;
                    if !hits.is_empty() {
                        files.push(FileHits {
                            target: source.target,
                            hits,
                        });
                    }
                }
            }
        }
        self.search.files = files;
        self.search.total = total;
        self.search.truncated = truncated;
        self.search.error = error;
        cx.notify();
    }

    /// Every file the search covers, in the order the list shows them: chapters, the
    /// package files, then text assets. Binary assets are left out.
    pub(super) fn search_sources(&self, cx: &App) -> Vec<Source> {
        let mut sources = Vec::new();
        for chapter in &self.project.chapters {
            let target = Target::Chapter(chapter.href.clone());
            if let Some(text) = self.source_of(&target, cx) {
                sources.push(Source { target, text });
            }
        }
        for path in PACKAGE_FILES {
            let target = Target::Package(path.to_string());
            if let Some(text) = self.source_of(&target, cx) {
                sources.push(Source { target, text });
            }
        }
        // The assets are walked directly. Looking each one up by href (what `source_of`
        // does) would scan every asset for every asset, once per keystroke.
        for asset in &self.project.assets {
            let target = Target::Asset(asset.href.clone());
            let text = match self.source_editor(&target) {
                Some(raw) => Some(raw.read(cx).text().to_string()),
                None => Self::asset_text(asset, &asset.href),
            };
            if let Some(text) = text {
                sources.push(Source { target, text });
            }
        }
        sources
    }

    /// The text a file's search and replace work on: what its open source editor
    /// holds (so unsaved edits count), otherwise the saved form. `None` when the file
    /// is not text.
    fn source_of(&self, target: &Target, cx: &App) -> Option<String> {
        if let Some(raw) = self.source_editor(target) {
            return Some(raw.read(cx).text().to_string());
        }
        match target {
            Target::Chapter(href) => self.live_document(href, cx).map(|doc| to_xhtml(&doc)),
            Target::Asset(href) => {
                let asset = self.project.assets.iter().find(|a| a.href == *href)?;
                Self::asset_text(asset, href)
            }
            Target::Package(path) => spine_epub::package_file(&self.project, path),
        }
    }

    /// The text an asset contributes to a search, or `None` when it is not text. Images
    /// and binary files still inside the .epub are not read just to be searched.
    fn asset_text(asset: &spine_epub::Asset, href: &str) -> Option<String> {
        if preview::shows(href) == Shows::Image {
            return None;
        }
        if matches!(asset.data, spine_epub::AssetData::Zipped { .. }) && !text_named(href) {
            return None;
        }
        text_of(&asset.bytes().ok()?)
    }

    /// The source editor that shows `target`, when one is open: a chapter's XHTML
    /// source, a text file's tab, or content.opf's source view.
    fn source_editor(&self, target: &Target) -> Option<Entity<RawEditor>> {
        let zip = match target {
            Target::Chapter(_) => None,
            Target::Asset(href) => Some(format!("OEBPS/{href}")),
            Target::Package(path) => Some(path.clone()),
        };
        for tab in &self.tabs {
            match (tab, target) {
                (TabKind::Chapter { href, raw, view: View::Raw, .. }, Target::Chapter(want))
                    if href == want =>
                {
                    return Some(raw.clone());
                }
                (TabKind::File { path, raw, .. }, _) if zip.as_deref() == Some(path.as_str()) => {
                    return Some(raw.clone());
                }
                (TabKind::Metadata { raw, view: MetaView::Source, .. }, Target::Package(path))
                    if path.as_str() == OPF =>
                {
                    return Some(raw.clone());
                }
                _ => {}
            }
        }
        None
    }

    /// Replaces the matches in one file. With `nth`, only the match at that index
    /// changes, and only if it still reads as the expected text. Returns how many
    /// matches changed.
    fn replace_in(
        &mut self,
        target: &Target,
        query: &Query,
        nth: Option<(usize, &str)>,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let shown = target.shown();
        let Some(text) = self.source_of(target, cx) else {
            return Err(format!("{shown} cannot be edited as text"));
        };
        let Some(re) = matching::compile(query)? else {
            return Ok(0);
        };
        let (new, count) = match nth {
            Some((index, expected)) => match matching::replace_nth(&re, &text, index, expected, query) {
                Some(new) => (new, 1),
                None => return Err(format!("{shown} changed since the list was made. The list was refreshed")),
            },
            None => matching::replace_all(&re, &text, query),
        };
        if count == 0 {
            return Ok(0);
        }
        self.apply_source(target, &new, cx)?;
        Ok(count)
    }

    /// Puts new text into a file: its open source editor (undoable), or the book.
    /// A chapter or package file is checked first, and left alone if it would not parse.
    fn apply_source(&mut self, target: &Target, new: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let shown = target.shown();
        let editor = self.source_editor(target);
        match target {
            Target::Chapter(href) => {
                let doc = from_xhtml(new).map_err(|err| format!("{shown} would not be valid XHTML: {err}"))?;
                if let Some(raw) = editor {
                    raw.update(cx, |r, cx| r.replace_all(new.to_string(), cx));
                    return Ok(());
                }
                if let Some(chapter) = self.project.chapters.iter_mut().find(|c| c.href == *href) {
                    chapter.document = doc;
                }
                self.refresh_tabs_for(href, cx);
            }
            Target::Asset(href) => {
                if let Some(raw) = editor {
                    raw.update(cx, |r, cx| r.replace_all(new.to_string(), cx));
                    return Ok(());
                }
                if let Some(asset) = self.project.assets.iter_mut().find(|a| a.href == *href) {
                    asset.set_bytes(new.as_bytes().to_vec());
                }
            }
            Target::Package(path) => {
                let mut trial = self.project.clone();
                apply_package_file(&mut trial, path, new)
                    .map_err(|err| format!("{shown} would not be valid: {err}"))?;
                if let Some(raw) = editor {
                    raw.update(cx, |r, cx| r.replace_all(new.to_string(), cx));
                    return Ok(());
                }
                self.project = trial;
            }
        }
        self.mark_changed();
        cx.notify();
        Ok(())
    }

    /// Replaces one match from the list, if it still reads as listed.
    pub(super) fn search_replace_one(&mut self, target: &Target, index: usize, cx: &mut Context<Self>) {
        let listed = self
            .search
            .files
            .iter()
            .find(|f| f.target == *target)
            .and_then(|f| f.hits.iter().find(|h| h.index == index))
            .map(|h| h.matched.clone());
        let Some(expected) = listed else {
            self.search_refresh(cx);
            return self.warn("That match is no longer in the list");
        };
        let query = self.search_query(cx);
        match self.replace_in(target, &query, Some((index, expected.as_str())), cx) {
            Ok(_) => self.say(Level::Success, format!("Replaced in {}", target.shown())),
            Err(err) => self.warn(err),
        }
        self.search_refresh(cx);
    }

    /// Replaces every match in one file.
    pub(super) fn search_replace_file(&mut self, target: &Target, cx: &mut Context<Self>) {
        let query = self.search_query(cx);
        match self.replace_in(target, &query, None, cx) {
            Ok(n) => self.say(Level::Success, format!("Replaced {n} in {}", target.shown())),
            Err(err) => self.warn(err),
        }
        self.search_refresh(cx);
    }

    /// Replaces every match in every file that has one. A file that would not parse
    /// is skipped and named in the message.
    pub(super) fn search_replace_all(&mut self, cx: &mut Context<Self>) {
        let query = self.search_query(cx);
        let targets: Vec<Target> = self.search.files.iter().map(|f| f.target.clone()).collect();
        let mut replaced = 0;
        let mut files = 0;
        let mut skipped = Vec::new();
        for target in &targets {
            match self.replace_in(target, &query, None, cx) {
                Ok(0) => {}
                Ok(n) => {
                    replaced += n;
                    files += 1;
                }
                Err(err) => skipped.push(err),
            }
        }
        if skipped.is_empty() {
            self.say(Level::Success, format!("Replaced {replaced} in {files} files"));
        } else {
            self.warn(format!(
                "Replaced {replaced} in {files} files. Skipped: {}",
                skipped.join("; ")
            ));
        }
        self.search_refresh(cx);
    }

    /// Opens a result: the file in its source view, with the match at `index` selected.
    pub(super) fn search_open(&mut self, target: &Target, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Target::Chapter(href) => self.open_chapter(href, View::Raw, window, cx),
            Target::Asset(href) => self.open_file(&format!("OEBPS/{href}"), window, cx),
            Target::Package(path) if path.as_str() == OPF => self.open_metadata(MetaView::Source, window, cx),
            Target::Package(path) => self.open_file(path, window, cx),
        }
        let Some(raw) = self.source_editor(target) else {
            return;
        };
        let query = self.search_query(cx);
        let Ok(Some(re)) = matching::compile(&query) else {
            return;
        };
        let text = raw.read(cx).text().to_string();
        if let Some(hit) = matching::find_all(&re, &text, index + 1).0.into_iter().nth(index) {
            raw.update(cx, |r, cx| r.select_range(hit.start..hit.end, cx));
        }
    }

    /// Turns a switch on or off. Switches that change what matches re-run the search.
    pub(super) fn search_toggle(&mut self, opt: Opt, cx: &mut Context<Self>) {
        let flag = match opt {
            Opt::Case => &mut self.search.case,
            Opt::Word => &mut self.search.word,
            Opt::Regex => &mut self.search.regex,
            Opt::Preserve => &mut self.search.preserve,
        };
        *flag = !*flag;
        if opt == Opt::Preserve {
            cx.notify();
        } else {
            self.search_refresh(cx);
        }
    }

    /// Shows or hides one file's matches in the list.
    pub(super) fn search_toggle_file(&mut self, shown: &str, cx: &mut Context<Self>) {
        if !self.search.collapsed.remove(shown) {
            self.search.collapsed.insert(shown.to_string());
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_assets_are_not_searched() {
        assert_eq!(text_of(b"body { color: red; }").as_deref(), Some("body { color: red; }"));
        assert!(text_of(&[0x89, b'P', b'N', b'G', 0xff]).is_none());
        assert!(text_of(b"abc\0def").is_none());
    }

    #[test]
    fn package_files_are_shown_without_the_oebps_folder() {
        assert_eq!(Target::Package("OEBPS/nav.xhtml".into()).shown(), "nav.xhtml");
        assert_eq!(Target::Chapter("text/c1.xhtml".into()).shown(), "text/c1.xhtml");
    }
}
