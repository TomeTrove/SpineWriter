//! Opens every EPUB in a folder, saves each to a temporary file and compares what went in
//! with what came out. It only reads the books. It prints a report and asserts nothing, so it
//! can be used as a baseline. Run by hand, on copies or on the original books (read-only):
//!
//! `SPINEWRITER_BOOKS=<folder> cargo test -p spine-epub --test roundtrip_folder -- --ignored --nocapture`
//!
//! Chapters are compared by their visible text, since a save renames and re-serialises
//! them. Other files are compared by file name, and the navigation and package files, which
//! export regenerates, are left out of that comparison.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use spine_epub::{export_epub, import_epub};

/// Every zip entry of the book, by name, with its bytes.
fn zip_entries(epub: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let Ok(file) = std::fs::File::open(epub) else {
        return out;
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return out;
    };
    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let mut bytes = Vec::new();
        if entry.read_to_end(&mut bytes).is_ok() {
            out.insert(name, bytes);
        }
    }
    out
}

/// The last path segment, which is how non-chapter files are matched across a save (names
/// can move folders or be sanitized, so the file name is the stable part).
fn base(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn is_chapter(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".xhtml") || lower.ends_with(".html") || lower.ends_with(".htm")
}

/// The navigation document or an NCX, which export regenerates.
fn is_contents(name: &str, bytes: &[u8]) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".ncx")
        || lower.ends_with(".opf")
        || (is_chapter(name) && bytes.windows(15).any(|w| w == b"epub:type=\"toc\""))
}

/// The text a reader would show: tags removed, whitespace collapsed.
fn visible_text(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut in_tag = false;
    for ch in xml.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Replaces character references (`&#N;`, `&#xH;`) and the XML named entities with the
/// characters they stand for, so `&#x201c;` and the real quote compare equal.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let Some(semi) = rest.find(';').filter(|&i| i <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        let decoded = if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        } else if let Some(dec) = name.strip_prefix('#') {
            dec.parse::<u32>().ok().and_then(char::from_u32)
        } else {
            match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => None,
            }
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of a file as import reads it: UTF-8, or Windows-1252 for a legacy-encoded file.
fn decoded(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}
/// Books in the folder, sorted by name.
fn books(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    found.retain(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("epub")));
    found.sort();
    found
}

#[test]
#[ignore = "needs SPINEWRITER_BOOKS pointing at a folder of EPUBs"]
fn folder_of_books_round_trips_with_the_gaps_listed() {
    let Some(dir) = std::env::var_os("SPINEWRITER_BOOKS") else {
        return;
    };
    let scratch = std::env::temp_dir().join("spine-roundtrip-folder");
    std::fs::create_dir_all(&scratch).expect("the scratch folder exists");

    for book in books(Path::new(&dir)) {
        let name = book.file_name().unwrap_or_default().to_string_lossy().into_owned();
        println!("== {name}");
        let (project, report) = match import_epub(&book) {
            Ok(opened) => opened,
            Err(err) => {
                println!("  import failed: {err:?}");
                continue;
            }
        };
        let saved = scratch.join(format!("{}.epub", name.trim_end_matches(".epub")));
        if let Err(err) = export_epub(&project, &saved) {
            println!("  export failed: {err:?}");
            continue;
        }
        let (_again, report_again) = match import_epub(&saved) {
            Ok(opened) => opened,
            Err(err) => {
                println!("  saved book does not reopen: {err:?}");
                continue;
            }
        };

        let before = zip_entries(&book);
        let after = zip_entries(&saved);
        let after_bases: BTreeSet<&str> = after.keys().map(|n| base(n)).collect();

        // Chapters: each one's visible text should still be in the saved book.
        let saved_text: HashSet<String> = after
            .iter()
            .filter(|(n, _)| is_chapter(n))
            .map(|(_, b)| visible_text(&decoded(b)))
            .collect();
        let mut lost_chapters = Vec::new();
        let mut chapters_checked = 0;
        for (n, bytes) in &before {
            if !is_chapter(n) || is_contents(n, bytes) {
                continue;
            }
            let text = visible_text(&decoded(bytes));
            if text.is_empty() {
                continue;
            }
            chapters_checked += 1;
            if !saved_text.contains(&text) {
                lost_chapters.push(n.clone());
            }
        }
        println!(
            "  chapters: {chapters_checked} checked by text, {} whose text is not in the saved book {:?}",
            lost_chapters.len(),
            lost_chapters.iter().take(5).collect::<Vec<_>>()
        );

        // Other files: each should still be in the saved book, by file name.
        let missing: Vec<&String> = before
            .iter()
            .filter(|(n, bytes)| !is_chapter(n) && !is_contents(n, bytes))
            .map(|(n, _)| n)
            .filter(|n| !n.ends_with('/') && *n != "mimetype")
            .filter(|n| !after_bases.contains(base(n)))
            .collect();
        println!("  entries: {} before, {} after; other files missing by name: {:?}", before.len(), after.len(), missing);

        // Binary files (fonts, images, audio) should be byte-identical to the original.
        let mut changed = Vec::new();
        for asset in &project.assets {
            if is_chapter(&asset.href) || asset.href.ends_with(".smil") || asset.href.ends_with(".css") {
                continue;
            }
            let Some(original) = before.iter().find(|(n, _)| base(n) == base(&asset.href)).map(|(_, b)| b) else {
                continue;
            };
            let Ok(now) = asset.bytes() else {
                continue;
            };
            if now.as_ref() != original.as_slice() {
                changed.push(asset.href.clone());
            }
        }
        println!("  binary assets whose bytes changed: {} {:?}", changed.len(), changed.iter().take(5).collect::<Vec<_>>());

        let package = &project.metadata.package;
        println!(
            "  kept files {}, links {}, landmarks {}, page targets {}, notes {}, warnings {}, reopen warnings {}",
            package.files.len(),
            package.links.len(),
            package.landmarks.len(),
            package.page_list.len(),
            report.notes.len(),
            report.warnings.len(),
            report_again.warnings.len(),
        );
        for warning in report.warnings.iter().take(5) {
            println!("  warning: {warning:?}");
        }
    }
}
