//! Test-only scalar observations of fresh UI manifests at the actual render boundary.
//! Shared-slice payload is counted as newly constructed ONLY for this fresh recording
//! conversion path; do not apply that inference to supplied or cached shared chunks.
//! Capture borrows the original manifest, allocates nothing, scans no ops, and clones
//! no owners. Bytes describe referenced shallow storage, not exclusive live/GPU bytes.

use std::mem::{size_of, size_of_val};

use fret_core::{SceneChunk, SceneChunkManifest, SceneChunkManifestEntry, SceneOp, TextBlobId};
use fret_ui::publication::WindowUiSceneAssemblyCosts;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub(crate) struct BufferObservation {
    pub(crate) entries: u64,
    pub(crate) manifest_entry_capacity: u64,
    pub(crate) ops: u64,
    pub(crate) text_blob_references: u64,
    pub(crate) logical_payload_bytes: u64,
    pub(crate) arc_slice_payload_bytes: u64,
    pub(crate) recorded_entries: u64,
    pub(crate) slice_entries: u64,
    pub(crate) retained_recording_ops_capacity: u64,
    pub(crate) retained_recording_text_capacity: u64,
    pub(crate) retained_recording_capacity_bytes: u64,
    pub(crate) retained_recording_spare_bytes: u64,
}

impl BufferObservation {
    /// Read before any manifest clone: its Vec capacity belongs to this exact owner.
    pub(crate) fn capture(manifest: &SceneChunkManifest) -> Self {
        let mut observed = Self {
            entries: manifest.len() as u64,
            manifest_entry_capacity: manifest.entries_capacity() as u64,
            ..Self::default()
        };
        for entry in manifest.entries() {
            let chunk = entry.chunk();
            let ops = chunk.ops_len();
            let text = chunk.text_blob_ids().len();
            let payload = (size_of_val(chunk.ops()) + size_of_val(chunk.text_blob_ids())) as u64;
            observed.ops += ops as u64;
            observed.text_blob_references += text as u64;
            observed.logical_payload_bytes += payload;
            if let Some((op_capacity, text_capacity)) = chunk.recorded_buffer_capacities() {
                assert!(ops > 0, "Recorded requires nonempty ops");
                for (len, cap) in [(ops, op_capacity), (text, text_capacity)] {
                    assert!(len <= cap);
                    // This checked per-buffer bound also requires cap == 0 when len == 0.
                    assert!(len.checked_mul(2).is_some_and(|limit| cap <= limit));
                }
                let capacity = op_capacity as u64 * size_of::<SceneOp>() as u64
                    + text_capacity as u64 * size_of::<TextBlobId>() as u64;
                observed.recorded_entries += 1;
                observed.retained_recording_ops_capacity += op_capacity as u64;
                observed.retained_recording_text_capacity += text_capacity as u64;
                observed.retained_recording_capacity_bytes += capacity;
                observed.retained_recording_spare_bytes += capacity - payload;
            } else {
                observed.slice_entries += 1;
                observed.arc_slice_payload_bytes += payload;
            }
        }
        observed
    }

    /// Compare with the same successful fresh UI assembly; A may be entirely Shared.
    pub(crate) fn assert_matches(&self, costs: &WindowUiSceneAssemblyCosts) {
        let c = costs;
        assert_eq!(c.operation.calls, 1);
        assert_eq!(c.operation.failures, 0);
        assert_eq!(
            *self,
            Self {
                entries: c.entries,
                manifest_entry_capacity: c.manifest_entry_capacity,
                ops: c.ops,
                text_blob_references: c.text_blob_references,
                logical_payload_bytes: c.logical_payload_bytes,
                arc_slice_payload_bytes: c.arc_slice_payload_bytes,
                recorded_entries: c.recorded_entries,
                slice_entries: c.slice_entries,
                retained_recording_ops_capacity: c.retained_recording_ops_capacity,
                retained_recording_text_capacity: c.retained_recording_text_capacity,
                retained_recording_capacity_bytes: c.retained_recording_capacity_bytes,
                retained_recording_spare_bytes: c.retained_recording_spare_bytes,
            }
        );
        let op_size = size_of::<SceneOp>() as u64;
        let text_size = size_of::<TextBlobId>() as u64;
        let entry_size = size_of::<SceneChunkManifestEntry>() as u64;
        assert_eq!(self.entries, self.recorded_entries + self.slice_entries);
        // Fresh Window assembly performs exactly one conversion, even when push drops empty output.
        assert_eq!(
            c.compact_recording_conversions,
            u64::from(self.recorded_entries == 0)
        );
        assert!(self.manifest_entry_capacity >= self.entries);
        assert_eq!(
            self.logical_payload_bytes,
            self.ops * op_size + self.text_blob_references * text_size
        );
        assert!(c.recording_ops_capacity >= self.ops);
        assert!(c.recording_text_capacity >= self.text_blob_references);
        assert_eq!(
            c.recording_buffer_capacity_bytes,
            c.recording_ops_capacity * op_size + c.recording_text_capacity * text_size
        );
        assert_eq!(
            self.retained_recording_capacity_bytes,
            self.retained_recording_ops_capacity * op_size
                + self.retained_recording_text_capacity * text_size
        );
        assert_eq!(
            self.logical_payload_bytes + self.retained_recording_spare_bytes,
            self.retained_recording_capacity_bytes + self.arc_slice_payload_bytes
        );
        if self.recorded_entries > 0 && self.slice_entries == 0 {
            assert_eq!(
                c.recording_ops_capacity,
                self.retained_recording_ops_capacity
            );
            assert_eq!(
                c.recording_text_capacity,
                self.retained_recording_text_capacity
            );
        }
        assert_eq!(c.scene_chunk_size_bytes, size_of::<SceneChunk>() as u64);
        assert_eq!(c.manifest_entry_size_bytes, entry_size);
        assert_eq!(
            c.boundary_fragment_entry_size_bytes,
            size_of::<fret_ui::tree::BoundarySceneFragmentEntry>() as u64
        );
        assert_eq!(
            c.manifest_entry_capacity_bytes,
            self.manifest_entry_capacity * entry_size
        );
    }
}
