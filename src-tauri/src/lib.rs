mod clipboard;
mod chrome;
mod epub;
mod export_txt;
mod external;
mod identifiers;
mod import;
mod open_doc;
mod lookup;
mod mobi;
mod people;
mod media;
mod range;
mod reader_script;
mod recent;
mod scripts;
mod settings;
mod smil;
mod stash;
mod subjects;
mod unpack;

use unpack::UnpackCache;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use recent::RecentStore;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, State, Wry};

/// The EPUB currently open. Editor text lives in the frontend; Rust only needs the path.
#[derive(Default)]
pub struct BookState(Mutex<Option<PathBuf>>);

/// The standalone audio file the user opened, and its cover art. Only this file is
/// served through the `media://` protocol.
#[derive(Default)]
pub struct MediaSlot {
    pub path: Option<PathBuf>,
    pub cover: Option<media::Cover>,
}

#[derive(Default)]
pub struct MediaState(Mutex<MediaSlot>);

/// Holds the last decompressed compressed-audio entry, so ranged reads don't re-inflate it.
#[derive(Default)]
pub struct EntryCache(Mutex<Option<epub::CachedEntry>>);

/// The book as it is being edited, as the viewers see it. `text` is unsaved text keyed by
/// current name. `layout`, once the structure has changed, says where each file's bytes come
/// from (the same layout the save writes). Set by the frontend before a viewer reads, and
/// cleared when a book is opened or saved.
#[derive(Default)]
pub struct WorkingBook {
    text: HashMap<String, String>,
    layout: Option<HashMap<String, epub::Source>>,
}

#[derive(Default)]
pub struct Overlay(Mutex<WorkingBook>);

/// Where the bytes of a file in the working book come from.
#[derive(Debug, PartialEq)]
enum Found {
    Text(String),
    /// An entry of the saved book, under its saved name.
    Archive(String),
    /// A file on disk the user added and has not saved yet.
    Disk(PathBuf),
    Missing,
}

/// Looks a file up by its current name. Unsaved text wins; otherwise the layout (when there is
/// one) says where the bytes are. Without a layout the name is the saved entry name.
fn locate(working: &WorkingBook, name: &str) -> Found {
    if let Some(text) = working.text.get(name) {
        return Found::Text(text.clone());
    }
    match &working.layout {
        None => Found::Archive(name.to_string()),
        Some(layout) => match layout.get(name) {
            Some(epub::Source::Archive { name }) => Found::Archive(name.clone()),
            Some(epub::Source::Disk { path }) => Found::Disk(PathBuf::from(path)),
            Some(epub::Source::Text) | None => Found::Missing,
        },
    }
}

fn locate_in(app: &AppHandle, name: &str) -> Found {
    let overlay = app.state::<Overlay>();
    let found = match overlay.0.lock() {
        Ok(working) => locate(&working, name),
        Err(_) => Found::Missing,
    };
    found
}

/// Bytes of a file in the working book, by current name.
fn read_working(app: &AppHandle, name: &str) -> Result<Vec<u8>, String> {
    match locate_in(app, name) {
        Found::Text(text) => Ok(text.into_bytes()),
        Found::Archive(entry) => epub::read_bytes(&current_path(&app.state::<BookState>())?, &entry),
        Found::Disk(path) => std::fs::read(&path).map_err(|e| e.to_string()),
        Found::Missing => Err(format!("{name} is not in the book")),
    }
}

fn set_path(state: &BookState, path: PathBuf) -> Result<(), String> {
    *state.0.lock().map_err(|e| e.to_string())? = Some(path);
    Ok(())
}

pub(crate) fn current_path(state: &BookState) -> Result<PathBuf, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "No EPUB is open".to_string())
}

/// Runs file I/O on a blocking thread so the UI never waits on zip work.
pub(crate) async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// Records a book as recently used and rebuilds the menu so the list stays current.
/// Also clears the working book, since the book on disk is now the source of truth.
fn remember(app: &AppHandle, path: &Path) -> Result<(), String> {
    app.state::<RecentStore>().add(path);
    let overlay = app.state::<Overlay>();
    *overlay.0.lock().map_err(|e| e.to_string())? = WorkingBook::default();
    refresh_menu(app)
}

fn error_response() -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(404)
        .header("Content-Type", "text/plain")
        .body(b"not found".to_vec())
        .expect("static response is valid")
}

/// Serves one resource of the open book to the reader: unsaved overlay text first,
/// then the archive.
/// Serves the opened standalone audio file (`/audio`) in byte ranges, or its cover (`/cover`).
fn serve_media(
    app: &AppHandle,
    uri_path: &str,
    range_header: Option<&str>,
) -> tauri::http::Response<Vec<u8>> {
    let slot = app.state::<MediaState>();
    let guard = match slot.0.lock() {
        Ok(g) => g,
        Err(_) => return error_response(),
    };
    // The cover is served whether the audio is a standalone file or inside an EPUB.
    if uri_path.trim_end_matches('/') == "/cover" {
        let Some(cover) = guard.cover.as_ref() else {
            return error_response();
        };
        return tauri::http::Response::builder()
            .status(200)
            .header("Content-Type", cover.mime)
            .header("Cache-Control", "no-store")
            .body(cover.bytes.clone())
            .unwrap_or_else(|_| error_response());
    }
    let Some(path) = guard.path.clone() else {
        return error_response();
    };
    drop(guard);

    let Ok(total) = std::fs::metadata(&path).map(|m| m.len()) else {
        return error_response();
    };
    let mime = path
        .file_name()
        .map(|n| epub::mime_for(&n.to_string_lossy()))
        .unwrap_or("application/octet-stream");
    range::respond(
        range::plan(range_header, total),
        total,
        mime,
        |start, len| media::read_file_range(&path, start, len),
    )
    .unwrap_or_else(|_| error_response())
}

/// Audio is served in byte ranges (for seeking). Unsaved text never applies to audio.
fn serve_audio(app: &AppHandle, name: &str, range_header: Option<&str>) -> tauri::http::Response<Vec<u8>> {
    let Ok(book) = current_path(&app.state::<BookState>()) else {
        return error_response();
    };
    // Large compressed entries (videos) are served from their unpacked copy, which allows seeking.
    if let Ok(Some(_)) = unpack::needs_unpack(&book, name) {
        let Ok(path) = app.state::<UnpackCache>().ensure(&book, name, |_, _| {}) else {
            return error_response();
        };
        let Ok(total) = std::fs::metadata(&path).map(|m| m.len()) else {
            return error_response();
        };
        return range::respond(
            range::plan(range_header, total),
            total,
            epub::mime_for(name),
            |start, len| media::read_file_range(&path, start, len),
        )
        .unwrap_or_else(|_| error_response());
    }
    let Ok(total) = epub::entry_size(&book, name) else {
        return error_response();
    };
    let cache = app.state::<EntryCache>();
    range::respond(
        range::plan(range_header, total),
        total,
        epub::mime_for(name),
        |start, len| epub::read_range(&book, name, start, len, &cache.0),
    )
    .unwrap_or_else(|_| error_response())
}

/// Serves a file on disk in byte ranges (audio or video the user added and has not saved).
fn serve_file(path: &Path, mime: &str, range_header: Option<&str>) -> tauri::http::Response<Vec<u8>> {
    let Ok(total) = std::fs::metadata(path).map(|m| m.len()) else {
        return error_response();
    };
    range::respond(range::plan(range_header, total), total, mime, |start, len| {
        media::read_file_range(path, start, len)
    })
    .unwrap_or_else(|_| error_response())
}

/// Serves one resource of the working book to the reader: unsaved text, the saved archive,
/// or a file the user added. A name that is not in the book (for example a deleted file) is a 404.
fn serve_epub(
    app: &AppHandle,
    uri_path: &str,
    range_header: Option<&str>,
    appearance: Option<String>,
) -> tauri::http::Response<Vec<u8>> {
    let name = epub::percent_decode(uri_path)
        .trim_start_matches('/')
        .to_string();

    let mime = epub::mime_for(&name);
    let found = locate_in(app, &name);
    if mime.starts_with("audio/") || mime.starts_with("video/") {
        return match found {
            Found::Archive(entry) => serve_audio(app, &entry, range_header),
            Found::Disk(path) => serve_file(&path, mime, range_header),
            Found::Text(_) | Found::Missing => error_response(),
        };
    }

    let read = match found {
        Found::Text(text) => Ok(text.into_bytes()),
        Found::Archive(entry) => {
            current_path(&app.state::<BookState>()).and_then(|book| epub::read_bytes(&book, &entry))
        }
        Found::Disk(path) => std::fs::read(&path).map_err(|e| e.to_string()),
        Found::Missing => Err(format!("{name} is not in the book")),
    };

    let Ok(mut bytes) = read else {
        return error_response();
    };

    let mime = epub::mime_for(&name);
    let mut csp = None;
    if mime == "application/xhtml+xml" {
        // Tell the reader which chapter is now showing, so the spine highlight follows
        // link clicks. Only chapters emit; styles, images and fonts do not.
        let _ = app.emit("reader-page", name.clone());
        // Every chapter gets the reader's page script, which applies the appearance and highlights
        // read-aloud sentences. The nonce is fresh per response, so the book's own scripts (which
        // have no nonce) still cannot run.
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let text = reader_script::inject(&text, &nonce);
        let text = match appearance.as_deref() {
            Some(css) => reader_script::inject_style(&text, css),
            None => text,
        };
        bytes = text.into_bytes();
        csp = Some(reader_script::page_csp(&nonce));
    }
    let mut builder = tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*");
    if let Some(policy) = csp {
        builder = builder.header("Content-Security-Policy", policy);
    }
    builder.body(bytes).unwrap_or_else(|_| error_response())
}

/// The SMIL pars (sentence to audio range) of a read-aloud chapter.
#[tauri::command]
async fn read_overlay(smil: String, app: AppHandle) -> Result<Vec<smil::Par>, String> {
    let book = current_path(&app.state::<BookState>())?;
    blocking(move || {
        let xml = epub::read_bytes(&book, &smil).and_then(|b| {
            String::from_utf8(b).map_err(|_| format!("{smil} is not valid UTF-8"))
        })?;
        Ok(smil::parse_overlay(&xml, &smil))
    })
    .await
}

/// Reads the tags, chapters and cover of audio inside the open EPUB, so the player can
/// show them. The audio itself is played through the epub:// protocol.
#[tauri::command]
async fn open_entry_audio(name: String, app: AppHandle) -> Result<media::AudioInfo, String> {
    let book = current_path(&app.state::<BookState>())?;
    // Audio is read from the saved book, so a file added and not saved yet cannot be opened here.
    let name = match locate_in(&app, &name) {
        Found::Archive(entry) => entry,
        _ => return Err(format!("{name} has not been saved yet")),
    };
    let handle = app.clone();
    let (info, cover) = blocking(move || {
        let unpacked = match unpack::needs_unpack(&book, &name)? {
            Some(_) => Some(handle.state::<UnpackCache>().ensure(&book, &name, |_, _| {})?),
            None => None,
        };
        let cache = handle.state::<EntryCache>();
        media::read_entry_info(&book, &name, &cache.0, unpacked.as_deref())
    })
    .await?;
    let slot = app.state::<MediaState>();
    let mut guard = slot.0.lock().map_err(|e| e.to_string())?;
    guard.path = None;
    guard.cover = cover;
    Ok(info)
}

/// Unpacks a large compressed entry (a video) before it plays, reporting progress as
/// `unpack-progress` events. Returns false when no unpacking is needed.
#[tauri::command]
async fn prepare_entry(name: String, app: AppHandle) -> Result<bool, String> {
    let book = current_path(&app.state::<BookState>())?;
    let handle = app.clone();
    blocking(move || {
        if unpack::needs_unpack(&book, &name)?.is_none() {
            return Ok(false);
        }
        let events = handle.clone();
        let label = name.clone();
        handle
            .state::<UnpackCache>()
            .ensure(&book, &name, move |done, total| {
                let _ = events.emit(
                    "unpack-progress",
                    serde_json::json!({ "name": label, "done": done, "total": total }),
                );
            })?;
        Ok(true)
    })
    .await
}

fn recent_label(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => format!("{name}  —  {}", dir.display()),
        _ => name,
    }
}

fn build_menu(app: &AppHandle, recent: &[PathBuf]) -> tauri::Result<Menu<Wry>> {
    let new = MenuItem::with_id(app, "new", "New EPUB…", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "open", "Open…", true, None::<&str>)?;
    let save = MenuItem::with_id(app, "save", "Save", true, None::<&str>)?;
    let save_as = MenuItem::with_id(app, "save_as", "Save As…", true, None::<&str>)?;

    // Recent items are ids of the form "recent:<path>"; see the menu event handler below.
    let recent_items: Vec<MenuItem<Wry>> = if recent.is_empty() {
        vec![MenuItem::with_id(
            app,
            "recent_none",
            "No Recent Files",
            false,
            None::<&str>,
        )?]
    } else {
        recent
            .iter()
            .map(|p| {
                MenuItem::with_id(
                    app,
                    format!("recent:{}", p.display()),
                    recent_label(p),
                    true,
                    None::<&str>,
                )
            })
            .collect::<tauri::Result<_>>()?
    };
    let clear = MenuItem::with_id(app, "recent_clear", "Clear Recent", !recent.is_empty(), None::<&str>)?;
    let sep_recent = PredefinedMenuItem::separator(app)?;

    let mut recent_refs: Vec<&dyn IsMenuItem<Wry>> = recent_items
        .iter()
        .map(|i| i as &dyn IsMenuItem<Wry>)
        .collect();
    recent_refs.push(&sep_recent);
    recent_refs.push(&clear);
    let open_recent = Submenu::with_items(app, "Open Recent", true, &recent_refs)?;

    let sep_open = PredefinedMenuItem::separator(app)?;
    let sep_save = PredefinedMenuItem::separator(app)?;
    let export_mobi_item = MenuItem::with_id(app, "export_mobi", "As MOBI…", true, None::<&str>)?;
    let export_text_item = MenuItem::with_id(app, "export_txt", "As Text…", true, None::<&str>)?;
    let export_menu = Submenu::with_items(app, "Export", true, &[&export_mobi_item, &export_text_item])?;
    let format_current = MenuItem::with_id(app, "format", "Format Current", true, None::<&str>)?;
    let format_all = MenuItem::with_id(app, "format_all", "Format All", true, None::<&str>)?;
    let format_menu = Submenu::with_items(app, "Format", true, &[&format_current, &format_all])?;
    let tools_menu = Submenu::with_items(app, "Tools", true, &[&format_menu])?;
    let sep_quit = PredefinedMenuItem::separator(app)?;
    let quit = PredefinedMenuItem::quit(app, None)?;

    let file_menu = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &new,
            &open,
            &open_recent,
            &sep_open,
            &save,
            &save_as,
            &export_menu,
            &sep_save,
            &sep_quit,
            &quit,
        ],
    )?;

    Menu::with_items(app, &[&file_menu, &tools_menu])
}

fn refresh_menu(app: &AppHandle) -> Result<(), String> {
    let recent = app.state::<RecentStore>().existing();
    let menu = build_menu(app, &recent).map_err(|e| e.to_string())?;
    app.set_menu(menu).map_err(|e| e.to_string())?;
    Ok(())
}

/// An EPUB path passed on the command line (file association or `spinewriter book.epub`).
#[tauri::command]
fn initial_path() -> Option<String> {
    std::env::args()
        .nth(1)
        .filter(|p| Path::new(p).is_file())
}

#[tauri::command]
async fn open_epub(
    path: String,
    app: AppHandle,
    state: State<'_, BookState>,
) -> Result<epub::BookInfo, String> {
    let p = PathBuf::from(&path);
    let info = blocking({
        let p = p.clone();
        move || epub::open(&p)
    })
    .await?;
    set_path(&state, p.clone())?;
    remember(&app, &p)?;
    Ok(info)
}

/// Opens a standalone audio file for the player. Does not touch the open book.
#[tauri::command]
async fn open_audio(
    path: String,
    app: AppHandle,
    state: State<'_, MediaState>,
) -> Result<media::AudioInfo, String> {
    let p = PathBuf::from(&path);
    let (info, cover) = blocking({
        let p = p.clone();
        move || media::read_info(&p)
    })
    .await?;
    {
        let mut slot = state.0.lock().map_err(|e| e.to_string())?;
        slot.path = Some(p.clone());
        slot.cover = cover;
    }
    app.state::<RecentStore>().add(&p);
    refresh_menu(&app)?;
    Ok(info)
}

/// Creates a new book at `dest` (title taken from the file name) and opens it. `language` and
/// `rights` are the new-book defaults from the settings.
#[tauri::command]
async fn create_epub(
    dest: String,
    language: String,
    rights: String,
    app: AppHandle,
    state: State<'_, BookState>,
) -> Result<epub::BookInfo, String> {
    let p = PathBuf::from(&dest);
    let title = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".to_string());
    let info = blocking({
        let p = p.clone();
        move || {
            epub::create(&p, &title, &language, &rights)?;
            epub::open(&p)
        }
    })
    .await?;
    set_path(&state, p.clone())?;
    remember(&app, &p)?;
    Ok(info)
}

#[tauri::command]
async fn read_text(name: String, state: State<'_, BookState>) -> Result<String, String> {
    let book = current_path(&state)?;
    blocking(move || epub::read_text(&book, &name)).await
}

/// Returns raw bytes (not JSON), so large images are not serialized as number arrays.
#[tauri::command]
async fn read_bytes(name: String, app: AppHandle) -> Result<tauri::ipc::Response, String> {
    let bytes = blocking(move || read_working(&app, &name)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Writes the open book as one plain text file. `opf` is the package file's current name. The
/// caller syncs the working book first, so unsaved edits are included. Resolves with the size in bytes.
#[tauri::command]
async fn export_txt(opf: String, dest: String, app: AppHandle) -> Result<usize, String> {
    blocking(move || {
        let read = |name: &str| -> Result<String, String> {
            read_working(&app, name).and_then(|bytes| String::from_utf8(bytes).map_err(|e| e.to_string()))
        };
        let text = export_txt::export_text(&opf, &read)?;
        std::fs::write(&dest, text.as_bytes()).map_err(|e| e.to_string())?;
        Ok(text.len())
    })
    .await
}

/// Writes the open book as a MOBI file, with the same working-copy rule as the text export. Resolves
/// with what was written and what had to be left out.
#[tauri::command]
async fn export_mobi(opf: String, dest: String, app: AppHandle) -> Result<mobi::Summary, String> {
    blocking(move || {
        let read_text = |name: &str| -> Result<String, String> {
            read_working(&app, name).and_then(|bytes| String::from_utf8(bytes).map_err(|e| e.to_string()))
        };
        let read_bytes = |name: &str| read_working(&app, name);
        mobi::export(&opf, &read_text, &read_bytes, Path::new(&dest))
    })
    .await
}

/// What opening a document made: the book that is now open, and what the conversion held or left out.
#[derive(serde::Serialize)]
struct OpenedDocument {
    book: epub::BookInfo,
    summary: import::build::Summary,
}

/// Converts a Word, OpenDocument, RTF or Kindle file to a new EPUB in the cache folder and opens that
/// copy. The original file is not changed, and the copy is not added to Open Recent: the user saves it
/// somewhere of their choosing.
#[tauri::command]
async fn open_document(path: String, app: AppHandle, state: State<'_, BookState>) -> Result<OpenedDocument, String> {
    let src = PathBuf::from(&path);
    let stem = src.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or("Book").to_string();
    let folder = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("converted").join(uuid::Uuid::new_v4().to_string());
    let dest = folder.join(format!("{stem}.epub"));
    let summary = blocking({
        let dest = dest.clone();
        move || {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            open_doc::convert(&src, &dest)
        }
    })
    .await?;
    let book = blocking({
        let dest = dest.clone();
        move || epub::open(&dest)
    })
    .await?;
    set_path(&state, dest)?;
    Ok(OpenedDocument { book, summary })
}

/// The save running in the background, if any: its id and cancel flag.
#[derive(Default)]
pub struct SaveJob {
    slot: Mutex<Option<(u64, Arc<AtomicBool>)>>,
    next_id: AtomicU64,
}

impl SaveJob {
    /// Frees the slot once the job with `id` has ended, so another save can start.
    fn finish(&self, id: u64) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().map(|(current, _)| *current) == Some(id) {
            *slot = None;
        }
    }
}

/// Starts saving edited text entries to `dest` (or in place when `dest` is None) on a
/// dedicated thread. Returns at once with the job id. Progress arrives as `save-progress`
/// events and the outcome as `save-finished`, so the window keeps responding meanwhile.
#[tauri::command]
fn start_save(
    dest: Option<String>,
    changes: HashMap<String, String>,
    layout: Option<Vec<epub::LayoutEntry>>,
    app: AppHandle,
    state: State<'_, BookState>,
    jobs: State<'_, SaveJob>,
) -> Result<u64, String> {
    let src = current_path(&state)?;
    let dest = dest.map(PathBuf::from).unwrap_or_else(|| src.clone());
    let id = jobs.next_id.fetch_add(1, Ordering::Relaxed) + 1;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = jobs.slot.lock().map_err(|e| e.to_string())?;
        if slot.is_some() {
            return Err("A save is already in progress".to_string());
        }
        *slot = Some((id, cancel.clone()));
    }
    let worker = app.clone();
    let spawned = std::thread::Builder::new()
        .name("save".into())
        .spawn(move || run_save(worker, id, src, dest, changes, layout, cancel));
    if let Err(e) = spawned {
        jobs.finish(id);
        return Err(e.to_string());
    }
    Ok(id)
}

/// Asks the running save to stop. The original file is left untouched.
#[tauri::command]
fn cancel_save(jobs: State<'_, SaveJob>) {
    let running = jobs.slot.lock().ok().and_then(|slot| slot.clone());
    if let Some((_, cancel)) = running {
        cancel.store(true, Ordering::Relaxed);
    }
}

/// Body of the save thread: writes the book, reopens it, and reports the outcome.
fn run_save(
    app: AppHandle,
    id: u64,
    src: PathBuf,
    dest: PathBuf,
    changes: HashMap<String, String>,
    layout: Option<Vec<epub::LayoutEntry>>,
    cancel: Arc<AtomicBool>,
) {
    // Works out what changes before the save overwrites `src` (Save in place). If that fails,
    // the save itself fails the same way below, so falling back to the text changes is enough.
    let changed: HashSet<String> = epub::changed_entries(&src, &changes, layout.as_deref())
        .unwrap_or_else(|_| changes.keys().cloned().collect());
    let progress_app = app.clone();
    let result = epub::save_with_progress(&src, &dest, &changes, layout.as_deref(), &cancel, &mut |done, total| {
        let _ = progress_app.emit(
            "save-progress",
            serde_json::json!({ "id": id, "done": done, "total": total }),
        );
    });

    let payload = match result {
        Ok(()) => match epub::open(&dest) {
            Ok(book) => {
                let _ = set_path(&app.state::<BookState>(), dest.clone());
                // A video that was not edited stays unpacked and playable across the save.
                app.state::<UnpackCache>().rebind(&src, &dest, &changed);
                let _ = remember(&app, &dest);
                serde_json::json!({ "id": id, "status": "ok", "book": book })
            }
            Err(message) => serde_json::json!({ "id": id, "status": "error", "message": message }),
        },
        Err(epub::SaveError::Cancelled) => serde_json::json!({ "id": id, "status": "cancelled" }),
        Err(epub::SaveError::Failed(message)) => {
            serde_json::json!({ "id": id, "status": "error", "message": message })
        }
    };

    // Free the slot before announcing the end, so the next save can start right away.
    app.state::<SaveJob>().finish(id);
    let _ = app.emit("save-finished", payload);
}

/// Sets the unsaved text the reader should show, keyed by entry name.
#[tauri::command]
fn set_overlay(
    changes: HashMap<String, String>,
    layout: Option<Vec<epub::LayoutEntry>>,
    overlay: State<'_, Overlay>,
) -> Result<(), String> {
    let layout: Option<HashMap<String, epub::Source>> =
        layout.map(|entries| entries.into_iter().map(|e| (e.name, e.from)).collect());
    *overlay.0.lock().map_err(|e| e.to_string())? = WorkingBook { text: changes, layout };
    Ok(())
}

/// Parses the Dublin Core metadata from OPF text.
#[tauri::command]
fn parse_metadata(opf: String) -> Result<epub::Metadata, String> {
    epub::parse_metadata(&opf)
}

/// Returns the OPF text with the metadata replaced by `metadata`.
#[tauri::command]
fn apply_metadata(opf: String, metadata: epub::Metadata) -> Result<String, String> {
    epub::apply_metadata(&opf, &metadata)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(BookState::default())
        .manage(Overlay::default())
        .manage(external::ExternalFiles::default())
        .manage(chrome::ChromeState::default())
        .manage(EntryCache::default())
        .manage(MediaState::default())
        .manage(SaveJob::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("media", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            let range = request
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            tauri::async_runtime::spawn(async move {
                let response = tauri::async_runtime::spawn_blocking(move || {
                    serve_media(&app, &path, range.as_deref())
                })
                .await
                .unwrap_or_else(|_| error_response());
                responder.respond(response);
            });
        })
        .register_asynchronous_uri_scheme_protocol("epub", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            let range = request
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            // The reader's appearance CSS, when the page address carries it (`ra=`, percent-encoded).
            let appearance = request
                .uri()
                .query()
                .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("ra=")))
                .map(epub::percent_decode);
            tauri::async_runtime::spawn(async move {
                let response = tauri::async_runtime::spawn_blocking(move || {
                    serve_epub(&app, &path, range.as_deref(), appearance)
                })
                .await
                .unwrap_or_else(|_| error_response());
                responder.respond(response);
            });
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(RecentStore::load(data_dir.join("recent.json")));
            app.manage(settings::SettingsFile(data_dir.join("settings.json")));
            app.manage(scripts::ScriptsFolder::load(
                data_dir.join("scripts.json"),
                data_dir.join("scripts"),
            ));

            // Unpacked videos live in the cache folder and are removed at startup and exit.
            let unpack_cache = unpack::UnpackCache::new(
                app.path().app_cache_dir()?.join("media-cache"),
            );
            unpack_cache.clear();
            app.manage(unpack_cache);

            // Books converted from other formats are kept in the cache until the next start, when nothing is open.
            let _ = std::fs::remove_dir_all(app.path().app_cache_dir()?.join("converted"));

            let recent = app.state::<RecentStore>().existing();
            let menu = build_menu(app.handle(), &recent)?;
            app.set_menu(menu)?;

            // Recent-list and clear actions are handled here; everything else goes to the frontend.
            app.on_menu_event(|app, event| {
                let id = event.id().as_ref();
                if id == "recent_clear" {
                    app.state::<RecentStore>().clear();
                    let _ = refresh_menu(app);
                } else {
                    let _ = app.emit("menu", id.to_string());
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            initial_path,
            open_epub,
            create_epub,
            read_text,
            read_bytes,
            start_save,
            cancel_save,
            set_overlay,
            parse_metadata,
            apply_metadata,
            open_audio,
            open_entry_audio,
            read_overlay,
            prepare_entry,
            scripts::scripts_dir,
            scripts::set_scripts_dir,
            scripts::list_scripts,
            scripts::read_script,
            scripts::write_script,
            scripts::new_package,
            scripts::delete_script,
            scripts::new_script,
            scripts::export_file,
            settings::read_settings,
            settings::write_settings,
            settings::settings_path,
            external::open_external,
            external::write_external,
            chrome::chrome_launch,
            chrome::chrome_connect,
            chrome::chrome_new_page,
            chrome::chrome_send,
            chrome::chrome_close_page,
            chrome::chrome_close,
            chrome::chrome_open,
            stash::stash_script_file,
            stash::stash_cover,
            export_txt,
            export_mobi,
            open_document,
            clipboard::clipboard_files,
            lookup::search_books,
            lookup::lookup_details,
            lookup::fetch_cover
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<UnpackCache>().clear();
                chrome::shutdown(&app.state::<chrome::ChromeState>());
                stash::clear(app);
            }
        });
}

#[cfg(test)]
mod working_book_tests {
    use super::*;

    fn working(text: &[(&str, &str)], layout: Option<&[(&str, epub::Source)]>) -> WorkingBook {
        WorkingBook {
            text: text.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            layout: layout.map(|l| l.iter().map(|(n, s)| (n.to_string(), s.clone())).collect()),
        }
    }

    #[test]
    fn without_a_layout_names_are_saved_entries_and_unsaved_text_wins() {
        let w = working(&[("OEBPS/ch1.xhtml", "edited")], None);
        assert_eq!(locate(&w, "OEBPS/ch1.xhtml"), Found::Text("edited".into()));
        assert_eq!(locate(&w, "OEBPS/ch2.xhtml"), Found::Archive("OEBPS/ch2.xhtml".into()));
    }

    #[test]
    fn a_renamed_file_resolves_to_its_saved_entry() {
        let layout = [("OEBPS/images/new.png", epub::Source::Archive { name: "OEBPS/cover.png".into() })];
        let w = working(&[], Some(&layout));
        assert_eq!(locate(&w, "OEBPS/images/new.png"), Found::Archive("OEBPS/cover.png".into()));
    }

    #[test]
    fn a_file_added_from_disk_is_read_from_disk() {
        let layout = [("OEBPS/images/cover.jpg", epub::Source::Disk { path: "C:/pics/cover.jpg".into() })];
        let w = working(&[], Some(&layout));
        assert_eq!(locate(&w, "OEBPS/images/cover.jpg"), Found::Disk(PathBuf::from("C:/pics/cover.jpg")));
    }

    #[test]
    fn a_deleted_file_is_missing_even_though_the_archive_has_it() {
        let layout = [("OEBPS/ch1.xhtml", epub::Source::Text)];
        let w = working(&[], Some(&layout));
        assert_eq!(locate(&w, "OEBPS/old.xhtml"), Found::Missing);
    }

    #[test]
    fn text_listed_in_the_layout_but_not_sent_is_missing() {
        let layout = [("OEBPS/ch1.xhtml", epub::Source::Text)];
        let w = working(&[], Some(&layout));
        assert_eq!(locate(&w, "OEBPS/ch1.xhtml"), Found::Missing);
    }
}
