# Find & Replace

Find & Replace searches every text file in the book at once, including the edits you have not saved yet. Open it from the rail, or with **File > Find in Book…** (Ctrl+Shift+F).

![Find & Replace results](/screenshots/find.png)

## Search

Type in the **Find** box and press Enter. Results are grouped by file, and each match shows its line number and the text around it. Click a match to open that file with the match selected.

Three options change how the search works:

- **Match case**: capitals and small letters must match.
- **Whole word**: a match must not be part of a longer word. Letters from any language count as part of a word.
- **Regex**: the search text is a regular expression.

Searches stop at 5,000 matches, and the summary tells you when that happens.

## Replace

- **Replace** changes one match.
- **Replace in file** changes every match in one file.
- **Replace All** changes every match in every listed file.

Replacements are ordinary unsaved edits. Save when you are happy with them, or use **Discard** to leave the book as it was.

With **Regex** on, the replacement can use capture groups: `$1` is the first group, `$2` the second, `$&` the whole match, and `$<name>` a named group. For example, with the regex `(\w+)@(\w+)` and the replacement `$2 at $1`, `ann@home` becomes `home at ann`.

If the book changes after a search, the results say so. Use **Search again** to refresh them.
