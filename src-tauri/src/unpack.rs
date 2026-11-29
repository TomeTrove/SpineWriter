//! Unpacks large compressed entries (such as videos) to a file in the app cache.
//!
//! Deflate has no random access, so a compressed video can only be played from the
//! start, and holding a 300+ MB video in memory is wasteful. Unpacking once to disk makes
//! seeking instant. Only one unpacked entry is kept at a time.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use zip::{CompressionMethod, ZipArchive};

/// Compressed entries at least this large are unpacked before they play.
pub const THRESHOLD: u64 = 32 * 1024 * 1024;

/// Size of an entry if it should be unpacked (compressed and at least `threshold` bytes).
pub fn needs_unpack_over(book: &Path, name: &str, threshold: u64) -> Result<Option<u64>, String> {
    let mut zip = ZipArchive::new(File::open(book).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let entry = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let size = entry.size();
    if entry.compression() != CompressionMethod::Stored && size >= threshold {
        Ok(Some(size))
    } else {
        Ok(None)
    }
}

/// `needs_unpack_over` with the default threshold.
pub fn needs_unpack(book: &Path, name: &str) -> Result<Option<u64>, String> {
    needs_unpack_over(book, name, THRESHOLD)
}

/// Identifies one entry of one version of a book, so a changed book is never served stale.
fn key_for(book: &Path, name: &str) -> Result<String, String> {
    let meta = fs::metadata(book).map_err(|e| e.to_string())?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Ok(format!("{}|{}|{}|{}", book.display(), meta.len(), modified, name))
}

fn file_name_for(key: &str) -> String {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    format!("{:016x}.bin", hasher.finish())
}

/// Copies an entry's decompressed bytes to `dest`. Writes to a `.part` file first, so an
/// interrupted unpack never leaves a truncated file that looks complete.
fn unpack_to(
    book: &Path,
    name: &str,
    dest: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let part = dest.with_extension("part");
    let result = copy_entry(book, name, &part, progress).and_then(|_| {
        fs::rename(&part, dest).map_err(|e| disk_error(name, &e))
    });
    if result.is_err() {
        let _ = fs::remove_file(&part);
    }
    result
}

fn copy_entry(
    book: &Path,
    name: &str,
    part: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let mut zip = ZipArchive::new(File::open(book).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut entry = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let total = entry.size();
    let mut out = File::create(part).map_err(|e| disk_error(name, &e))?;
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = entry
            .read(&mut buf)
            .map_err(|e| format!("Could not read \"{name}\": {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| disk_error(name, &e))?;
        done += n as u64;
        progress(done, total);
    }
    out.flush().map_err(|e| disk_error(name, &e))?;
    Ok(())
}

fn disk_error(name: &str, e: &std::io::Error) -> String {
    format!(
        "Could not unpack \"{name}\" to the cache. Check that there is enough free disk space. ({e})"
    )
}

/// The one entry that is unpacked: which book and entry it came from, its key, and its file.
struct Unpacked {
    key: String,
    path: PathBuf,
    book: PathBuf,
    name: String,
}

/// Holds the folder of unpacked entries and the one entry that is currently unpacked.
pub struct UnpackCache {
    dir: PathBuf,
    current: Mutex<Option<Unpacked>>,
}

impl UnpackCache {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            current: Mutex::new(None),
        }
    }

    /// Empties the cache folder. Called at startup and on exit.
    pub fn clear(&self) {
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        *current = None;
        let _ = fs::remove_dir_all(&self.dir);
        let _ = fs::create_dir_all(&self.dir);
    }

    /// Path of an unpacked copy of the entry, unpacking it first if needed.
    ///
    /// Calls are serialized: a second request waits for the first to finish rather than
    /// starting another unpack. Unpacking a different entry deletes the previous copy.
    pub fn ensure(
        &self,
        book: &Path,
        name: &str,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<PathBuf, String> {
        let key = key_for(book, name)?;
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(u) = current.as_ref() {
            if u.key == key && u.path.is_file() {
                return Ok(u.path.clone());
            }
        }
        if let Some(old) = current.take() {
            let _ = fs::remove_file(old.path);
        }
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let dest = self.dir.join(file_name_for(&key));
        unpack_to(book, name, &dest, &mut progress)?;
        *current = Some(Unpacked {
            key,
            path: dest.clone(),
            book: book.to_path_buf(),
            name: name.to_string(),
        });
        Ok(dest)
    }

    /// Called after a save. The unpacked copy stays valid if its entry was not changed, so
    /// the book's new version (new size and time) is matched to it. Otherwise it is removed.
    pub fn rebind(&self, old_book: &Path, new_book: &Path, changed: &HashSet<String>) {
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        let keep = matches!(
            current.as_ref(),
            Some(u) if u.book == old_book && !changed.contains(&u.name)
        );
        if keep {
            if let Some(u) = current.as_mut() {
                if let Ok(new_key) = key_for(new_book, &u.name) {
                    u.key = new_key;
                    u.book = new_book.to_path_buf();
                    return;
                }
            }
        }
        if let Some(old) = current.take() {
            let _ = fs::remove_file(old.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{SystemTime, UNIX_EPOCH as EPOCH};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("unpack-test-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn book_with(path: &Path, entries: &[(&str, &[u8], CompressionMethod)]) {
        let mut w = ZipWriter::new(File::create(path).unwrap());
        for (name, bytes, method) in entries {
            let opts = SimpleFileOptions::default().compression_method(*method);
            w.start_file(*name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn only_large_compressed_entries_need_unpacking() {
        let dir = temp_dir("needs");
        let path = dir.join("b.epub");
        let big: Vec<u8> = (0..50_000u32).map(|i| (i % 97) as u8).collect();
        book_with(
            &path,
            &[
                ("big.mp4", &big, CompressionMethod::Deflated),
                ("stored.mp4", &big, CompressionMethod::Stored),
                ("small.mp4", b"tiny", CompressionMethod::Deflated),
            ],
        );
        assert_eq!(needs_unpack_over(&path, "big.mp4", 10_000).unwrap(), Some(50_000));
        assert_eq!(needs_unpack_over(&path, "stored.mp4", 10_000).unwrap(), None);
        assert_eq!(needs_unpack_over(&path, "small.mp4", 10_000).unwrap(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rebind_keeps_the_copy_for_a_saved_book_unless_its_entry_changed() {
        let dir = temp_dir("rebind");
        let path = dir.join("b.epub");
        let video: Vec<u8> = (0..30_000u32).map(|i| (i * 9 % 247) as u8).collect();
        book_with(&path, &[("v.mp4", &video, CompressionMethod::Deflated)]);
        let cache = UnpackCache::new(dir.join("cache"));
        cache.clear();
        let unpacked = cache.ensure(&path, "v.mp4", |_, _| {}).unwrap();

        // The book is rewritten (new size and time) but the video entry is unchanged.
        let rewritten = dir.join("b2.epub");
        book_with(
            &rewritten,
            &[("v.mp4", &video, CompressionMethod::Deflated), ("new.xhtml", b"<html/>", CompressionMethod::Stored)],
        );
        cache.rebind(&path, &rewritten, &HashSet::new());
        let mut calls = 0;
        let again = cache.ensure(&rewritten, "v.mp4", |_, _| calls += 1).unwrap();
        assert_eq!(again, unpacked, "the same unpacked file is used");
        assert_eq!(calls, 0, "no second unpack after a save");

        // If the video itself was changed by the save, the copy is dropped.
        let changed: HashSet<String> = ["v.mp4".to_string()].into_iter().collect();
        cache.rebind(&rewritten, &rewritten, &changed);
        assert!(!unpacked.exists());

        cache.clear();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unpacked_bytes_match_and_are_reused_then_replaced() {
        let dir = temp_dir("cache");
        let path = dir.join("b.epub");
        let a: Vec<u8> = (0..30_000u32).map(|i| (i * 3 % 251) as u8).collect();
        let b: Vec<u8> = (0..30_000u32).map(|i| (i * 5 % 241) as u8).collect();
        book_with(
            &path,
            &[
                ("a.mp4", &a, CompressionMethod::Deflated),
                ("b.mp4", &b, CompressionMethod::Deflated),
            ],
        );
        let cache = UnpackCache::new(dir.join("cache"));
        cache.clear();

        let mut calls = 0;
        let first = cache.ensure(&path, "a.mp4", |_, _| calls += 1).unwrap();
        assert_eq!(fs::read(&first).unwrap(), a);
        assert!(calls > 0, "progress is reported while unpacking");

        let mut again = 0;
        let same = cache.ensure(&path, "a.mp4", |_, _| again += 1).unwrap();
        assert_eq!(same, first);
        assert_eq!(again, 0, "a second request reuses the unpacked file");

        let second = cache.ensure(&path, "b.mp4", |_, _| {}).unwrap();
        assert_eq!(fs::read(&second).unwrap(), b);
        assert!(!first.exists(), "the previous unpacked entry is deleted");

        cache.clear();
        assert!(!second.exists(), "clearing empties the cache");
        fs::remove_dir_all(dir).unwrap();
    }
}
