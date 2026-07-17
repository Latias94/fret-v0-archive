use std::num::NonZeroU64;
use std::sync::Arc;

use crate::{AppWindowId, NodeId};

use super::SemanticsSnapshot;

/// Stable identity of one semantics tree instance.
///
/// Tree owners allocate non-zero values without reuse. Platform hosts only retain and echo the
/// value associated with a published snapshot; they must not synthesize replacement identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SemanticsTreeId(NonZeroU64);

impl SemanticsTreeId {
    /// Restores an identity at a trusted tree-owner or host boundary.
    ///
    /// This constructor exists for tree allocation, platform transport, and deterministic tests.
    /// Callers remain responsible for the non-reuse requirement.
    pub const fn from_raw(raw: u64) -> Result<Self, SemanticsTreeIdError> {
        match NonZeroU64::new(raw) {
            Some(raw) => Ok(Self(raw)),
            None => Err(SemanticsTreeIdError::Zero),
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticsTreeIdError {
    Zero,
}

impl std::fmt::Display for SemanticsTreeIdError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zero => formatter.write_str("semantics tree ID must be non-zero"),
        }
    }
}

impl std::error::Error for SemanticsTreeIdError {}

/// Monotonic revision of a published semantics snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SemanticsRevision(NonZeroU64);

impl SemanticsRevision {
    pub const fn initial() -> Self {
        Self(NonZeroU64::MIN)
    }

    /// Restores a revision at a trusted publisher or host boundary.
    pub const fn from_raw(raw: u64) -> Result<Self, SemanticsRevisionError> {
        match NonZeroU64::new(raw) {
            Some(raw) => Ok(Self(raw)),
            None => Err(SemanticsRevisionError::Zero),
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    /// Advances the revision without wrapping into a reused coordinate.
    pub fn checked_next(self) -> Result<Self, SemanticsRevisionError> {
        self.0
            .checked_add(1)
            .map(Self)
            .ok_or(SemanticsRevisionError::Overflow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticsRevisionError {
    Zero,
    Overflow,
}

impl std::fmt::Display for SemanticsRevisionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zero => formatter.write_str("semantics revision must be non-zero"),
            Self::Overflow => {
                formatter.write_str("semantics revision overflow requires a new tree identity")
            }
        }
    }
}

impl std::error::Error for SemanticsRevisionError {}

/// Finite numeric replacement carried by an accessibility action.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticsNumericValue(f64);

impl SemanticsNumericValue {
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    pub const fn get(self) -> f64 {
        self.0
    }
}

/// Complete value replacement for a text or numeric control.
#[derive(Debug, Clone, PartialEq)]
pub enum SemanticsActionValue {
    Text(String),
    Numeric(SemanticsNumericValue),
}

/// Finite logical scroll delta in the target's portable coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticsScrollDelta {
    x: f64,
    y: f64,
}

impl SemanticsScrollDelta {
    pub fn new(x: f64, y: f64) -> Option<Self> {
        (x.is_finite() && y.is_finite()).then_some(Self { x, y })
    }

    pub const fn x(self) -> f64 {
        self.x
    }

    pub const fn y(self) -> f64 {
        self.y
    }
}

/// Directed UTF-8 byte selection for a portable semantics text value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SemanticsTextSelection {
    anchor: u32,
    focus: u32,
}

impl SemanticsTextSelection {
    pub const fn new(anchor: u32, focus: u32) -> Self {
        Self { anchor, focus }
    }

    pub const fn anchor(self) -> u32 {
        self.anchor
    }

    pub const fn focus(self) -> u32 {
        self.focus
    }
}

/// One backend-neutral accessibility operation addressed to an exact semantics target.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SemanticsAction {
    Focus,
    Invoke,
    SetValue(SemanticsActionValue),
    Decrement,
    Increment,
    ScrollBy(SemanticsScrollDelta),
    SetTextSelection(SemanticsTextSelection),
    ReplaceSelectedText(String),
}

/// Accessibility action paired with the snapshot coordinates that advertised it.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticsActionRequest {
    pub window: AppWindowId,
    pub tree: SemanticsTreeId,
    pub revision: SemanticsRevision,
    pub target: NodeId,
    pub action: SemanticsAction,
}

/// Fail-closed reason returned before an accessibility action mutates UI state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SemanticsActionRejectReason {
    WrongWindow,
    StaleTree,
    StaleSnapshot,
    StaleTarget,
    BarrierRejected,
    UnsupportedAction,
    Disabled,
    ReadOnly,
    ActiveComposition,
    InvalidPayload,
    StaleHandler,
}

/// Observable result of routing one accessibility action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SemanticsActionOutcome {
    Handled,
    Rejected(SemanticsActionRejectReason),
}

/// Immutable semantics publication retained by a platform accessibility host.
///
/// The tree identity and revision travel with the exact snapshot they coordinate. Hosts retain
/// this value as a unit until every native action referring to that publication has been decoded.
#[derive(Debug, Clone)]
pub struct PublishedSemanticsSnapshot {
    tree: SemanticsTreeId,
    revision: SemanticsRevision,
    snapshot: Arc<SemanticsSnapshot>,
}

impl PublishedSemanticsSnapshot {
    pub fn new(
        tree: SemanticsTreeId,
        revision: SemanticsRevision,
        snapshot: Arc<SemanticsSnapshot>,
    ) -> Self {
        Self {
            tree,
            revision,
            snapshot,
        }
    }

    pub fn window(&self) -> AppWindowId {
        self.snapshot.window
    }

    pub const fn tree(&self) -> SemanticsTreeId {
        self.tree
    }

    pub const fn revision(&self) -> SemanticsRevision {
        self.revision
    }

    pub fn snapshot(&self) -> &SemanticsSnapshot {
        &self.snapshot
    }
}
