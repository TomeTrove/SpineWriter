//! The EPUBs opened lately, most recent first, for File > Open Recent. They are
//! kept in a small text file in the user's config folder, one path per line.

use std::fs;
use std::path::{Path, PathBuf};

/// How many paths are kept.
pub const MAX: usize = 10;

const FILE: &str = "recent.txt";

/// Reads the list from its text form. Blank lines and repeats are skipped.
pub fn parse(text: &str) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let path = Path::new(line);
        if list.len() < MAX && !list.iter().any(|known| same(known, path)) {
            list.push(path.to_path_buf());
        }
    }
    list
}

/// The list's text form: one path per line.
pub fn serialize(list: &[PathBuf]) -> String {
    list.iter().map(|path| format!("{}\n", path.display())).collect()
}

/// Moves `path` to the front of the list, adding it if it is new, and drops the oldest
/// paths past [`MAX`].
pub fn push(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|known| !same(known, path));
    list.insert(0, path.to_path_buf());
    list.truncate(MAX);
}

/// Drops `path` from the list.
pub fn remove(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|known| !same(known, path));
}

/// Whether two paths name the same file. Windows paths ignore case.
fn same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn file() -> Option<PathBuf> {
    crate::prefs::config_dir().map(|dir| dir.join(FILE))
}

/// The saved list, or an empty one when there is none yet.
pub fn load() -> Vec<PathBuf> {
    file()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// Saves the list. A failure is ignored: the menu still works for this session.
pub fn save(list: &[PathBuf]) {
    let Some(path) = file() else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, serialize(list));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn serialize_and_parse_round_trip() {
        let list = paths(&["C:/books/a.epub", "C:/books/b.epub"]);
        assert_eq!(parse(&serialize(&list)), list);
    }

    #[test]
    fn parse_skips_blank_lines_and_repeats() {
        let text = "C:/a.epub\r\n\r\n  \nC:/b.epub\nC:/a.epub\n";
        assert_eq!(parse(text), paths(&["C:/a.epub", "C:/b.epub"]));
    }

    #[test]
    fn parse_keeps_at_most_max() {
        let text: String = (0..MAX + 5).map(|i| format!("C:/{i}.epub\n")).collect();
        let list = parse(&text);
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0], PathBuf::from("C:/0.epub"));
    }

    #[test]
    fn push_puts_the_newest_first_and_moves_repeats() {
        let mut list = paths(&["C:/a.epub", "C:/b.epub"]);
        push(&mut list, Path::new("C:/c.epub"));
        assert_eq!(list, paths(&["C:/c.epub", "C:/a.epub", "C:/b.epub"]));
        push(&mut list, Path::new("C:/b.epub"));
        assert_eq!(list, paths(&["C:/b.epub", "C:/c.epub", "C:/a.epub"]));
    }

    #[test]
    fn push_drops_the_oldest_past_the_cap() {
        let mut list = Vec::new();
        for i in 0..MAX + 3 {
            push(&mut list, Path::new(&format!("C:/{i}.epub")));
        }
        assert_eq!(list.len(), MAX);
        assert_eq!(list[0], PathBuf::from(format!("C:/{}.epub", MAX + 2)));
        assert!(!list.contains(&PathBuf::from("C:/0.epub")));
    }

    #[test]
    fn remove_drops_only_that_path() {
        let mut list = paths(&["C:/a.epub", "C:/b.epub"]);
        remove(&mut list, Path::new("C:/a.epub"));
        assert_eq!(list, paths(&["C:/b.epub"]));
        remove(&mut list, Path::new("C:/missing.epub"));
        assert_eq!(list, paths(&["C:/b.epub"]));
    }

    #[test]
    fn windows_paths_match_regardless_of_case() {
        let mut list = paths(&["C:/Books/A.epub"]);
        push(&mut list, Path::new("c:/books/a.EPUB"));
        if cfg!(windows) {
            assert_eq!(list.len(), 1);
        } else {
            assert_eq!(list.len(), 2);
        }
    }
}
