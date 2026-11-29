//! Text files outside the open book (such as settings.json), opened as tabs in the Files tab and
//! saved back to their own place on disk. Only a path the user has opened can be written.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::State;

/// Larger files are not opened as text.
const MAX_BYTES: u64 = 8 * 1024 * 1024;

const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// The paths the user has opened in this session. Only these can be written.
#[derive(Default)]
pub struct ExternalFiles(pub Mutex<HashSet<PathBuf>>);

#[derive(Serialize)]
pub struct Opened {
    pub text: String,
    /// The file used CRLF line endings. The text has LF; they are put back on save.
    pub crlf: bool,
    /// The file started with a UTF-8 byte order mark, which is put back on save.
    pub bom: bool,
}

/// The text of a file's bytes, with its line endings and byte order mark noted.
pub fn decode(bytes: &[u8]) -> Result<Opened, String> {
    let (bom, body) = match bytes.strip_prefix(&BOM) {
        Some(rest) => (true, rest),
        None => (false, bytes),
    };
    let text = std::str::from_utf8(body).map_err(|_| "This file is not text (it is not UTF-8).".to_string())?;
    let crlf = text.contains("\r\n");
    let text = if crlf { text.replace("\r\n", "\n") } else { text.to_string() };
    Ok(Opened { text, crlf, bom })
}

/// The bytes to write for `text`, with the line endings and byte order mark the file had.
pub fn encode(text: &str, crlf: bool, bom: bool) -> Vec<u8> {
    let body = if crlf { text.replace('\n', "\r\n") } else { text.to_string() };
    let mut out = Vec::with_capacity(body.len() + 3);
    if bom {
        out.extend_from_slice(&BOM);
    }
    out.extend_from_slice(body.as_bytes());
    out
}

/// Writes `bytes` to `path` through a temporary file, so a failed write leaves the old file in place.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp_name = path.as_os_str().to_owned();
    tmp_name.push(".swtmp");
    let tmp = PathBuf::from(tmp_name);
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

/// Checks that `path` is one the user opened, then writes it.
fn write_known(known: &HashSet<PathBuf>, path: &Path, bytes: &[u8]) -> Result<(), String> {
    if !known.contains(path) {
        return Err("This file was not opened in SpineWriter, so it is not written.".into());
    }
    write_atomic(path, bytes)
}

#[tauri::command]
pub fn open_external(path: String, files: State<ExternalFiles>) -> Result<Opened, String> {
    let path = PathBuf::from(&path);
    let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err("This file is larger than 8 MB, so it is not opened as text.".into());
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    let opened = decode(&bytes)?;
    files.0.lock().map_err(|e| e.to_string())?.insert(path);
    Ok(opened)
}

#[tauri::command]
pub fn write_external(
    path: String,
    text: String,
    crlf: bool,
    bom: bool,
    files: State<ExternalFiles>,
) -> Result<(), String> {
    let known = files.0.lock().map_err(|e| e.to_string())?;
    write_known(&known, Path::new(&path), &encode(&text, crlf, bom))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("external-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn crlf_and_bom_survive_a_round_trip() {
        let bytes = [&BOM[..], b"{\r\n  \"a\": 1\r\n}\r\n"].concat();
        let opened = decode(&bytes).unwrap();
        assert!(opened.bom && opened.crlf);
        assert_eq!(opened.text, "{\n  \"a\": 1\n}\n");
        assert_eq!(encode(&opened.text, opened.crlf, opened.bom), bytes);
    }

    #[test]
    fn a_plain_lf_file_stays_lf_without_a_bom() {
        let opened = decode(b"body {}\n").unwrap();
        assert!(!opened.bom && !opened.crlf);
        assert_eq!(encode(&opened.text, false, false), b"body {}\n");
    }

    #[test]
    fn a_file_that_is_not_utf8_is_refused() {
        assert!(decode(&[0xFF, 0xFE, 0x00]).is_err());
    }

    #[test]
    fn writing_is_refused_for_a_path_that_was_not_opened() {
        let dir = temp_dir("refused");
        let path = dir.join("other.json");
        fs::write(&path, "{}").unwrap();
        let known = HashSet::new();
        assert!(write_known(&known, &path, b"{\"x\":1}").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_known_path_is_written_and_no_temp_file_is_left() {
        let dir = temp_dir("written");
        let path = dir.join("notes.txt");
        fs::write(&path, "old").unwrap();
        let known: HashSet<PathBuf> = [path.clone()].into_iter().collect();
        write_known(&known, &path, b"new").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert!(!dir.join("notes.txt.swtmp").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
