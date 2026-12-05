---
title: "Import and export"
description: "Make a new EPUB from a Word, OpenDocument or RTF file, and export a book as text or MOBI."
section: User guide
order: 7
---

# Import and export

SpineWriter can bring in a document from another program and send a book out in two other forms.

## Open a document or a Kindle book

**File > Open…** opens a Word (.docx), OpenDocument (.odt), RTF (.rtf), Kindle (.mobi, .azw3) or older Kindle (.azw, .prc) file as a new EPUB.

1. Choose the file. The original is not changed.
2. SpineWriter builds the book and opens it, and reports the chapters and images it made, and anything it could not carry over.
3. The book is open but not saved yet. **File > Save** (Ctrl+S) asks where to keep the new EPUB; the name starts from the original file's name.

If the book you have open has unsaved changes, SpineWriter asks first, as it does for **New EPUB**.

Kindle books: classic MOBI files and AZW3 (KF8) files are read, with their chapters, pictures, contents and style sheet. Kindle books protected by DRM cannot be opened, and neither can MOBI files that use Huffman compression.

### What comes across

| Kept | Left out |
| --- | --- |
| Headings, from the heading styles or outline levels | Text boxes, equations, charts and SmartArt (reported) |
| Paragraphs, with their alignment and quotes | Comments |
| Bold, italic, underline, strikethrough, superscript and subscript | Old binary .doc files: save them as .docx first |
| Bulleted and numbered lists, including nested ones | Page layout, headers, footers and columns |
| Tables | Tracked deletions are dropped; tracked insertions are kept |
| Links and footnotes (each footnote becomes a note at the end of its chapter) | |
| Pictures | |
| The title and author from the document's properties | |

Each chapter starts at the top heading level the document uses, usually Heading 1. Text before the first heading becomes the first chapter. A document with no headings becomes one chapter.

RTF is the loosest of the three formats. Headings, styles, pictures and tables come across, but lists come in as their bullet or number text, and unusual layouts may come in as plain text.

Other formats, such as Apple Pages, Google Docs and PDF, are not supported. Export them to .docx or .odt first.

## Export as text

**File > Export > As Text…** writes the whole book as one plain text file (.txt), in reading order.

- The title and author come first, then every chapter.
- Each heading and paragraph is on its own line, with a blank line between them.
- List items start with `- ` or a number.
- Table cells are separated by tabs.
- Pictures with alt text appear as `[Image: alt text]`.
- Style sheets, scripts and the contents page are left out.

The export uses the book as it is now, **including unsaved edits**. The book itself is not changed or saved.

## Export as MOBI

**File > Export > As MOBI…** writes the book as a MOBI file, the format Kindle reads. SpineWriter writes it itself, so you do not need Calibre or any other program.

MOBI is an older format, so some things are simplified:

- The text, headings, bold, italic, underline, lists, tables, block quotes and the contents are kept, with links between chapters.
- Pictures: JPEG and GIF are kept. PNG and WebP are converted to JPEG, and very large pictures are made smaller. SVG pictures are left out.
- The cover, if the book has one, is the first picture.
- Style sheets, fixed layouts, audio and video are not included.

The export reports anything it left out. The file has been checked for structure, but not yet on a Kindle, so open it on your device to check it before you rely on it.

The export uses the book as it is now, including unsaved edits, and the book itself is not changed.
