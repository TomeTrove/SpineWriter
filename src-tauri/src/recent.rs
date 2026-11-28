//! The list of recently opened EPUBs, kept in the app data folder as JSON.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_RECENT: usize = 10;

pub struct RecentStore {
    file: PathBuf,
    items: Mutex<Vec<PathBuf>>,
}

impl RecentStore {
    /// Loads the list from `file`. A missing or unreadable file means an empty list.
    pub fn load(file: PathBuf) -> Self {
        let items = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .unwrap_or_default()
            .into_iter()
            .map(PathBuf::from)
            .collect();
        Self {
            file,
            items: Mutex::new(items),
        }
    }

    /// Moves `path` to the top of the list.
    pub fn add(&self, path: &Path) {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.retain(|p| p != path);
        items.insert(0, path.to_path_buf());
        items.truncate(MAX_RECENT);
        self.persist(&items);
    }

    pub fn clear(&self) {
        let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.clear();
        self.persist(&items);
    }

    /// Recent books that still exist on disk, most recent first.
    pub fn existing(&self) -> Vec<PathBuf> {
        let items = self.items.lock().unwrap_or_else(|e| e.into_inner());
        items.iter().filter(|p| p.is_file()).cloned().collect()
    }

    fn persist(&self, items: &[PathBuf]) {
        if let Some(dir) = self.file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let strings: Vec<String> = items
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if let Ok(json) = serde_json::to_string_pretty(&strings) {
            let _ = fs::write(&self.file, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> (RecentStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("recent-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        (RecentStore::load(dir.join("recent.json")), dir)
    }

    #[test]
    fn add_moves_to_front_dedupes_and_caps_the_list() {
        let (store, dir) = temp_store("add");
        let books: Vec<PathBuf> = (0..12)
            .map(|i| {
                let p = dir.join(format!("book{i}.epub"));
                fs::write(&p, b"x").unwrap();
                p
            })
            .collect();

        for p in &books {
            store.add(p);
        }
        store.add(&books[5]);

        let list = store.items.lock().unwrap().clone();
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0], books[5]);
        assert_eq!(list.iter().filter(|p| **p == books[5]).count(), 1);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn existing_skips_missing_files_and_list_survives_reload() {
        let (store, dir) = temp_store("reload");
        let kept = dir.join("kept.epub");
        fs::write(&kept, b"x").unwrap();
        store.add(&kept);
        store.add(&dir.join("gone.epub"));

        let reloaded = RecentStore::load(dir.join("recent.json"));
        assert_eq!(reloaded.existing(), vec![kept]);

        fs::remove_dir_all(dir).unwrap();
    }
}
