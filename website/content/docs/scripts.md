---
title: "Scripts"
description: "Write TypeScript scripts that change a book, dry run them and review the results."
section: User guide
order: 6
---

# Scripts

Scripts are small TypeScript programs that work on the open book: change metadata, tidy text, rename characters, or build a glossary. SpineWriter uses the same API as the epub-scripter command-line tool, so most of its scripts run unchanged.

![The Scripts tab after a run](/screenshots/scripts.png)

## Your scripts folder

Scripts live in one folder. By default it is the `scripts` folder in the app's data directory, and it is created the first time you open the Scripts tab, with two examples and a type file. To use another folder, open **Settings > General** and choose it there.

Edit scripts in any editor, then press **Run**. SpineWriter reads the file again each time, so the saved version is what runs. The `spinewriter.d.ts` file in the folder gives your editor autocompletion and checking.

The Scripts tab lists the folder as a tree. Right-click a folder, or the empty space in the list, to create a **New script** or a **New package**. Right-click a script to **Delete** it. A new script goes in the folder of the script you have selected.

## Run a script

1. Open a book.
2. Open the Scripts tab and select a script. Its code is shown in an editor with TypeScript highlighting, so you can edit it there. **Ctrl+S** saves it, and **Revert** shows the saved version again.
3. Press **Run**, or **Dry run** to see what would change without applying it. A run saves the script first, so it always runs the text you can see.

Each script runs on the book as it is now, including your unsaved edits. Its changes appear as unsaved edits, so you can review them in the Files tab and then save or discard them. **Cancel** stops a run at any point. Changes from the end of the run are dropped, but anything the script applied earlier with `ctx.checkpoint()` or `ctx.save()` is kept, and the cancel message says how many files were kept. A script that does a lot of work should call `ctx.checkpoint()` now and then, so a cancel does not lose everything.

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
| `ctx.checkpoint()` | Applies the changes made so far to the open book, as unsaved edits, and keeps running. Resolves with how many files were applied. Work applied this way survives a Cancel or a failure later in the run. Later changes are applied at the next checkpoint or at the end of the run. |
| `ctx.save()` | Applies the changes made so far, then writes the book to its `.epub` file. Resolves when the file is written; rejects if the save fails. Use it to put long runs on disk as they go. |

| `ctx.prompt(message, { default?, title?, okLabel? })` | Asks the user for text, such as the address of a page to read. Resolves with the text, or `null` if they cancel; check for `null` and stop. |
| `ctx.confirm(message, { title?, okLabel? })` | Asks a yes or no question. Resolves `true` only when confirmed. |
| `ctx.choose(message, choices, { default?, title?, okLabel? })` | Asks the user to pick one choice. A choice is a string, or `{ value, label }`. Resolves with the value picked, or `null` if they cancel. |

If the user edited a file after the script read it, a checkpoint skips that file and says so in the log, as it does at the end of a run. Checkpoints and saves do nothing on a dry run except log what they would apply.

A prompt waits its turn if another dialog is open, and it closes if the run is cancelled. The example "Scrape a web page" asks for its address with `ctx.prompt` and rejects anything that is not a web address.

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

## Packages and modules

Scripts can be split into several files.

- A **script at the top** of the scripts folder is a one-off. It runs itself.
- A **folder with a `main.ts`** is a package. Running any file in it runs that `main.ts`, and the other files in the folder are its modules. You can copy a whole package folder into the scripts folder. In the Scripts tab a package starts collapsed: click its chevron to show its files, or click its name to open its `main.ts`.
- A **folder without a `main.ts`** holds modules only. They can be edited and imported, but they have no Run.

Modules are imported in two ways:

- `./` and `../` are relative to the importing file: `import { slugify } from "./helpers"` and `import { x } from "../shared/x"`.
- `@/` is from the scripts folder, wherever the importing file is: `import { dom } from "@/shared/dom"`. A package uses this to reach a shared library without counting `../`.

The `.ts` extension is optional. A circular import (A imports B, which imports A) stops the run with a message that names the cycle. An import cannot leave the scripts folder.

Modules do not receive `ctx`. Pass what they need from the entry script.

The example "example-package" shows a package: `main.ts` imports `helpers.ts`.

## Web pages with Chrome

Scripts can open web pages in Chrome, for example to read a page and turn it into book content.

- Turn on **Allow scripts to control Chrome** in Settings > General. It is off by default. Each run asks once before it first uses Chrome. If you say no, the script gets a clear error.
- **Chrome location** in the same place is optional. Leave it blank and SpineWriter looks for Chrome, then Edge, in the usual install folders.
- `ctx.chrome.launch({ headless: true })` starts a Chrome with its own temporary profile, so it never sees your logged-in sessions. Headless means no window. Chrome that a script starts is closed when the run ends, even if it fails or you cancel.
- `ctx.chrome.connect(port)` attaches to a Chrome you started yourself with a debugging port. Closing never stops that browser. Start it with its own profile:

```
chrome --remote-debugging-port=9222 --user-data-dir="C:\tmp\scrape-profile"
```

A browser has pages. `browser.newPage(url?)` opens one. On a page:

| Method | What it does |
| --- | --- |
| `goto(url, { timeout })` | Opens an address and waits for it to load |
| `waitFor(selector, { timeout })` | Waits until an element matches a CSS selector |
| `waitForLoad(timeout?)` | Waits for the page to finish loading |
| `html()` | The page's HTML |
| `text(selector?)` | Visible text of an element, or of the page; `null` if nothing matches |
| `title()`, `url()` | The page's title and address |
| `click(selector)`, `type(selector, text)` | Clicks an element, or types into an input |
| `evaluate(expression)` | Runs JavaScript in the page and returns its value |
| `send(method, params)` | Any Chrome DevTools Protocol command, for anything not listed here |
| `close()` | Closes the page |

The example "Scrape a web page" saves a page's HTML next to the book as `page.html`. It does nothing on a dry run.

## Limits of the sandbox

Scripts run in a separate worker inside the app, which keeps them from harming the app or your computer:

- They can import `epub-scripter` or `spinewriter`, `cheerio` and `yaml`, and files in the scripts folder (see Packages and modules below). Other imports, including `node:fs`, are refused with a message.
- They cannot reach the network or the file system directly. The only route to the web is `ctx.chrome`, which needs your permission (see below). `ctx.exportFile` is the way to write a file.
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
