use serde::Serialize;

/// Committed model and authored mirror state frozen at the synchronous redraw boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct TypingSnapshot {
    pub draft: String,
    pub mirror: String,
    pub edits: u64,
}
