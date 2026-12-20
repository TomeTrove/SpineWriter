//! The explorer tree: every file of the EPUB zip as nested folders, flattened into
//! the rows the sidebar shows. Folders come first, as in VS Code; files keep their
//! order, so chapters stay in reading order inside `OEBPS/text`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use spine_epub::Project;

/// What a row stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A folder, identified by its zip path, e.g. `OEBPS/text`.
    Folder(String),
    /// A chapter, identified by its href relative to `OEBPS/`.
    Chapter(String),
    /// Any other book file, identified by its href relative to `OEBPS/`.
    Asset(String),
    /// A file the package writes itself, identified by its zip path, e.g. `OEBPS/content.opf`.
    Generated(String),
}

/// The kind of file a row shows, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Folder,
    Xhtml,
    Css,
    Image,
    Font,
    Opf,
    Ncx,
    Xml,
    Text,
    Other,
}

impl Icon {
    /// Whether a file with this icon is plain text that can be edited as source.
    pub fn is_text(self) -> bool {
        matches!(self, Icon::Css | Icon::Opf | Icon::Ncx | Icon::Xml | Icon::Text)
    }
}

/// The icon for a file, from its extension.
pub fn icon_for(name: &str) -> Icon {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("xhtml" | "html" | "htm") => Icon::Xhtml,
        Some("css") => Icon::Css,
        Some("png" | "jpg" | "jpeg" | "gif" | "svg" | "webp") => Icon::Image,
        Some("ttf" | "otf" | "woff" | "woff2") => Icon::Font,
        Some("opf") => Icon::Opf,
        Some("ncx") => Icon::Ncx,
        Some("xml" | "smil") => Icon::Xml,
        Some("txt" | "md" | "markdown" | "vtt" | "json" | "js" | "csv") => Icon::Text,
        _ => Icon::Other,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: usize,
    pub label: String,
    pub node: Node,
    pub icon: Icon,
    /// `Some(expanded)` for folders, `None` for files.
    pub expanded: Option<bool>,
}

/// A folder in the tree: its subfolders by name, and its files in the order they were added.
#[derive(Default)]
struct Dir {
    /// Zip path of the folder, e.g. `OEBPS/text`. Empty for the root.
    path: String,
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, Node)>,
}

impl Dir {
    /// Inserts the file at `parts` below this folder, creating its folders on the way.
    fn insert(&mut self, parts: &[&str], node: Node) {
        let Some((name, rest)) = parts.split_first() else {
            return;
        };
        if rest.is_empty() {
            self.files.push(((*name).to_string(), node));
        } else {
            self.subdir(name).insert(rest, node);
        }
    }

    /// Inserts a folder, and any folders above it, without a file. Existing folders are reused.
    fn insert_dir(&mut self, parts: &[&str]) {
        if let Some((name, rest)) = parts.split_first() {
            self.subdir(name).insert_dir(rest);
        }
    }

    /// The subfolder called `name`, created if it is not there yet.
    fn subdir(&mut self, name: &str) -> &mut Dir {
        if !self.dirs.contains_key(name) {
            let path = if self.path.is_empty() {
                name.to_string()
            } else {
                format!("{}/{name}", self.path)
            };
            self.dirs.insert(name.to_string(), Dir { path, ..Dir::default() });
        }
        self.dirs.get_mut(name).expect("inserted above")
    }
}

/// Builds the rows for `project`: the zip as it is exported, laid out as a tree.
/// Folders listed in `collapsed` (by zip path) show no children. `empty_folders` are
/// folders the user made that hold no file yet; they show up but are not in the zip.
pub fn rows(project: &Project, collapsed: &HashSet<String>, empty_folders: &BTreeSet<String>) -> Vec<Row> {
    let mut top = Dir::default();
    top.insert(&["mimetype"], Node::Generated("mimetype".into()));
    top.insert(
        &["META-INF", "container.xml"],
        Node::Generated("META-INF/container.xml".into()),
    );
    for name in ["content.opf", "nav.xhtml", "toc.ncx"] {
        top.insert(&["OEBPS", name], Node::Generated(format!("OEBPS/{name}")));
    }
    for chapter in &project.chapters {
        let zip = format!("OEBPS/{}", chapter.href);
        let parts: Vec<&str> = zip.split('/').collect();
        top.insert(&parts, Node::Chapter(chapter.href.clone()));
    }
    for asset in &project.assets {
        let zip = format!("OEBPS/{}", asset.href);
        let parts: Vec<&str> = zip.split('/').collect();
        top.insert(&parts, Node::Asset(asset.href.clone()));
    }
    for folder in empty_folders {
        let parts: Vec<&str> = folder.split('/').collect();
        top.insert_dir(&parts);
    }
    let mut out = Vec::new();
    flatten(&top, 0, collapsed, &mut out);
    out
}

/// Folders first, by name ignoring case; then files in the order they were added.
fn flatten(dir: &Dir, depth: usize, collapsed: &HashSet<String>, out: &mut Vec<Row>) {
    let mut subdirs: Vec<(&String, &Dir)> = dir.dirs.iter().collect();
    subdirs.sort_by_cached_key(|(name, _)| name.to_lowercase());
    for (name, sub) in subdirs {
        let expanded = !collapsed.contains(&sub.path);
        out.push(Row {
            depth,
            label: name.clone(),
            node: Node::Folder(sub.path.clone()),
            icon: Icon::Folder,
            expanded: Some(expanded),
        });
        if expanded {
            flatten(sub, depth + 1, collapsed, out);
        }
    }
    for (name, node) in &dir.files {
        out.push(Row {
            depth,
            label: name.clone(),
            node: node.clone(),
            icon: icon_for(name),
            expanded: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spine_doc::Document;
    use spine_epub::{Asset, Chapter};

    fn chapter(href: &str) -> Chapter {
        Chapter {
            href: href.into(),
            linear: true,
            document: Document::default(),
        }
    }

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.label.as_str()).collect()
    }

    #[test]
    fn shows_the_zip_layout_with_folders_first() {
        let project = Project {
            chapters: vec![chapter("text/b.xhtml"), chapter("text/a.xhtml")],
            assets: vec![Asset::new("images/cover.png", vec![])],
            ..Project::default()
        };
        let rows = rows(&project, &HashSet::new(), &BTreeSet::new());
        assert_eq!(
            labels(&rows),
            [
                "META-INF",
                "container.xml",
                "OEBPS",
                "images",
                "cover.png",
                "text",
                "b.xhtml",
                "a.xhtml",
                "content.opf",
                "nav.xhtml",
                "toc.ncx",
                "mimetype",
            ]
        );
        assert_eq!(rows[2].depth, 0);
        assert_eq!(rows[5].node, Node::Folder("OEBPS/text".into()));
        assert_eq!(rows[6].node, Node::Chapter("text/b.xhtml".into()));
        assert_eq!(rows[6].depth, 2);
    }

    #[test]
    fn collapsed_folder_hides_children() {
        let project = Project {
            chapters: vec![chapter("text/a.xhtml")],
            ..Project::default()
        };
        let collapsed: HashSet<String> = ["OEBPS/text".to_string()].into_iter().collect();
        let rows = rows(&project, &collapsed, &BTreeSet::new());
        let text = rows.iter().find(|r| r.label == "text").unwrap();
        assert_eq!(text.expanded, Some(false));
        assert!(!labels(&rows).contains(&"a.xhtml"));
    }

    #[test]
    fn empty_folder_shows_once_and_nests_under_its_parents() {
        let project = Project {
            chapters: vec![chapter("text/a.xhtml")],
            ..Project::default()
        };
        let empty: BTreeSet<String> = ["OEBPS/text", "OEBPS/drafts/notes"]
            .into_iter()
            .map(String::from)
            .collect();
        let rows = rows(&project, &HashSet::new(), &empty);
        // "text" already exists from the chapter, so it is not listed twice.
        assert_eq!(rows.iter().filter(|r| r.label == "text").count(), 1);
        let drafts = rows.iter().find(|r| r.label == "drafts").unwrap();
        assert_eq!(drafts.node, Node::Folder("OEBPS/drafts".into()));
        assert_eq!(drafts.depth, 1);
        let notes = rows.iter().find(|r| r.label == "notes").unwrap();
        assert_eq!(notes.node, Node::Folder("OEBPS/drafts/notes".into()));
        assert_eq!(notes.depth, 2);
        assert_eq!(notes.expanded, Some(true));
    }

    #[test]
    fn generated_files_are_marked_and_icons_follow_extensions() {
        let rows = rows(&Project::default(), &HashSet::new(), &BTreeSet::new());
        let opf = rows.iter().find(|r| r.label == "content.opf").unwrap();
        assert_eq!(opf.node, Node::Generated("OEBPS/content.opf".into()));
        assert_eq!(opf.icon, Icon::Opf);
        assert_eq!(icon_for("cover.PNG"), Icon::Image);
        assert_eq!(icon_for("ch1.xhtml"), Icon::Xhtml);
        assert_eq!(icon_for("book.css"), Icon::Css);
        assert_eq!(icon_for("LICENSE"), Icon::Other);
        assert_eq!(icon_for("clip.smil"), Icon::Xml);
        assert_eq!(icon_for("captions.vtt"), Icon::Text);
        assert!(icon_for("clip.SMIL").is_text());
        assert!(icon_for("captions.vtt").is_text());
        assert!(Icon::Css.is_text());
        assert!(!Icon::Image.is_text());
    }
}
