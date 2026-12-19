//! Assets that stay inside the `.epub` they were opened from.

use crate::project::{Asset, AssetData, Chapter, Metadata, Project, SPILL_THRESHOLD};
use crate::{export_epub, import_epub, import_epub_bytes, write_epub};
use spine_doc::{Block, Document, Run};
use std::io::Cursor;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("spine-epub-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn picture() -> Vec<u8> {
    (0..5000u32).map(|i| (i % 251) as u8).collect()
}

fn book() -> Project {
    Project {
        metadata: Metadata {
            title: "Lazy".into(),
            identifier: Some("urn:uuid:lazy".into()),
            ..Metadata::default()
        },
        chapters: vec![Chapter::new(
            "text/c.xhtml",
            Document {
                blocks: vec![Block::para(vec![Run::plain("Hello.")])],
                ..Default::default()
            },
        )],
        assets: vec![
            Asset::new("images/pic.png", picture()),
            Asset::new("styles/a.css", b"p { margin: 0; }".to_vec()),
        ],
        ..Project::default()
    }
}

/// Writes the sample book to `path`, the way a saved EPUB looks on disk.
fn write_book(path: &std::path::Path) {
    let bytes = write_epub(&book(), Cursor::new(Vec::new())).unwrap().into_inner();
    std::fs::write(path, bytes).unwrap();
}

fn pic(project: &Project) -> &Asset {
    project.assets.iter().find(|a| a.href == "images/pic.png").unwrap()
}

#[test]
fn binary_assets_stay_in_the_file_until_read() {
    let dir = scratch("lazy-read");
    let path = dir.join("book.epub");
    write_book(&path);

    let (project, _) = import_epub(&path).unwrap();
    let image = pic(&project);
    assert!(matches!(image.data, AssetData::Zipped { .. }));
    assert_eq!(image.len(), 5000);
    assert_eq!(image.bytes().unwrap().as_ref(), picture().as_slice());

    // Text is small and is read at once.
    let css = project.assets.iter().find(|a| a.href == "styles/a.css").unwrap();
    assert!(matches!(css.data, AssetData::Memory(_)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lazy_assets_are_copied_into_a_new_save() {
    let dir = scratch("lazy-copy");
    let path = dir.join("book.epub");
    write_book(&path);

    let (project, _) = import_epub(&path).unwrap();
    let copy = dir.join("copy.epub");
    export_epub(&project, &copy).unwrap();
    let (again, _) = import_epub(&copy).unwrap();
    assert_eq!(pic(&again).bytes().unwrap().as_ref(), picture().as_slice());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_over_the_source_keeps_assets_readable() {
    let dir = scratch("lazy-save-in-place");
    let path = dir.join("book.epub");
    write_book(&path);

    let (mut project, _) = import_epub(&path).unwrap();
    export_epub(&project, &path).unwrap();
    project.saved_to(&path).unwrap();
    assert_eq!(pic(&project).bytes().unwrap().as_ref(), picture().as_slice());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_source_file_that_changed_is_not_read() {
    let dir = scratch("lazy-changed");
    let path = dir.join("book.epub");
    write_book(&path);

    let (project, _) = import_epub(&path).unwrap();
    std::fs::write(&path, b"replaced by something else").unwrap();
    assert!(pic(&project).bytes().is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn edited_binary_data_is_kept_in_memory_until_spilled() {
    let dir = scratch("lazy-spill");
    let mut project = book();
    let image = project.assets.iter_mut().find(|a| a.href == "images/pic.png").unwrap();
    image.set_bytes(vec![7; SPILL_THRESHOLD + 10]);
    assert!(matches!(image.data, AssetData::Memory(_)));

    image.spill(&dir).unwrap();
    assert!(matches!(image.data, AssetData::Spilled { .. }));
    assert_eq!(image.len() as usize, SPILL_THRESHOLD + 10);
    assert_eq!(image.bytes().unwrap().len(), SPILL_THRESHOLD + 10);

    // A spilled file is written into the EPUB like any other.
    let bytes = write_epub(&project, Cursor::new(Vec::new())).unwrap().into_inner();
    let (back, _) = import_epub_bytes(&bytes).unwrap();
    assert_eq!(pic(&back).bytes().unwrap().len(), SPILL_THRESHOLD + 10);

    // Small data is not moved out of memory.
    let mut small = Asset::new("images/small.png", vec![1, 2]);
    small.spill(&dir).unwrap();
    assert!(matches!(small.data, AssetData::Memory(_)));
    let _ = std::fs::remove_dir_all(&dir);
}
