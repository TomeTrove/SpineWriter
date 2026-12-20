//! Undo and redo for the source editor. A step stores the edits it made, not a copy of
//! the whole text, so a large chapter costs the size of the change rather than the size
//! of the chapter. Typing is grouped into steps, so one undo removes a word rather than
//! a character.

/// The most steps kept.
pub const MAX_STEPS: usize = 2000;
/// The most text the steps keep, counting removed and inserted text together.
pub const MAX_BYTES: usize = 64 << 20;
/// The most characters one typing group holds before a new group starts.
const GROUP_CHARS: usize = 400;

/// One edit as it was made: at byte `at`, `removed` was replaced by `inserted`.
/// Positions are those of the text at the moment of the edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

/// What kind of edit a step is. Only steps of the same kind are grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A character typed at the caret.
    Typing,
    /// A character deleted by Backspace or Delete.
    Erasing,
    /// Anything else: paste, cut, commands, formatting.
    Other,
}

#[derive(Clone, Debug)]
struct Step {
    edits: Vec<Edit>,
    /// Selection (anchor, head) before and after the step.
    before: (usize, usize),
    after: (usize, usize),
    kind: Kind,
    /// Set once the group must not grow any further.
    closed: bool,
    chars: usize,
    bytes: usize,
}

fn bytes_of(edits: &[Edit]) -> usize {
    edits.iter().map(|e| e.removed.len() + e.inserted.len()).sum()
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    bytes: usize,
}

impl History {
    /// Records an edit that has just been made. `edits` are in the order they were made,
    /// and `before`/`after` are the selections around them. `ends_group` closes the group
    /// after this edit, as a line break or the end of a word does.
    pub fn record(
        &mut self,
        edits: Vec<Edit>,
        before: (usize, usize),
        after: (usize, usize),
        kind: Kind,
        ends_group: bool,
    ) {
        if edits.is_empty() {
            return;
        }
        self.redo.clear();
        let added = bytes_of(&edits);
        let chars: usize = edits.iter().map(|e| e.inserted.chars().count().max(e.removed.chars().count())).sum();
        if let Some(last) = self.undo.last_mut() {
            let can_group = kind != Kind::Other
                && last.kind == kind
                && !last.closed
                && last.after == before
                && last.chars + chars <= GROUP_CHARS
                && edits.len() == 1;
            if can_group {
                last.edits.extend(edits);
                last.after = after;
                last.closed = ends_group;
                last.chars += chars;
                last.bytes += added;
                self.bytes += added;
                self.trim();
                return;
            }
        }
        self.undo.push(Step {
            edits,
            before,
            after,
            kind,
            closed: ends_group,
            chars,
            bytes: added,
        });
        self.bytes += added;
        self.trim();
    }

    fn trim(&mut self) {
        while (self.undo.len() > MAX_STEPS || self.bytes > MAX_BYTES) && self.undo.len() > 1 {
            let old = self.undo.remove(0);
            self.bytes -= old.bytes;
        }
    }

    /// Undoes the newest step on `text`. Returns the selection to restore.
    pub fn undo(&mut self, text: &mut String) -> Option<(usize, usize)> {
        let step = self.undo.pop()?;
        for e in step.edits.iter().rev() {
            text.replace_range(e.at..e.at + e.inserted.len(), &e.removed);
        }
        let selection = step.before;
        self.bytes -= step.bytes;
        self.redo.push(step);
        Some(selection)
    }

    /// Redoes the newest undone step on `text`. Returns the selection to restore.
    pub fn redo(&mut self, text: &mut String) -> Option<(usize, usize)> {
        let step = self.redo.pop()?;
        for e in &step.edits {
            text.replace_range(e.at..e.at + e.removed.len(), &e.inserted);
        }
        let selection = step.after;
        self.bytes += step.bytes;
        self.undo.push(step);
        Some(selection)
    }

    /// Forgets all steps. Used when the text is replaced from outside the editor.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.bytes = 0;
    }

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// The part of `old` that differs from `new`, as one replacement: the common start and
/// end are left out. Returns the range in `old` and the text that goes there.
pub fn changed_middle<'a>(old: &str, new: &'a str) -> (std::ops::Range<usize>, &'a str) {
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let max_tail = old.len().min(new.len()) - start;
    let mut tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_tail)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    let old_end = old.len() - tail;
    let new_end = new.len() - tail;
    (start..old_end, &new[start..new_end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(at: usize, c: &str) -> Edit {
        Edit { at, removed: String::new(), inserted: c.to_string() }
    }

    /// Types `s` at the caret, one character at a time, as the editor does.
    fn type_text(h: &mut History, text: &mut String, caret: &mut usize, s: &str) {
        for c in s.chars() {
            let before = (*caret, *caret);
            let mut buf = [0u8; 4];
            let piece = c.encode_utf8(&mut buf).to_string();
            text.insert_str(*caret, &piece);
            *caret += piece.len();
            let ends = c == '\n' || c == ' ';
            h.record(vec![typed(*caret - piece.len(), &piece)], before, (*caret, *caret), Kind::Typing, ends);
        }
    }

    #[test]
    fn typing_a_word_is_one_undo_step() {
        let mut h = History::default();
        let mut text = String::new();
        let mut caret = 0;
        type_text(&mut h, &mut text, &mut caret, "hello");
        assert_eq!(text, "hello");
        assert_eq!(h.undo(&mut text), Some((0, 0)));
        assert_eq!(text, "");
        assert!(!h.can_undo());
    }

    #[test]
    fn a_space_after_a_word_ends_the_group() {
        let mut h = History::default();
        let mut text = String::new();
        let mut caret = 0;
        type_text(&mut h, &mut text, &mut caret, "one two");
        h.undo(&mut text);
        assert_eq!(text, "one ", "the group of 'two' is undone, the space closed 'one '");
        h.undo(&mut text);
        assert_eq!(text, "");
    }

    #[test]
    fn a_caret_move_starts_a_new_group() {
        let mut h = History::default();
        let mut text = String::from("ab");
        h.record(vec![typed(2, "c")], (2, 2), (3, 3), Kind::Typing, false);
        text.push('c');
        // The caret moved back to 0 before typing again: a separate step.
        h.record(vec![typed(0, "x")], (0, 0), (1, 1), Kind::Typing, false);
        text.insert(0, 'x');
        h.undo(&mut text);
        assert_eq!(text, "abc");
        h.undo(&mut text);
        assert_eq!(text, "ab");
    }

    #[test]
    fn redo_replays_and_a_new_edit_clears_it() {
        let mut h = History::default();
        let mut text = String::new();
        h.record(vec![typed(0, "a")], (0, 0), (1, 1), Kind::Other, true);
        text.push('a');
        h.undo(&mut text);
        assert_eq!(text, "");
        assert_eq!(h.redo(&mut text), Some((1, 1)));
        assert_eq!(text, "a");
        h.undo(&mut text);
        h.record(vec![typed(0, "b")], (0, 0), (1, 1), Kind::Other, true);
        text.insert(0, 'b');
        assert!(!h.can_redo());
    }

    #[test]
    fn backspaces_group_together() {
        let mut h = History::default();
        let mut text = String::from("abc");
        let mut caret = 3;
        for _ in 0..2 {
            let before = (caret, caret);
            let removed = text[caret - 1..caret].to_string();
            text.remove(caret - 1);
            caret -= 1;
            h.record(
                vec![Edit { at: caret, removed, inserted: String::new() }],
                before,
                (caret, caret),
                Kind::Erasing,
                false,
            );
        }
        assert_eq!(text, "a");
        h.undo(&mut text);
        assert_eq!(text, "abc");
    }

    #[test]
    fn a_group_is_capped_in_length() {
        let mut h = History::default();
        let mut text = String::new();
        let mut caret = 0;
        type_text(&mut h, &mut text, &mut caret, &"x".repeat(GROUP_CHARS + 10));
        h.undo(&mut text);
        assert_eq!(text.len(), GROUP_CHARS, "the first group is kept to its cap");
    }

    #[test]
    fn steps_are_limited_by_bytes() {
        let mut h = History::default();
        let big = "x".repeat(MAX_BYTES / 2);
        h.record(vec![typed(0, &big)], (0, 0), (big.len(), big.len()), Kind::Other, true);
        h.record(vec![typed(0, &big)], (0, 0), (big.len(), big.len()), Kind::Other, true);
        h.record(vec![typed(0, &big)], (0, 0), (big.len(), big.len()), Kind::Other, true);
        assert!(h.bytes <= MAX_BYTES, "kept {} bytes", h.bytes);
        assert!(h.can_undo(), "the newest step is always kept");
    }

    #[test]
    fn a_multi_edit_command_is_undone_in_reverse_order() {
        // Indent two lines of "a\nb" as one command: edits applied from the end.
        let mut text = String::from("a\nb");
        let mut h = History::default();
        let edits = vec![
            Edit { at: 2, removed: String::new(), inserted: "  ".into() },
            Edit { at: 0, removed: String::new(), inserted: "  ".into() },
        ];
        // Apply them as recorded.
        for e in &edits {
            text.replace_range(e.at..e.at, &e.inserted);
        }
        assert_eq!(text, "  a\n  b");
        h.record(edits, (0, 0), (0, 0), Kind::Other, true);
        h.undo(&mut text);
        assert_eq!(text, "a\nb");
        h.redo(&mut text);
        assert_eq!(text, "  a\n  b");
    }

    #[test]
    fn changed_middle_keeps_the_shared_ends() {
        assert_eq!(changed_middle("hello world", "hello there world"), (6..6, "there "));
        assert_eq!(changed_middle("abc", "abc"), (3..3, ""));
        assert_eq!(changed_middle("abc", "xbz"), (0..3, "xbz"));
        assert_eq!(changed_middle("", "new"), (0..0, "new"));
        assert_eq!(changed_middle("gone", ""), (0..4, ""));
    }

    #[test]
    fn changed_middle_respects_characters() {
        let old = "é-x";
        let new = "è-x";
        let (range, mid) = changed_middle(old, new);
        assert!(old.is_char_boundary(range.start) && old.is_char_boundary(range.end));
        assert_eq!(format!("{}{}{}", &old[..range.start], mid, &old[range.end..]), new);
    }
}
