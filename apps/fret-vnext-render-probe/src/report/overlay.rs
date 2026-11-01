use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OverlayDismissal {
    Escape,
    OutsidePress,
}

/// Nested overlay state frozen at the synchronous redraw boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct OverlaySnapshot {
    pub parent_open: bool,
    pub child_open: bool,
    pub parent_actions: u64,
    pub child_actions: u64,
    pub parent_dismissals: u64,
    pub child_dismissals: u64,
    pub parent_closes: u64,
    pub child_closes: u64,
    pub parent_last_dismissal: Option<OverlayDismissal>,
    pub child_last_dismissal: Option<OverlayDismissal>,
}
