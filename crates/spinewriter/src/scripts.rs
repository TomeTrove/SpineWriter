//! The scripts folder: where scripts are kept, which ones there are, and the text a
//! new script starts from.

use std::path::{Path, PathBuf};

/// Where scripts live: `scripts` inside the config folder.
pub fn dir() -> Option<PathBuf> {
    crate::prefs::config_dir().map(|dir| dir.join("scripts"))
}

/// Whether `name` is a plain script file name: `something.rhai`, with no folder part.
pub fn is_script_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() > ".rhai".len()
        && name.ends_with(".rhai")
        && !name.contains(['/', '\\'])
        && !name.starts_with('.')
}

/// The script files in `dir`, sorted without regard to case. A missing folder has none.
pub fn list(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_script_name(name))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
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

/// What a new script contains: the API in brief, and a small example.
pub const TEMPLATE: &str = r#"// A SpineWriter script. It changes the open book, which is left unsaved:
// save the book yourself when the script has done what you wanted.
//
// Paths are relative to the book's OEBPS folder, as the file browser shows them:
//   "text/chapter-1.xhtml", "images/cover.png"
//
// Files
//   files()                       every file, as #{path, kind} ("chapter" or "asset")
//   exists(path)                  true or false
//   read_text(path)               the file as text (a chapter as its XHTML)
//   write_text(path, text)        replace a file's content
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
// Example: put a note at the top of every chapter.
for file in files() {
    if file.kind == "chapter" {
        insert_block(file.path, 0, "paragraph", "Draft: " + file.path);
        print("Marked " + file.path);
    }
}
"#;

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
    fn listing_skips_other_files_and_sorts_by_name() {
        let dir = temp_dir("list");
        std::fs::write(dir.join("Zeta.rhai"), "").unwrap();
        std::fs::write(dir.join("alpha.rhai"), "").unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        std::fs::create_dir(dir.join("folder.rhai")).unwrap();
        assert_eq!(list(&dir), vec!["alpha.rhai".to_string(), "Zeta.rhai".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_has_no_scripts() {
        assert!(list(Path::new("definitely/not/a/real/folder")).is_empty());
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
    fn the_template_is_a_valid_script() {
        // The example is real code; it is compiled here so a bad edit to the template is caught.
        spine_script::check(TEMPLATE).expect("the template compiles");
    }
}
