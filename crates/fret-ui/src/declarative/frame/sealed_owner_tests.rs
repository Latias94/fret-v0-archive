use super::*;
use crate::declarative::frame::shared_descriptions::PlacementDescriptions;
use crate::declarative::frame::{ElementInstance, FrameElementRecord, FrameRecordHandle};
use crate::element::{Length, PressableProps, ScrollProps, StackProps, TextProps};
use crate::elements::GlobalElementId;
use crate::environment::PublishedEnvironment;
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use slotmap::SlotMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

fn record(id: u64, instance: ElementInstance) -> FrameElementRecord {
    FrameElementRecord {
        element: GlobalElementId(id),
        instance,
        inherited_foreground: None,
        inherited_text_style: None,
        semantics_decoration: None,
        key_context: None,
        layout_direction: Default::default(),
    }
}

fn fixture() -> (WindowFrame, NodeId, NodeId) {
    let mut app = Application::new();
    let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x27_5ea1_0001),
            "stable Frame data",
            None,
        )
        .unwrap();
    let entity = app.new_entity(()).unwrap();
    let draft = app.begin_window_publication(&authority, scope).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut nodes = SlotMap::<NodeId, ()>::with_key();
    let root = nodes.insert(());
    let text = nodes.insert(());
    let button = nodes.insert(());
    let mut root_props = StackProps::default();
    root_props.layout.size.width = Length::Fill;
    root_props.layout.size.height = Length::Fill;
    let block = Arc::new(PlacementDescriptions {
        placement,
        records: vec![
            record(2, ElementInstance::Text(TextProps::new("immutable"))),
            record(3, ElementInstance::Pressable(PressableProps::default())),
        ],
    });
    let mut frame = WindowFrame::default();
    let data = frame.staging_mut();
    data.environment = Some(PublishedEnvironment::capture(&app, scope).unwrap());
    data.instances
        .insert(root, record(1, ElementInstance::Stack(root_props)));
    for (index, node) in [text, button].into_iter().enumerate() {
        data.instances.insert(
            node,
            FrameRecordHandle::Shared {
                block: Arc::clone(&block),
                index,
            },
        );
        data.children.insert(node, Arc::from([]));
    }
    data.children.insert(root, Arc::from([text, button]));
    (frame, root, text)
}

#[test]
fn stable_frame_data_proof_follows_the_actual_owner_and_requires_a_fresh_borrow_after_move() {
    let (mut frame, root, _) = fixture();
    assert!(frame.data_proof().is_none());
    let mut work = WindowUiConstructionWork::default();
    frame.seal_for_normal_phases(root, Some(&mut work));
    assert!(frame.data_proof().unwrap().matches(&frame));
    assert_eq!(work.frame_data_seal_attempts, 1);
    assert_eq!(work.frame_data_seals, 1);
    assert_eq!(work.frame_data_seal_stable_records, 3);
    assert_eq!(work.frame_data_seal_legacy_binding_records, 3);
    assert_eq!(work.frame_data_seal_static_pointer_records, 3);
    assert_eq!(work.frame_data_seal_code_free_records, 3);
    let (other, _, _) = fixture();
    assert!(!frame.data_proof().unwrap().matches(&other));

    let moved = std::mem::take(&mut frame);
    assert!(frame.data_proof().is_none());
    assert!(moved.data_proof().unwrap().matches(&moved));
    assert!(!moved.data_proof().unwrap().matches(&frame));
    let replaced = std::mem::replace(&mut frame, moved);
    assert!(replaced.data_proof().is_none());
    assert!(frame.data_proof().unwrap().matches(&frame));

    // Taking just raw data goes through the gate and cannot copy its former seal.
    let data = std::mem::take(frame.staging_mut());
    assert!(frame.data_proof().is_none());
    let mut reconstructed = WindowFrame::from_staging(data);
    assert!(reconstructed.data_proof().is_none());
    reconstructed.seal_for_normal_phases(root, None);
    assert!(reconstructed.data_proof().is_some());
}

#[test]
fn stable_frame_mutable_borrow_revokes_before_a_noop_or_static_svg_replacement_panics() {
    let (mut frame, root, _) = fixture();
    frame.seal_for_normal_phases(root, None);
    assert!(frame.data_proof().is_some());
    let revision = frame.revision;
    let _ = frame.staging_mut();
    assert_eq!(frame.revision, revision);
    assert!(
        frame.data_proof().is_none(),
        "a mutable borrow alone must revoke the seal"
    );
    frame.seal_for_normal_phases(root, None);
    assert!(frame.data_proof().is_some());
    let panic = catch_unwind(AssertUnwindSafe(|| {
        *frame.staging_mut().instances.instance_mut(root).unwrap() = ElementInstance::SvgIcon(
            crate::element::SvgIconProps::new(crate::SvgSource::Static(b"<svg/>")),
        );
        std::panic::panic_any(0x5ea1_u64);
    }))
    .unwrap_err();
    assert_eq!(*panic.downcast::<u64>().unwrap(), 0x5ea1);
    assert_eq!(
        frame.revision, revision,
        "revision is not a content version"
    );
    assert!(frame.data_proof().is_none());
    assert!(
        frame.retained_product_is_code_free(None),
        "the static-pointer predicate is separate"
    );
    assert!(frame.contains_unattributed_static_pointer(None));
    frame.seal_for_normal_phases(root, None);
    assert!(frame.data_proof().is_none());
}

#[test]
fn stable_frame_seal_checks_unaddressed_block_payloads_and_keeps_other_owned_shapes_dynamic() {
    let (mut frame, root, text) = fixture();
    frame.seal_for_normal_phases(root, None);
    let pin = frame.instances.pin(text).unwrap();
    assert!(frame.data_proof().is_some());
    let FrameRecordHandle::Shared { block, index } = pin else {
        panic!("shared fixture")
    };
    let mut records = block.records.clone();
    records.push(record(
        9,
        ElementInstance::SvgIcon(crate::element::SvgIconProps::new(crate::SvgSource::Static(
            b"<svg/>",
        ))),
    ));
    frame.staging_mut().instances.insert(
        text,
        FrameRecordHandle::Shared {
            block: Arc::new(PlacementDescriptions {
                placement: block.placement,
                records,
            }),
            index,
        },
    );
    frame.seal_for_normal_phases(root, None);
    assert!(frame.data_proof().is_none());
    assert!(!frame.retained_product_is_code_free(None));

    let (mut frame, root, text) = fixture();
    let mut owned = frame.instances.get(text).unwrap().clone();
    owned.instance = ElementInstance::Scroll(ScrollProps {
        scroll_handle: Some(crate::ScrollHandle::default()),
        ..Default::default()
    });
    frame.staging_mut().instances.insert(text, owned);
    assert!(frame.retained_product_is_code_free(None));
    assert!(!frame.contains_legacy_model_binding(None));
    assert!(!frame.contains_unattributed_static_pointer(None));
    frame.seal_for_normal_phases(root, None);
    assert!(
        frame.data_proof().is_none(),
        "Owned scroll must retain its dynamic full audit"
    );
}
