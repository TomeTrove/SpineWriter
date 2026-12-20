//! The scripts folder: where scripts are kept, which ones there are, and the text a
//! new script starts from.
//!
//! A script is identified by its path in the folder, with `/` between the folders:
//! `tidy.rhai` is a single-file script, and `tidy/main.rhai` is the main file of the
//! package `tidy`. A package is a folder with a `main.rhai` in it; the other `.rhai`
//! files in the folder, and in its subfolders, are the package's helpers, which scripts
//! import by name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use spine_script::Library;

/// Where scripts live: `scripts` inside the config folder.
pub fn dir() -> Option<PathBuf> {
    crate::prefs::config_dir().map(|dir| dir.join("scripts"))
}

/// The file every package runs from.
pub const MAIN: &str = "main.rhai";

/// Folders deeper than this inside the scripts folder are not searched.
const MAX_DEPTH: usize = 8;
/// Largest script an import may load, in bytes.
const MAX_FILE_BYTES: u64 = 1 << 20;
/// Most script text one run may load, in bytes.
const MAX_TOTAL_BYTES: u64 = 16 << 20;
/// Most scripts one run may load.
const MAX_FILES: usize = 2_000;
/// Most folders a script id may name, counting its file.
const MAX_ID_PARTS: usize = 4;

/// Whether `name` is a plain script file name: `something.rhai`, with no folder part.
pub fn is_script_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() > ".rhai".len()
        && name.ends_with(".rhai")
        && !name.contains(['/', '\\'])
        && !name.starts_with('.')
}

/// Whether `name` can name a package folder or a folder inside one.
pub fn is_folder_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}

/// Whether `id` is a script id: folders separated by `/`, then a script file name.
pub fn is_script_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('/').collect();
    if parts.len() > MAX_ID_PARTS {
        return false;
    }
    match parts.split_last() {
        Some((file, folders)) => folders.iter().all(|f| is_folder_name(f)) && is_script_name(file),
        None => false,
    }
}

/// The id of a script file in the scripts folder, or `None` for a path outside it.
pub fn id_of(path: &Path) -> Option<String> {
    let rel = path.strip_prefix(dir()?).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The script a Run button starts for a file: its package's main file for a file inside a
/// package, and the file itself for a single script.
pub fn run_id_for(id: &str) -> String {
    match id.split_once('/') {
        Some((package, _)) => format!("{package}/{MAIN}"),
        None => id.to_string(),
    }
}

/// The script an id given by a caller means: an id as it is, or, for a bare package
/// name, that package's main file.
pub fn resolve_run(name: &str) -> String {
    if name.to_ascii_lowercase().ends_with(EXTENSION) {
        name.to_string()
    } else {
        format!("{name}/{MAIN}")
    }
}

/// One entry of the Scripts panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A single-file script, by its id.
    Script(String),
    /// A package: its name, and the ids of its `.rhai` files, main file first.
    Package { name: String, files: Vec<String> },
}

impl Item {
    /// The name shown for the entry.
    pub fn name(&self) -> &str {
        match self {
            Item::Script(id) => id,
            Item::Package { name, .. } => name,
        }
    }
}

/// The entries of the scripts folder, sorted without regard to case. A missing folder
/// has none. Hidden entries and links are skipped, and a folder without a `main.rhai`
/// is not a package.
pub fn tree(dir: &Path) -> Vec<Item> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else { continue };
        if kind.is_file() && is_script_name(&name) {
            items.push(Item::Script(name));
        } else if kind.is_dir() && is_folder_name(&name) && entry.path().join(MAIN).is_file() {
            let mut files = Vec::new();
            rhai_files(&entry.path(), &name, 1, &mut files);
            // The main file comes first; the rest keep their order.
            let main = format!("{name}/{MAIN}");
            files.retain(|f| *f != main);
            files.insert(0, main);
            items.push(Item::Package { name, files });
        }
    }
    items.sort_by_key(|item| item.name().to_lowercase());
    items
}

/// Every `.rhai` file below `folder`, as ids that start with `prefix`.
fn rhai_files(folder: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) {
    if depth > MAX_DEPTH {
        return;
    }
    let mut entries: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else { continue };
        let id = format!("{prefix}/{name}");
        if kind.is_dir() && is_folder_name(&name) {
            rhai_files(&entry.path(), &id, depth + 1, out);
        } else if kind.is_file() && is_script_name(&name) {
            out.push(id);
        }
    }
}

/// Every script id in `dir`: the single scripts, and the files of each package.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for item in tree(dir) {
        match item {
            Item::Script(id) => names.push(id),
            Item::Package { files, .. } => names.extend(files),
        }
    }
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// The file names (not folders) directly in `folder`.
fn names_in(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

/// Every script in the folder, read now, for the imports of one run. Files that are
/// too large, unreadable, or past the limits are left out.
pub fn snapshot(dir: &Path) -> Library {
    let mut files = HashMap::new();
    let mut total = 0u64;
    collect_sources(dir, "", 0, &mut files, &mut total);
    Library { files }
}

fn collect_sources(folder: &Path, prefix: &str, depth: usize, files: &mut HashMap<String, String>, total: &mut u64) {
    if depth > MAX_DEPTH {
        return;
    }
    let mut entries: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let id = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        if kind.is_dir() {
            collect_sources(&entry.path(), &id, depth + 1, files, total);
        } else if kind.is_file() && is_script_name(&name) {
            if files.len() >= MAX_FILES {
                return;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.len() > MAX_FILE_BYTES || *total + meta.len() > MAX_TOTAL_BYTES {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            *total += meta.len();
            files.insert(id, text);
        }
    }
}

/// A file name for a new script that is not among `existing`: `new-script.rhai`,
/// then `new-script-2.rhai`, and so on.
pub fn new_name(existing: &[String]) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 { "new-script.rhai".to_string() } else { format!("new-script-{n}.rhai") };
        if !existing.contains(&name) {
            return name;
        }
        n += 1;
    }
}

/// The extension every script has. It is not editable in a rename.
pub const EXTENSION: &str = ".rhai";

/// The name without its `.rhai` extension (`tidy.rhai` gives `tidy`).
pub fn stem_of(name: &str) -> &str {
    match name.len().checked_sub(EXTENSION.len()).and_then(|i| name.get(i..)) {
        Some(tail) if tail.eq_ignore_ascii_case(EXTENSION) => &name[..name.len() - EXTENSION.len()],
        _ => name,
    }
}

/// The part of a typed name that becomes the new name: a `.rhai` at its end is dropped,
/// and a name that cannot be a file name is refused.
fn typed_stem(typed: &str) -> Result<&str, String> {
    let stem = stem_of(typed.trim());
    if stem.is_empty() {
        return Err("The name is empty".into());
    }
    if stem.starts_with('.') {
        return Err("A name cannot start with a dot".into());
    }
    if stem.ends_with('.') || stem.ends_with(' ') {
        return Err("A name cannot end with a dot or a space".into());
    }
    if stem.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("A name cannot contain / \\ : * ? \" < > |".into());
    }
    Ok(stem)
}

/// Splits an id into its folder (`""` at the top) and its file name.
fn split_id(id: &str) -> (&str, &str) {
    id.rsplit_once('/').unwrap_or(("", id))
}

/// Renames the script `old` (an id) in `dir`. `typed` is the stem the user wrote; a
/// `.rhai` at its end is dropped, so the extension cannot be changed or doubled. The
/// script stays in its folder. Returns the new id. Refused: an empty stem, a leading or
/// trailing dot or space, characters a file name cannot hold, a name another file in
/// the folder already has, and the main file of a package (its name is fixed).
pub fn rename(dir: &Path, old: &str, typed: &str) -> Result<String, String> {
    let stem = typed_stem(typed)?;
    let (folder, file) = split_id(old);
    if folder.find('/').is_none() && !folder.is_empty() && file == MAIN {
        return Err(format!("{MAIN} is the main file of its package and keeps its name"));
    }
    let new_file = format!("{stem}{EXTENSION}");
    if !is_script_name(&new_file) {
        return Err(format!("{new_file} is not a valid script name"));
    }
    let new = if folder.is_empty() { new_file.clone() } else { format!("{folder}/{new_file}") };
    if new == old {
        return Ok(new);
    }
    if !dir.join(old).is_file() {
        return Err(format!("{old} no longer exists"));
    }
    // Another file with the same name (in any letter case) blocks the rename. The old
    // file itself may change only its case.
    let folder_path = if folder.is_empty() { dir.to_path_buf() } else { dir.join(folder) };
    if names_in(&folder_path).iter().any(|n| n.eq_ignore_ascii_case(&new_file) && n != file) {
        return Err(format!("{new_file} already exists"));
    }
    std::fs::rename(dir.join(old), dir.join(&new)).map_err(|err| format!("Could not rename {old}: {err}"))?;
    Ok(new)
}

/// Renames the package folder `old` in `dir`. Refused: the same name rules as a script,
/// and a name a single script or another package already has.
pub fn rename_package(dir: &Path, old: &str, typed: &str) -> Result<String, String> {
    let stem = typed_stem(typed)?;
    if !is_folder_name(stem) {
        return Err(format!("{stem} is not a valid package name"));
    }
    if stem == old {
        return Ok(old.to_string());
    }
    if !dir.join(old).is_dir() {
        return Err(format!("{old} no longer exists"));
    }
    let taken = tree(dir).iter().any(|item| {
        let name = item.name();
        name.eq_ignore_ascii_case(stem) && name != old
    });
    if taken || dir.join(format!("{stem}{EXTENSION}")).exists() {
        return Err(format!("{stem} already exists"));
    }
    std::fs::rename(dir.join(old), dir.join(stem)).map_err(|err| format!("Could not rename {old}: {err}"))?;
    Ok(stem.to_string())
}

/// Makes a new package folder with a main file and a helper, and returns its name.
pub fn new_package(dir: &Path) -> Result<String, String> {
    let existing: Vec<String> = tree(dir).iter().map(|i| i.name().to_lowercase()).collect();
    let mut n = 1;
    let name = loop {
        let candidate = if n == 1 { "new-package".to_string() } else { format!("new-package-{n}") };
        if !existing.contains(&candidate) {
            break candidate;
        }
        n += 1;
    };
    let folder = dir.join(&name);
    std::fs::create_dir_all(&folder).map_err(|err| format!("Could not create {}: {err}", folder.display()))?;
    std::fs::write(folder.join(MAIN), PACKAGE_MAIN).map_err(|err| format!("Could not create {name}: {err}"))?;
    std::fs::write(folder.join("helpers.rhai"), PACKAGE_HELPERS)
        .map_err(|err| format!("Could not create {name}: {err}"))?;
    Ok(name)
}

/// Makes a new script file in the package folder `package`, and returns its id.
pub fn new_package_file(dir: &Path, package: &str) -> Result<String, String> {
    let folder = dir.join(package);
    if !folder.is_dir() {
        return Err(format!("{package} is not a package"));
    }
    let name = new_name(&names_in(&folder));
    std::fs::write(folder.join(&name), PACKAGE_FILE).map_err(|err| format!("Could not create {name}: {err}"))?;
    Ok(format!("{package}/{name}"))
}

/// What a new script contains: the API in brief, and a small example.
pub const TEMPLATE: &str = r#"// A SpineWriter script. It changes the open book, which is left unsaved:
// save the book yourself when the script has done what you wanted.
//
// Paths are relative to the book's OEBPS folder, as the file browser shows them:
//   "text/chapter-1.xhtml", "images/cover.png"
//
// Files
//   files()                       every file, as #{path, kind}: "chapter", "asset",
//                                 "nav" (nav.xhtml, toc.ncx) or "package" (content.opf)
//   exists(path)                  true or false
//   read_text(path)               the file as text (a chapter as its XHTML)
//   write_text(path, text)        replace a file's content
//   read_base64(path)             the file's bytes as base64 (any file)
//   write_base64(path, data)      replace the file's bytes from base64
//   create(path, text)            new chapter if the name ends in .xhtml, otherwise a new asset
//   copy(from, to)  move(from, to)  delete(path)
//   move_chapter(path, position)  change a chapter's place in reading order
//
// Contents of a chapter (blocks are numbered from 0, as blocks(path) lists them)
//   blocks(path)                  #{kind, level, text} for each block
//   set_block_text(path, n, text)
//   insert_block(path, n, kind, text)   kind: paragraph, heading1..heading6, quote, code
//   delete_block(path, n)
//   replace_text(path, from, to)  returns how many matches changed
//   replace_regex(path, pattern, to)  returns how many matches changed (to may use $1)
//
// Book
//   meta()                        map of title, authors, language, publisher, ...
//   set_meta(field, value)        authors are separated by semicolons
//
// Output and timing
//   print(text)                   a line in the Output panel
//   sleep(ms)                     pause, so changes can be watched as they happen
//
// Asking the user
//   ask(question)  ask(question, default)     text; returns what was typed
//   ask_number(question)  ask_number(question, default)   a number
//   confirm(question)             yes or no; returns true or false
//   choose(question, options)     one of a list of text; returns the choice
//
// Example: put a note at the top of every chapter.
for file in files() {
    if file.kind == "chapter" {
        insert_block(file.path, 0, "paragraph", "Draft: " + file.path);
        print("Marked " + file.path);
    }
}
"#;

/// The main file of a new package.
pub const PACKAGE_MAIN: &str = r#"// The main file of this package: it runs when you start the package.
// The other files in this folder are its helpers. Import one by its name, without
// the .rhai, and call its functions as name::function():
import "./helpers" as h;

// IMPORTED is true when another script imports this file, and false when it is run.
// Code that should only run when started goes inside this check.
if !IMPORTED {
    print(h::greeting());
}
"#;

/// A helper file of a new package.
pub const PACKAGE_HELPERS: &str = r#"// Helpers for main.rhai. Every function here can be called from a script that imports
// this file. Top-level code here runs when the file is first imported.
fn greeting() {
    "Hello from the package"
}
"#;

/// A helper file added to a package.
pub const PACKAGE_FILE: &str = "// A helper file of this package. Import it from main.rhai by its name, without .rhai.\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spinewriter-scripts-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_rhai_files_are_scripts() {
        assert!(is_script_name("tidy.rhai"));
        assert!(!is_script_name(".rhai"));
        assert!(!is_script_name("notes.txt"));
        assert!(!is_script_name("sub/tidy.rhai"));
        assert!(!is_script_name(".hidden.rhai"));
    }

    #[test]
    fn script_ids_are_folders_then_a_script() {
        assert!(is_script_id("tidy.rhai"));
        assert!(is_script_id("tidy/main.rhai"));
        assert!(is_script_id("tidy/sub/util.rhai"));
        assert!(!is_script_id("tidy/../x.rhai"));
        assert!(!is_script_id("tidy/.hidden/x.rhai"));
        assert!(!is_script_id("tidy/main.txt"));
        assert!(!is_script_id("a/b/c/d/e.rhai"));
        assert!(!is_script_id("/abs.rhai"));
        assert!(!is_script_id("tidy"));
    }

    #[test]
    fn a_run_of_a_package_file_starts_its_main_file() {
        assert_eq!(run_id_for("tidy/util.rhai"), "tidy/main.rhai");
        assert_eq!(run_id_for("tidy/sub/x.rhai"), "tidy/main.rhai");
        assert_eq!(run_id_for("tidy.rhai"), "tidy.rhai");
        assert_eq!(resolve_run("tidy"), "tidy/main.rhai");
        assert_eq!(resolve_run("tidy.rhai"), "tidy.rhai");
    }

    #[test]
    fn listing_shows_scripts_and_packages_and_skips_other_files() {
        let dir = temp_dir("list");
        std::fs::write(dir.join("Zeta.rhai"), "").unwrap();
        std::fs::write(dir.join("alpha.rhai"), "").unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        std::fs::create_dir(dir.join("nomain")).unwrap();
        std::fs::write(dir.join("nomain/x.rhai"), "").unwrap();
        std::fs::create_dir(dir.join("tidy")).unwrap();
        std::fs::write(dir.join("tidy/util.rhai"), "").unwrap();
        std::fs::write(dir.join("tidy/main.rhai"), "").unwrap();
        std::fs::create_dir(dir.join("tidy/sub")).unwrap();
        std::fs::write(dir.join("tidy/sub/deep.rhai"), "").unwrap();
        assert_eq!(
            list(&dir),
            vec!["alpha.rhai", "tidy/main.rhai", "tidy/sub/deep.rhai", "tidy/util.rhai", "Zeta.rhai"]
        );
        let items = tree(&dir);
        assert_eq!(items.iter().map(|i| i.name()).collect::<Vec<_>>(), ["alpha.rhai", "tidy", "Zeta.rhai"]);
        match &items[1] {
            Item::Package { files, .. } => assert_eq!(files[0], "tidy/main.rhai"),
            other => panic!("expected a package, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_has_no_scripts() {
        assert!(list(Path::new("definitely/not/a/real/folder")).is_empty());
        assert!(tree(Path::new("definitely/not/a/real/folder")).is_empty());
    }

    #[test]
    fn snapshot_holds_the_scripts_it_can_import() {
        let dir = temp_dir("snapshot");
        std::fs::create_dir_all(dir.join("pkg")).unwrap();
        std::fs::write(dir.join("pkg/main.rhai"), "fn a() {}").unwrap();
        std::fs::write(dir.join("single.rhai"), "fn b() {}").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a script").unwrap();
        std::fs::write(dir.join(".hidden.rhai"), "").unwrap();
        std::fs::write(dir.join("big.rhai"), vec![b'x'; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        let lib = snapshot(&dir);
        assert_eq!(lib.files.get("pkg/main.rhai").map(String::as_str), Some("fn a() {}"));
        assert_eq!(lib.files.get("single.rhai").map(String::as_str), Some("fn b() {}"));
        assert!(!lib.files.contains_key("notes.txt"));
        assert!(!lib.files.contains_key(".hidden.rhai"));
        assert!(!lib.files.contains_key("big.rhai"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_names_skip_the_ones_taken() {
        assert_eq!(new_name(&[]), "new-script.rhai");
        let taken = vec!["new-script.rhai".to_string()];
        assert_eq!(new_name(&taken), "new-script-2.rhai");
        let taken = vec!["new-script.rhai".to_string(), "new-script-2.rhai".to_string()];
        assert_eq!(new_name(&taken), "new-script-3.rhai");
    }

    #[test]
    fn a_new_package_has_a_main_file_that_compiles() {
        let dir = temp_dir("new-package");
        let name = new_package(&dir).unwrap();
        assert_eq!(name, "new-package");
        assert_eq!(new_package(&dir).unwrap(), "new-package-2");
        let main = std::fs::read_to_string(dir.join("new-package/main.rhai")).unwrap();
        spine_script::check(&main).expect("the package main file compiles");
        let file = new_package_file(&dir, "new-package").unwrap();
        assert_eq!(file, "new-package/new-script.rhai");
        assert!(dir.join("new-package/new-script.rhai").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renaming_keeps_the_extension() {
        let dir = temp_dir("rename-ext");
        std::fs::write(dir.join("tidy.rhai"), "").unwrap();
        assert_eq!(rename(&dir, "tidy.rhai", "clean").unwrap(), "clean.rhai");
        assert!(dir.join("clean.rhai").is_file());
        assert!(!dir.join("tidy.rhai").exists());
        // A typed extension is dropped rather than doubled.
        assert_eq!(rename(&dir, "clean.rhai", "tidy.rhai").unwrap(), "tidy.rhai");
        assert_eq!(rename(&dir, "tidy.rhai", "other.RHAI").unwrap(), "other.rhai");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_in_a_package_is_renamed_inside_its_folder() {
        let dir = temp_dir("rename-inner");
        std::fs::create_dir(dir.join("pkg")).unwrap();
        std::fs::write(dir.join("pkg/main.rhai"), "").unwrap();
        std::fs::write(dir.join("pkg/util.rhai"), "").unwrap();
        assert_eq!(rename(&dir, "pkg/util.rhai", "tools").unwrap(), "pkg/tools.rhai");
        assert!(dir.join("pkg/tools.rhai").is_file());
        assert!(rename(&dir, "pkg/tools.rhai", "main").is_err());
        assert!(rename(&dir, "pkg/main.rhai", "start").is_err(), "the main file keeps its name");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_package_is_renamed_as_a_folder() {
        let dir = temp_dir("rename-package");
        std::fs::create_dir(dir.join("pkg")).unwrap();
        std::fs::write(dir.join("pkg/main.rhai"), "").unwrap();
        std::fs::write(dir.join("taken.rhai"), "").unwrap();
        assert!(rename_package(&dir, "pkg", "taken").is_err());
        assert_eq!(rename_package(&dir, "pkg", "tools").unwrap(), "tools");
        assert!(dir.join("tools/main.rhai").is_file());
        assert!(!dir.join("pkg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_names_are_refused_and_nothing_moves() {
        let dir = temp_dir("rename-bad");
        std::fs::write(dir.join("tidy.rhai"), "").unwrap();
        assert!(rename(&dir, "tidy.rhai", "  ").is_err());
        assert!(rename(&dir, "tidy.rhai", ".rhai").is_err());
        assert!(rename(&dir, "tidy.rhai", ".hidden").is_err());
        assert!(rename(&dir, "tidy.rhai", "end.").is_err());
        assert!(rename(&dir, "tidy.rhai", "a/b").is_err());
        assert!(rename(&dir, "tidy.rhai", "a:b").is_err());
        assert!(dir.join("tidy.rhai").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_taken_name_is_refused_in_any_case() {
        let dir = temp_dir("rename-taken");
        std::fs::write(dir.join("tidy.rhai"), "").unwrap();
        std::fs::write(dir.join("clean.rhai"), "").unwrap();
        assert!(rename(&dir, "tidy.rhai", "Clean").is_err());
        assert!(dir.join("tidy.rhai").is_file());
        // The same file may change only its letter case.
        assert_eq!(rename(&dir, "tidy.rhai", "TIDY").unwrap(), "TIDY.rhai");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_script_and_the_same_name_are_handled() {
        let dir = temp_dir("rename-missing");
        assert!(rename(&dir, "gone.rhai", "new").is_err());
        std::fs::write(dir.join("tidy.rhai"), "").unwrap();
        assert_eq!(rename(&dir, "tidy.rhai", "tidy").unwrap(), "tidy.rhai");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stems_drop_only_the_extension() {
        assert_eq!(stem_of("tidy.rhai"), "tidy");
        assert_eq!(stem_of("tidy.RHAI"), "tidy");
        assert_eq!(stem_of("tidy"), "tidy");
    }

    #[test]
    fn the_templates_are_valid_scripts() {
        // The examples are real code; they are compiled here so a bad edit is caught.
        spine_script::check(TEMPLATE).expect("the template compiles");
        spine_script::check(PACKAGE_MAIN).expect("the package main file compiles");
        spine_script::check(PACKAGE_HELPERS).expect("the helper file compiles");
    }
}
