//! Standalone audio files opened from File > Open: tags, chapters, cover art and
//! ranged reads for playback. Only the file the user opened is ever read.

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use zip::{CompressionMethod, ZipArchive};

use crate::epub;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_ms: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct AudioInfo {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub chapters: Vec<Chapter>,
    pub has_cover: bool,
}

pub struct Cover {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// Reads what the player needs from an audio file. Only MP4-based files (m4a, m4b, mp4)
/// carry tags and chapters; other formats use the file name as the title.
pub fn read_info(path: &Path) -> Result<(AudioInfo, Option<Cover>), String> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Audio".to_string());
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let label = path.to_string_lossy().into_owned();
    if !matches!(ext.as_str(), "m4a" | "m4b" | "mp4") {
        return Ok(untagged(label, stem));
    }
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    read_info_from(&mut file, &ext, &stem, label)
}

/// Same as `read_info`, for any seekable source (a file, or an entry inside an EPUB).
/// `ext` is the lowercase extension, `fallback_title` is used when there is no tag title.
pub fn read_info_from<R: Read + Seek>(
    reader: &mut R,
    ext: &str,
    fallback_title: &str,
    label: String,
) -> Result<(AudioInfo, Option<Cover>), String> {
    if !matches!(ext, "m4a" | "m4b" | "mp4") {
        return Ok(untagged(label, fallback_title.to_string()));
    }
    let mut info = untagged(label, fallback_title.to_string()).0;

    let tag = mp4ameta::Tag::read_from(reader).map_err(|e| e.to_string())?;
    if let Some(title) = tag.title().filter(|t| !t.trim().is_empty()) {
        info.title = title.to_string();
    }
    if let Some(artist) = tag.artist() {
        info.artist = artist.to_string();
    }
    if let Some(album) = tag.album() {
        info.album = album.to_string();
    }
    info.chapters = tag
        .chapters()
        .iter()
        .map(|c| Chapter {
            title: c.title.clone(),
            start_ms: c.start.as_millis() as u64,
        })
        .collect();

    let cover = tag.artwork().map(|img| Cover {
        mime: match img.fmt {
            mp4ameta::ImgFmt::Jpeg => "image/jpeg",
            mp4ameta::ImgFmt::Png => "image/png",
            mp4ameta::ImgFmt::Bmp => "image/bmp",
        },
        bytes: img.data.to_vec(),
    });
    info.has_cover = cover.is_some();
    Ok((info, cover))
}

/// Tags, chapters and cover of audio stored inside an EPUB. Uncompressed entries are read
/// by seeking; compressed ones are decompressed once (kept in `cache`).
pub fn read_entry_info(
    book: &Path,
    name: &str,
    cache: &Mutex<Option<epub::CachedEntry>>,
    unpacked: Option<&Path>,
) -> Result<(AudioInfo, Option<Cover>), String> {
    let file_name = name.rsplit('/').next().unwrap_or(name);
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), e.to_ascii_lowercase()),
        None => (file_name.to_string(), String::new()),
    };
    if !matches!(ext.as_str(), "m4a" | "m4b" | "mp4") {
        return Ok(untagged(name.to_string(), stem));
    }

    // A large compressed entry has already been unpacked to a file: read tags from that
    // file rather than decompressing the whole entry into memory.
    if let Some(path) = unpacked {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        return read_info_from(&mut file, &ext, &stem, name.to_string());
    }

    let mut zip = ZipArchive::new(File::open(book).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let stored = zip
        .by_name(name)
        .map_err(|e| format!("{name}: {e}"))?
        .compression()
        == CompressionMethod::Stored;
    if stored {
        let mut entry = zip
            .by_name_seek(name)
            .map_err(|e| format!("{name}: {e}"))?;
        read_info_from(&mut entry, &ext, &stem, name.to_string())
    } else {
        let bytes = epub::entry_bytes_cached(book, name, cache)?;
        read_info_from(&mut Cursor::new(bytes.as_slice()), &ext, &stem, name.to_string())
    }
}

fn untagged(path: String, title: String) -> (AudioInfo, Option<Cover>) {
    (
        AudioInfo {
            path,
            title,
            artist: String::new(),
            album: String::new(),
            chapters: Vec::new(),
            has_cover: false,
        },
        None,
    )
}

/// Reads `len` bytes of a file starting at `start`.
pub fn read_file_range(path: &Path, start: u64, len: u64) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; len as usize];
    file.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_uses_the_file_name_and_has_no_chapters() {
        let dir = std::env::temp_dir().join(format!("media-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Morning Tone.wav");
        std::fs::write(&path, b"RIFF0000WAVE").unwrap();

        let (info, cover) = read_info(&path).unwrap();
        assert_eq!(info.title, "Morning Tone");
        assert!(info.chapters.is_empty());
        assert!(cover.is_none());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ranged_file_reads_return_the_requested_bytes() {
        let dir = std::env::temp_dir().join(format!("media-range-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("data.bin");
        let data: Vec<u8> = (0..1000u32).map(|i| (i % 256) as u8).collect();
        std::fs::write(&path, &data).unwrap();

        assert_eq!(read_file_range(&path, 100, 50).unwrap(), data[100..150].to_vec());
        assert_eq!(read_file_range(&path, 0, 1000).unwrap(), data);

        std::fs::remove_dir_all(dir).unwrap();
    }
}
