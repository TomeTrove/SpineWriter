//! Files and folders copied in the system's file manager (Explorer on Windows), read when Paste is used
//! in the Files tab. A copied folder is expanded to its files, each with its path inside that folder,
//! so the folder keeps its structure when it is pasted.

use std::path::Path;

use serde::Serialize;

/// Most files one paste may bring in. A larger selection is cut off here rather than read in full.
const LIMIT: usize = 5000;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ClipboardFile {
    /// Where the file is on disk.
    pub path: String,
    /// Its path inside what was copied, with "/" between folders (for example "images/cover.png").
    pub relative: String,
}

/// The files on the system clipboard, folders expanded to their files. Empty when the clipboard holds
/// no files, or on a system where they cannot be read yet.
#[tauri::command]
pub fn clipboard_files() -> Result<Vec<ClipboardFile>, String> {
    let mut out = Vec::new();
    for listed in system_file_list() {
        if out.len() >= LIMIT {
            break;
        }
        let path = Path::new(&listed);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if path.is_dir() {
            collect(path, &name, &mut out)?;
        } else if path.is_file() {
            out.push(ClipboardFile { path: listed.clone(), relative: name });
        }
    }
    out.truncate(LIMIT);
    Ok(out)
}

/// Adds every file under `dir`, with the relative paths starting at `prefix`. Symbolic links are
/// skipped, so a link back into a parent folder cannot loop.
fn collect(dir: &Path, prefix: &str, out: &mut Vec<ClipboardFile>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries {
        if out.len() >= LIMIT {
            break;
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}/{name}");
        let path = entry.path();
        if file_type.is_dir() {
            collect(&path, &relative, out)?;
        } else if file_type.is_file() {
            out.push(ClipboardFile { path: path.to_string_lossy().into_owned(), relative });
        }
    }
    Ok(())
}

#[cfg(windows)]
fn system_file_list() -> Vec<String> {
    use clipboard_win::{formats, get_clipboard};
    get_clipboard(formats::FileList).unwrap_or_default()
}

#[cfg(not(windows))]
fn system_file_list() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_expanded_with_its_structure_and_links_are_skipped() {
        let dir = std::env::temp_dir().join(format!("spinewriter-clip-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("images/deep")).unwrap();
        std::fs::write(dir.join("images/cover.png"), b"x").unwrap();
        std::fs::write(dir.join("images/deep/fig.png"), b"y").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&dir, dir.join("images/loop")).unwrap();

        let mut out = Vec::new();
        collect(&dir.join("images"), "images", &mut out).unwrap();
        let mut relatives: Vec<String> = out.iter().map(|f| f.relative.clone()).collect();
        relatives.sort();
        assert_eq!(relatives, vec!["images/cover.png", "images/deep/fig.png"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod system_clipboard_tests {
    /// Prints what the system clipboard holds. Put a file on the clipboard first, then run with --ignored.
    #[test]
    #[ignore]
    fn prints_the_system_clipboard() {
        let files = super::clipboard_files().unwrap();
        println!("CLIPBOARD {files:?}");
    }
}
