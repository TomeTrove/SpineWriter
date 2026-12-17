//! The explorer tree: every file of the EPUB zip as nested folders, flattened into
//! the rows the sidebar shows. Folders come first, as in VS Code; files keep their
//! order, so chapters stay in reading order inside `OEBPS/text`.

use std::collections::{BTreeSet, HashSet};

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
        Some("xml") => Icon::Xml,
        Some("txt" | "md") => Icon::Text,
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

enum Entry {
    Dir { name: String, path: String, children: Vec<Entry> },
    File { name: String, node: Node },
}

/// Inserts the file at `parts` below `parent` (a zip path, empty at the root),
/// creating its folders on the way.
fn insert(children: &mut Vec<Entry>, parent: &str, parts: &[&str], node: Node) {
    let (name, rest) = parts.split_first().expect("a path has at least one part");
    if rest.is_empty() {
        children.push(Entry::File {
            name: (*name).to_string(),
            node,
        });
        return;
    }
    let path = if parent.is_empty() {
        (*name).to_string()
    } else {
        format!("{parent}/{name}")
    };
    let index = children.iter().position(
        |e| matches!(e, Entry::Dir { name: n, .. } if n == name),
    );
    let index = match index {
        Some(i) => i,
        None => {
            children.push(Entry::Dir {
                name: (*name).to_string(),
                path: path.clone(),
                children: Vec::new(),
            });
            children.len() - 1
        }
    };
    if let Entry::Dir { children, .. } = &mut children[index] {
        insert(children, &path, rest, node);
    }
}

/// Folders before files, folders by name, files in the order they were inserted.
fn order(entries: &mut [Entry]) {
    entries.sort_by(|a, b| match (a, b) {
        (Entry::Dir { name: x, .. }, Entry::Dir { name: y, .. }) => {
            x.to_lowercase().cmp(&y.to_lowercase())
        }
        (Entry::Dir { .. }, Entry::File { .. }) => std::cmp::Ordering::Less,
        (Entry::File { .. }, Entry::Dir { .. }) => std::cmp::Ordering::Greater,
        (Entry::File { .. }, Entry::File { .. }) => std::cmp::Ordering::Equal,
    });
    for entry in entries {
        if let Entry::Dir { children, .. } = entry {
            order(children);
        }
    }
}

/// Inserts a folder, and any folders above it, without a file. Existing folders are reused.
fn insert_dir(children: &mut Vec<Entry>, parent: &str, parts: &[&str]) {
    let Some((name, rest)) = parts.split_first() else {
        return;
    };
    let path = if parent.is_empty() {
        (*name).to_string()
    } else {
        format!("{parent}/{name}")
    };
    let index = match children
        .iter()
        .position(|e| matches!(e, Entry::Dir { name: n, .. } if n == name))
    {
        Some(i) => i,
        None => {
            children.push(Entry::Dir {
                name: (*name).to_string(),
                path: path.clone(),
                children: Vec::new(),
            });
            children.len() - 1
        }
    };
    if let Entry::Dir { children, .. } = &mut children[index] {
        insert_dir(children, &path, rest);
    }
}

/// Builds the rows for `project`: the zip as it is exported, laid out as a tree.
/// Folders listed in `collapsed` (by zip path) show no children. `empty_folders` are
/// folders the user made that hold no file yet; they show up but are not in the zip.
pub fn rows(project: &Project, collapsed: &HashSet<String>, empty_folders: &BTreeSet<String>) -> Vec<Row> {
    let mut top = Vec::new();
    insert(&mut top, "", &["mimetype"], Node::Generated("mimetype".into()));
    insert(
        &mut top,
        "",
        &["META-INF", "container.xml"],
        Node::Generated("META-INF/container.xml".into()),
    );
    for name in ["content.opf", "nav.xhtml", "toc.ncx"] {
        insert(&mut top, "", &["OEBPS", name], Node::Generated(format!("OEBPS/{name}")));
    }
    for chapter in &project.chapters {
        let zip = format!("OEBPS/{}", chapter.href);
        let parts: Vec<&str> = zip.split('/').collect();
        insert(&mut top, "", &parts, Node::Chapter(chapter.href.clone()));
    }
    for asset in &project.assets {
        let zip = format!("OEBPS/{}", asset.href);
        let parts: Vec<&str> = zip.split('/').collect();
        insert(&mut top, "", &parts, Node::Asset(asset.href.clone()));
    }
    for folder in empty_folders {
        let parts: Vec<&str> = folder.split('/').collect();
        insert_dir(&mut top, "", &parts);
    }
    order(&mut top);
    let mut out = Vec::new();
    flatten(&top, 0, collapsed, &mut out);
    out
}

fn flatten(entries: &[Entry], depth: usize, collapsed: &HashSet<String>, out: &mut Vec<Row>) {
    for entry in entries {
        match entry {
            Entry::File { name, node } => out.push(Row {
                depth,
                label: name.clone(),
                node: node.clone(),
                icon: icon_for(name),
                expanded: None,
            }),
            Entry::Dir { name, path, children } => {
                let expanded = !collapsed.contains(path);
                out.push(Row {
                    depth,
                    label: name.clone(),
                    node: Node::Folder(path.clone()),
                    icon: Icon::Folder,
                    expanded: Some(expanded),
                });
                if expanded {
                    flatten(children, depth + 1, collapsed, out);
                }
            }
        }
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
        assert!(Icon::Css.is_text());
        assert!(!Icon::Image.is_text());
    }
}
