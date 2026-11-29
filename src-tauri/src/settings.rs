//! The formatter settings, kept as `settings.json` in the app data folder so they can be
//! backed up, shared, or edited by hand. The frontend keeps the last good copy if a file is bad.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tauri::State;

/// Where `settings.json` lives.
pub struct SettingsFile(pub PathBuf);

/// The file's text, or "{}" when it does not exist yet.
fn read(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok("{}".to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Checks that `json` parses, then writes it pretty-printed. A temporary file is renamed over
/// the real one, so a failed write never leaves a half-written settings file.
fn write(path: &Path, json: &str) -> Result<(), String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Not valid JSON: {e}"))?;
    let mut text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    text.push('\n');
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

#[tauri::command]
pub fn read_settings(file: State<SettingsFile>) -> Result<String, String> {
    read(&file.0)
}

#[tauri::command]
pub fn write_settings(file: State<SettingsFile>, json: String) -> Result<(), String> {
    write(&file.0, &json)
}

#[tauri::command]
pub fn settings_path(file: State<SettingsFile>) -> String {
    file.0.display().to_string()
}

/// Shows settings.json in the system file manager. The file is selected when it exists (Windows
/// and macOS); otherwise, and on Linux, its folder opens.
#[tauri::command]
pub fn reveal_settings(file: State<SettingsFile>) -> Result<(), String> {
    reveal(&file.0)
}

fn reveal(path: &Path) -> Result<(), String> {
    let folder = path.parent().ok_or("settings.json has no folder")?;
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let exists = path.exists();
    let spawned = if cfg!(target_os = "windows") {
        let mut cmd = std::process::Command::new("explorer");
        if exists {
            cmd.arg(format!("/select,{}", path.display()));
        } else {
            cmd.arg(folder);
        }
        cmd.spawn()
    } else if cfg!(target_os = "macos") {
        let mut cmd = std::process::Command::new("open");
        if exists {
            cmd.arg("-R").arg(path);
        } else {
            cmd.arg(folder);
        }
        cmd.spawn()
    } else {
        std::process::Command::new("xdg-open").arg(folder).spawn()
    };
    spawned.map(|_| ()).map_err(|e| format!("Could not open the file manager: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("settings-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("settings.json")
    }

    #[test]
    fn missing_file_reads_as_empty_object() {
        assert_eq!(read(&temp_file("missing")).unwrap(), "{}");
    }

    #[test]
    fn invalid_json_is_refused_and_nothing_is_written() {
        let path = temp_file("invalid");
        assert!(write(&path, "{ not json").is_err());
        assert!(!path.exists());
    }

    #[test]
    fn valid_json_round_trips_and_leaves_no_temp_file() {
        let path = temp_file("valid");
        write(&path, r#"{"version":1,"format":{"printWidth":88}}"#).unwrap();
        let back: serde_json::Value = serde_json::from_str(&read(&path).unwrap()).unwrap();
        assert_eq!(back["format"]["printWidth"], 88);
        assert!(!path.with_extension("json.tmp").exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
