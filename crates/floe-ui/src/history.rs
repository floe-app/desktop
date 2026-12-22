//! Undo and redo for the open take's look and trim. Every state is a whole scene, so
//! undoing never has to know what changed: a slider, a backdrop, a switch or a trim.
//! The history belongs to the take it was made in and is dropped when another take
//! opens.

/// Past and future states around the one on screen.
#[derive(Debug)]
pub(super) struct History<T> {
    /// The state saved last; a change is recorded against it.
    saved: T,
    past: Vec<T>,
    future: Vec<T>,
}

/// Oldest states are forgotten beyond this many steps, so a long session does not
/// keep every slider release.
const LIMIT: usize = 200;

impl<T: Clone + PartialEq> History<T> {
    /// A history that starts at `state`, with nothing to undo.
    pub fn new(state: T) -> Self {
        Self {
            saved: state,
            past: Vec::new(),
            future: Vec::new(),
        }
    }

    /// A preview shown during a gesture is not yet a scene we can export.
    pub fn is_current(&self, state: &T) -> bool {
        *state == self.saved
    }

    /// `state` was saved. A state equal to the last saved one is not a step; any other
    /// becomes the new present and clears what could be redone. Returns whether a step
    /// was recorded.
    pub fn commit(&mut self, state: &T) -> bool {
        if self.is_current(state) {
            return false;
        }
        let before = std::mem::replace(&mut self.saved, state.clone());
        self.past.push(before);
        if self.past.len() > LIMIT {
            self.past.remove(0);
        }
        self.future.clear();
        true
    }

    /// The state before the present one, which becomes the present. `None` when there
    /// is nothing to undo.
    pub fn undo(&mut self) -> Option<T> {
        let before = self.past.pop()?;
        let now = std::mem::replace(&mut self.saved, before.clone());
        self.future.push(now);
        Some(before)
    }

    /// The state undone last, which becomes the present again.
    pub fn redo(&mut self) -> Option<T> {
        let after = self.future.pop()?;
        let now = std::mem::replace(&mut self.saved, after.clone());
        self.past.push(now);
        Some(after)
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::{History, LIMIT};

    #[test]
    fn a_drag_preview_is_not_current_until_release() {
        let mut history = History::new((9, 11));
        assert!(!history.is_current(&(10, 12)));
        assert!(history.commit(&(10, 12)));
        assert!(history.is_current(&(10, 12)));
        assert_eq!(history.undo(), Some((9, 11)));
        assert!(history.is_current(&(9, 11)));
    }

    #[test]
    fn a_new_history_has_nothing_to_undo_or_redo() {
        let mut h = History::new(0);
        assert!(!h.can_undo() && !h.can_redo());
        assert_eq!(h.undo(), None);
        assert_eq!(h.redo(), None);
    }

    #[test]
    fn undo_and_redo_walk_the_saved_states() {
        let mut h = History::new(0);
        assert!(h.commit(&1));
        assert!(h.commit(&2));
        assert_eq!(h.undo(), Some(1));
        assert_eq!(h.undo(), Some(0));
        assert_eq!(h.undo(), None);
        assert_eq!(h.redo(), Some(1));
        assert_eq!(h.redo(), Some(2));
        assert_eq!(h.redo(), None);
    }

    #[test]
    fn saving_the_same_state_again_is_not_a_step() {
        let mut h = History::new(0);
        assert!(!h.commit(&0));
        assert!(h.commit(&1));
        assert!(!h.commit(&1));
        assert_eq!(h.undo(), Some(0));
        assert!(!h.can_undo());
    }

    #[test]
    fn a_new_change_after_undo_drops_what_could_be_redone() {
        let mut h = History::new(0);
        h.commit(&1);
        h.commit(&2);
        h.undo();
        assert!(h.can_redo());
        h.commit(&5);
        assert!(!h.can_redo());
        assert_eq!(h.undo(), Some(1));
    }

    #[test]
    fn a_state_reached_by_undo_is_what_the_next_change_is_measured_against() {
        let mut h = History::new(0);
        h.commit(&1);
        h.undo();
        // Saving the state undo returned is not another step.
        assert!(!h.commit(&0));
        assert!(h.can_redo());
    }

    #[test]
    fn only_the_newest_steps_are_kept() {
        let mut h = History::new(0);
        for state in 1..=LIMIT + 50 {
            h.commit(&state);
        }
        let mut undone = 0;
        while h.undo().is_some() {
            undone += 1;
        }
        assert_eq!(undone, LIMIT);
    }
}
