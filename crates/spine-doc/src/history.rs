//! Undo and redo as whole-document snapshots, with grouping of typing.

use crate::model::Document;
use crate::ops::Selection;

const LIMIT: usize = 500;

#[derive(Default)]
pub struct History {
    undo: Vec<(Document, Selection)>,
    redo: Vec<(Document, Selection)>,
    last_group: Option<&'static str>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// Call before changing the document. Consecutive records with the same
    /// `group` (e.g. `"typing"`) share one undo step; `None` never groups.
    pub fn record(&mut self, doc: &Document, sel: Selection, group: Option<&'static str>) {
        self.redo.clear();
        if group.is_some() && group == self.last_group {
            return;
        }
        self.undo.push((doc.clone(), sel));
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.last_group = group;
    }

    /// Ends the current typing group, e.g. after the caret moves.
    pub fn break_group(&mut self) {
        self.last_group = None;
    }

    /// Restores the previous state. Returns the selection to restore.
    pub fn undo(&mut self, doc: &mut Document, sel: Selection) -> Option<Selection> {
        let (previous, prev_sel) = self.undo.pop()?;
        self.redo.push((std::mem::replace(doc, previous), sel));
        self.last_group = None;
        Some(prev_sel)
    }

    pub fn redo(&mut self, doc: &mut Document, sel: Selection) -> Option<Selection> {
        let (next, next_sel) = self.redo.pop()?;
        self.undo.push((std::mem::replace(doc, next), sel));
        self.last_group = None;
        Some(next_sel)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, Run};

    fn doc(text: &str) -> Document {
        Document {
            title: String::new(),
            blocks: vec![Block::para(vec![Run::plain(text)])],
            ..Default::default()
        }
    }

    #[test]
    fn undo_and_redo_restore_documents() {
        let mut h = History::new();
        let mut d = doc("a");
        h.record(&d, Selection::caret(1), None);
        d = doc("ab");
        let sel = h.undo(&mut d, Selection::caret(2)).unwrap();
        assert_eq!(d, doc("a"));
        assert_eq!(sel, Selection::caret(1));
        h.redo(&mut d, Selection::caret(1)).unwrap();
        assert_eq!(d, doc("ab"));
    }

    #[test]
    fn typing_groups_into_one_step() {
        let mut h = History::new();
        let mut d = doc("");
        h.record(&d, Selection::caret(0), Some("typing"));
        d = doc("a");
        h.record(&d, Selection::caret(1), Some("typing"));
        d = doc("ab");
        h.undo(&mut d, Selection::caret(2));
        assert_eq!(d, doc(""));
        assert!(!h.can_undo());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut h = History::new();
        let mut d = doc("a");
        h.record(&d, Selection::caret(1), None);
        d = doc("b");
        h.undo(&mut d, Selection::caret(0));
        assert!(h.can_redo());
        h.record(&d, Selection::caret(0), None);
        assert!(!h.can_redo());
    }
}
