mod epub;
mod recent;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use recent::RecentStore;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, State, Wry};

/// The EPUB currently open. Editor text lives in the frontend; Rust only needs the path.
#[derive(Default)]
pub struct BookState(Mutex<Option<PathBuf>>);

fn set_path(state: &BookState, path: PathBuf) -> Result<(), String> {
    *state.0.lock().map_err(|e| e.to_string())? = Some(path);
    Ok(())
}

fn current_path(state: &BookState) -> Result<PathBuf, String> {
    state
        .0
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| "No EPUB is open".to_string())
}

/// Runs file I/O on a blocking thread so the UI never waits on zip work.
async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// Records a book as recently used and rebuilds the menu so the list stays current.
fn remember(app: &AppHandle, path: &Path) -> Result<(), String> {
    app.state::<RecentStore>().add(path);
    refresh_menu(app)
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
    let new = MenuItem::with_id(app, "new", "New EPUB…", true, Some("CmdOrCtrl+N"))?;
    let open = MenuItem::with_id(app, "open", "Open…", true, Some("CmdOrCtrl+O"))?;
    let save = MenuItem::with_id(app, "save", "Save", true, Some("CmdOrCtrl+S"))?;
    let save_as = MenuItem::with_id(app, "save_as", "Save As…", true, Some("CmdOrCtrl+Shift+S"))?;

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
            &sep_save,
            &quit,
        ],
    )?;

    Menu::with_items(app, &[&file_menu])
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

/// Creates a new book at `dest` (title taken from the file name) and opens it.
#[tauri::command]
async fn create_epub(
    dest: String,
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
            epub::create(&p, &title)?;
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
async fn read_bytes(
    name: String,
    state: State<'_, BookState>,
) -> Result<tauri::ipc::Response, String> {
    let book = current_path(&state)?;
    let bytes = blocking(move || epub::read_bytes(&book, &name)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Saves edited text entries to `dest` (or in place when `dest` is None), then reopens the result.
#[tauri::command]
async fn save_epub(
    dest: Option<String>,
    changes: HashMap<String, String>,
    app: AppHandle,
    state: State<'_, BookState>,
) -> Result<epub::BookInfo, String> {
    let src = current_path(&state)?;
    let dest = dest.map(PathBuf::from).unwrap_or_else(|| src.clone());
    let info = blocking({
        let dest = dest.clone();
        move || {
            epub::save(&src, &dest, &changes)?;
            epub::open(&dest)
        }
    })
    .await?;
    set_path(&state, dest.clone())?;
    remember(&app, &dest)?;
    Ok(info)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(BookState::default())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(RecentStore::load(data_dir.join("recent.json")));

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
            save_epub
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
