# Scripts

Scripts are small TypeScript programs that work on the open book: change metadata, tidy text, rename characters, or build a glossary. SpineWriter uses the same API as the epub-scripter command-line tool, so most of its scripts run unchanged.

![The Scripts tab after a run](/screenshots/scripts.png)

## Your scripts folder

Scripts live in one folder. By default it is the `scripts` folder in the app's data directory, and it is created the first time you open the Scripts tab, with two examples and a type file. To use another folder, open **Settings > General** and choose it there.

Edit scripts in any editor, then press **Run**. SpineWriter reads the file again each time, so the saved version is what runs. The `spinewriter.d.ts` file in the folder gives your editor autocompletion and checking.

## Run a script

1. Open a book.
2. Open the Scripts tab and select a script.
3. Press **Run**, or **Dry run** to see what would change without applying it.

Each script runs on the book as it is now, including your unsaved edits. Its changes appear as unsaved edits, so you can review them in the Files tab and then save or discard them. **Cancel** stops a run at any point, and nothing is applied.

## What a script looks like

```ts
import { defineScript } from "spinewriter"; // "epub-scripter" works too

export default defineScript(async (epub, ctx) => {
  ctx.log(`Before: "${epub.title}" by ${epub.authors.join(", ")}`);

  epub.setMeta("publisher", "Me");

  await epub.forEachChapter(async (chapter) => {
    // Calling dom() marks the chapter to be written back, so only call it when you edit.
    const $ = await chapter.dom();
    $("img").remove();
  });

  const count = await epub.replaceText("colour", "color");
  ctx.log(`${count} replacements`);
});
```

## The `ctx` object

| Member | What it does |
| --- | --- |
| `ctx.fileName`, `ctx.inputPath` | The book's file name and full path. |
| `ctx.dryRun` | `true` during a dry run. |
| `ctx.log(...)` | Writes a line to the Scripts tab log. |
| `ctx.progress(fraction, message?)` | Shows progress from 0 to 1 for a long run. `forEachChapter` reports it for you. |
| `ctx.exportFile(name, text)` | Writes a text file next to the book, such as a glossary. It asks before replacing an existing file. Only a plain file name is accepted. |

## The `epub` object

| Member | What it does |
| --- | --- |
| `title`, `authors`, `language`, `identifier` | Common metadata. `title`, `authors` and `language` can be set; `identifier` is read-only. |
| `getMeta(field)` / `setMeta(field, value or values)` | Any Dublin Core field, such as `publisher`, `description`, `date` or `subject`. |
| `items()` | Every manifest entry, with `id`, `href`, `path`, `mediaType` and `properties`. |
| `spine()` | Manifest entries in reading order. |
| `chapters()` | The XHTML documents of the spine, as `Chapter` objects. |
| `forEachChapter(fn)` | Runs `fn(chapter, index)` for each chapter, in order. |
| `toc()` | The table of contents as a tree of `{ title, href, path, children }`. |
| `replaceText(search, replacement)` | Replaces text (not tags or attributes) in every chapter. Returns the count. |
| `replaceNames(rules)` | Renames characters in one pass, with an optional introduction for each. |
| `modified` | `true` once the script has changed anything. |
| `listFiles()` / `hasFile(path)` | The files in the book. |
| `readText(path)` / `readBinary(path)` | Reads any file, as text or as bytes. |
| `writeText(path, text)` | Adds or replaces a text file, such as a stylesheet. |

Paths are relative to the book, for example `OEBPS/text/ch01.xhtml`. Use `items()` or `listFiles()` to see them.

`writeBinary` and `removeFile` are not supported yet. To add an image, use **Add files from disk…** in the Files tab. To remove a file, delete it there.

## The `Chapter` object

| Member | What it does |
| --- | --- |
| `id`, `href`, `path` | Identifiers for the chapter. |
| `text()` | Plain text with whitespace collapsed (read-only). |
| `rawText()` | Text with whitespace kept (read-only). |
| `paragraphs()` | The text of each paragraph-like block, in order (read-only). |
| `html()` | The raw XHTML (read-only). |
| `dom()` | An editable cheerio DOM. Calling it marks the chapter for saving. |
| `setHtml(xhtml)` | Replaces the whole chapter. |

Chapters you never call `dom()` on, or `setHtml()`, are left byte for byte as they were.

## Limits of the sandbox

Scripts run in a separate worker inside the app, which keeps them from harming the app or your computer:

- They can import `epub-scripter` or `spinewriter`, `cheerio` and `yaml`. Other imports, including `node:fs` and relative files, are refused with a message.
- They have no network access and cannot reach the file system directly. `ctx.exportFile` is the way to write a file.
- They cannot use `window` or the app's own functions.

A script that uses `node:fs` to write a file needs one change: replace the write with `ctx.exportFile(name, text)`.

## Example: standardise chapter headings

The `example-chapter-headings.ts` script gives every chapter the same opening headings:

```html
<h1>Chapter 5</h1>
<h2>A Grand Adventure</h2>
```

It finds the number and title wherever the book puts them: in one heading or two, in either order, as digits, number words (`Five`) or roman numerals (`V`). Chapters that already match are left alone. Chapters without a number are numbered in reading order. A chapter without a title gets only the `<h1>`. Cover, contents and copyright pages are skipped. Run it with **Dry run** first to see each chapter's result in the log.

## Example: strip a suffix from the title

```ts
import { defineScript } from "spinewriter";

export default defineScript(async (epub, ctx) => {
  const before = epub.title ?? "";
  epub.title = before.replace(/\s*\(Unabridged\)$/, "");
  ctx.log(`Title: "${before}" → "${epub.title}"`);
});
```
