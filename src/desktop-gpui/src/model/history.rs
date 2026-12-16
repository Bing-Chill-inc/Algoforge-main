//! Snapshot-based undo/redo. Every user action records the document state before
//! it; a revision number per state drives the unsaved-changes indicator.

use super::document::Document;

const LIMIT: usize = 500;

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<(Document, u64)>,
    redo: Vec<(Document, u64)>,
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an action: `before` is the state prior to the change, `current` the
    /// state after it. Nothing is recorded when the action changed nothing.
    pub fn commit(&mut self, before: Document, current: &Document) -> bool {
        if before == *current {
            return false;
        }
        self.undo.push((before, self.revision));
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.next_revision += 1;
        self.revision = self.next_revision;
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self, current: &mut Document) -> bool {
        let Some((doc, rev)) = self.undo.pop() else { return false };
        self.redo.push((std::mem::replace(current, doc), self.revision));
        self.revision = rev;
        true
    }

    pub fn redo(&mut self, current: &mut Document) -> bool {
        let Some((doc, rev)) = self.redo.pop() else { return false };
        self.undo.push((std::mem::replace(current, doc), self.revision));
        self.revision = rev;
        true
    }

    pub fn mark_saved(&mut self) {
        self.saved_revision = self.revision;
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Forget everything (a new document was loaded in place).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ElementType, MAIN_PLAN};

    #[test]
    fn undo_redo_and_dirty_state() {
        let mut doc = Document::new();
        let mut h = History::new();
        assert!(!h.is_dirty());
        let before = doc.clone();
        doc.add_node(MAIN_PLAN, 1.0, 1.0, ElementType::Exit.new_kind());
        assert!(h.commit(before, &doc));
        assert!(h.is_dirty());
        h.mark_saved();
        assert!(!h.is_dirty());
        assert!(h.undo(&mut doc));
        assert!(doc.is_empty() && h.is_dirty());
        assert!(h.redo(&mut doc));
        assert!(!doc.is_empty() && !h.is_dirty());
        assert!(!h.commit(doc.clone(), &doc));
    }
}
