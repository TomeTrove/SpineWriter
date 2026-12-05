---
title: "Find & Replace"
description: "Search every text file and replace across the book."
section: User guide
order: 5
---

# Find & Replace

Find & Replace searches every text file in the book at once, including the edits you have not saved yet. Open it from the rail, or press **Ctrl+Shift+F** from anywhere in the app.

![Find & Replace results](/screenshots/find.png)

## Search

Type in the **Find** box and press Enter. Results are grouped by file, and each match shows its line number and the text around it. The first match is selected straight away.

The results are in a sidebar on the left. The panel on the right shows the file of the selected match, with the match highlighted. Click another match to switch the panel to it. The panel is a real editor: you can change the file there, and the results update as you type. **Open in editor** opens the file in the Files tab at the match.

Three options change how the search works:

- **Match case**: capitals and small letters must match.
- **Whole word**: a match must not be part of a longer word. Letters from any language count as part of a word.
- **Regex**: the search text is a regular expression.

Searches stop at 5,000 matches, and the summary tells you when that happens.

## Replace

- **Replace** changes one match.
- **Replace in file** changes every match in one file.
- **Replace All** changes every match in every listed file.

Replacements are ordinary unsaved edits. Save when you are happy with them, or use **Discard** in the Files tab to leave the book as it was.

With **Regex** on, the replacement can use capture groups: `$1` is the first group, `$2` the second, `$&` the whole match, and `$<name>` a named group. For example, with the regex `(\w+)@(\w+)` and the replacement `$2 at $1`, `ann@home` becomes `home at ann`.

If the book changes after a search, the results say so. Use **Search again** to refresh them.
