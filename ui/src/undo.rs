//! What was there before each change, to go back (Ctrl+Z) and forward again.

use std::time::{Duration, Instant};

/// Changes closer than this are one: a word being typed, a bar being dragged.
const TOGETHER: Duration = Duration::from_millis(600);
const KEEP: usize = 100;

#[derive(Debug, Clone)]
pub struct Undo<T> {
    past: Vec<T>,
    future: Vec<T>,
    last: Option<Instant>,
}

impl<T> Default for Undo<T> {
    fn default() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
            last: None,
        }
    }
}

impl<T> Undo<T> {
    /// Call after a change, with what there was before it.
    pub(crate) fn changed(&mut self, before: T, now: Instant) {
        let together = self
            .last
            .is_some_and(|last| now.duration_since(last) < TOGETHER);
        self.last = Some(now);
        self.future.clear();
        if together && !self.past.is_empty() {
            return;
        }
        if self.past.len() == KEEP {
            self.past.remove(0);
        }
        self.past.push(before);
    }

    /// The next change is another one, however soon it comes.
    pub(crate) fn pause(&mut self) {
        self.last = None;
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// What to go back to; `current` is kept to come forward again.
    pub(crate) fn undo(&mut self, current: T) -> Option<T> {
        let before = self.past.pop()?;
        self.future.push(current);
        self.last = None;
        Some(before)
    }

    pub(crate) fn redo(&mut self, current: T) -> Option<T> {
        let after = self.future.pop()?;
        self.past.push(current);
        self.last = None;
        Some(after)
    }
}

#[test]
fn quick_changes_are_undone_together() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut undo = Undo::default();
    undo.changed("", at(0));
    undo.changed("h", at(100));
    undo.changed("ho", at(5000));
    assert_eq!(undo.undo("hola"), Some("ho"));
    assert_eq!(undo.undo("ho"), Some(""));
    assert_eq!(undo.undo(""), None);
    assert_eq!(undo.redo(""), Some("ho"));
    assert_eq!(undo.redo("ho"), Some("hola"));
    assert_eq!(undo.redo("hola"), None);
    // A new change leaves nothing to come forward to.
    assert_eq!(undo.undo("hola"), Some("ho"));
    undo.changed("ho", at(5001));
    assert!(!undo.can_redo());
    assert_eq!(undo.undo("hoy"), Some("ho"));
}
