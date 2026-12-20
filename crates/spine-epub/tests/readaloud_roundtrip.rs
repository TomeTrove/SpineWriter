//! Opens a read-aloud book, saves it to a temporary file, and opens that again. It reads
//! the book only. Run by hand, on a copy of the book:
//!
//! `SPINEWRITER_READALOUD=<path to a copy> cargo test -p spine-epub --test readaloud_roundtrip -- --ignored --nocapture`

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use spine_epub::{export_epub, import_epub};

/// The text of the zip entry whose name ends with `suffix`, if there is one.
fn entry_text(epub: &Path, suffix: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(epub).ok()?).ok()?;
    let name = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .find(|n| n == suffix || n.ends_with(&format!("/{suffix}")))?;
    let mut text = String::new();
    zip.by_name(&name).ok()?.read_to_string(&mut text).ok()?;
    Some(text)
}

/// The values of every `id="..."` attribute in the text.
fn ids_in(text: &str) -> HashSet<String> {
    text.split(" id=\"").skip(1).filter_map(|rest| rest.split('"').next()).map(str::to_string).collect()
}

/// Each `src="file#id"` in a SMIL file, as (file, id).
fn smil_targets(smil: &str) -> Vec<(String, String)> {
    smil.split("src=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter_map(|src| src.split_once('#'))
        .map(|(file, id)| (file.rsplit('/').next().unwrap_or(file).to_string(), id.to_string()))
        .collect()
}

#[test]
#[ignore = "needs SPINEWRITER_READALOUD pointing at a copy of a read-aloud book"]
fn readaloud_book_keeps_its_links() {
    let Some(source) = std::env::var_os("SPINEWRITER_READALOUD") else {
        return;
    };
    let source = Path::new(&source);
    let (project, report) = import_epub(source).expect("the book opens");
    let saved = std::env::temp_dir().join("spine-readaloud-roundtrip.epub");
    export_epub(&project, &saved).expect("the book saves");
    let (again, report_again) = import_epub(&saved).expect("the saved book opens");

    let before = &project.metadata.package;
    let after = &again.metadata.package;
    println!("links: {} before, {} after", before.links.len(), after.links.len());
    println!("spine properties: {} before, {} after", before.spine_properties.len(), after.spine_properties.len());
    println!("page direction: {:?} before, {:?} after", before.page_direction, after.page_direction);
    println!("warnings after reopen: {:?}", report_again.warnings);
    println!("notes: {:?}", report.notes);
    assert_eq!(before.links, after.links, "links keep their files");
    assert_eq!(before.spine_properties, after.spine_properties);
    assert_eq!(before.page_direction, after.page_direction);

    // Every #id a SMIL file points at should still be an id in the chapter it names.
    let mut missing_before = 0;
    let mut missing_after = 0;
    let mut total = 0;
    for asset in project.assets.iter().filter(|a| a.href.ends_with(".smil")) {
        let smil = String::from_utf8_lossy(&asset.bytes().expect("the SMIL file reads")).into_owned();
        for (file, id) in smil_targets(&smil) {
            total += 1;
            let chapter_before = source_chapter(source, &file);
            let chapter_after = entry_text(&saved, &file);
            if !chapter_before.is_some_and(|t| ids_in(&t).contains(&id)) {
                missing_before += 1;
            }
            if !chapter_after.is_some_and(|t| ids_in(&t).contains(&id)) {
                missing_after += 1;
            }
        }
    }
    println!("SMIL references: {total}; missing before save {missing_before}, after save {missing_after}");
    assert!(missing_after <= missing_before, "saving must not lose ids the read-aloud timing needs");
}

/// The text of a chapter in the book as it was opened.
fn source_chapter(source: &Path, file: &str) -> Option<String> {
    entry_text(source, file)
}
