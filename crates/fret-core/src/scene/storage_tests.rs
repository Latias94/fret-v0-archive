#[cfg(test)]
mod storage_tests {
    use crate::TextBlobId;
    use crate::geometry::Point;
    use crate::scene::{
        Color, DrawOrder, Paint, SceneChunk, SceneChunkScopeKind, SceneOp, SceneRecording,
    };
    use std::sync::Arc;

    fn sample() -> SceneRecording {
        let first = TextBlobId::from(slotmap::KeyData::from_ffi(1));
        let second = TextBlobId::from(slotmap::KeyData::from_ffi(2));
        let text = |text, order| SceneOp::Text {
            order: DrawOrder(order),
            origin: Point::default(),
            text,
            paint: Paint::Solid(Color::TRANSPARENT).into(),
            outline: None,
            shadow: None,
        };
        let mut scene = SceneRecording::default();
        scene.replay_ops(&[
            SceneOp::PushOpacity { opacity: 0.5 },
            text(second, 7),
            SceneOp::PushLayer { layer: 9 },
            text(first, 2),
            SceneOp::PopLayer,
            text(second, 11),
            text(first, 2),
            SceneOp::PopOpacity,
        ]);
        scene
    }

    fn swapped(mut ops: Vec<SceneOp>, mut ids: Vec<TextBlobId>, mut hash: u64) -> SceneRecording {
        let mut scene = SceneRecording::default();
        scene.swap_storage(&mut ops, &mut ids, &mut hash);
        scene
    }

    #[test]
    fn bounded_recording_freeze_reuses_both_buffers_and_clone_shares() {
        let source = sample();
        let mut ops = Vec::with_capacity(2 * source.ops_len());
        let mut ids = Vec::with_capacity(2 * source.text_blob_ids().len());
        ops.extend_from_slice(source.ops());
        ids.extend_from_slice(source.text_blob_ids());
        let recording = swapped(ops, ids, 0);
        let caps = recording.buffer_capacities();
        assert!(caps.0 > recording.ops_len() && caps.0 <= 2 * recording.ops_len());
        assert!(caps.1 > recording.text_blob_ids().len());
        assert!(caps.1 <= 2 * recording.text_blob_ids().len());
        let pointers = (recording.ops().as_ptr(), recording.text_blob_ids().as_ptr());
        let chunk = SceneChunk::from(recording);
        assert_eq!(chunk.ops().as_ptr(), pointers.0);
        assert_eq!(chunk.text_blob_ids().as_ptr(), pointers.1);
        assert_eq!(chunk.recorded_buffer_capacities(), Some(caps));
        let shared = chunk.clone();
        assert_eq!(shared.recorded_buffer_capacities(), Some(caps));
        assert_eq!(shared.ops().as_ptr(), pointers.0);
        assert_eq!(shared.text_blob_ids().as_ptr(), pointers.1);
        drop(chunk);
        let mut replayed = SceneRecording::default();
        shared.replay_into(&mut replayed);
        assert_eq!(replayed.ops_len(), source.ops_len());
        assert_eq!(replayed.fingerprint(), source.fingerprint());
        assert_eq!(replayed.text_blob_ids(), source.text_blob_ids());
        let orders = shared.ops().iter().filter_map(|op| match op {
            SceneOp::Text { order, .. } => Some(order.0),
            _ => None,
        });
        assert!(orders.eq([7, 2, 11, 2]));
        assert!(matches!(shared.ops()[2], SceneOp::PushLayer { layer: 9 }));
        assert!(matches!(shared.ops()[4], SceneOp::PopLayer));
        let no_text = swapped(vec![SceneOp::PopLayer], Vec::new(), 0);
        let caps = no_text.buffer_capacities();
        assert_eq!(caps.1, 0);
        let chunk = SceneChunk::from(no_text);
        assert_eq!(chunk.recorded_buffer_capacities(), Some(caps));
    }

    #[test]
    fn borrowed_snapshot_is_independent_and_immutable_after_recording_reuse() {
        let mut recording = sample();
        let expected_hash = recording.fingerprint();
        let expected_ids = recording.text_blob_ids().to_vec();
        let snapshot = SceneChunk::from_scene(&recording);
        assert_ne!(snapshot.ops().as_ptr(), recording.ops().as_ptr());
        let recorded_ids = recording.text_blob_ids().as_ptr();
        assert_ne!(snapshot.text_blob_ids().as_ptr(), recorded_ids);
        recording.clear();
        recording.push(SceneOp::PopLayer);
        drop(recording);
        let mut replayed = SceneRecording::default();
        snapshot.replay_into(&mut replayed);
        assert_eq!(replayed.ops_len(), 8);
        assert_eq!(replayed.fingerprint(), expected_hash);
        assert_eq!(replayed.text_blob_ids(), expected_ids);
        assert!(snapshot.closure().is_scope_closed());
    }

    #[test]
    fn swapped_recording_recomputes_hash_and_unbalanced_resource_closure() {
        let source = sample();
        let mut ops = source.ops().to_vec();
        ops[0] = SceneOp::PopOpacity;
        ops[7] = SceneOp::PushLayer { layer: 17 };
        let mut expected = SceneRecording::default();
        expected.replay_ops(&ops);
        let stale_hash = expected.fingerprint() ^ u64::MAX;
        let recording = swapped(ops, source.text_blob_ids().to_vec(), stale_hash);
        assert_eq!(recording.fingerprint(), stale_hash);
        let caps = recording.buffer_capacities();
        let chunk = SceneChunk::from(recording);
        assert_eq!(chunk.recorded_buffer_capacities(), Some(caps));
        assert_eq!(chunk.fingerprint(), expected.fingerprint());
        assert_ne!(chunk.fingerprint(), stale_hash);
        let closure = chunk.closure();
        assert_eq!(closure, SceneChunk::from_scene(&expected).closure());
        let opacity = closure.scope(SceneChunkScopeKind::Opacity);
        assert_eq!(opacity.inherited_pops, 1);
        assert_eq!(closure.scope(SceneChunkScopeKind::Layer).open_pushes, 1);
        assert!(!closure.is_scope_closed());
        assert_eq!(chunk.text_blob_ids(), source.text_blob_ids());
        let resources = closure.resources().text_blobs();
        assert_eq!(resources, &source.text_blob_ids()[..2]);
    }

    #[test]
    fn either_oversized_buffer_and_reserved_empty_recordings_use_compact_storage() {
        let source = sample();
        let mut large_ops = source.ops().to_vec();
        let mut large_ids = source.text_blob_ids().to_vec();
        large_ops.reserve(64);
        large_ids.reserve(64);
        let mut one_extra_op = Vec::with_capacity(2 * source.ops_len() + 1);
        one_extra_op.extend_from_slice(source.ops());
        assert_eq!(one_extra_op.capacity(), 2 * source.ops_len() + 1);
        let mut one_extra_id = Vec::with_capacity(2 * source.text_blob_ids().len() + 1);
        one_extra_id.extend_from_slice(source.text_blob_ids());
        assert_eq!(one_extra_id.capacity(), 2 * source.text_blob_ids().len() + 1);
        for recording in [
            swapped(one_extra_op, source.text_blob_ids().to_vec(), 0),
            swapped(source.ops().to_vec(), one_extra_id, 0),
            swapped(large_ops, source.text_blob_ids().to_vec(), 0),
            swapped(source.ops().to_vec(), large_ids, 0),
            swapped(vec![SceneOp::PopLayer], Vec::with_capacity(64), 0),
            swapped(Vec::with_capacity(64), Vec::new(), 0),
            swapped(Vec::new(), Vec::with_capacity(64), 0),
            SceneRecording::default(),
        ] {
            let caps = recording.buffer_capacities();
            assert!(
                recording.ops_len() == 0
                    || caps.0 > 2 * recording.ops_len()
                    || caps.1 > 2 * recording.text_blob_ids().len()
            );
            let pointers = (recording.ops().as_ptr(), recording.text_blob_ids().as_ptr());
            let expected = SceneChunk::from_scene(&recording);
            let chunk = SceneChunk::from(recording);
            assert_eq!(chunk.recorded_buffer_capacities(), None);
            if !chunk.is_empty() {
                assert_ne!(chunk.ops().as_ptr(), pointers.0);
            }
            if !chunk.text_blob_ids().is_empty() {
                assert_ne!(chunk.text_blob_ids().as_ptr(), pointers.1);
            }
            assert_eq!(chunk.fingerprint(), expected.fingerprint());
            assert_eq!(chunk.closure(), expected.closure());
            assert_eq!(chunk.text_blob_ids(), expected.text_blob_ids());
        }
    }

    #[test]
    fn supplied_arcs_keep_payload_identity_duplicate_index_and_release_strong_owners() {
        let source = sample();
        let ops: Arc<[SceneOp]> = Arc::from(source.ops().to_vec());
        let ids: Arc<[TextBlobId]> = Arc::from(source.text_blob_ids().to_vec());
        let weak_ops = Arc::downgrade(&ops);
        let weak_ids = Arc::downgrade(&ids);
        assert_eq!((Arc::strong_count(&ops), Arc::strong_count(&ids)), (1, 1));
        let chunk = SceneChunk::from_ops_and_text_blob_ids(Arc::clone(&ops), Arc::clone(&ids));
        assert_eq!(chunk.recorded_buffer_capacities(), None);
        assert_eq!(chunk.ops().as_ptr(), ops.as_ptr());
        assert_eq!(chunk.text_blob_ids().as_ptr(), ids.as_ptr());
        assert_eq!(chunk.text_blob_ids(), source.text_blob_ids());
        assert_eq!((Arc::strong_count(&ops), Arc::strong_count(&ids)), (2, 2));
        let shared = chunk.clone();
        assert_eq!((Arc::strong_count(&ops), Arc::strong_count(&ids)), (3, 3));
        drop(chunk);
        assert_eq!((Arc::strong_count(&ops), Arc::strong_count(&ids)), (2, 2));
        drop(shared);
        assert_eq!((Arc::strong_count(&ops), Arc::strong_count(&ids)), (1, 1));
        let derived = SceneChunk::from_ops(Arc::clone(&ops));
        assert_eq!(derived.recorded_buffer_capacities(), None);
        assert_eq!(derived.ops().as_ptr(), ops.as_ptr());
        assert_eq!(derived.text_blob_ids(), ids.as_ref());
        assert_eq!(Arc::strong_count(&ops), 2);
        drop(derived);
        assert_eq!(Arc::strong_count(&ops), 1);
        drop(ops);
        drop(ids);
        assert!(weak_ops.upgrade().is_none());
        assert!(weak_ids.upgrade().is_none());
    }
}
