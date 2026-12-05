---
title: "Files"
description: "Browse, edit, move and add the files in a book."
section: User guide
order: 4
---

# Files

The Files tab shows every file in the book, grouped by folder. A dot marks each file in the reading order, and a dot after a name marks a file with unsaved text.

![The file tree with a right-click menu](/screenshots/files-menu.png)

## Select and open

- Click a file to open it in the editor.
- **Ctrl+click** adds or removes a file from the selection, and **Shift+click** selects a range.
- **Ctrl+click** a folder selects every file in it.

## Move and rename

- Press **F2**, or choose **Rename** from the right-click menu, to rename the selected file or folder in place. Press Enter to finish or Esc to cancel.
- Choose **Move to…** to put one or several items in another folder, or drag them onto a folder in the tree.
- Folders can be selected, renamed, moved and deleted the same way: everything inside moves with them.

Links are updated to match. Chapter links, images, the stylesheet links in XHTML, and `url()` references in CSS are rewritten, and so are the package file's manifest and spine, so the book keeps working.

## Delete

Press **Del**, or choose **Delete** from the menu. Before anything is deleted, SpineWriter lists every link in other files that would break. Deleting also removes the file from the manifest and the spine.

## Create

- **New chapter** adds an XHTML chapter from a template, linked to the book's stylesheet, at the end of the reading order.
- **New file** creates an empty text file with any extension, such as a stylesheet.
- **New folder** creates a folder. It stays in the tree until a file goes into it or you save.
- **Add files from disk…** copies images, fonts, audio or video into the book.

## Pending changes

File changes are written when you save. Until then, new files are marked with **+**, and moved or renamed files show **→**, with the old name on hover. A banner above the tree says changes are waiting, with a **Discard** button that reopens the book as it is on disk.

SpineWriter can't undo individual file operations. **Discard** is the way back to the saved book.

## Text files outside the book

You can edit text files that are not in the book, such as your settings file or a stylesheet on disk.

- **File > Open…** (or Ctrl+O) accepts text files as well as books. Pick **All files** to open anything else in the dialog. Each text file opens as a tab in the editor.
- The Settings page's **Edit settings.json** button opens the settings file the same way.
- Save (Ctrl+S) writes a text file back to its own place on disk. Its line endings and byte order mark are kept. A settings file must stay valid JSON, or the save is refused.
- Right-click the file's tab, or the editor, and choose **Add to book…** to copy the file's current text into the book, in the folder you choose. Its tab then becomes the book's file, and the file on disk is left as it was.
- Files outside the book stay open when you open a different book. Closing one with unsaved edits asks first.

Files outside the book are not searched by Find, not formatted by **Format all**, and not visible to scripts. Files larger than 8 MB, and files that are not UTF-8 text, cannot be opened.
