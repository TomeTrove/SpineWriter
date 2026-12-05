---
title: "Reader and audio"
description: "Read a book, listen to its audio and follow read-aloud."
section: User guide
order: 2
---

# Reader and audio

The Reader shows the book as it reads: one page at a time, with a list on the right.

![The Reader](/screenshots/reader.png)

## The list on the right

The list has two views, picked with the buttons at its top:

- **Contents** (the default) shows the book's table of contents, with chapter titles and sub-sections indented. Click an entry to open it. An entry that points into the middle of a page opens at that spot. Standalone audio files opened with **File > Open** are listed under Files.
- **Reading order** lists every page in the order the book reads them, by file name. Use it to reach pages that are not in the contents, such as a cover or a copyright page.

If the book has no table of contents, the Contents view says so and shows the reading order instead. The view you choose is kept while the app is open.

## Moving through the book

- **Previous** and **Next** move between pages. The page count shows where you are.
- Click a link inside a page and the list highlight and page number follow it.
- Use the icon at the right end of the toolbar to hide or show the list.

## Appearance

![The Aa popover with the reading appearance controls](/screenshots/reader-appearance.png)

Click **Aa**, in the toolbar, to change how chapters look: the theme (Light, Sepia or Dark), the font, the text size, the line spacing, the page width, the margins and the alignment. Changes apply to the open page at once, and the page keeps its place.

Each control has a **Book default** choice, which keeps the book's own styling. **Reset to book defaults** puts every control back to it. The same controls are in **Settings > Reader**, with a preview.

![Settings > Reader, with the appearance controls and a preview](/screenshots/settings-reader.png)

These settings are saved in `settings.json` and apply to every book. A theme changes the text and background colours of the whole chapter, so a book's own coloured boxes take the theme colours while a theme is on.

## Audio and video

Audio and video inside the book, and audio or video opened with **File > Open**, appear in the Reader as items. Audio plays in a bottom sheet with playback controls and the book's chapters, where it has them (m4a and m4b chapters). SpineWriter remembers where you stopped.

A video inside a chapter plays in the page.

Large videos inside an EPUB are unpacked to a cache folder before they play, so seeking is fast. This needs free disk space about the size of the video. The cache is emptied when the app starts and when it closes.

## Read-aloud

Chapters with an EPUB 3 media overlay are read sentence by sentence, and the current sentence is highlighted. Click a sentence to jump to it, use the sentence controls, or change the speed.

## The saved book

The Reader shows the book as it is saved. Text edits and file changes such as moved or new files appear in the Reader once you save.
