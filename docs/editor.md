# The source editor

The source view (an XHTML chapter in source view, a file tab, `content.opf`, or a script)
is a plain text editor. This page lists its keys. Settings: Editor page.

## Editing

| Key | What it does |
|---|---|
| Tab | Indents the line at the caret, or every selected line |
| Shift+Tab | Removes one indent from the selected lines (one tab, or up to one indent of spaces) |
| Enter | New line, keeping the indent of the line above |
| Shift+Alt+Up / Down | Copies the selected lines above or below; the selection moves to the copy below |
| Alt+Up / Down | Moves the selected lines up or down one line |
| Ctrl+Shift+K | Deletes the selected lines |
| Ctrl+/ | Comments or uncomments the lines (`<!-- -->` in markup, `/* */` in CSS, `//` in Rhai, `#` in YAML) |
| Ctrl+Backspace / Ctrl+Delete | Deletes the word before / after the caret |
| Typing `>` after an opening tag | Adds the closing tag after the caret, in XHTML and HTML: `<div>` becomes `<div></div>` with the caret between |

Each of these is one undo step. Ctrl+Z undoes, Ctrl+Y or Ctrl+Shift+Z redoes.
Typing a word is one undo step, and a line break or a space after a word starts a new one.

## Moving

| Key | What it does |
|---|---|
| Ctrl+Left / Ctrl+Right | Moves to the start of the previous word, or the end of the next |
| Home | On a wrapped row that is not the first of its line, the start of that row. Otherwise the first non-blank character of the line; again for column 0 |
| End | On a wrapped row that is not the last of its line, the end of that row. Otherwise the end of the line |
| Ctrl+Home / Ctrl+End | Start / end of the text |
| Page Up / Page Down | Moves by one screen |
| Shift with any of these | Extends the selection |

## Selecting

| Action | What it does |
|---|---|
| Double click | Selects the word (letters, digits and `_`; a run of symbols or of spaces is a word too) |
| Triple click | Selects the whole line, with its line break |
| Drag after a double or triple click | Extends by whole words or lines |
| Ctrl+A | Selects everything |

In the page editor, a triple click selects the paragraph.

## Output and Problems panels

The Output and Problems panels are read-only editors. Drag to select text, double or triple click to select a word or line, and Ctrl+C to copy. A plain click on a problem opens its chapter; a drag or a double click only selects.

## Right-click menu

Right-clicking a source editor (XHTML source, metadata source, or a file tab with a formatter)
offers Format Document. Shift+Alt+F does the same. The page editor has no right-click menu.

## Wrapping

Alt+Z turns line wrapping on and off (Settings > Editor > Long lines chooses the start-up
state). Off, long lines scroll sideways. On, they wrap onto several rows at the window's width.
A row wraps after the last space that fits, or inside a word when none fits. Wrapped rows after the first are indented by the line's own leading indent (at most half the row's width).

## Colours

Tags, attributes, values, comments, entities and declarations are coloured in XHTML, HTML,
XML, OPF and SMIL. CSS, YAML, Rhai scripts and Markdown have their own colours: headings, fenced and inline code, emphasis markers and links in Markdown. A tag or comment that
runs over several lines keeps its colour on every line.
