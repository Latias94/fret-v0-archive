//! Deterministic state transitions for a controlled dialog.
//!
//! Layer installation, focus routing, and dismissal ingress belong to `fret-ui`. This module owns
//! only the reusable open/close policy that recipe crates can embed in an Entity-backed `View`.

/// Why an open dialog requested a close transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogCloseReason {
    CloseControl,
    Escape,
    OutsidePress,
    Programmatic,
}

/// One author- or mechanism-originated dialog transition request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogEvent {
    Open,
    Toggle,
    Close(DialogCloseReason),
    SetOpen(bool),
}

/// Focus handoff implied by an accepted dialog transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogFocusIntent {
    None,
    MoveIntoDialog,
    RestoreTrigger,
}

/// Result of applying one event to [`DialogState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogTransition {
    changed: bool,
    open: bool,
    close_reason: Option<DialogCloseReason>,
    focus: DialogFocusIntent,
}

impl DialogTransition {
    pub const fn changed(self) -> bool {
        self.changed
    }

    pub const fn is_open(self) -> bool {
        self.open
    }

    pub const fn close_reason(self) -> Option<DialogCloseReason> {
        self.close_reason
    }

    pub const fn focus_intent(self) -> DialogFocusIntent {
        self.focus
    }
}

/// Minimal controlled dialog state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DialogState {
    open: bool,
}

impl DialogState {
    pub const fn new(open: bool) -> Self {
        Self { open }
    }

    pub const fn is_open(self) -> bool {
        self.open
    }

    pub fn apply(&mut self, event: DialogEvent) -> DialogTransition {
        let previous = self.open;
        let (next, close_reason) = match event {
            DialogEvent::Open => (true, None),
            DialogEvent::Toggle => (
                !previous,
                previous.then_some(DialogCloseReason::Programmatic),
            ),
            DialogEvent::Close(reason) => (false, previous.then_some(reason)),
            DialogEvent::SetOpen(open) => (
                open,
                (previous && !open).then_some(DialogCloseReason::Programmatic),
            ),
        };
        self.open = next;
        let changed = previous != next;
        let focus = match (previous, next) {
            (false, true) => DialogFocusIntent::MoveIntoDialog,
            (true, false) => DialogFocusIntent::RestoreTrigger,
            _ => DialogFocusIntent::None,
        };
        DialogTransition {
            changed,
            open: next,
            close_reason,
            focus,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_and_closing_emit_exact_focus_handoffs() {
        let mut state = DialogState::default();

        let opened = state.apply(DialogEvent::Open);
        assert!(opened.changed());
        assert!(opened.is_open());
        assert_eq!(opened.close_reason(), None);
        assert_eq!(opened.focus_intent(), DialogFocusIntent::MoveIntoDialog);

        let closed = state.apply(DialogEvent::Close(DialogCloseReason::Escape));
        assert!(closed.changed());
        assert!(!closed.is_open());
        assert_eq!(closed.close_reason(), Some(DialogCloseReason::Escape));
        assert_eq!(closed.focus_intent(), DialogFocusIntent::RestoreTrigger);
    }

    #[test]
    fn redundant_requests_are_idempotent_and_do_not_replay_focus() {
        let mut state = DialogState::new(true);

        let opened = state.apply(DialogEvent::Open);
        assert!(!opened.changed());
        assert_eq!(opened.focus_intent(), DialogFocusIntent::None);

        let closed = state.apply(DialogEvent::Close(DialogCloseReason::OutsidePress));
        assert!(closed.changed());
        assert_eq!(closed.close_reason(), Some(DialogCloseReason::OutsidePress));

        let closed_again = state.apply(DialogEvent::Close(DialogCloseReason::CloseControl));
        assert!(!closed_again.changed());
        assert_eq!(closed_again.close_reason(), None);
        assert_eq!(closed_again.focus_intent(), DialogFocusIntent::None);
    }

    #[test]
    fn toggle_and_programmatic_close_keep_a_stable_reason_contract() {
        let mut state = DialogState::default();
        assert!(state.apply(DialogEvent::Toggle).is_open());

        let toggled_closed = state.apply(DialogEvent::Toggle);
        assert_eq!(
            toggled_closed.close_reason(),
            Some(DialogCloseReason::Programmatic)
        );

        assert!(state.apply(DialogEvent::SetOpen(true)).is_open());
        let set_closed = state.apply(DialogEvent::SetOpen(false));
        assert_eq!(
            set_closed.close_reason(),
            Some(DialogCloseReason::Programmatic)
        );
    }
}
