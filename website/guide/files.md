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
