//! The on-disk project format: a folder that mirrors the EPUB's `OEBPS/` layout.
//!
//! ```text
//! my-book/
//!   project.toml          metadata, spine order, cover, stylesheets, asset list
//!   text/chapter-1.xhtml  chapters, as XHTML
//!   images/cover.jpg      assets, as the bytes they are
//! ```
//!
//! Chapter files are plain XHTML, so the project diffs cleanly in version control.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spine_doc::{from_xhtml, to_xhtml};

use crate::export::check_href;
use crate::project::{Asset, Chapter, Metadata, Project, TocEntry};
use crate::EpubError;

const MANIFEST: &str = "project.toml";

#[derive(Serialize, Deserialize)]
struct Manifest {
    title: String,
    #[serde(default)]
    authors: Vec<String>,
    language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rights: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    subjects: Vec<String>,
    /// Unmodelled Dublin Core elements, as `[name, text]` pairs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    extra: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    #[serde(default)]
    stylesheets: Vec<String>,
    /// Chapter hrefs in reading order.
    chapters: Vec<String>,
    /// Chapters with `linear = false` (absent means every chapter is linear).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    nonlinear: Vec<String>,
    /// Asset hrefs (everything that is not a chapter).
    assets: Vec<String>,
    /// Media types overriding the extension guess, keyed by asset href.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    media_types: BTreeMap<String, String>,
    /// Table of contents; absent means one entry per chapter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    toc: Vec<TocEntry>,
}

/// Writes the project into `dir`, creating it if needed. Existing files that
/// the project does not reference are left alone.
pub fn save_folder(project: &Project, dir: &Path) -> Result<(), EpubError> {
    let manifest = Manifest {
        title: project.metadata.title.clone(),
        authors: project.metadata.authors.clone(),
        language: project.metadata.language.clone(),
        identifier: project.metadata.identifier.clone(),
        publisher: project.metadata.publisher.clone(),
        description: project.metadata.description.clone(),
        date: project.metadata.date.clone(),
        rights: project.metadata.rights.clone(),
        subjects: project.metadata.subjects.clone(),
        extra: project.metadata.extra.clone(),
        cover: project.cover.clone(),
        stylesheets: project.stylesheets.clone(),
        chapters: project.chapters.iter().map(|c| c.href.clone()).collect(),
        nonlinear: project
            .chapters
            .iter()
            .filter(|c| !c.linear)
            .map(|c| c.href.clone())
            .collect(),
        assets: project.assets.iter().map(|a| a.href.clone()).collect(),
        media_types: project
            .assets
            .iter()
            .filter_map(|a| Some((a.href.clone(), a.media_type.clone()?)))
            .collect(),
        toc: project.toc.clone(),
    };
    let text = toml::to_string_pretty(&manifest)
        .map_err(|e| EpubError::Invalid(format!("cannot serialize project: {e}")))?;

    fs::create_dir_all(dir)?;
    for chapter in &project.chapters {
        let path = resolve(dir, &chapter.href)?;
        write_file(&path, to_xhtml(&chapter.document).as_bytes())?;
    }
    for asset in &project.assets {
        let path = resolve(dir, &asset.href)?;
        write_file(&path, &asset.data)?;
    }
    write_file(&dir.join(MANIFEST), text.as_bytes())?;
    Ok(())
}

/// Reads a project written by [`save_folder`].
pub fn open_folder(dir: &Path) -> Result<Project, EpubError> {
    let text = fs::read_to_string(dir.join(MANIFEST))?;
    let manifest: Manifest = toml::from_str(&text)
        .map_err(|e| EpubError::Invalid(format!("{MANIFEST}: {e}")))?;

    let mut chapters = Vec::with_capacity(manifest.chapters.len());
    for href in manifest.chapters {
        let path = resolve(dir, &href)?;
        let xml = fs::read_to_string(&path)?;
        let document = from_xhtml(&xml)
            .map_err(|e| EpubError::Invalid(format!("{href}: {e}")))?;
        let linear = !manifest.nonlinear.contains(&href);
        chapters.push(Chapter { href, document, linear });
    }
    let mut assets = Vec::with_capacity(manifest.assets.len());
    for href in manifest.assets {
        let path = resolve(dir, &href)?;
        let data = fs::read(&path)?;
        let media_type = manifest.media_types.get(&href).cloned();
        assets.push(Asset { href, data, media_type });
    }

    Ok(Project {
        metadata: Metadata {
            title: manifest.title,
            authors: manifest.authors,
            language: manifest.language,
            identifier: manifest.identifier,
            publisher: manifest.publisher,
            description: manifest.description,
            date: manifest.date,
            rights: manifest.rights,
            subjects: manifest.subjects,
            extra: manifest.extra,
        },
        chapters,
        assets,
        cover: manifest.cover,
        stylesheets: manifest.stylesheets,
        toc: manifest.toc,
    })
}

/// Maps an href to a path under `dir`, refusing anything that could escape it.
fn resolve(dir: &Path, href: &str) -> Result<PathBuf, EpubError> {
    check_href(href).map_err(EpubError::Invalid)?;
    let mut path = dir.to_path_buf();
    for part in href.split('/') {
        path.push(part);
    }
    Ok(path)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), EpubError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use spine_doc::{Block, Document, Run};

    #[test]
    fn folder_round_trip() {
        let mut project = Project {
            metadata: Metadata {
                title: "Round trip".into(),
                authors: vec!["A. Writer".into()],
                ..Metadata::default()
            },
            chapters: vec![
                Chapter::new(
                    "text/one.xhtml",
                    Document {
                        title: "One".into(),
                        blocks: vec![Block::para(vec![Run::plain("Hello & goodbye")])],
                        ..Default::default()
                    },
                ),
                Chapter {
                    linear: false,
                    ..Chapter::new("text/notes.xhtml", Document::default())
                },
            ],
            assets: vec![Asset {
                media_type: Some("image/png".into()),
                ..Asset::new("images/cover.png", vec![0x89, b'P', b'N', b'G', 0, 255])
            }],
            cover: Some("images/cover.png".into()),
            stylesheets: vec![],
            toc: vec![TocEntry {
                label: "One".into(),
                href: "text/one.xhtml#top".into(),
                children: vec![TocEntry {
                    label: "Notes".into(),
                    href: "text/notes.xhtml".into(),
                    children: vec![],
                }],
            }],
        };
        project.metadata.rights = Some("© 2026 A. Writer".into());
        project.metadata.subjects = vec!["Fiction".into()];
        project.metadata.extra = vec![("dc:source".into(), "print edition".into())];
        let dir = std::env::temp_dir().join(format!("spine-folder-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        save_folder(&project, &dir).unwrap();
        let loaded = open_folder(&dir).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(loaded, project);
    }

    #[test]
    fn rejects_escaping_hrefs() {
        let dir = std::env::temp_dir();
        assert!(resolve(&dir, "../evil.xhtml").is_err());
        assert!(resolve(&dir, "text/ok.xhtml").is_ok());
    }
}
