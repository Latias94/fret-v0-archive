#[cfg(all(test, feature = "scene-storage-diagnostics"))]
mod storage_diagnostics_tests {
    use crate::TextBlobId;
    use crate::geometry::{Point, Rect};
    use crate::scene::storage_diagnostics::{
        RecordedBufferStorageSnapshot, recorded_buffer_storage_snapshot,
    };
    use crate::scene::{
        Color, DrawOrder, Paint, SceneChunk, SceneChunkManifest, SceneChunkManifestEntry, SceneOp,
        SceneRecording,
    };
    use std::sync::Arc;

    // Select one test per isolated process. These reads require quiescent writer seams;
    // neither matching arithmetic nor repeated snapshots establishes concurrent consistency.
    fn snapshot() -> RecordedBufferStorageSnapshot {
        let value = recorded_buffer_storage_snapshot();
        assert!(!value.arithmetic_invalid);
        assert!(value.created.checked_sub(value.destroyed).is_some());
        value
    }

    fn assert_delta(
        baseline: &RecordedBufferStorageSnapshot,
        created: usize,
        destroyed: usize,
        capacities: (usize, usize),
    ) {
        let actual = snapshot();
        assert_eq!(
            actual.created,
            baseline.created.checked_add(created).unwrap()
        );
        assert_eq!(
            actual.destroyed,
            baseline.destroyed.checked_add(destroyed).unwrap()
        );
        assert_eq!(
            actual.live_ops_capacity,
            baseline
                .live_ops_capacity
                .checked_add(capacities.0)
                .unwrap()
        );
        assert_eq!(
            actual.live_text_capacity,
            baseline
                .live_text_capacity
                .checked_add(capacities.1)
                .unwrap()
        );
        assert_eq!(actual.guard_size_bytes, baseline.guard_size_bytes);
        assert_eq!(
            actual.recorded_payload_size_bytes,
            baseline.recorded_payload_size_bytes
        );
    }

    fn sample() -> SceneRecording {
        let text = |raw, order| SceneOp::Text {
            order: DrawOrder(order),
            origin: Point::default(),
            text: TextBlobId::from(slotmap::KeyData::from_ffi(raw)),
            paint: Paint::Solid(Color::TRANSPARENT).into(),
            outline: None,
            shadow: None,
        };
        let mut scene = SceneRecording::default();
        scene.replay_ops(&[
            SceneOp::PushOpacity { opacity: 0.5 },
            text(1, 7),
            text(2, 3),
            SceneOp::PopOpacity,
        ]);
        scene
    }

    fn swapped(mut ops: Vec<SceneOp>, mut ids: Vec<TextBlobId>) -> SceneRecording {
        let mut recording = SceneRecording::default();
        let mut external_hash = 0;
        recording.swap_storage(&mut ops, &mut ids, &mut external_hash);
        recording
    }

    fn bounded_capacities(recording: &SceneRecording) -> (usize, usize) {
        assert!(!recording.ops().is_empty());
        let caps = recording.buffer_capacities();
        for (len, cap) in [
            (recording.ops_len(), caps.0),
            (recording.text_blob_ids().len(), caps.1),
        ] {
            assert!(len <= cap);
            assert!(len.checked_mul(2).is_some_and(|limit| cap <= limit));
        }
        caps
    }

    #[test]
    fn recorded_manifest_last_clone_releases_unique_buffer_capacities() {
        let baseline = snapshot();
        let recording = sample();
        let caps = bounded_capacities(&recording);
        let expected_hash = recording.fingerprint();
        assert_delta(&baseline, 0, 0, (0, 0));

        let chunk = SceneChunk::from(recording);
        assert_eq!(chunk.recorded_buffer_capacities(), Some(caps));
        assert_delta(&baseline, 1, 0, caps);
        let mut original = SceneChunkManifest::default();
        original.push(SceneChunkManifestEntry::new(
            chunk,
            Rect::default(),
            Point::default(),
        ));
        assert_eq!(original.len(), 1);
        assert_delta(&baseline, 1, 0, caps);
        let shared = original.clone();
        assert_eq!(
            shared.entries()[0].chunk().ops().as_ptr(),
            original.entries()[0].chunk().ops().as_ptr()
        );
        assert_delta(&baseline, 1, 0, caps);

        drop(original);
        assert_delta(&baseline, 1, 0, caps);
        assert_eq!(shared.entries()[0].chunk().fingerprint(), expected_hash);
        assert_eq!(
            shared.entries()[0].chunk().recorded_buffer_capacities(),
            Some(caps)
        );
        drop(shared);
        assert_delta(&baseline, 1, 1, (0, 0));
    }

    #[test]
    fn non_recorded_constructors_and_compact_fallbacks_leave_census_unchanged() {
        let baseline = snapshot();
        let source = sample();
        let ops: Arc<[SceneOp]> = Arc::from(source.ops());
        let ids: Arc<[TextBlobId]> = Arc::from(source.text_blob_ids());
        for chunk in [
            SceneChunk::default(),
            SceneChunk::from(SceneRecording::default()),
            SceneChunk::from_scene(&SceneRecording::default()),
            SceneChunk::from_ops(Arc::clone(&ops)),
            SceneChunk::from_ops_and_text_blob_ids(Arc::clone(&ops), Arc::clone(&ids)),
        ] {
            assert_eq!(chunk.recorded_buffer_capacities(), None);
            assert_delta(&baseline, 0, 0, (0, 0));
            drop(chunk);
            assert_delta(&baseline, 0, 0, (0, 0));
        }

        let mut oversized_ops = Vec::with_capacity(2 * source.ops_len() + 1);
        oversized_ops.extend_from_slice(source.ops());
        assert!(oversized_ops.capacity() > 2 * oversized_ops.len());
        let mut oversized_ids = Vec::with_capacity(2 * source.text_blob_ids().len() + 1);
        oversized_ids.extend_from_slice(source.text_blob_ids());
        assert!(oversized_ids.capacity() > 2 * oversized_ids.len());
        for recording in [
            swapped(oversized_ops, source.text_blob_ids().to_vec()),
            swapped(source.ops().to_vec(), oversized_ids),
            swapped(vec![SceneOp::PopLayer], Vec::with_capacity(64)),
            swapped(Vec::with_capacity(64), Vec::new()),
            swapped(Vec::new(), Vec::with_capacity(64)),
            swapped(Vec::with_capacity(64), Vec::with_capacity(64)),
        ] {
            let caps = recording.buffer_capacities();
            assert!(
                recording.ops().is_empty()
                    || caps.0 > 2 * recording.ops_len()
                    || caps.1 > 2 * recording.text_blob_ids().len()
            );
            // Expected data stays in ordinary slices/Vecs, never another Recorded owner.
            let expected_ops = recording.ops_len();
            let expected_ids = recording.text_blob_ids().to_vec();
            let chunk = SceneChunk::from(recording);
            assert_eq!(chunk.recorded_buffer_capacities(), None);
            assert_eq!(chunk.ops_len(), expected_ops);
            assert_eq!(chunk.text_blob_ids(), expected_ids);
            assert_delta(&baseline, 0, 0, (0, 0));
            drop(chunk);
            assert_delta(&baseline, 0, 0, (0, 0));
        }
        drop(ops);
        drop(ids);
        assert_delta(&baseline, 0, 0, (0, 0));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn recorded_ordered_index_panic_balances_created_and_destroyed() {
        let baseline = snapshot();
        let source = sample();
        let mut wrong_order = source.text_blob_ids().to_vec();
        wrong_order.swap(0, 1);
        assert_ne!(wrong_order.as_slice(), source.text_blob_ids());
        let recording = swapped(source.ops().to_vec(), wrong_order);
        bounded_capacities(&recording);
        assert_delta(&baseline, 0, 0, (0, 0));

        // The real common ordered-index assertion runs after actual Recorded registration.
        let result = std::panic::catch_unwind(move || SceneChunk::from(recording));
        assert!(
            result.is_err(),
            "the real ordered-index validation must panic"
        );
        drop(result);
        assert_delta(&baseline, 1, 1, (0, 0));
    }
}
