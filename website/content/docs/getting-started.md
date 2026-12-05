---
title: "Getting started"
description: "Install SpineWriter and open your first book."
section: User guide
order: 1
---

# Getting started

SpineWriter is a desktop app for reading, editing and scripting EPUB books. It is built with Tauri, so it starts quickly and uses little memory.

## Install

Download the installer for your system from the [Download](/download) page. Windows, macOS (Apple silicon and Intel) and Linux are supported.

## Try a sample book

The [Samples](/samples/) page has free, open source sample books to try: a novel, poetry, a webtoon, a manga, a picture book and a right-to-left story.

## Open or create a book

- **File > Open…** (Ctrl+O) opens an EPUB. Audio and video files open in the Reader and leave the book as it is.
- **File > Open Recent** lists the books you used most recently.
- **File > New EPUB…** (Ctrl+N) creates an empty book at a location you choose.
- **File > Open…** also opens Word (.docx), OpenDocument (.odt), RTF (.rtf) and Kindle (.mobi, .azw3) files as a new EPUB, and **File > Export** writes the book as text or MOBI. See [Import and export](/docs/import-export/).
- You can also pass a book on the command line, which is how file association works.

## The main window

SpineWriter always opens on the **Metadata** page. The rail on the left switches between the tabs:

| Tab | What it is for |
| --- | --- |
| Metadata | The book's details, cover and links, in a read-only view. **Edit** opens the form. |
| Reader | Read the book, with its contents (or reading order) on the right. Plays audio and video. |
| Files | The file tree and the code editor for XHTML, CSS and the package file. |
| Find & Replace | Search every text file and replace text. |
| Scripts | Run TypeScript scripts over the book. |
| Settings | The gear at the bottom of the rail: general options, formatting, the Reader's appearance and metadata lists. |

![The Reader tab with a chapter open](/screenshots/reader.png)

## Saving

**File > Save** (Ctrl+S) writes the book. Saving runs in the background: a progress notice shows how far it has got, and you can keep working or press **Cancel**. A cancelled save leaves the file unchanged.

Edits are kept until you save. If you try to close the app, or open another book, with unsaved changes, SpineWriter asks first.

## Formats

- **EPUB**: open, browse, edit, read and save.
- **Audio**: mp3, wav, m4a and m4b. aac, ogg, opus and flac also play where the system supports them.
- **Video**: mp4, m4v, webm, ogv and mov, as the system plays them.

Audio playback uses the system web view. On Windows, mp3, wav and AAC (m4a and m4b) work out of the box. On macOS and Linux, AAC depends on the system's codecs.
