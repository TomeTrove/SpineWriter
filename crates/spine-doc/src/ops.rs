//! Editing operations on a [`Document`].
//!
//! Positions are *global character offsets*. The document is viewed as text:
//! each text block contributes its characters, each atomic block (image, rule,
//! code block, raw markup) contributes one object character, and blocks are
//! separated by a `'\n'` boundary. A position `p` sits between characters
//! `p - 1` and `p`. Every operation returns the new caret position.

use crate::model::{normalize_runs, without_id, Attrs, Block, Document, Marks, Run};
use std::ops::Range;

/// Stands in for an atomic block in the flat text view.
pub const OBJECT_CHAR: char = '\u{FFFC}';

/// A caret (`anchor == head`) or a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Selection {
            anchor: pos,
            head: pos,
        }
    }

    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
}

/// The kind of a text block, as set by the formatting commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    Quote,
    ListItem { ordered: bool },
}

/// Inline marks that can be toggled over a selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Code,
}

// ---------------------------------------------------------------------------
// Layout queries
// ---------------------------------------------------------------------------

fn runs_of(block: &Block) -> Option<&Vec<Run>> {
    match block {
        Block::Paragraph { runs, .. }
        | Block::Heading { runs, .. }
        | Block::Quote { runs, .. }
        | Block::ListItem { runs, .. } => Some(runs),
        _ => None,
    }
}

fn runs_of_mut(block: &mut Block) -> Option<&mut Vec<Run>> {
    match block {
        Block::Paragraph { runs, .. }
        | Block::Heading { runs, .. }
        | Block::Quote { runs, .. }
        | Block::ListItem { runs, .. } => Some(runs),
        _ => None,
    }
}

/// The attributes of a text block (empty for other blocks).
fn attrs_of(block: &Block) -> Attrs {
    match block {
        Block::Paragraph { attrs, .. }
        | Block::Heading { attrs, .. }
        | Block::Quote { attrs, .. }
        | Block::ListItem { attrs, .. } => attrs.clone(),
        _ => Vec::new(),
    }
}

fn kind_of(block: &Block) -> Option<BlockKind> {
    match block {
        Block::Paragraph { .. } => Some(BlockKind::Paragraph),
        Block::Heading { level, .. } => Some(BlockKind::Heading(*level)),
        Block::Quote { .. } => Some(BlockKind::Quote),
        Block::ListItem { ordered, .. } => Some(BlockKind::ListItem { ordered: *ordered }),
        _ => None,
    }
}

/// A text block of `kind` holding `runs` and `attrs`.
fn with_runs(kind: BlockKind, runs: Vec<Run>, attrs: Attrs) -> Block {
    match kind {
        BlockKind::Paragraph => Block::Paragraph { runs, attrs },
        BlockKind::Heading(level) => Block::Heading { level, runs, attrs },
        BlockKind::Quote => Block::Quote { runs, attrs },
        BlockKind::ListItem { ordered } => Block::ListItem { ordered, runs, attrs },
    }
}

fn block_len(block: &Block) -> usize {
    match runs_of(block) {
        Some(runs) => runs.iter().map(|r| r.text.chars().count()).sum(),
        None => 1,
    }
}

/// Global start offset of every block.
pub fn block_starts(doc: &Document) -> Vec<usize> {
    let mut starts = Vec::with_capacity(doc.blocks.len());
    let mut pos = 0;
    for block in &doc.blocks {
        starts.push(pos);
        pos += block_len(block) + 1;
    }
    starts
}

/// Length of the flat text view, in characters.
pub fn total_len(doc: &Document) -> usize {
    match doc.blocks.last() {
        None => 0,
        Some(last) => block_starts(doc).last().copied().unwrap_or(0) + block_len(last),
    }
}

/// The block index and the offset inside it for a global position.
pub fn locate(doc: &Document, pos: usize) -> (usize, usize) {
    if doc.blocks.is_empty() {
        return (0, 0);
    }
    let pos = pos.min(total_len(doc));
    let starts = block_starts(doc);
    let mut index = 0;
    for (i, &start) in starts.iter().enumerate() {
        if start <= pos {
            index = i;
        } else {
            break;
        }
    }
    (index, pos - starts[index])
}

/// The global position of `offset` inside block `block`.
pub fn position_of(doc: &Document, block: usize, offset: usize) -> usize {
    block_starts(doc).get(block).copied().unwrap_or(0) + offset
}

/// The flat text view: blocks joined by `'\n'`, atomic blocks as [`OBJECT_CHAR`].
pub fn flat_text(doc: &Document) -> String {
    let mut out = String::new();
    for (i, block) in doc.blocks.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match runs_of(block) {
            Some(runs) => runs.iter().for_each(|r| out.push_str(&r.text)),
            None => out.push(OBJECT_CHAR),
        }
    }
    out
}

/// The text between two global positions, as shown in the flat view.
pub fn text_between(doc: &Document, range: Range<usize>) -> String {
    flat_text(doc)
        .chars()
        .skip(range.start)
        .take(range.end - range.start)
        .collect()
}

/// Makes sure there is always at least one block.
pub fn ensure_nonempty(doc: &mut Document) {
    if doc.blocks.is_empty() {
        doc.blocks.push(Block::para(Vec::new()));
    }
}

// ---------------------------------------------------------------------------
// Run helpers
// ---------------------------------------------------------------------------

fn split_str(s: &str, chars: usize) -> (String, String) {
    let byte = s.char_indices().nth(chars).map(|(i, _)| i).unwrap_or(s.len());
    (s[..byte].to_string(), s[byte..].to_string())
}

/// Splits runs at character `at`.
fn split_runs(runs: &[Run], at: usize) -> (Vec<Run>, Vec<Run>) {
    let (mut head, mut tail) = (Vec::new(), Vec::new());
    let mut remaining = at;
    for run in runs {
        let n = run.text.chars().count();
        if remaining == 0 {
            tail.push(run.clone());
        } else if remaining >= n {
            head.push(run.clone());
            remaining -= n;
        } else {
            let (a, b) = split_str(&run.text, remaining);
            head.push(Run::with_marks(a, run.marks.clone()));
            tail.push(Run::with_marks(b, run.marks.clone()));
            remaining = 0;
        }
    }
    (head, tail)
}

/// Splits runs into (before, middle, after) for the character range `lo..hi`.
fn slice_runs(runs: &[Run], lo: usize, hi: usize) -> (Vec<Run>, Vec<Run>, Vec<Run>) {
    let (before, rest) = split_runs(runs, lo);
    let (middle, after) = split_runs(&rest, hi - lo);
    (before, middle, after)
}

fn set_mark(marks: &mut Marks, mark: Mark, on: bool) {
    match mark {
        Mark::Bold => marks.bold = on,
        Mark::Italic => marks.italic = on,
        Mark::Underline => marks.underline = on,
        Mark::Code => marks.code = on,
    }
}

fn has_mark(marks: &Marks, mark: Mark) -> bool {
    match mark {
        Mark::Bold => marks.bold,
        Mark::Italic => marks.italic,
        Mark::Underline => marks.underline,
        Mark::Code => marks.code,
    }
}

/// Text-block spans `(block, lo, hi)` covered by `a..b`, in local offsets.
fn spans(doc: &Document, a: usize, b: usize) -> Vec<(usize, usize, usize)> {
    if doc.blocks.is_empty() || a >= b {
        return Vec::new();
    }
    let (ba, oa) = locate(doc, a);
    let (bb, ob) = locate(doc, b);
    let mut out = Vec::new();
    for bi in ba..=bb {
        if let Some(_) = runs_of(&doc.blocks[bi]) {
            let len = block_len(&doc.blocks[bi]);
            let lo = if bi == ba { oa } else { 0 };
            let hi = if bi == bb { ob } else { len };
            if lo < hi {
                out.push((bi, lo, hi));
            }
        }
    }
    out
}

/// Applies `f` to the marks of every character in `a..b`.
fn map_marks(doc: &mut Document, a: usize, b: usize, f: impl Fn(&mut Marks)) {
    for (bi, lo, hi) in spans(doc, a, b) {
        let runs = runs_of_mut(&mut doc.blocks[bi]).expect("spans only cover text blocks");
        let (before, mut middle, after) = slice_runs(runs, lo, hi);
        for run in &mut middle {
            f(&mut run.marks);
        }
        let mut merged = before;
        merged.extend(middle);
        merged.extend(after);
        *runs = normalize_runs(merged);
    }
}

// ---------------------------------------------------------------------------
// Text editing
// ---------------------------------------------------------------------------

/// Inserts text at `pos`. Line breaks split blocks. `marks` overrides the
/// formatting of the inserted text; by default it continues the text before it.
pub fn insert_text(doc: &mut Document, pos: usize, text: &str, marks: Option<Marks>) -> usize {
    ensure_nonempty(doc);
    if text.is_empty() {
        return pos.min(total_len(doc));
    }
    if text.contains('\n') {
        let mut pos = pos;
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                pos = split_block(doc, pos);
            }
            pos = insert_text(doc, pos, line, marks.clone());
        }
        return pos;
    }

    let (b, o) = locate(doc, pos);
    let n = text.chars().count();
    match runs_of(&doc.blocks[b]) {
        Some(runs) => {
            let (mut head, tail) = split_runs(runs, o);
            let inherited = match (head.last(), tail.first()) {
                (Some(r), _) | (None, Some(r)) => r.marks.clone(),
                _ => Marks::default(),
            };
            head.push(Run::with_marks(text, marks.unwrap_or(inherited)));
            head.extend(tail);
            *runs_of_mut(&mut doc.blocks[b]).unwrap() = normalize_runs(head);
            position_of(doc, b, o + n)
        }
        None => {
            // Typing next to an image or rule starts a new paragraph beside it.
            let at = if o == 0 { b } else { b + 1 };
            let block = Block::para(vec![Run::with_marks(text, marks.unwrap_or_default())]);
            doc.blocks.insert(at, block);
            position_of(doc, at, n)
        }
    }
}

/// Splits the block at `pos` (Enter). Empty list items and quotes turn into
/// paragraphs, which is how a list or quote is exited.
pub fn split_block(doc: &mut Document, pos: usize) -> usize {
    ensure_nonempty(doc);
    let (b, o) = locate(doc, pos);
    let kind = match kind_of(&doc.blocks[b]) {
        Some(kind) => kind,
        None => {
            // Atomic block: Enter before or after it opens an empty paragraph.
            let at = if o == 0 { b } else { b + 1 };
            doc.blocks.insert(at, Block::para(Vec::new()));
            return position_of(doc, at, 0);
        }
    };
    let runs = runs_of(&doc.blocks[b]).unwrap().clone();
    let attrs = attrs_of(&doc.blocks[b]);
    let (head, tail) = split_runs(&runs, o);
    if matches!(kind, BlockKind::ListItem { .. } | BlockKind::Quote)
        && head.is_empty()
        && tail.is_empty()
    {
        doc.blocks[b] = Block::para(Vec::new());
        return position_of(doc, b, 0);
    }
    let second = match kind {
        BlockKind::Heading(_) => BlockKind::Paragraph,
        other => other,
    };
    doc.blocks[b] = with_runs(kind, normalize_runs(head), attrs.clone());
    doc.blocks.insert(b + 1, with_runs(second, normalize_runs(tail), without_id(&attrs)));
    position_of(doc, b + 1, 0)
}

/// Deletes the characters in `a..b`. Deleting across blocks merges them; the
/// first block keeps its kind.
pub fn delete_range(doc: &mut Document, a: usize, b: usize) -> usize {
    ensure_nonempty(doc);
    let (a, b) = (a.min(b), a.max(b).min(total_len(doc)));
    if a == b {
        return a;
    }
    let (ba, oa) = locate(doc, a);
    let (bb, ob) = locate(doc, b);

    if ba == bb {
        match runs_of(&doc.blocks[ba]) {
            Some(runs) => {
                let (before, _, after) = slice_runs(runs, oa, ob);
                let mut merged = before;
                merged.extend(after);
                *runs_of_mut(&mut doc.blocks[ba]).unwrap() = normalize_runs(merged);
            }
            None => {
                if oa == 0 && ob == 1 {
                    doc.blocks.remove(ba);
                }
            }
        }
    } else {
        // Text blocks keep their surviving text; atomic blocks survive only
        // when the deletion stops just beside them.
        let first = doc.blocks[ba].clone();
        let last = doc.blocks[bb].clone();
        let mut replacement: Vec<Block> = Vec::new();
        match (runs_of(&first), runs_of(&last)) {
            (Some(fr), Some(lr)) => {
                let mut runs = split_runs(fr, oa).0;
                runs.extend(split_runs(lr, ob).1);
                let kind = kind_of(&first).expect("text block has a kind");
                replacement.push(with_runs(kind, normalize_runs(runs), attrs_of(&first)));
            }
            (fr, lr) => {
                match fr {
                    Some(fr) => {
                        let kind = kind_of(&first).expect("text block has a kind");
                        replacement.push(with_runs(kind, normalize_runs(split_runs(fr, oa).0), attrs_of(&first)));
                    }
                    None if oa > 0 => replacement.push(first.clone()),
                    None => {}
                }
                match lr {
                    Some(lr) => {
                        let kind = kind_of(&last).expect("text block has a kind");
                        replacement.push(with_runs(kind, normalize_runs(split_runs(lr, ob).1), attrs_of(&last)));
                    }
                    None if ob == 0 => replacement.push(last.clone()),
                    None => {}
                }
            }
        }
        doc.blocks.splice(ba..=bb, replacement);
    }
    repair_groups(doc);
    ensure_nonempty(doc);
    a.min(total_len(doc))
}

/// Removes container markers whose partner was deleted, so every `GroupStart`
/// still has its `GroupEnd`. The content stays in place, unwrapped.
fn repair_groups(doc: &mut Document) {
    let mut open: Vec<usize> = Vec::new();
    let mut keep = vec![true; doc.blocks.len()];
    for i in 0..doc.blocks.len() {
        match &doc.blocks[i] {
            Block::GroupStart { .. } => open.push(i),
            Block::GroupEnd { tag } => {
                let found = open.iter().rposition(|&s| {
                    matches!(&doc.blocks[s], Block::GroupStart { tag: t, .. } if t == tag)
                });
                match found {
                    Some(k) => {
                        for &unclosed in &open[k + 1..] {
                            keep[unclosed] = false;
                        }
                        open.truncate(k);
                    }
                    None => keep[i] = false,
                }
            }
            _ => {}
        }
    }
    for &unclosed in &open {
        keep[unclosed] = false;
    }
    if keep.iter().any(|k| !k) {
        let mut flags = keep.into_iter();
        doc.blocks.retain(|_| flags.next().unwrap_or(true));
    }
}

/// Backspace: deletes the character before `pos`. At the start of a heading,
/// list item or quote, first turns it back into a paragraph.
pub fn delete_backward(doc: &mut Document, pos: usize) -> usize {
    ensure_nonempty(doc);
    if pos == 0 {
        return 0;
    }
    let (b, o) = locate(doc, pos);
    if o == 0 {
        if let Some(kind) = kind_of(&doc.blocks[b]) {
            if kind != BlockKind::Paragraph {
                let attrs = attrs_of(&doc.blocks[b]);
                doc.blocks[b] = with_runs(BlockKind::Paragraph, runs_of(&doc.blocks[b]).unwrap().clone(), attrs);
                return pos;
            }
        }
    }
    delete_range(doc, pos - 1, pos)
}

/// Delete key: deletes the character after `pos`.
pub fn delete_forward(doc: &mut Document, pos: usize) -> usize {
    let total = total_len(doc);
    if pos >= total {
        return pos.min(total);
    }
    delete_range(doc, pos, pos + 1)
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

/// Toggles an inline mark over `a..b`. If every character already has it, the
/// mark is removed; otherwise it is added. Returns whether it is now applied.
pub fn toggle_mark(doc: &mut Document, a: usize, b: usize, mark: Mark) -> bool {
    let (a, b) = (a.min(b), a.max(b));
    let covered = spans(doc, a, b);
    if covered.is_empty() {
        return false;
    }
    let all_have = covered.iter().all(|&(bi, lo, hi)| {
        let runs = runs_of(&doc.blocks[bi]).unwrap();
        let (_, middle, _) = slice_runs(runs, lo, hi);
        middle.iter().all(|r| has_mark(&r.marks, mark))
    });
    let on = !all_have;
    map_marks(doc, a, b, |m| set_mark(m, mark, on));
    on
}

/// Sets or clears the link on `a..b`.
pub fn set_link(doc: &mut Document, a: usize, b: usize, href: Option<String>) {
    map_marks(doc, a, b, |m| m.link = href.clone());
}

/// Changes the kind of every text block touched by `a..b`.
pub fn set_block_kind(doc: &mut Document, a: usize, b: usize, kind: BlockKind) {
    ensure_nonempty(doc);
    let (a, b) = (a.min(b), a.max(b));
    let (ba, _) = locate(doc, a);
    let (bb, _) = locate(doc, b);
    for bi in ba..=bb {
        if let Some(runs) = runs_of(&doc.blocks[bi]).cloned() {
            let attrs = attrs_of(&doc.blocks[bi]);
            doc.blocks[bi] = with_runs(kind, runs, attrs);
        }
    }
}

/// Inserts an atomic block (image, rule, ...) after the block at `pos`. An empty
/// paragraph at `pos` is replaced instead. Returns the new block's position.
pub fn insert_block(doc: &mut Document, pos: usize, block: Block) -> usize {
    ensure_nonempty(doc);
    let (b, _) = locate(doc, pos);
    let replace = runs_of(&doc.blocks[b]).map_or(false, |_| block_len(&doc.blocks[b]) == 0);
    let at = if replace {
        doc.blocks[b] = block;
        b
    } else {
        doc.blocks.insert(b + 1, block);
        b + 1
    };
    position_of(doc, at, 0)
}

/// The kind of the text block containing `pos`, if it is a text block.
pub fn kind_at(doc: &Document, pos: usize) -> Option<BlockKind> {
    if doc.blocks.is_empty() {
        return None;
    }
    let (b, _) = locate(doc, pos);
    kind_of(&doc.blocks[b])
}

/// Marks in effect at `pos`: those of the character before it, or the one after
/// at the start of a block.
pub fn marks_at(doc: &Document, pos: usize) -> Marks {
    if doc.blocks.is_empty() {
        return Marks::default();
    }
    let (b, o) = locate(doc, pos);
    let Some(runs) = runs_of(&doc.blocks[b]) else {
        return Marks::default();
    };
    let (head, tail) = split_runs(runs, o);
    match (head.last(), tail.first()) {
        (Some(r), _) | (None, Some(r)) => r.marks.clone(),
        _ => Marks::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(text: &str) -> Block {
        Block::para(vec![Run::plain(text)])
    }

    fn doc_of(blocks: Vec<Block>) -> Document {
        Document {
            title: String::new(),
            blocks,
            ..Default::default()
        }
    }

    fn text_of(doc: &Document) -> Vec<String> {
        doc.blocks
            .iter()
            .map(|b| runs_of(b).map(|r| r.iter().map(|x| x.text.as_str()).collect()).unwrap_or_default())
            .collect()
    }

    fn bold() -> Marks {
        Marks {
            bold: true,
            ..Default::default()
        }
    }

    #[test]
    fn typing_inserts_at_caret() {
        let mut d = doc_of(vec![para("helo")]);
        let p = insert_text(&mut d, 3, "l", None);
        assert_eq!(text_of(&d), vec!["hello"]);
        assert_eq!(p, 4);
    }

    #[test]
    fn typing_inherits_marks_of_previous_character() {
        let mut d = doc_of(vec![Block::para(vec![Run::with_marks("ab", bold())])]);
        insert_text(&mut d, 2, "c", None);
        assert_eq!(d.blocks[0], Block::para(vec![Run::with_marks("abc", bold())]));
    }

    #[test]
    fn explicit_marks_override_inheritance() {
        let mut d = doc_of(vec![Block::para(vec![Run::with_marks("ab", bold())])]);
        insert_text(&mut d, 2, "c", Some(Marks::default()));
        assert_eq!(
            d.blocks[0],
            Block::para(vec![Run::with_marks("ab", bold()), Run::plain("c")])
        );
    }

    #[test]
    fn enter_splits_paragraph() {
        let mut d = doc_of(vec![para("hello world")]);
        let p = split_block(&mut d, 5);
        assert_eq!(text_of(&d), vec!["hello", " world"]);
        assert_eq!(p, 6);
    }

    #[test]
    fn enter_in_heading_continues_as_paragraph() {
        let mut d = doc_of(vec![Block::Heading { attrs: Vec::new(),
            level: 2,
            runs: vec![Run::plain("Title")],
        }]);
        split_block(&mut d, 5);
        assert_eq!(d.blocks[0], Block::Heading { attrs: Vec::new(), level: 2, runs: vec![Run::plain("Title")] });
        assert_eq!(d.blocks[1], Block::para(vec![]));
    }

    #[test]
    fn enter_in_list_item_makes_another_item_and_empty_one_exits() {
        let item = |t: &str| Block::ListItem { attrs: Vec::new(),
            ordered: false,
            runs: vec![Run::plain(t)],
        };
        let mut d = doc_of(vec![item("one")]);
        split_block(&mut d, 3);
        assert_eq!(d.blocks.len(), 2);
        assert!(matches!(d.blocks[1], Block::ListItem { .. }));
        // Enter again on the now-empty item leaves the list.
        split_block(&mut d, 4);
        assert_eq!(d.blocks[1], Block::para(vec![]));
    }

    #[test]
    fn delete_within_block() {
        let mut d = doc_of(vec![para("hello")]);
        let p = delete_range(&mut d, 1, 3);
        assert_eq!(text_of(&d), vec!["hlo"]);
        assert_eq!(p, 1);
    }

    #[test]
    fn backspace_across_boundary_merges_blocks_keeping_first_kind() {
        let mut d = doc_of(vec![
            Block::Heading { attrs: Vec::new(),
                level: 1,
                runs: vec![Run::plain("Head")],
            },
            para("body"),
        ]);
        // Position 4 is the end of the heading; backspace removes the separator.
        let p = delete_backward(&mut d, 5);
        assert_eq!(d.blocks.len(), 1);
        assert_eq!(d.blocks[0], Block::Heading { attrs: Vec::new(), level: 1, runs: vec![Run::plain("Headbody")] });
        assert_eq!(p, 4);
    }

    #[test]
    fn backspace_at_start_of_heading_turns_it_into_paragraph() {
        let mut d = doc_of(vec![Block::Heading { attrs: Vec::new(),
            level: 1,
            runs: vec![Run::plain("T")],
        }]);
        delete_backward(&mut d, 0);
        assert_eq!(d.blocks[0], Block::Heading { attrs: Vec::new(), level: 1, runs: vec![Run::plain("T")] });
        let mut d2 = doc_of(vec![para("x"), Block::Heading { attrs: Vec::new(),
            level: 1,
            runs: vec![Run::plain("T")],
        }]);
        delete_backward(&mut d2, 2);
        assert_eq!(d2.blocks[1], Block::para(vec![Run::plain("T")]));
    }

    #[test]
    fn delete_across_blocks_keeps_outer_text() {
        let mut d = doc_of(vec![para("abc"), para("def"), para("ghi")]);
        // From "b" (pos 1) to "h" (pos 9): removes "bc\ndef\ng".
        delete_range(&mut d, 1, 9);
        assert_eq!(text_of(&d), vec!["ahi"]);
    }

    #[test]
    fn image_can_be_deleted_with_backspace_and_typing_beside_it() {
        let mut d = doc_of(vec![
            para("a"),
            Block::Image { attrs: Vec::new(),
                src: "../images/x.png".into(),
                alt: String::new(),
            },
            para("b"),
        ]);
        // Flat view: "a" \n OBJ \n "b" -> OBJ is at position 2.
        assert_eq!(flat_text(&d), "a\n\u{FFFC}\nb");
        delete_backward(&mut d, 3); // after the image
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(text_of(&d), vec!["a", "b"]);
    }

    #[test]
    fn typing_after_image_starts_paragraph() {
        let mut d = doc_of(vec![Block::HorizontalRule]);
        let p = insert_text(&mut d, 1, "hi", None);
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(text_of(&d)[1], "hi");
        assert_eq!(p, 4);
    }

    #[test]
    fn toggle_bold_on_partial_selection_and_back() {
        let mut d = doc_of(vec![para("hello")]);
        assert!(toggle_mark(&mut d, 1, 4, Mark::Bold));
        assert_eq!(
            d.blocks[0],
            Block::para(vec![
                Run::plain("h"),
                Run::with_marks("ell", bold()),
                Run::plain("o"),
            ])
        );
        assert!(!toggle_mark(&mut d, 1, 4, Mark::Bold));
        assert_eq!(d.blocks[0], para("hello"));
    }

    #[test]
    fn toggle_mark_spans_blocks() {
        let mut d = doc_of(vec![para("ab"), para("cd")]);
        assert!(toggle_mark(&mut d, 1, 4, Mark::Italic));
        let italic = |t: &str| Run::with_marks(t, Marks { italic: true, ..Default::default() });
        assert_eq!(d.blocks[0], Block::para(vec![Run::plain("a"), italic("b")]));
        assert_eq!(d.blocks[1], Block::para(vec![italic("c"), Run::plain("d")]));
    }

    #[test]
    fn set_block_kind_and_link() {
        let mut d = doc_of(vec![para("title")]);
        set_block_kind(&mut d, 0, 0, BlockKind::Heading(1));
        assert!(matches!(d.blocks[0], Block::Heading { level: 1, .. }));
        set_link(&mut d, 0, 2, Some("https://example.com".into()));
        if let Block::Heading { runs, .. } = &d.blocks[0] {
            assert_eq!(runs[0].marks.link.as_deref(), Some("https://example.com"));
        } else {
            panic!("expected heading");
        }
    }

    #[test]
    fn multi_line_paste_creates_paragraphs() {
        let mut d = doc_of(vec![para("ab")]);
        let p = insert_text(&mut d, 1, "x\ny", None);
        assert_eq!(text_of(&d), vec!["ax", "yb"]);
        assert_eq!(p, 4); // "ax" + newline + "y" -> after the y
    }

    #[test]
    fn empty_document_stays_editable() {
        let mut d = Document::default();
        insert_text(&mut d, 0, "hi", None);
        assert_eq!(text_of(&d), vec!["hi"]);
        delete_range(&mut d, 0, 2);
        assert_eq!(d.blocks.len(), 1);
    }
}

#[cfg(test)]
mod attr_tests {
    use super::*;
    use crate::model::{attr, set_attr};

    fn classed(text: &str) -> Block {
        let mut attrs = Vec::new();
        set_attr(&mut attrs, "class", "lead");
        set_attr(&mut attrs, "id", "p1");
        Block::Paragraph {
            runs: vec![Run::plain(text)],
            attrs,
        }
    }

    fn doc(blocks: Vec<Block>) -> Document {
        Document {
            blocks,
            ..Default::default()
        }
    }

    #[test]
    fn split_keeps_attrs_on_head_and_drops_id_on_tail() {
        let mut d = doc(vec![classed("abcd")]);
        split_block(&mut d, 2);
        match (&d.blocks[0], &d.blocks[1]) {
            (Block::Paragraph { runs: a, attrs: aa }, Block::Paragraph { runs: b, attrs: ba }) => {
                assert_eq!(a[0].text, "ab");
                assert_eq!(b[0].text, "cd");
                assert_eq!(attr(aa, "class"), Some("lead"));
                assert_eq!(attr(aa, "id"), Some("p1"));
                assert_eq!(attr(ba, "class"), Some("lead"));
                assert_eq!(attr(ba, "id"), None);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn changing_kind_keeps_attrs() {
        let mut d = doc(vec![classed("Title")]);
        set_block_kind(&mut d, 0, 0, BlockKind::Heading(2));
        match &d.blocks[0] {
            Block::Heading { level, attrs, .. } => {
                assert_eq!(*level, 2);
                assert_eq!(attr(attrs, "class"), Some("lead"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn merging_keeps_first_blocks_attrs() {
        let mut second = classed("tail");
        if let Block::Paragraph { attrs, .. } = &mut second {
            set_attr(attrs, "class", "other");
        }
        let mut d = doc(vec![classed("head"), second]);
        delete_range(&mut d, 4, 5);
        match &d.blocks[0] {
            Block::Paragraph { attrs, runs } => {
                assert_eq!(attr(attrs, "class"), Some("lead"));
                assert_eq!(runs[0].text, "headtail");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn deleting_a_container_marker_unwraps_its_partner() {
        let mut d = doc(vec![
            Block::GroupStart {
                tag: "section".into(),
                attrs: Vec::new(),
            },
            Block::para(vec![Run::plain("inside")]),
            Block::GroupEnd {
                tag: "section".into(),
            },
        ]);
        // Delete the opening marker only: its close must not stay behind.
        delete_range(&mut d, 0, 1);
        assert!(!d.blocks.iter().any(|b| matches!(b, Block::GroupEnd { .. })));
        assert!(!d.blocks.iter().any(|b| matches!(b, Block::GroupStart { .. })));
        assert!(d.blocks.iter().any(|b| matches!(b, Block::Paragraph { .. })));
    }
}
