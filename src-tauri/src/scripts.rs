//! The user's scripts: a folder of TypeScript files that the Scripts tab lists and runs.
//! Scripts run in a sandboxed worker in the frontend; the only thing they can write is a
//! file next to the open book (`export_file`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{blocking, current_path, BookState};

/// Seeded on first use. Existing files are never overwritten, so edits survive.
const SEEDS: &[(&str, &str)] = &[
    ("spinewriter.d.ts", include_str!("../scripts-seed/spinewriter.d.ts")),
    ("example-chapter-headings.ts", include_str!("../scripts-seed/example-chapter-headings.ts")),
    ("example-cleanup.ts", include_str!("../scripts-seed/example-cleanup.ts")),
    ("example-metadata.ts", include_str!("../scripts-seed/example-metadata.ts")),
];

const TEMPLATE: &str = r#"import { defineScript } from "spinewriter";

// Runs once per EPUB. Edit the book however you like. Changes become unsaved edits,
// so you can review them and then save (or discard them).
export default defineScript(async (epub, ctx) => {
  ctx.log(`Title: ${epub.title}`);

  await epub.forEachChapter(async (chapter) => {
    // Call dom() only when you want to edit the chapter's markup.
    const $ = await chapter.dom();
    // Example: $("img").remove();
  });
});
"#;

#[derive(Serialize, Deserialize, Default)]
struct Config {
    /// Set only when the user picked a folder other than the default.
    dir: Option<PathBuf>,
}

/// The scripts folder. Its location is kept in `config_file` in the app data folder.
pub struct ScriptsFolder {
    config_file: PathBuf,
    default_dir: PathBuf,
    dir: Mutex<PathBuf>,
}

impl ScriptsFolder {
    pub fn load(config_file: PathBuf, default_dir: PathBuf) -> Self {
        let config: Config = fs::read_to_string(&config_file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let dir = config.dir.unwrap_or_else(|| default_dir.clone());
        let folder = Self {
            config_file,
            default_dir,
            dir: Mutex::new(dir),
        };
        let _ = seed(&folder.current());
        folder
    }

    fn current(&self) -> PathBuf {
        self.dir.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, dir: PathBuf) -> Result<(), String> {
        let config = Config {
            dir: (dir != self.default_dir).then(|| dir.clone()),
        };
        if let Some(parent) = self.config_file.parent() {
            fs::create_dir_all(parent).map_err(err)?;
        }
        let json = serde_json::to_string_pretty(&config).map_err(err)?;
        fs::write(&self.config_file, json).map_err(err)?;
        *self.dir.lock().unwrap_or_else(|e| e.into_inner()) = dir;
        Ok(())
    }
}

/// Creates the folder if needed and writes any missing example files.
fn seed(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(err)?;
    for (name, content) in SEEDS {
        let path = dir.join(name);
        if !path.exists() {
            fs::write(&path, content).map_err(err)?;
        }
    }
    Ok(())
}

/// Script file names in `dir`, sorted. Type declaration files are not scripts.
fn list(dir: &Path) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map_err(err)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".ts") && !name.ends_with(".d.ts"))
        .collect();
    names.sort();
    Ok(names)
}

/// Rejects anything that is not a plain file name (no folders, no `..`, no odd characters).
fn validate_plain_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 200 || name == "." || name == ".." {
        return Err(format!("Invalid file name: {name:?}"));
    }
    if name
        .chars()
        .any(|c| "/\\:*?\"<>|".contains(c) || c.is_control())
    {
        return Err(format!("Invalid file name: {name:?}"));
    }
    Ok(())
}

fn validate_script_name(name: &str) -> Result<(), String> {
    validate_plain_name(name)?;
    if !name.ends_with(".ts") || name.ends_with(".d.ts") {
        return Err("Scripts must be .ts files.".to_string());
    }
    Ok(())
}

fn script_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    validate_script_name(name)?;
    Ok(dir.join(name))
}

/// Creates a script from the template. Refuses to replace an existing file.
fn create(dir: &Path, name: &str) -> Result<String, String> {
    let name = if name.ends_with(".ts") {
        name.to_string()
    } else {
        format!("{name}.ts")
    };
    let path = script_path(dir, &name)?;
    if path.exists() {
        return Err(format!("Already exists: {name}"));
    }
    fs::write(&path, TEMPLATE).map_err(err)?;
    Ok(name)
}

/// Writes `text` as `name` in `dir`, going through a temporary file so a failed write
/// leaves any existing file intact.
fn write_export(dir: &Path, book_name: &str, name: &str, text: &str, overwrite: bool) -> Result<(), String> {
    validate_plain_name(name)?;
    if name.eq_ignore_ascii_case(book_name) {
        return Err("A script cannot overwrite the open book.".to_string());
    }
    let dest = dir.join(name);
    if dest.exists() && !overwrite {
        // The frontend recognises this prefix and asks the user before retrying with overwrite.
        return Err(format!("exists:{name}"));
    }
    let tmp = dir.join(format!("{name}.tmp"));
    fs::write(&tmp, text).map_err(err)?;
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        err(e)
    })
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
pub fn scripts_dir(folder: State<ScriptsFolder>) -> String {
    folder.current().display().to_string()
}

#[tauri::command]
pub fn set_scripts_dir(folder: State<ScriptsFolder>, path: String) -> Result<String, String> {
    let dir = PathBuf::from(path);
    if !dir.is_dir() {
        return Err(format!("Not a folder: {}", dir.display()));
    }
    seed(&dir)?;
    folder.set(dir.clone())?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn list_scripts(folder: State<ScriptsFolder>) -> Result<Vec<String>, String> {
    list(&folder.current())
}

#[tauri::command]
pub fn read_script(folder: State<ScriptsFolder>, name: String) -> Result<String, String> {
    let path = script_path(&folder.current(), &name)?;
    fs::read_to_string(path).map_err(err)
}

#[tauri::command]
pub fn new_script(folder: State<ScriptsFolder>, name: String) -> Result<String, String> {
    create(&folder.current(), &name)
}

#[tauri::command]
pub async fn export_file(
    book: State<'_, BookState>,
    name: String,
    text: String,
    overwrite: bool,
) -> Result<(), String> {
    let book_path = current_path(&book)?;
    let dir = book_path
        .parent()
        .ok_or_else(|| "The open book has no folder.".to_string())?
        .to_path_buf();
    let book_name = book_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    blocking(move || write_export(&dir, &book_name, &name, &text, overwrite)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scripts-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_names_that_are_not_plain_files() {
        for bad in ["", ".", "..", "../x.ts", "a/b.ts", "a\\b.ts", "c:x.ts", "x*.ts"] {
            assert!(validate_plain_name(bad).is_err(), "{bad:?} should be rejected");
        }
        assert!(validate_plain_name("book.glossary.yml").is_ok());
    }

    #[test]
    fn scripts_must_be_ts_and_not_declarations() {
        assert!(validate_script_name("clean.ts").is_ok());
        assert!(validate_script_name("clean.js").is_err());
        assert!(validate_script_name("spinewriter.d.ts").is_err());
    }

    #[test]
    fn seeds_examples_without_overwriting_edits() {
        let dir = temp_dir("seed");
        seed(&dir).unwrap();
        assert!(dir.join("example-cleanup.ts").is_file());
        fs::write(dir.join("example-cleanup.ts"), "mine").unwrap();
        seed(&dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join("example-cleanup.ts")).unwrap(), "mine");
        assert_eq!(
            list(&dir).unwrap(),
            vec!["example-chapter-headings.ts", "example-cleanup.ts", "example-metadata.ts"]
        );
    }

    #[test]
    fn creates_from_template_and_refuses_to_replace() {
        let dir = temp_dir("create");
        assert_eq!(create(&dir, "strip-images").unwrap(), "strip-images.ts");
        assert!(fs::read_to_string(dir.join("strip-images.ts")).unwrap().contains("defineScript"));
        assert!(create(&dir, "strip-images.ts").is_err());
    }

    #[test]
    fn export_stays_in_the_book_folder_and_asks_before_replacing() {
        let dir = temp_dir("export");
        write_export(&dir, "book.epub", "glossary.yml", "a: 1", false).unwrap();
        assert_eq!(fs::read_to_string(dir.join("glossary.yml")).unwrap(), "a: 1");
        assert_eq!(
            write_export(&dir, "book.epub", "glossary.yml", "a: 2", false).unwrap_err(),
            "exists:glossary.yml"
        );
        write_export(&dir, "book.epub", "glossary.yml", "a: 2", true).unwrap();
        assert_eq!(fs::read_to_string(dir.join("glossary.yml")).unwrap(), "a: 2");
        assert!(write_export(&dir, "book.epub", "../evil.txt", "x", true).is_err());
        assert!(write_export(&dir, "book.epub", "BOOK.EPUB", "x", true).is_err());
        assert!(!dir.join("glossary.yml.tmp").exists());
    }
}
