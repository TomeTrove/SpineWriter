//! Text editing rules for the source editor, with no GPUI in them, so they can be
//! unit-tested on their own. Positions are byte offsets into the text.
//!
//! An edit command works out a [`Plan`]: a list of [`Change`]s in the coordinates of
//! the text before the command, plus where the selection should end up. The editor
//! applies the plan as one undo step.

use std::ops::Range;

use super::syntax::Syntax;

/// The width of a tab character on screen, in columns.
pub const TAB_STOP: usize = 4;

/// The indent unit: a number of spaces, or one tab character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    Spaces(usize),
    Tab,
}

impl Indent {
    /// The width of one indent on screen.
    pub fn width(self) -> usize {
        match self {
            Indent::Spaces(n) => n.max(1),
            Indent::Tab => TAB_STOP,
        }
    }

    /// The text for one indent placed at display column `col`: spaces up to the next
    /// multiple of the width, or a tab character.
    pub fn at_column(self, col: usize) -> String {
        match self {
            Indent::Tab => "\t".to_string(),
            Indent::Spaces(_) => " ".repeat(self.width() - col % self.width()),
        }
    }

    /// The text of one whole indent, for indenting a line.
    pub fn unit(self) -> String {
        match self {
            Indent::Tab => "\t".to_string(),
            Indent::Spaces(_) => " ".repeat(self.width()),
        }
    }
}

/// One replacement: `range` (in the old text) becomes `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
}

/// What a command does to the text, and where the selection goes afterwards.
/// Changes are sorted by position and do not overlap.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub anchor: usize,
    pub head: usize,
}

impl Plan {
    /// A plan that changes nothing and keeps the selection.
    pub fn none(anchor: usize, head: usize) -> Plan {
        Plan { changes: Vec::new(), anchor, head }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// The text after applying `changes` (sorted, non-overlapping, old coordinates).
#[cfg(test)]
fn apply(text: &str, changes: &[Change]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut last = 0;
    for c in changes {
        out.push_str(&text[last..c.range.start]);
        out.push_str(&c.text);
        last = c.range.end;
    }
    out.push_str(&text[last..]);
    out
}

/// Where a position in the old text lands after `changes`. A position exactly at the
/// start of a change stays before it, so text inserted at a selection's start is
/// included in that selection. A position inside a removed range moves to its start.
pub fn map_pos(pos: usize, changes: &[Change]) -> usize {
    let mut shift: isize = 0;
    for c in changes {
        if c.range.start >= pos {
            break;
        }
        if pos >= c.range.end {
            shift += c.text.len() as isize - c.range.len() as isize;
        } else {
            return (c.range.start as isize + shift) as usize;
        }
    }
    (pos as isize + shift) as usize
}

// ---------------------------------------------------------------------------
// Lines
// ---------------------------------------------------------------------------

/// Byte offset of the start of every line. Always has at least one entry, `0`.
pub fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = Vec::with_capacity(text.len() / 40 + 1);
    starts.push(0);
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    starts
}

/// The index of the line that holds byte offset `pos`. The newline that ends a line
/// belongs to that line.
pub fn line_of(starts: &[usize], pos: usize) -> usize {
    match starts.binary_search(&pos) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    }
}

/// The byte offset where the line starting at `start` ends (its newline, or the end).
pub fn line_end(text: &str, start: usize) -> usize {
    text[start..].find('\n').map_or(text.len(), |i| start + i)
}

/// The line indices a selection touches. A selection that ends exactly at the start of
/// a line does not touch that line.
#[cfg(test)]
fn touched_lines(text: &str, anchor: usize, head: usize) -> Range<usize> {
    let starts = line_starts(text);
    touched_lines_in(&starts, anchor, head)
}

fn touched_lines_in(starts: &[usize], anchor: usize, head: usize) -> Range<usize> {
    let (lo, hi) = (anchor.min(head), anchor.max(head));
    let first = line_of(starts, lo);
    let mut last = line_of(starts, hi);
    if hi > lo && last > first && hi == starts[last] {
        last -= 1;
    }
    first..last + 1
}

/// The text of lines `lines`, from the start of the first to the end of the last,
/// with the newline that ends the last line included when there is one.
fn block_range(text: &str, starts: &[usize], lines: &Range<usize>) -> Range<usize> {
    let start = starts[lines.start];
    let last = lines.end - 1;
    let end = if last + 1 < starts.len() { starts[last + 1] } else { text.len() };
    start..end
}

/// The leading spaces and tabs of a line.
pub fn leading_ws(line: &str) -> &str {
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    &line[..n]
}

// ---------------------------------------------------------------------------
// Columns
// ---------------------------------------------------------------------------

/// How many columns a character takes when it starts at column `col`.
pub fn cell_width(c: char, col: usize) -> usize {
    if c == '\t' {
        TAB_STOP - col % TAB_STOP
    } else {
        1
    }
}

/// The display width of `s` when it starts at column `start`.
pub fn measure(s: &str, start: usize) -> usize {
    let mut col = start;
    for c in s.chars() {
        col += cell_width(c, col);
    }
    col - start
}

/// The display column of byte offset `pos` in a line that starts at `line_start`.
pub fn display_col(text: &str, line_start: usize, pos: usize) -> usize {
    measure(&text[line_start..pos], 0)
}

// ---------------------------------------------------------------------------
// Indent
// ---------------------------------------------------------------------------

/// Tab, or Shift+Tab when `outdent`. With the caret alone, Tab inserts an indent at
/// the caret. Otherwise every touched line is indented (or outdented).
pub fn indent(text: &str, anchor: usize, head: usize, outdent: bool, indent: Indent) -> Plan {
    if !outdent && anchor == head {
        let ls = line_of_pos(text, head);
        let at = indent.at_column(display_col(text, ls, head));
        let changes = vec![Change { range: head..head, text: at.clone() }];
        let caret = head + at.len();
        return Plan { changes, anchor: caret, head: caret };
    }
    let starts = line_starts(text);
    let lines = touched_lines_in(&starts, anchor, head);
    let mut changes = Vec::new();
    for l in lines {
        let start = starts[l];
        let end = line_end(text, start);
        if outdent {
            if let Some(change) = outdent_at(text, start, indent) {
                changes.push(change);
            }
        } else if end > start {
            changes.push(Change { range: start..start, text: indent.unit() });
        }
    }
    if changes.is_empty() {
        return Plan::none(anchor, head);
    }
    Plan {
        anchor: map_pos(anchor, &changes),
        head: map_pos(head, &changes),
        changes,
    }
}

/// The change that removes one indent from the start of a line, if it has one.
fn outdent_at(text: &str, start: usize, indent: Indent) -> Option<Change> {
    let rest = &text[start..];
    if rest.starts_with('\t') {
        return Some(Change { range: start..start + 1, text: String::new() });
    }
    let spaces = rest.bytes().take_while(|&b| b == b' ').count().min(indent.width());
    if spaces == 0 {
        None
    } else {
        Some(Change { range: start..start + spaces, text: String::new() })
    }
}

fn line_of_pos(text: &str, pos: usize) -> usize {
    let starts = line_starts(text);
    starts[line_of(&starts, pos)]
}

// ---------------------------------------------------------------------------
// Copy and move lines
// ---------------------------------------------------------------------------

/// Copies the lines a selection touches, above (`down == false`) or below. The
/// selection moves onto the copy: below, it follows the copy; above, the copy takes
/// the original's place and the selection keeps its positions.
pub fn copy_lines(text: &str, anchor: usize, head: usize, down: bool) -> Plan {
    let starts = line_starts(text);
    let lines = touched_lines_in(&starts, anchor, head);
    let block = block_range(text, &starts, &lines);
    let body = &text[block.clone()];
    let ends_with_newline = body.ends_with('\n');
    if down {
        // Below: the copy starts after the block, after a newline if the block had none.
        let (at, insert, copy_start) = if ends_with_newline {
            (block.end, body.to_string(), block.end)
        } else {
            (block.end, format!("\n{body}"), block.end + 1)
        };
        let shift = copy_start - block.start;
        Plan {
            changes: vec![Change { range: at..at, text: insert }],
            anchor: anchor + shift,
            head: head + shift,
        }
    } else {
        let insert = if ends_with_newline { body.to_string() } else { format!("{body}\n") };
        Plan {
            changes: vec![Change { range: block.start..block.start, text: insert }],
            anchor,
            head,
        }
    }
}

/// Moves the lines a selection touches one line up or down. Returns `None` when the
/// block is already at the top or bottom of the text.
pub fn move_lines(text: &str, anchor: usize, head: usize, down: bool) -> Option<Plan> {
    let starts = line_starts(text);
    let lines = touched_lines_in(&starts, anchor, head);
    let count = starts.len();
    if down && lines.end >= count || !down && lines.start == 0 {
        return None;
    }
    // The two blocks swap places. Only the last line of the text may lack a line break,
    // and that stays true of whichever block ends up last.
    let block = block_range(text, &starts, &lines);
    let neighbour = if down {
        lines.end..lines.end + 1
    } else {
        lines.start - 1..lines.start
    };
    let nb = block_range(text, &starts, &neighbour);
    let (first, second) = if down { (block.clone(), nb.clone()) } else { (nb.clone(), block.clone()) };
    let span_ends_bare = block.end.max(nb.end) == text.len() && !text.ends_with('\n');
    let with_break = |s: &str| {
        if s.ends_with('\n') {
            s.to_string()
        } else {
            format!("{s}\n")
        }
    };
    let second_text = &text[second.clone()];
    let first_text = &text[first.clone()];
    let mut new_text = with_break(second_text);
    if span_ends_bare {
        new_text.push_str(first_text.trim_end_matches('\n'));
    } else {
        new_text.push_str(&with_break(first_text));
    }
    let start = first.start;
    let end = second.end;
    // The moved block keeps its place within itself: it moves by the length of the other
    // block, as it now stands.
    let (anchor, head) = if down {
        let shift = with_break(second_text).len();
        (anchor + shift, head + shift)
    } else {
        let shift = text[nb.clone()].len();
        (anchor - shift, head - shift)
    };
    let changes = vec![Change { range: start..end, text: new_text }];
    Some(Plan { changes, anchor, head })
}

/// Deletes the lines a selection touches, with their line breaks.
pub fn delete_lines(text: &str, anchor: usize, head: usize) -> Plan {
    let starts = line_starts(text);
    let lines = touched_lines_in(&starts, anchor, head);
    let mut range = block_range(text, &starts, &lines);
    if range.end == text.len() && range.start > 0 && !text[..range.start].is_empty() && !text[range.clone()].ends_with('\n') {
        // The last line has no line break after it: take the break before it instead.
        range.start -= 1;
    }
    let caret = range.start.min(text.len());
    Plan {
        changes: vec![Change { range, text: String::new() }],
        anchor: caret,
        head: caret,
    }
}

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

/// Comments or uncomments the lines a selection touches, with the comment marks of
/// `syntax`. When every non-blank line is already commented they are uncommented,
/// otherwise each non-blank line is commented. Markup and CSS comments wrap each line;
/// line comments go at the least indented column. `None` when the syntax has no
/// comments, or when a line holds the text that would end the comment early (`--` in
/// XML, `*/` in CSS).
pub fn toggle_comment(text: &str, anchor: usize, head: usize, syntax: Syntax) -> Option<Plan> {
    let (open, close) = syntax.comment()?;
    let open_t = open.trim_end();
    let close_t = close.trim_start();
    let starts = line_starts(text);
    let lines: Vec<(usize, &str)> = touched_lines_in(&starts, anchor, head)
        .map(|l| {
            let start = starts[l];
            (start, &text[start..line_end(text, start)])
        })
        .collect();
    let content: Vec<(usize, &str)> = lines.iter().copied().filter(|(_, l)| !l.trim().is_empty()).collect();
    if content.is_empty() {
        return Some(Plan::none(anchor, head));
    }
    let body_of = |line: &str| line[leading_ws(line).len()..].to_string();
    let all_commented = content.iter().all(|(_, l)| {
        let body = body_of(l);
        body.starts_with(open_t) && (close_t.is_empty() || body.trim_end().ends_with(close_t))
    });
    let mut changes = Vec::new();
    if all_commented {
        for &(start, line) in &content {
            let indent = leading_ws(line).len();
            // Remove the opening mark and the space after it, if there is one.
            let mut from = start + indent + open_t.len();
            if text[from..].starts_with(' ') {
                from += 1;
            }
            changes.push(Change { range: start + indent..from, text: String::new() });
            if !close_t.is_empty() {
                // Remove the closing mark and the space before it, if there is one.
                let to = start + line.trim_end().len();
                let mut cut = to - close_t.len();
                if cut > from && text[..cut].ends_with(' ') {
                    cut -= 1;
                }
                changes.push(Change { range: cut..to, text: String::new() });
            }
        }
    } else {
        // A comment that holds `--` (XML) or `*/` (CSS) would end early: refuse instead.
        for &(_, line) in &content {
            if (syntax.is_markup() && line.contains("--")) || (syntax == Syntax::Css && line.contains("*/")) {
                return None;
            }
        }
        if close_t.is_empty() {
            // Line comments start at the least indented column, so the block stays aligned.
            let column = content.iter().map(|(_, l)| leading_ws(l).len()).min().unwrap_or(0);
            for &(start, _) in &content {
                changes.push(Change { range: start + column..start + column, text: open.to_string() });
            }
        } else {
            for &(start, line) in &content {
                let indent = leading_ws(line).len();
                changes.push(Change { range: start + indent..start + indent, text: open.to_string() });
                let end = start + line.trim_end().len();
                changes.push(Change { range: end..end, text: close.to_string() });
            }
        }
    }
    Some(Plan {
        anchor: map_pos(anchor, &changes),
        head: map_pos(head, &changes),
        changes,
    })
}

// ---------------------------------------------------------------------------
// Words
// ---------------------------------------------------------------------------

/// The kinds of character a word is made of. A run of one kind is one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Letters, digits and `_`.
    Word,
    /// Blank space within a line.
    Space,
    /// A line break. Each one is a word of its own.
    Break,
    /// Anything else: punctuation and symbols. `-` is one of these.
    Other,
}

pub fn class_of(c: char) -> Class {
    if c == '\n' {
        Class::Break
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Other
    }
}

/// The run of characters of one class around `pos`. The character at `pos` is used,
/// or the one before it at the end of the text. An empty range at the end of an empty
/// text.
pub fn word_at(text: &str, pos: usize) -> Range<usize> {
    let pos = pos.min(text.len());
    let at = text[pos..].chars().next().map(|c| (pos, c));
    let Some((_, c)) = at.or_else(|| text[..pos].chars().next_back().map(|c| (pos, c))) else {
        return pos..pos;
    };
    let class = class_of(c);
    let mut start = pos;
    if at.is_none() {
        start = pos - c.len_utf8();
    }
    while let Some(p) = prev_char(text, start) {
        if class_of(p.1) != class {
            break;
        }
        start = p.0;
    }
    let mut end = start;
    for ch in text[start..].chars() {
        if class_of(ch) != class {
            break;
        }
        end += ch.len_utf8();
    }
    start..end
}

fn prev_char(text: &str, pos: usize) -> Option<(usize, char)> {
    text[..pos].char_indices().next_back()
}

/// Where Ctrl+Left goes: the start of the word before `pos`. Blank space, line breaks
/// included, is skipped first.
pub fn word_left(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while let Some((i, c)) = prev_char(text, p) {
        if !c.is_whitespace() {
            break;
        }
        p = i;
    }
    let Some((_, c)) = prev_char(text, p) else {
        return 0;
    };
    let class = class_of(c);
    while let Some((i, c)) = prev_char(text, p) {
        if class_of(c) != class {
            break;
        }
        p = i;
    }
    p
}

/// Where Ctrl+Right goes: the end of the word after `pos`.
pub fn word_right(text: &str, pos: usize) -> usize {
    let mut p = pos.min(text.len());
    while let Some(c) = text[p..].chars().next() {
        if !c.is_whitespace() {
            break;
        }
        p += c.len_utf8();
    }
    let Some(c) = text[p..].chars().next() else {
        return text.len();
    };
    let class = class_of(c);
    for ch in text[p..].chars() {
        if class_of(ch) != class {
            break;
        }
        p += ch.len_utf8();
    }
    p
}

// ---------------------------------------------------------------------------
// Wrapping
// ---------------------------------------------------------------------------

/// Splits one line into the rows it shows at `cols` columns wide. Each row breaks
/// after the last space that fits, or inside a word when no space fits. A row is
/// never empty unless the line is. The result covers the line with no gaps.
#[cfg(test)]
pub fn wrap_rows(line: &str, cols: usize) -> Vec<Range<usize>> {
    wrap_rows_padded(line, cols, 0)
}

/// As [`wrap_rows`], but the rows after the first start `pad` columns in, to make room
/// for the indentation drawn in front of them.
pub fn wrap_rows_padded(line: &str, cols: usize, pad: usize) -> Vec<Range<usize>> {
    let cols = cols.max(1);
    let pad = pad.min(cols / 2);
    let mut rows = Vec::new();
    let mut row_start = 0;
    let mut col = 0;
    // Where a row can break after a space: the byte after the space.
    let mut brk: Option<usize> = None;
    // Whether the row so far has a character other than blank space. Indentation is
    // never a row of its own, so a break needs text before it.
    let mut row_has_text = false;
    for (i, c) in line.char_indices() {
        loop {
            let w = cell_width(c, col);
            if col + w <= cols || i == row_start {
                break;
            }
            let at = match brk {
                Some(b) if b > row_start => b,
                _ => i,
            };
            rows.push(row_start..at);
            row_start = at;
            col = pad + measure(&line[at..i], pad);
            row_has_text = line[at..i].chars().any(|c| !c.is_whitespace());
            brk = None;
        }
        col += cell_width(c, col);
        if c == ' ' || c == '\t' {
            if row_has_text {
                brk = Some(i + c.len_utf8());
            }
        } else {
            row_has_text = true;
        }
    }
    rows.push(row_start..line.len());
    rows
}
// ---------------------------------------------------------------------------
// Closing tags
// ---------------------------------------------------------------------------

/// Elements that never have a closing tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// After a `>` was typed at `caret`, the closing tag that goes after the caret, if the
/// `>` ended an opening tag: `<div>` gives `</div>`. Self-closing tags, void elements,
/// closing and declaration tags, comments, a `>` inside a quoted attribute, and a tag
/// whose closing tag already follows get nothing.
pub fn closing_tag_for(text: &str, caret: usize) -> Option<String> {
    if caret == 0 || caret > text.len() || !text[..caret].ends_with('>') {
        return None;
    }
    let window_start = {
        let mut s = caret.saturating_sub(4096);
        while !text.is_char_boundary(s) {
            s += 1;
        }
        s
    };
    let before = &text[window_start..caret];
    let lt = window_start + before.rfind('<')?;
    let tag = &text[lt..caret];
    // The `>` just typed must be the one that closes this tag: no quote may be open
    // before it, and no earlier `>` may close the tag.
    let mut quote: Option<char> = None;
    let body = &tag[1..tag.len() - 1];
    for c in body.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '>' => return None,
            None => {}
        }
    }
    if quote.is_some() {
        return None;
    }
    let name: String = tag[1..]
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
        .collect();
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    if body.trim_end().ends_with('/') {
        return None;
    }
    if VOID.contains(&name.to_ascii_lowercase().as_str()) {
        return None;
    }
    // Inside a comment: the last `<!--` is after the last `-->`.
    let prior = &text[..lt];
    if let Some(open) = prior.rfind("<!--") {
        if prior.rfind("-->").is_none_or(|close| close < open) {
            return None;
        }
    }
    let closing = format!("</{name}>");
    if text[caret..].starts_with(&closing) {
        return None;
    }
    Some(closing)
}

// ---------------------------------------------------------------------------
// Shown text
// ---------------------------------------------------------------------------

/// The text a row shows: each tab becomes the spaces up to its next tab stop, counted
/// from the start of the row. Other characters are kept as they are.
#[cfg(test)]
pub fn shown(row: &str) -> String {
    shown_from(row, 0)
}

/// [`shown`] for a row that starts at display column `start`, so its tab stops line up
/// with the rest of the line.
pub fn shown_from(row: &str, start: usize) -> String {
    let mut out = String::with_capacity(row.len());
    let mut col = start;
    for c in row.chars() {
        if c == '\t' {
            let w = cell_width(c, col);
            out.extend(std::iter::repeat_n(' ', w));
            col += w;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

/// The byte offset in [`shown`]`(row)` where byte `pos` of `row` is.
#[cfg(test)]
pub fn shown_index(row: &str, pos: usize) -> usize {
    shown_index_from(row, pos, 0)
}

/// [`shown_index`] for a row that starts at display column `start`.
pub fn shown_index_from(row: &str, pos: usize, start: usize) -> usize {
    let mut shown_at = 0;
    let mut col = start;
    for (i, c) in row.char_indices() {
        if i >= pos {
            break;
        }
        if c == '\t' {
            let w = cell_width(c, col);
            shown_at += w;
            col += w;
        } else {
            shown_at += c.len_utf8();
            col += 1;
        }
    }
    shown_at
}

/// The byte offset in `row` that is shown at byte `shown_pos` of [`shown`]`(row)`. A
/// position inside the spaces of a tab goes to the tab.
#[cfg(test)]
pub fn byte_at_shown(row: &str, shown_pos: usize) -> usize {
    byte_at_shown_from(row, shown_pos, 0)
}

/// [`byte_at_shown`] for a row that starts at display column `start`.
pub fn byte_at_shown_from(row: &str, shown_pos: usize, start: usize) -> usize {
    let mut shown_at = 0;
    let mut col = start;
    for (i, c) in row.char_indices() {
        let w = if c == '\t' { cell_width(c, col) } else { c.len_utf8() };
        if shown_at + w > shown_pos {
            return i;
        }
        shown_at += w;
        col += if c == '\t' { w } else { 1 };
    }
    row.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_plan(text: &str, plan: &Plan) -> String {
        apply(text, &plan.changes)
    }

    #[test]
    fn line_starts_and_lookup() {
        let text = "one\ntwo\n\nfour";
        let starts = line_starts(text);
        assert_eq!(starts, vec![0, 4, 8, 9]);
        assert_eq!(line_of(&starts, 0), 0);
        assert_eq!(line_of(&starts, 3), 0, "the newline belongs to its line");
        assert_eq!(line_of(&starts, 4), 1);
        assert_eq!(line_of(&starts, 9), 3);
        assert_eq!(line_of(&starts, text.len()), 3);
        assert_eq!(line_starts(""), vec![0]);
        assert_eq!(line_end(text, 4), 7);
        assert_eq!(line_end(text, 9), text.len());
    }

    #[test]
    fn touched_lines_excludes_a_line_the_selection_only_reaches() {
        let text = "a\nb\nc\n";
        assert_eq!(touched_lines(text, 0, 0), 0..1);
        assert_eq!(touched_lines(text, 0, 3), 0..2, "the newline of line 1 is still line 1");
        assert_eq!(touched_lines(text, 0, 4), 0..2, "ends at the start of line 3: excluded");
        assert_eq!(touched_lines(text, 2, 0), 0..1, "backwards, ending at the start of line 1");
        assert_eq!(touched_lines(text, 2, 2), 1..2, "a caret touches its own line");
    }

    #[test]
    fn indent_at_caret_goes_to_the_next_stop() {
        let text = "abc";
        let plan = indent(text, 1, 1, false, Indent::Spaces(4));
        assert_eq!(apply_plan(text, &plan), "a   bc");
        assert_eq!((plan.anchor, plan.head), (4, 4));
        let plan = indent(text, 3, 3, false, Indent::Tab);
        assert_eq!(apply_plan(text, &plan), "abc\t");
    }

    #[test]
    fn indent_selection_indents_every_touched_line() {
        let text = "one\n\nthree\nfour\n";
        // From the middle of line 0 to the middle of line 2.
        let plan = indent(text, 1, 9, false, Indent::Spaces(2));
        assert_eq!(apply_plan(text, &plan), "  one\n\n  three\nfour\n");
        // The selection still covers the same text: the first line's text moved right by two.
        assert_eq!(plan.anchor, 3, "the selection's start is still on the letter o");
    }

    #[test]
    fn indent_skips_empty_lines_and_a_line_only_reached_at_column_zero() {
        let text = "a\n\nb\n";
        let plan = indent(text, 0, 4, false, Indent::Spaces(2));
        assert_eq!(apply_plan(text, &plan), "  a\n\n  b\n");
        let plan = indent(text, 0, 2, false, Indent::Spaces(2));
        assert_eq!(apply_plan(text, &plan), "  a\n\nb\n", "end at column 0 of line 2 keeps line 2 out");
    }

    #[test]
    fn outdent_removes_one_tab_or_up_to_one_indent_of_spaces() {
        let text = "\tone\n   two\nthree\n";
        let plan = indent(text, 0, text.len() - 1, true, Indent::Spaces(2));
        assert_eq!(apply_plan(text, &plan), "one\n two\nthree\n");
        // A tab outdents one tab, whatever the indent width.
        let plan = indent(text, 0, 0, true, Indent::Spaces(2));
        assert_eq!(apply_plan(text, &plan), "one\n   two\nthree\n");
        let plan = indent(text, 0, 0, true, Indent::Tab);
        assert_eq!(apply_plan(text, &plan), "one\n   two\nthree\n");
        let plan = indent(text, 0, 0, true, Indent::Spaces(2));
        assert_eq!(apply_plan(text, &plan), "one\n   two\nthree\n");
    }

    #[test]
    fn outdent_of_a_line_with_no_indent_changes_nothing() {
        let text = "one\ntwo\n";
        let plan = indent(text, 0, 5, true, Indent::Spaces(4));
        assert!(plan.is_empty());
        assert_eq!((plan.anchor, plan.head), (0, 5));
    }

    #[test]
    fn outdent_moves_the_caret_left_with_the_text() {
        let text = "    x\n";
        let plan = indent(text, 5, 5, true, Indent::Spaces(4));
        assert_eq!(apply_plan(text, &plan), "x\n");
        assert_eq!(plan.head, 1);
    }

    #[test]
    fn copy_down_puts_the_copy_below_and_selects_it() {
        let text = "one\ntwo\nthree\n";
        let plan = copy_lines(text, 5, 5, true);
        assert_eq!(apply_plan(text, &plan), "one\ntwo\ntwo\nthree\n");
        assert_eq!((plan.anchor, plan.head), (9, 9));
    }

    #[test]
    fn copy_down_repeated_keeps_copying_the_copy() {
        let text = "one\ntwo\n";
        let once = copy_lines(text, 0, 0, true);
        let text2 = apply_plan(text, &once);
        assert_eq!(text2, "one\none\ntwo\n");
        let twice = copy_lines(&text2, once.anchor, once.head, true);
        assert_eq!(apply_plan(&text2, &twice), "one\none\none\ntwo\n");
    }

    #[test]
    fn copy_up_keeps_the_selection_on_the_copy() {
        let text = "one\ntwo\n";
        let plan = copy_lines(text, 4, 6, false);
        assert_eq!(apply_plan(text, &plan), "one\ntwo\ntwo\n");
        assert_eq!((plan.anchor, plan.head), (4, 6));
    }

    #[test]
    fn copy_of_the_last_line_without_a_newline() {
        let text = "one\ntwo";
        let down = copy_lines(text, 5, 5, true);
        assert_eq!(apply_plan(text, &down), "one\ntwo\ntwo");
        assert_eq!((down.anchor, down.head), (9, 9));
        let up = copy_lines(text, 5, 5, false);
        assert_eq!(apply_plan(text, &up), "one\ntwo\ntwo");
    }

    #[test]
    fn move_lines_swaps_with_a_neighbour() {
        let text = "one\ntwo\nthree\n";
        let plan = move_lines(text, 4, 4, true).unwrap();
        assert_eq!(apply_plan(text, &plan), "one\nthree\ntwo\n");
        assert_eq!(plan.head, 10, "caret follows its line");
        let plan = move_lines(text, 4, 4, false).unwrap();
        assert_eq!(apply_plan(text, &plan), "two\none\nthree\n");
        assert_eq!(plan.head, 0);
    }

    #[test]
    fn move_lines_stops_at_the_ends() {
        let text = "one\ntwo";
        assert!(move_lines(text, 0, 0, false).is_none());
        assert!(move_lines(text, 5, 5, true).is_none());
        let plan = move_lines(text, 5, 5, false).unwrap();
        assert_eq!(apply_plan(text, &plan), "two\none");
    }

    #[test]
    fn delete_lines_removes_the_line_and_its_break() {
        let text = "one\ntwo\nthree\n";
        let plan = delete_lines(text, 5, 5);
        assert_eq!(apply_plan(text, &plan), "one\nthree\n");
        assert_eq!(plan.head, 4);
    }

    #[test]
    fn delete_of_the_last_line_takes_the_break_before_it() {
        let text = "one\ntwo";
        let plan = delete_lines(text, 5, 5);
        assert_eq!(apply_plan(text, &plan), "one");
    }

    #[test]
    fn word_classes() {
        let text = "font-size a_b\n  x";
        assert_eq!(word_at(text, 1), 0..4, "font");
        assert_eq!(word_at(text, 4), 4..5, "the hyphen is a word of its own");
        assert_eq!(word_at(text, 6), 5..9, "size");
        assert_eq!(word_at(text, 9), 9..10, "the space run is one word");
        assert_eq!(word_at(text, 11), 10..13, "a_b is one word");
        assert_eq!(word_at(text, 13), 13..14, "a line break is a word of its own");
        assert_eq!(word_at(text, 14), 14..16, "indent spaces");
        assert_eq!(word_at("", 0), 0..0);
        // At the end of the text the word before the caret is used.
        assert_eq!(word_at("abc", 3), 0..3);
    }

    #[test]
    fn word_at_handles_multibyte_text() {
        let text = "héllo wörld";
        assert_eq!(word_at(text, 3), 0..6, "after the two-byte é");
        assert_eq!(word_at(text, 8), 7..13, "on the two-byte ö");
    }

    #[test]
    fn ctrl_arrows_move_by_word() {
        let text = "  foo bar-baz\nqux";
        assert_eq!(word_right(text, 0), 5, "skips the indent, stops after foo");
        assert_eq!(word_right(text, 5), 9, "stops after bar");
        assert_eq!(word_right(text, 9), 10, "the hyphen is a word");
        assert_eq!(word_right(text, 14), 17, "crosses the break to the end");
        assert_eq!(word_left(text, 9), 6, "back to the start of bar");
        assert_eq!(word_left(text, 6), 2, "back over the space to foo");
        assert_eq!(word_left(text, 2), 0);
        assert_eq!(word_left(text, 0), 0);
        assert_eq!(word_right("abc", 3), 3);
    }

    #[test]
    fn wrap_breaks_after_a_space_that_fits() {
        assert_eq!(wrap_rows("aaa bbb ccc", 7), vec![0..4, 4..11]);
        assert_eq!(wrap_rows("aaa bbb ccc", 8), vec![0..8, 8..11]);
    }

    #[test]
    fn wrap_breaks_inside_a_word_that_is_too_long() {
        assert_eq!(wrap_rows("abcdefghij", 4), vec![0..4, 4..8, 8..10]);
    }

    #[test]
    fn wrap_keeps_short_and_empty_lines_whole() {
        assert_eq!(wrap_rows("", 10), vec![0..0]);
        assert_eq!(wrap_rows("abcd", 4), vec![0..4]);
    }

    #[test]
    fn wrap_counts_tabs_and_multibyte_characters() {
        // A tab at column 0 is four columns, so "\tabcd" fills a row of 8.
        assert_eq!(wrap_rows("\tabcd", 8), vec![0..5]);
        assert_eq!(wrap_rows("\tabcde", 8), vec![0..5, 5..6]);
        // Indentation alone is not a row: the long word breaks where it no longer fits.
        assert_eq!(wrap_rows("    abcdefgh", 6), vec![0..6, 6..12]);
        // "é" is one column and two bytes, so the break is on a character boundary.
        let rows = wrap_rows("ééééé", 2);
        assert_eq!(rows, vec![0..4, 4..8, 8..10]);
    }

    #[test]
    fn closing_tag_after_an_opening_tag() {
        let text = "<div>";
        assert_eq!(closing_tag_for(text, 5).as_deref(), Some("</div>"));
        let text = "<p class=\"a>b\">";
        assert_eq!(closing_tag_for(text, text.len()).as_deref(), Some("</p>"));
        let text = "<epub:switch id='x'>";
        assert_eq!(closing_tag_for(text, text.len()).as_deref(), Some("</epub:switch>"));
    }

    #[test]
    fn no_closing_tag_for_these() {
        for text in ["<br>", "<img src=\"a.png\">", "<p/>", "<p />", "</div>", "<!DOCTYPE html>", "<?xml?>", "a > b", "<a href=\"x>"] {
            assert_eq!(closing_tag_for(text, text.len()), None, "{text}");
        }
        let text = "<!-- <div>";
        assert_eq!(closing_tag_for(text, text.len()), None, "inside a comment");
        let text = "<!-- x --> <div>";
        assert_eq!(closing_tag_for(text, text.len()), Some("</div>".into()), "after a comment");
    }

    #[test]
    fn no_closing_tag_when_one_already_follows() {
        let text = "<div></div>";
        assert_eq!(closing_tag_for(text, 5), None);
    }

    #[test]
    fn tabs_are_shown_as_spaces_to_the_next_stop() {
        assert_eq!(shown("a\tb"), "a   b");
        assert_eq!(shown("\t\tx"), "        x");
        assert_eq!(shown("ééé"), "ééé");
        // Byte positions map through the expansion both ways.
        let row = "a\tb\té";
        assert_eq!(shown(row), "a   b   é");
        assert_eq!(shown_index(row, 0), 0);
        assert_eq!(shown_index(row, 1), 1);
        assert_eq!(shown_index(row, 2), 4, "after the tab");
        assert_eq!(shown_index(row, row.len()), shown(row).len());
        assert_eq!(byte_at_shown(row, 4), 2);
        assert_eq!(byte_at_shown(row, 2), 1, "inside the tab's spaces goes to the tab");
        assert_eq!(byte_at_shown(row, 100), row.len());
        for pos in row.char_indices().map(|(i, _)| i) {
            assert_eq!(byte_at_shown(row, shown_index(row, pos)), pos);
        }
    }

    #[test]
    fn closing_tag_needs_the_gt_just_typed() {
        assert_eq!(closing_tag_for("<div", 4), None);
        assert_eq!(closing_tag_for("", 0), None);
    }
}

#[cfg(test)]
mod comment_tests {
    use super::*;

    fn commented(text: &str, a: usize, h: usize, syntax: Syntax) -> String {
        let plan = toggle_comment(text, a, h, syntax).expect("a comment");
        apply(text, &plan.changes)
    }

    #[test]
    fn line_comments_go_at_the_least_indented_column() {
        let text = "a\n  b\n\n";
        let out = commented(text, 0, 6, Syntax::Rhai);
        assert_eq!(out, "// a\n//   b\n\n", "blank lines are left alone");
        assert_eq!(commented(&out, 0, out.len() - 1, Syntax::Rhai), text, "and come back");
    }

    #[test]
    fn markup_and_css_wrap_each_line_and_unwrap_again() {
        let text = "  <p>x</p>\n";
        let out = commented(text, 2, 2, Syntax::Xhtml);
        assert_eq!(out, "  <!-- <p>x</p> -->\n");
        assert_eq!(commented(&out, 2, 2, Syntax::Xhtml), text);
        assert_eq!(commented("p {}", 0, 0, Syntax::Css), "/* p {} */");
        assert_eq!(commented("/* p {} */", 0, 0, Syntax::Css), "p {}");
    }

    #[test]
    fn a_mixed_block_is_commented_as_a_whole() {
        let out = commented("// a\nb\n", 0, 7, Syntax::Rhai);
        assert_eq!(out, "// // a\n// b\n", "not all commented, so every line is");
    }

    #[test]
    fn a_line_that_would_end_the_comment_early_is_refused() {
        assert!(toggle_comment("a -- b", 0, 0, Syntax::Markup).is_none());
        assert!(toggle_comment("a */ b", 0, 0, Syntax::Css).is_none());
        assert!(toggle_comment("x", 0, 0, Syntax::Plain).is_none());
    }

    #[test]
    fn the_selection_follows_the_text() {
        let text = "one\ntwo\n";
        let plan = toggle_comment(text, 4, 7, Syntax::Yaml).unwrap();
        assert_eq!(apply(text, &plan.changes), "one\n# two\n");
        assert_eq!(plan.anchor, 4, "a selection that starts at a line's start keeps the mark in it");
    }
}

#[cfg(test)]
mod pad_tests {
    use super::*;

    #[test]
    fn continuation_rows_start_at_the_pad() {
        let line = "    alpha beta gamma";
        let rows: Vec<&str> = wrap_rows_padded(line, 10, 4)
            .into_iter()
            .map(|r| &line[r])
            .collect();
        assert_eq!(rows, vec!["    alpha ", "beta ", "gamma"]);
    }

    #[test]
    fn pad_is_capped_at_half_the_width() {
        let line = "        abcdefghijkl";
        let rows = wrap_rows_padded(line, 8, 20);
        // Pad is capped at 4, so continuation rows measure from column 4.
        assert!(rows.len() >= 2);
        let covered: usize = rows.iter().map(|r| r.len()).sum();
        assert_eq!(covered, line.len());
    }

    #[test]
    fn padded_and_plain_wrap_agree_with_no_pad() {
        let line = "one two three four five six";
        assert_eq!(wrap_rows(line, 9), wrap_rows_padded(line, 9, 0));
    }

    #[test]
    fn shown_from_uses_the_row_start_column() {
        assert_eq!(shown_from("\tx", 2), "  x");
        assert_eq!(shown_from("\tx", 0), "    x");
    }

    #[test]
    fn offset_helpers_agree_with_each_other() {
        let row = "a\tb";
        assert_eq!(shown_index_from(row, 2, 2), 2);
        assert_eq!(byte_at_shown_from(row, 2, 2), 2);
        assert_eq!(byte_at_shown_from(row, 1, 2), 1);
    }
}
