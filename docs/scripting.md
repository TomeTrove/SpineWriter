# Scripting SpineWriter books

A script is a short program that changes the open book for you: it can edit
chapters, create, copy, move or delete files, reorder chapters and change the
metadata. It runs against the book that is open in the editor.

## Where scripts live

Scripts are plain `.rhai` files in a `scripts` folder inside SpineWriter's
settings folder:

- Windows: `%APPDATA%\SpineWriter\scripts`
- macOS: `~/Library/Application Support/SpineWriter/scripts`
- Linux: `$XDG_CONFIG_HOME/spinewriter/scripts` (or `~/.config/spinewriter/scripts`)

A script can also be a **package**: a folder in the scripts folder with a
`main.rhai` in it. The package runs from its main file; the other `.rhai` files in
the folder, and in its subfolders, are helpers that scripts import (see
[Packages and imports](#packages-and-imports)). **New package** makes one with a
main file and a helper.

The Scripts panel in the activity bar lists them. Right-click a script (or press F2 with its tab open) to rename it in place. Only the name changes; the `.rhai` extension stays. **New script** writes a
template and opens it in a source tab. Clicking a script's name opens it, and
Ctrl+S saves the script file (not the book). While a script tab is open, the
play icon at the top right of the editor runs the script; it becomes a stop
icon while the script runs.

## What a run does

- Before the script starts, every open chapter is copied into the book, and
  every script tab is saved. The script therefore starts from what you see.
- The book changes while the script runs. New, moved and deleted files appear in
  the explorer straight away, and open chapters update as the script edits them.
- While it runs, the editors are covered. The play icon in the tab bar turns
  into a **Stop** icon, and the Output panel has one too (Escape also stops it). Stopping ends the script at its next step; the changes
  made so far stay in the book.
- When the script ends, the book is **unsaved**. Save it yourself (Ctrl+S) when
  the result is right, or close it and choose Discard to throw the changes away.
- Output from `print` appears in the Output panel. An error shows its line number.

Scripts can only touch the open book. They cannot read or write files on disk,
use the network, or run other programs.

## Paths

Paths are relative to the book's `OEBPS` folder, the same way the explorer shows
them: `text/chapter-1.xhtml`, `images/cover.png`. A path that ends in `.xhtml` is
a chapter; anything else is a book file such as an image or stylesheet.

## Files

| Call | What it does |
| --- | --- |
| `files()` | Every file, chapters first in reading order, then assets, then the package files. Each is `#{path, kind}`, where kind is `"chapter"`, `"asset"`, `"nav"` (`nav.xhtml` and `toc.ncx`) or `"package"` (`content.opf`). |
| `exists(path)` | `true` if the book has that file, including the package files. |
| `read_text(path)` | The file's text. A chapter comes back as its XHTML. Text files such as `.css`, `.txt` and `.md` work too; binary files such as images and fonts do not (use `read_base64`). |
| `write_text(path, text)` | Replaces a file's content. A chapter's text must be valid XHTML. |
| `read_base64(path)` | The file's bytes as standard base64. Works for every file, binary or text. |
| `write_base64(path, data)` | Replaces a file's bytes from standard base64. Line breaks and missing padding are accepted. Up to 64 MiB. |
| `create(path, text)` | Adds a file. A `.xhtml` path makes a chapter (appended to the reading order). |
| `copy(from, to)` | Copies a file to a new name. |
| `move(from, to)` | Renames or moves a file. The cover, stylesheets and contents follow it. |
| `delete(path)` | Removes a file, and its contents entries and cover or stylesheet references. |
| `move_chapter(path, position)` | Moves a chapter to a new place in the reading order (0 is first). |

Names must be valid book paths: no spaces, `?`, `#`, `%`, `<`, `>`, quotes or backslashes, and no leading `/`.
Creating, copying or moving onto an existing name is an error.

Moving a file does not rewrite links to it inside other chapters. Use
`replace_text` for that.

To add an image or font, make the file and then fill it in:
`create("images/logo.png", "")` followed by
`write_base64("images/logo.png", data)`.

## Package files

`nav.xhtml`, `toc.ncx` and `content.opf` are generated from the book when it is
saved. They can be read and written, but not created, copied, moved or deleted.

- `nav.xhtml` and `toc.ncx` are two views of one contents list. Writing either
  replaces the whole list, and the other file follows. Entries that point at
  something other than a chapter are dropped.
- A nested `<ol>` makes nested entries. A `<span>` heading with no link, such as
  `<li><span>Part One</span><ol>...</ol></li>`, is a section: it groups the entries
  under it and keeps its place in nav.xhtml. `toc.ncx` cannot hold a section, so
  it uses the first linked entry under the section instead, and a section with no
  linked entries is left out of it. Writing `toc.ncx` therefore turns sections into
  links, so edit `nav.xhtml` to keep them.
- A list item with text and no link, such as `<li>Part Two<ol>...</ol></li>`, is a
  section too, labelled with that text. An empty list item is kept as a section with
  no label.
- `content.opf` holds the metadata, cover and reading order. Writing it updates
  those. Parts the book does not model are not kept, as when the file is edited in
  the explorer.
- Text comes back in the form the book would save, so reading a file after writing
  it may show different spacing or attribute order.

## Chapter contents

Blocks are numbered from 0 in the order `blocks(path)` lists them.

| Call | What it does |
| --- | --- |
| `blocks(path)` | Each block as `#{kind, level, text}`. Kinds: `paragraph`, `heading`, `quote`, `list`, `cell` (a table cell), `image`, `rule`, `code`, `group`, `raw`. |
| `set_block_text(path, n, text)` | Replaces a block's text. Inline bold, italic and links in that block are dropped. |
| `insert_block(path, n, kind, text)` | Inserts a block. Kinds: `paragraph`, `heading1` to `heading6`, `quote`, `code`. |
| `delete_block(path, n)` | Removes a block. |
| `replace_text(path, from, to)` | Replaces every match and returns the count. A match must lie within one piece of formatted text. |
| `replace_regex(path, pattern, to)` | Like `replace_text` with a regular expression. `to` may use `$1`, `$2`, and so on. |

## Book

| Call | What it does |
| --- | --- |
| `meta()` | A map with `title`, `authors`, `language`, `publisher`, `description`, `date`, `rights` and `identifier`. |
| `set_meta(field, value)` | Sets one field. Authors are separated by semicolons. An empty value clears an optional field. |

## Output and timing

| Call | What it does |
| --- | --- |
| `print(text)` | Adds a line to the Output panel. |
| `sleep(ms)` | Pauses for up to 60 seconds. Useful for watching changes arrive; a Stop interrupts it. |

## Language

The language is [Rhai](https://rhai.rs), which looks like Rust or JavaScript:
`let`, `if`, `for n in 1..=10 { }`, functions, arrays `[1, 2]`, maps
`#{key: "value"}`, and strings with `+` for joining. A few things to know:

- `replace()` on a string changes that string in place and returns nothing. Write
  `text.replace("a", "b"); create(path, text);`, not `create(path, text.replace(...))`.
- Numbers join to text with `+`: `"chapter-" + n + ".xhtml"`.

## Packages and imports

A package is a folder with a `main.rhai`. Its main file runs when the package is
run; any file of the package can be run from its tab, and runs the main file.
Other files of the package are helpers. A script imports them by name, without
`.rhai`:

```rhai
import "helpers" as h;          // helpers.rhai, or helpers/main.rhai
import "tidy/util" as u;        // tidy/util.rhai or tidy/util/main.rhai
import "./sub/tools" as t;      // relative to the importing file's folder
h::greeting();
```

Call a function of an imported file as `name::function()`. A package name wins
over a single script of the same name. Every script in the scripts folder can be
imported, not only those in a package.

- Top-level code of an imported file runs once, when it is first imported.
- `IMPORTED` is `false` when a file is run and `true` when it is imported. A
  package's main file can use it to run its work only when started:
  `if !IMPORTED { run(); }`.
- Imports are read when the run starts. An import cannot reach outside the scripts
  folder, and an import cycle is an error that names the chain.
- Renaming a script or package does not change imports that name it.

## Asking the user

A script can stop and ask the user a question. A dialog shows the question, and
the script waits for the answer. Cancel, Escape and Stop end the script as stopped.

| Call | What it does |
| --- | --- |
| `ask(question)` | Text the user types. Returns the text. |
| `ask(question, default)` | As above, with the text box filled in with `default`. |
| `ask_number(question)` | A number. Returns an integer for a whole number, otherwise a float. |
| `ask_number(question, default)` | As above, with a suggested number. |
| `confirm(question)` | Yes or no. Returns `true` or `false`. |
| `choose(question, options)` | One of a list of text, which the user picks. Returns the chosen text. Between 1 and 200 options. |

Questions are at most 2,000 characters. Each question and its answer are written to
the Output panel, so a run can be followed afterwards. A script run through MCP
waits for the user to answer; the call's timeout still applies.

## Example

```rhai
// Number the chapters: chapter 1, chapter 2, and so on, in the heading.
let n = 0;
for file in files() {
    if file.kind == "chapter" {
        n += 1;
        set_block_text(file.path, 0, "Chapter " + n);
        print("Numbered " + file.path);
        sleep(300);
    }
}
```

A script that writes new chapters:

```rhai
let intro = read_text("text/chapter-1.xhtml");
for i in 2..=4 {
    let copy = intro;
    copy.replace("Chapter 1", "Chapter " + i);
    create("text/chapter-" + i + ".xhtml", copy);
}
```
