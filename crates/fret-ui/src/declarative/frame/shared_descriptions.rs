use super::{ElementInstance, FrameElementRecord};
use fret_runtime::window_publication::ViewPlacementId;
use std::ops::Deref;
use std::sync::Arc;

/// Immutable data for one exact authoring occurrence. Never retains a tree or executable owner.
pub(crate) struct PlacementDescriptions {
    pub(super) placement: ViewPlacementId,
    pub(super) records: Vec<FrameElementRecord>,
}

/// An owned fallback or a pinned position in an admitted immutable description block.
#[derive(Clone)]
pub(crate) enum FrameRecordHandle {
    Owned(Box<FrameElementRecord>),
    Shared {
        block: Arc<PlacementDescriptions>,
        index: usize,
    },
}

impl FrameRecordHandle {
    pub(crate) fn is_shared(&self) -> bool {
        matches!(self, Self::Shared { .. })
    }

    pub(crate) fn same_shared_description(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Shared {
                    block: left,
                    index: li,
                },
                Self::Shared {
                    block: right,
                    index: ri,
                },
            ) => li == ri && Arc::ptr_eq(left, right),
            _ => false,
        }
    }

    pub(crate) fn into_owned(self) -> FrameElementRecord {
        match self {
            Self::Owned(record) => *record,
            Self::Shared { .. } => panic!("a shared description cannot be materialized implicitly"),
        }
    }

    pub(crate) fn owned_instance_mut(&mut self) -> &mut ElementInstance {
        match self {
            Self::Owned(record) => &mut record.instance,
            Self::Shared { .. } => {
                panic!("an immutable description cannot acquire mutable custody")
            }
        }
    }
}

impl From<FrameElementRecord> for FrameRecordHandle {
    fn from(record: FrameElementRecord) -> Self {
        Self::Owned(Box::new(record))
    }
}

impl Deref for FrameRecordHandle {
    type Target = FrameElementRecord;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Owned(record) => record,
            Self::Shared { block, index } => &block.records[*index],
        }
    }
}

impl std::fmt::Debug for FrameRecordHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameRecordHandle")
            .field("shared", &self.is_shared())
            .field("record", &**self)
            .finish()
    }
}
