//! The file that tells clients where the server is and what its token is: `mcp.txt`
//! in the settings folder, with `port=` and `token=` lines. The stdio bridge reads
//! it too. The token is kept across runs, so a client set up once keeps working.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "mcp.txt";

/// The port tried first when the app starts, so a client set up with a URL keeps working.
pub const DEFAULT_PORT: u16 = 7842;

/// What the file holds. Either part may be missing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discovery {
    pub port: Option<u16>,
    pub token: Option<String>,
}

impl Discovery {
    /// The file text: one `key=value` line per part.
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        if let Some(port) = self.port {
            text.push_str(&format!("port={port}\n"));
        }
        if let Some(token) = &self.token {
            text.push_str(&format!("token={token}\n"));
        }
        text
    }

    /// Reads the file text. Unknown lines and bad values are ignored.
    pub fn from_text(text: &str) -> Discovery {
        let mut found = Discovery::default();
        for line in text.lines() {
            let Some((key, value)) = line.trim().split_once('=') else {
                continue;
            };
            match key.trim() {
                "port" => found.port = value.trim().parse().ok(),
                "token" => {
                    let token = value.trim();
                    if !token.is_empty() {
                        found.token = Some(token.to_string());
                    }
                }
                _ => {}
            }
        }
        found
    }
}

pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

/// Reads the file in `dir`. A missing or unreadable file reads as empty.
pub fn read(dir: &Path) -> Discovery {
    fs::read_to_string(path(dir)).map(|text| Discovery::from_text(&text)).unwrap_or_default()
}

/// Writes the file in `dir`. On Unix it is readable by its owner only, since the token is a password.
pub fn write(dir: &Path, found: &Discovery) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let file = path(dir);
    fs::write(&file, found.to_text())?;
    restrict(&file)
}

#[cfg(unix)]
pub fn restrict(file: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(file, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
pub fn restrict(_file: &Path) -> io::Result<()> {
    Ok(())
}

/// A new random token: 32 bytes as 64 hex digits.
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|err| format!("could not make a token: {err}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_text_round_trips() {
        let found = Discovery { port: Some(7842), token: Some("abc123".into()) };
        assert_eq!(Discovery::from_text(&found.to_text()), found);
        assert_eq!(Discovery::from_text(&Discovery::default().to_text()), Discovery::default());
    }

    #[test]
    fn bad_lines_are_ignored() {
        let found = Discovery::from_text("port=nonsense\ntoken=\ngarbage\n");
        assert_eq!(found, Discovery::default());
    }

    #[test]
    fn tokens_are_random_hex() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn a_written_file_is_read_back() {
        let dir = std::env::temp_dir().join(format!("spinewriter-mcp-test-{}", std::process::id()));
        let found = Discovery { port: Some(9001), token: Some(new_token().unwrap()) };
        write(&dir, &found).unwrap();
        assert_eq!(read(&dir), found);
        let _ = fs::remove_dir_all(&dir);
    }
}
