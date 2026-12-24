//! Renaming files and folders in the book, and keeping every reference to them true.
//!
//! Paths are relative to `OEBPS/`, with `/` between folders. A rename first plans the
//! moves (and refuses bad names before anything changes), then moves each file, then
//! rewrites the references inside the chapters and CSS files: image sources, links,
//! stylesheet links, raw markup, and `url()`/`@import` in CSS. The package's cover,
//! stylesheet list and table of contents follow through `spine_script`'s move.
//!
//! Stylesheets, SMIL read-aloud files and SVG images are rewritten as text. Not rewritten:
//! references inside other binary assets, and `srcset`.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use spine_doc::{Block, Document};
use spine_epub::{check_href, Project};
use spine_script::Request;

use crate::explorer::Node;

/// The folder part of an href: `text/a.xhtml` → `text`, `a.xhtml` → ``.
pub fn dir_of(href: &str) -> &str {
    href.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("")
}

/// Joins `dir` and `name`, the way a file sits in a folder.
fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// `target` (a relative reference) seen from the folder `dir`, as one normalised href.
pub fn resolve(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    parts.join("/")
}

/// The reference that points from the folder `from_dir` to the href `target`.
pub fn relative(from_dir: &str, target: &str) -> String {
    let from: Vec<&str> = if from_dir.is_empty() {
        Vec::new()
    } else {
        from_dir.split('/').collect()
    };
    let to: Vec<&str> = target.split('/').collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend(to[common..].iter().copied());
    parts.join("/")
}

/// Whether a reference leaves the book (`https:`, `mailto:`, `data:` and so on).
fn has_scheme(reference: &str) -> bool {
    reference
        .find(':')
        .is_some_and(|i| !reference[..i].contains('/'))
}

/// Rewrites one reference that a file at `old_dir` held when that file now sits in
/// `new_dir`. `moves` maps each moved file's old href to its new one. Returns `None`
/// when the reference needs no change.
pub fn retarget(
    reference: &str,
    old_dir: &str,
    new_dir: &str,
    moves: &HashMap<String, String>,
) -> Option<String> {
    if reference.is_empty() || reference.starts_with('#') || reference.starts_with('/') || has_scheme(reference) {
        return None;
    }
    let split = reference.find(['#', '?']).unwrap_or(reference.len());
    let (path, tail) = reference.split_at(split);
    if path.is_empty() {
        return None;
    }
    let old_target = resolve(old_dir, path);
    let new_target = moves.get(&old_target).cloned().unwrap_or_else(|| old_target.clone());
    let rewritten = relative(new_dir, &new_target);
    if rewritten == path {
        return None;
    }
    Some(format!("{rewritten}{tail}"))
}

/// The moves a rename of `node` to `name` needs: one `(old href, new href)` pair per
/// file that moves. Empty when nothing moves (renaming to the same name, or an empty
/// folder, which the caller renames itself). Every name is checked before anything
/// is changed.
pub fn plan_moves(project: &Project, node: &Node, name: &str) -> Result<Vec<(String, String)>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("The name is empty".into());
    }
    if name.contains('/') {
        return Err("A name cannot contain '/'. Use a folder rename to move things.".into());
    }
    let existing: Vec<&str> = project
        .chapters
        .iter()
        .map(|c| c.href.as_str())
        .chain(project.assets.iter().map(|a| a.href.as_str()))
        .collect();

    let moves: Vec<(String, String)> = match node {
        Node::Chapter(href) => {
            let name = if name.ends_with(".xhtml") {
                name.to_string()
            } else {
                format!("{name}.xhtml")
            };
            let target = join(dir_of(href), &name);
            if &target == href {
                return Ok(Vec::new());
            }
            vec![(href.clone(), target)]
        }
        Node::Asset(href) => {
            if name.ends_with(".xhtml") || name.ends_with(".html") {
                return Err("Only chapters can be .xhtml. Use a name without that extension.".into());
            }
            let target = join(dir_of(href), name);
            if &target == href {
                return Ok(Vec::new());
            }
            vec![(href.clone(), target)]
        }
        Node::Folder(zip) => {
            let Some(rel) = zip.strip_prefix("OEBPS/") else {
                return Err("This folder cannot be renamed".into());
            };
            let new_folder = join(dir_of(rel), name);
            if new_folder == rel {
                return Ok(Vec::new());
            }
            existing
                .iter()
                .filter(|href| href.starts_with(&format!("{rel}/")))
                .map(|href| {
                    let inner = &href[rel.len() + 1..];
                    ((*href).to_string(), format!("{new_folder}/{inner}"))
                })
                .collect()
        }
        Node::Generated(path) => return Err(format!("{path} cannot be renamed")),
    };

    // Each target must be a valid href and must not land on a file that stays put.
    let moving: Vec<&str> = moves.iter().map(|(from, _)| from.as_str()).collect();
    for (_, to) in &moves {
        check_href(to)?;
        if existing.contains(&to.as_str()) && !moving.contains(&to.as_str()) {
            return Err(format!("{to} already exists"));
        }
    }
    Ok(moves)
}

/// Applies planned moves to the project and rewrites every reference to them. Returns
/// the hrefs of the chapters and CSS files whose content changed.
pub fn apply_moves(project: &mut Project, moves: &[(String, String)]) -> Result<Vec<String>, String> {
    // Phase 1 moves each file to a temporary name and phase 2 to its final name, so a
    // swap or a chain of renames cannot collide with a file that has not moved yet.
    let temporary: Vec<String> = (0..moves.len()).map(|i| format!("spinewriter-rename-{i}.tmp")).collect();
    if project
        .chapters
        .iter()
        .map(|c| c.href.as_str())
        .chain(project.assets.iter().map(|a| a.href.as_str()))
        .any(|href| temporary.iter().any(|t| t == href))
    {
        return Err("Another file is using a temporary name; rename it first.".into());
    }
    for ((from, _), tmp) in moves.iter().zip(&temporary) {
        spine_script::apply(project, Request::Move(from.clone(), tmp.clone()))?;
    }
    for ((_, to), tmp) in moves.iter().zip(&temporary) {
        spine_script::apply(project, Request::Move(tmp.clone(), to.clone()))?;
    }

    let map: HashMap<String, String> = moves.iter().cloned().collect();
    let back: HashMap<&str, &str> = moves.iter().map(|(from, to)| (to.as_str(), from.as_str())).collect();
    let original = |href: &str| -> String { back.get(href).copied().unwrap_or(href).to_string() };

    let mut changed = Vec::new();
    for chapter in &mut project.chapters {
        // Every chapter is checked, moved or not: any of them may point at a moved file.
        let old = original(&chapter.href);
        let before = chapter.document.clone();
        rewrite_document(&mut chapter.document, dir_of(&old), dir_of(&chapter.href), &map);
        if chapter.document != before {
            changed.push(chapter.href.clone());
        }
    }
    for asset in &mut project.assets {
        // Stylesheets, SMIL read-aloud files and SVG images hold references as text.
        let kind = if asset.href.ends_with(".css") {
            rewrite_css as fn(&str, &str, &str, &HashMap<String, String>) -> String
        } else if asset.href.ends_with(".smil") || asset.href.ends_with(".svg") {
            rewrite_markup
        } else {
            continue;
        };
        let Some(text) = asset.bytes().ok().and_then(|b| String::from_utf8(b.into_owned()).ok()) else {
            continue;
        };
        let old = original(&asset.href);
        let rewritten = kind(&text, dir_of(&old), dir_of(&asset.href), &map);
        if rewritten != text {
            asset.set_bytes(rewritten.into_bytes());
            changed.push(asset.href.clone());
        }
    }
    Ok(changed)
}

fn rewrite_document(doc: &mut Document, old_dir: &str, new_dir: &str, map: &HashMap<String, String>) {
    doc.head_extra = rewrite_markup(&doc.head_extra, old_dir, new_dir, map);
    for sheet in &mut doc.stylesheets {
        if let Some(new) = retarget(sheet, old_dir, new_dir, map) {
            *sheet = new;
        }
    }
    let fix = |reference: &mut String| {
        if let Some(new) = retarget(reference, old_dir, new_dir, map) {
            *reference = new;
        }
    };
    for block in &mut doc.blocks {
        match block {
            Block::Paragraph { runs, .. }
            | Block::Heading { runs, .. }
            | Block::Quote { runs, .. }
            | Block::ListItem { runs, .. }
            | Block::Cell { runs, .. } => {
                for run in runs {
                    if let Some(link) = &mut run.marks.link {
                        fix(link);
                    }
                }
            }
            Block::Image { src, .. } => fix(src),
            Block::Raw(xml) => *xml = rewrite_markup(xml, old_dir, new_dir, map),
            _ => {}
        }
    }
}

/// `href`, `src` and `xlink:href` values in raw markup.
fn rewrite_markup(xml: &str, old_dir: &str, new_dir: &str, map: &HashMap<String, String>) -> String {
    static ATTR: OnceLock<Regex> = OnceLock::new();
    let attr = ATTR.get_or_init(|| Regex::new(r#"((?:xlink:)?(?:href|src)\s*=\s*")([^"]*)(")"#).unwrap());
    attr.replace_all(xml, |caps: &regex::Captures| {
        match retarget(&caps[2], old_dir, new_dir, map) {
            Some(new) => format!("{}{new}{}", &caps[1], &caps[3]),
            None => caps[0].to_string(),
        }
    })
    .into_owned()
}

/// `url(...)` and `@import` targets in a stylesheet.
fn rewrite_css(text: &str, old_dir: &str, new_dir: &str, map: &HashMap<String, String>) -> String {
    static URL: OnceLock<Regex> = OnceLock::new();
    static IMPORT: OnceLock<Regex> = OnceLock::new();
    let url = URL.get_or_init(|| Regex::new(r#"(url\(\s*['"]?)([^'")\s]+)(['"]?\s*\))"#).unwrap());
    let import = IMPORT.get_or_init(|| Regex::new(r#"(@import\s+['"])([^'"]+)(['"])"#).unwrap());
    let pass = |re: &Regex, text: &str| {
        re.replace_all(text, |caps: &regex::Captures| {
            match retarget(&caps[2], old_dir, new_dir, map) {
                Some(new) => format!("{}{new}{}", &caps[1], &caps[3]),
                None => caps[0].to_string(),
            }
        })
        .into_owned()
    };
    let text = pass(url, text);
    pass(import, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spine_doc::{Document, Run};
    use spine_epub::{Asset, Chapter, TocEntry};

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect()
    }

    fn chapter(href: &str, doc: Document) -> Chapter {
        Chapter::new(href, doc)
    }

    #[test]
    fn resolve_and_relative_are_inverse() {
        assert_eq!(resolve("text", "../images/a.png"), "images/a.png");
        assert_eq!(resolve("text", "./b.xhtml#x"), "text/b.xhtml#x");
        assert_eq!(relative("text", "images/a.png"), "../images/a.png");
        assert_eq!(relative("", "images/a.png"), "images/a.png");
        assert_eq!(relative("a/b", "a/c/d.png"), "../c/d.png");
    }

    #[test]
    fn retarget_keeps_fragments_and_skips_external_targets() {
        let m = map(&[("images/a.png", "images/b.png")]);
        assert_eq!(retarget("../images/a.png", "text", "text", &m).as_deref(), Some("../images/b.png"));
        assert_eq!(retarget("../images/a.png#x", "text", "text", &m).as_deref(), Some("../images/b.png#x"));
        assert_eq!(retarget("#top", "text", "text", &m), None);
        assert_eq!(retarget("https://example.com/a.png", "text", "text", &m), None);
        assert_eq!(retarget("data:image/png;base64,AAAA", "text", "text", &m), None);
        assert_eq!(retarget("mailto:a@b.c", "text", "text", &m), None);
        assert_eq!(retarget("/abs/a.png", "text", "text", &m), None);
        // An unmoved reference in an unmoved chapter needs no change.
        assert_eq!(retarget("../images/a.png", "text", "text", &HashMap::new()), None);
    }

    #[test]
    fn retarget_follows_a_referrer_that_moved_folders() {
        // The chapter moved from text/ to front/: "../images/a.png" still reaches the
        // same image from front/, so nothing changes.
        let m = map(&[("text/ch.xhtml", "front/ch.xhtml")]);
        assert_eq!(retarget("../images/a.png", "text", "front", &m), None);
        // A sibling chapter it linked to moved with it: the link stays a sibling link.
        let m = map(&[("text/ch.xhtml", "front/ch.xhtml"), ("text/next.xhtml", "front/next.xhtml")]);
        assert_eq!(retarget("next.xhtml", "text", "front", &m), None);
        assert_eq!(retarget("next.xhtml#s", "text", "front", &m), None);
        // A chapter that moved to another folder while its target stayed behind.
        let m = map(&[("text/ch.xhtml", "front/ch.xhtml")]);
        assert_eq!(retarget("other.xhtml", "text", "front", &m).as_deref(), Some("../text/other.xhtml"));
    }

    #[test]
    fn plans_a_chapter_rename_with_the_extension() {
        let project = Project {
            chapters: vec![chapter("text/a.xhtml", Document::default())],
            ..Project::default()
        };
        let moves = plan_moves(&project, &Node::Chapter("text/a.xhtml".into()), "intro").unwrap();
        assert_eq!(moves, vec![("text/a.xhtml".to_string(), "text/intro.xhtml".to_string())]);
        assert!(plan_moves(&project, &Node::Chapter("text/a.xhtml".into()), "a").unwrap().is_empty());
    }

    #[test]
    fn plans_refuse_bad_names_and_collisions_before_moving() {
        let project = Project {
            chapters: vec![chapter("text/a.xhtml", Document::default()), chapter("text/b.xhtml", Document::default())],
            ..Project::default()
        };
        let node = Node::Chapter("text/a.xhtml".into());
        assert!(plan_moves(&project, &node, "").is_err());
        assert!(plan_moves(&project, &node, "x/y").is_err());
        assert!(plan_moves(&project, &node, "has space").is_err());
        assert!(plan_moves(&project, &node, "b").unwrap_err().contains("already exists"));
    }

    #[test]
    fn folder_rename_moves_every_file_inside_it() {
        let project = Project {
            chapters: vec![chapter("text/a.xhtml", Document::default())],
            assets: vec![Asset::new("images/cover.png", vec![]), Asset::new("images/sub/x.png", vec![])],
            ..Project::default()
        };
        let mut moves = plan_moves(&project, &Node::Folder("OEBPS/images".into()), "pics").unwrap();
        moves.sort();
        assert_eq!(
            moves,
            vec![
                ("images/cover.png".to_string(), "pics/cover.png".to_string()),
                ("images/sub/x.png".to_string(), "pics/sub/x.png".to_string()),
            ]
        );
        assert!(plan_moves(&project, &Node::Generated("OEBPS/content.opf".into()), "x").is_err());
    }

    #[test]
    fn renaming_an_image_updates_chapter_sources_and_links() {
        let mut doc = Document::default();
        doc.blocks.push(Block::Image {
            src: "../images/a.png".into(),
            alt: String::new(),
            attrs: Vec::new(),
        });
        let mut link = Run::plain("see");
        link.marks.link = Some("../images/a.png".into());
        doc.blocks.push(Block::para(vec![link]));
        doc.blocks.push(Block::Raw("<svg><image xlink:href=\"../images/a.png\"/></svg>".into()));
        let mut project = Project {
            chapters: vec![chapter("text/c.xhtml", doc)],
            assets: vec![Asset::new("images/a.png", vec![1, 2, 3])],
            ..Project::default()
        };
        let moves = plan_moves(&project, &Node::Asset("images/a.png".into()), "b.png").unwrap();
        let changed = apply_moves(&mut project, &moves).unwrap();
        assert_eq!(changed, vec!["text/c.xhtml".to_string()]);
        let doc = &project.chapters[0].document;
        assert!(matches!(&doc.blocks[0], Block::Image { src, .. } if src == "../images/b.png"));
        let Block::Paragraph { runs, .. } = &doc.blocks[1] else { panic!() };
        assert_eq!(runs[0].marks.link.as_deref(), Some("../images/b.png"));
        assert!(matches!(&doc.blocks[2], Block::Raw(x) if x.contains("xlink:href=\"../images/b.png\"")));
        assert_eq!(project.assets[0].href, "images/b.png");
    }

    #[test]
    fn folder_rename_keeps_relative_links_between_moved_chapters() {
        let mut first = Document::default();
        let mut link = Run::plain("next");
        link.marks.link = Some("next.xhtml#top".into());
        first.blocks.push(Block::para(vec![link]));
        let mut second = Document::default();
        let mut back = Run::plain("back");
        back.marks.link = Some("../images/cover.png".into());
        second.blocks.push(Block::para(vec![back]));
        let mut project = Project {
            chapters: vec![chapter("text/one.xhtml", first), chapter("text/next.xhtml", second)],
            assets: vec![Asset::new("images/cover.png", vec![])],
            ..Project::default()
        };
        let mut moves = plan_moves(&project, &Node::Folder("OEBPS/text".into()), "story").unwrap();
        moves.sort();
        apply_moves(&mut project, &moves).unwrap();
        let Block::Paragraph { runs, .. } = &project.chapters[0].document.blocks[0] else { panic!() };
        assert_eq!(runs[0].marks.link.as_deref(), Some("next.xhtml#top"));
        let Block::Paragraph { runs, .. } = &project.chapters[1].document.blocks[0] else { panic!() };
        assert_eq!(runs[0].marks.link.as_deref(), Some("../images/cover.png"));
        assert_eq!(project.chapters[0].href, "story/one.xhtml");
    }

    #[test]
    fn chapter_rename_updates_toc_and_its_own_links_stay_valid() {
        let mut doc = Document::default();
        let mut link = Run::plain("me");
        link.marks.link = Some("a.xhtml#sec".into());
        doc.blocks.push(Block::para(vec![link]));
        let mut project = Project {
            chapters: vec![chapter("text/a.xhtml", doc)],
            toc: vec![TocEntry {
                label: "A".into(),
                href: "text/a.xhtml#sec".into(),
                children: Vec::new(),
            }],
            ..Project::default()
        };
        let moves = plan_moves(&project, &Node::Chapter("text/a.xhtml".into()), "b").unwrap();
        apply_moves(&mut project, &moves).unwrap();
        assert_eq!(project.toc[0].href, "text/b.xhtml#sec");
        let Block::Paragraph { runs, .. } = &project.chapters[0].document.blocks[0] else { panic!() };
        assert_eq!(runs[0].marks.link.as_deref(), Some("b.xhtml#sec"));
    }

    #[test]
    fn links_inside_table_cells_follow_a_chapter_rename() {
        let mut doc = Document::default();
        let mut link = Run::plain("me");
        link.marks.link = Some("a.xhtml#sec".into());
        doc.blocks.push(Block::GroupStart { tag: "table".into(), attrs: Vec::new() });
        doc.blocks.push(Block::GroupStart { tag: "tr".into(), attrs: Vec::new() });
        doc.blocks.push(Block::Cell { header: false, runs: vec![link], attrs: Vec::new() });
        doc.blocks.push(Block::GroupEnd { tag: "tr".into() });
        doc.blocks.push(Block::GroupEnd { tag: "table".into() });
        let mut project = Project {
            chapters: vec![chapter("text/a.xhtml", doc)],
            ..Project::default()
        };
        let moves = plan_moves(&project, &Node::Chapter("text/a.xhtml".into()), "b").unwrap();
        apply_moves(&mut project, &moves).unwrap();
        let Block::Cell { runs, .. } = &project.chapters[0].document.blocks[2] else { panic!() };
        assert_eq!(runs[0].marks.link.as_deref(), Some("b.xhtml#sec"));
    }

    #[test]
    fn css_urls_and_imports_follow_the_file_and_its_targets() {
        let mut project = Project {
            chapters: vec![chapter("text/c.xhtml", Document::default())],
            assets: vec![
                Asset::new("styles/book.css", b"@import \"base.css\";\nbody { background: url('../images/bg.png'); }".to_vec()),
                Asset::new("styles/base.css", b"p { }".to_vec()),
                Asset::new("images/bg.png", vec![]),
            ],
            stylesheets: vec!["styles/book.css".into()],
            ..Project::default()
        };
        let mut moves = plan_moves(&project, &Node::Folder("OEBPS/styles".into()), "theme").unwrap();
        moves.extend(plan_moves(&project, &Node::Asset("images/bg.png".into()), "pic.png").unwrap());
        moves.sort();
        let changed = apply_moves(&mut project, &moves).unwrap();
        assert!(changed.contains(&"theme/book.css".to_string()));
        let css_bytes = project.assets.iter().find(|a| a.href == "theme/book.css").unwrap().bytes().unwrap().into_owned();
        let css = std::str::from_utf8(&css_bytes).unwrap();
        assert!(css.contains("@import \"base.css\""));
        assert!(css.contains("url('../images/pic.png')"));
        assert_eq!(project.stylesheets, vec!["theme/book.css".to_string()]);
    }

    #[test]
    fn smil_references_follow_renamed_chapters_audio_and_the_smil_itself() {
        let smil = br#"<smil><body><seq><par><text src="../text/c.xhtml#p1"/><audio src="../audio/a.mp3#t=0,1"/></par></seq></body></smil>"#;
        let mut project = Project {
            chapters: vec![chapter("text/c.xhtml", Document::default())],
            assets: vec![
                Asset::new("media/c1.smil", smil.to_vec()),
                Asset::new("audio/a.mp3", vec![]),
            ],
            ..Project::default()
        };
        let mut moves = plan_moves(&project, &Node::Chapter("text/c.xhtml".into()), "intro").unwrap();
        moves.extend(plan_moves(&project, &Node::Asset("audio/a.mp3".into()), "b.mp3").unwrap());
        moves.extend(plan_moves(&project, &Node::Asset("media/c1.smil".into()), "intro.smil").unwrap());
        apply_moves(&mut project, &moves).unwrap();
        let bytes = project.assets.iter().find(|a| a.href == "media/intro.smil").unwrap().bytes().unwrap().into_owned();
        let text = std::str::from_utf8(&bytes).unwrap();
        assert!(text.contains(r#"src="../text/intro.xhtml#p1""#), "{text}");
        assert!(text.contains(r#"src="../audio/b.mp3#t=0,1""#), "{text}");
    }

    #[test]
    fn swapping_two_names_works() {
        let mut project = Project {
            chapters: vec![chapter("text/a.xhtml", Document::default()), chapter("text/b.xhtml", Document::default())],
            ..Project::default()
        };
        let moves = vec![
            ("text/a.xhtml".to_string(), "text/b.xhtml".to_string()),
            ("text/b.xhtml".to_string(), "text/a.xhtml".to_string()),
        ];
        // Planning refuses this (the targets are taken), but the move itself must not
        // collide: each file goes through a temporary name.
        apply_moves(&mut project, &moves).unwrap();
        let hrefs: Vec<&str> = project.chapters.iter().map(|c| c.href.as_str()).collect();
        assert_eq!(hrefs, vec!["text/b.xhtml", "text/a.xhtml"]);
    }
}
