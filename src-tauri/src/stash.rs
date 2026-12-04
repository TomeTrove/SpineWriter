//! Image files a script makes (for example a comic's pages, or a cover). The worker sends each file's
//! bytes here as soon as it has them, so a long run does not hold every image in memory. The files
//! are kept in the app's cache folder until the run's changes are applied; on save they are copied
//! into the book.

use std::fs;
use std::path::PathBuf;

use tauri::{AppHandle, Manager};

/// Larger images are refused, so one file cannot exhaust the cache.
const MAX_BYTES: usize = 30 * 1024 * 1024;

/// The kinds of file a script may stash: images only, for now.
const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "svg"];

/// The folder holding stashed files.
fn stash_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_cache_dir().map_err(|e| e.to_string())?.join("script-files"))
}

/// Checks a file name that a script gave: a plain name with an allowed image extension. Returns
/// the extension in lower case.
pub fn check_file_name(name: &str) -> Result<String, String> {
    let plain = !name.is_empty()
        && name.len() <= 200
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c))
        && !name.starts_with('.');
    if !plain {
        return Err(format!("Invalid file name: {name:?}"));
    }
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("{name:?} is not an image file ({}).", EXTENSIONS.join(", ")));
    }
    Ok(ext)
}

/// Stores the raw bytes of one file and returns the path it was written to. The name comes in the
/// `x-file-name` header; the bytes are the raw request body.
#[tauri::command]
pub fn stash_script_file(request: tauri::ipc::Request<'_>, app: AppHandle) -> Result<String, String> {
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .ok_or("The file name is missing.")?
        .to_string();
    let ext = check_file_name(&name)?;
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => bytes,
        _ => return Err("The file's bytes were not sent as raw data.".into()),
    };
    if bytes.len() > MAX_BYTES {
        return Err(format!("{name} is larger than 30 MB."));
    }
    let dir = stash_dir(&app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.{}", uuid::Uuid::new_v4().simple(), ext));
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// Stores a cover image found online under the file name it is given (so it can become the book's
/// `images/cover-online.jpg`). Each one gets a folder of its own in the cache, cleared with the rest.
#[tauri::command]
pub fn stash_cover(request: tauri::ipc::Request<'_>, app: AppHandle) -> Result<String, String> {
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .ok_or("The file name is missing.")?
        .to_string();
    check_file_name(&name)?;
    let bytes = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => bytes,
        _ => return Err("The file's bytes were not sent as raw data.".into()),
    };
    if bytes.len() > MAX_BYTES {
        return Err(format!("{name} is larger than 30 MB."));
    }
    let dir = stash_dir(&app)?.join(uuid::Uuid::new_v4().simple().to_string());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&name);
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// Removes every stashed file. Called at startup and on exit, so nothing is left behind.
pub fn clear(app: &AppHandle) {
    if let Ok(dir) = stash_dir(app) {
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_image_names_are_accepted() {
        assert_eq!(check_file_name("page-01.JPG").unwrap(), "jpg");
        assert_eq!(check_file_name("cover.png").unwrap(), "png");
        assert!(check_file_name("notes.txt").is_err());
        assert!(check_file_name("../x.png").is_err());
        assert!(check_file_name("a/b.png").is_err());
        assert!(check_file_name(".hidden.png").is_err());
        assert!(check_file_name("").is_err());
    }
}
