/// Entry counts and semantic capacities of a window frame's record indexes.
///
/// In slotmap 1.1.1, SecondaryMap capacity is its backing slot vector's capacity minus the sentinel;
/// it includes vacant slots. HashMap capacity is a lower bound on the number of identity entries
/// that fit without reallocation, not the raw bucket count.
#[doc(hidden)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WindowUiFrameRecordStorage {
    /// Occupied node record entries.
    pub records: u64,
    /// Owned payloads plus all payloads in unique blocks reachable from this directory.
    /// Includes unindexed block records; excludes independent external data pins.
    pub retained_records: u64,
    /// Payloads in those unique shared blocks, not the number of shared directory slots.
    pub shared_records: u64,
    /// Unique immutable blocks reachable from this directory.
    pub shared_blocks: u64,
    /// Record directory slot capacity, including vacant slots and excluding the sentinel.
    pub record_slots_capacity: u64,
    /// Distinct element identities in the reverse index, not the number of node bindings.
    pub element_identities: u64,
    /// Semantic identity-entry capacity reported by HashMap.
    pub element_identity_capacity: u64,
}

/// Entry counts and semantic capacities of a window frame's top-level containers.
///
/// Directory and stamp capacities use SecondaryMap slot semantics, including vacant slots and
/// excluding the sentinel. Child directory counts do not count individual child nodes.
#[doc(hidden)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WindowUiFrameStorage {
    /// Node record and reverse-identity index storage.
    pub records: WindowUiFrameRecordStorage,
    /// Occupied parent-to-children directory entries.
    pub child_directories: u64,
    /// Child directory slot capacity, excluding children Arc payloads.
    pub child_directory_slots_capacity: u64,
    /// Occupied accessibility stamp entries.
    pub accessibility_stamps: u64,
    /// Accessibility stamp directory slot capacity.
    pub accessibility_stamp_slots_capacity: u64,
}
