use std::sync::Arc;

use accesskit::{Action, ActionData, ActionRequest, TreeId};
use fret_core::{
    AppWindowId, NodeId, PublishedSemanticsSnapshot, Px, Rect, SemanticsAction,
    SemanticsActionValue, SemanticsActions, SemanticsFlags, SemanticsNode, SemanticsNodeExtra,
    SemanticsNumericValue, SemanticsRevision, SemanticsRole, SemanticsRoot, SemanticsSnapshot,
    SemanticsTreeId,
};
use slotmap::KeyData;

use crate::ids::to_accesskit_id;
use crate::mapping::tree_update_from_snapshot;
use crate::{
    AccessKitActionDecodeError, decode_action_request, tree_update_from_published_snapshot,
};

fn node(raw: u64) -> NodeId {
    NodeId::from(KeyData::from_ffi(raw))
}

fn window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn snapshot(actions: SemanticsActions) -> Arc<SemanticsSnapshot> {
    let root = node(1);
    let target = node(2);
    let bounds = Rect::new(
        fret_core::Point::new(Px(0.0), Px(0.0)),
        fret_core::Size::new(Px(100.0), Px(80.0)),
    );
    let mut extra = SemanticsNodeExtra::default();
    extra.scroll.x = Some(3.0);
    extra.scroll.x_max = Some(100.0);
    extra.scroll.y = Some(5.0);
    extra.scroll.y_max = Some(100.0);

    Arc::new(SemanticsSnapshot {
        window: window(1),
        roots: vec![SemanticsRoot {
            root,
            visible: true,
            blocks_underlay_input: false,
            hit_testable: true,
            z_index: 0,
        }],
        barrier_root: None,
        focus_barrier_root: None,
        focus: Some(target),
        captured: None,
        nodes: vec![
            SemanticsNode {
                id: root,
                parent: None,
                role: SemanticsRole::Window,
                bounds,
                flags: SemanticsFlags::default(),
                test_id: None,
                active_descendant: None,
                pos_in_set: None,
                set_size: None,
                label: None,
                value: None,
                extra: SemanticsNodeExtra::default(),
                text_selection: None,
                text_composition: None,
                actions: SemanticsActions::default(),
                labelled_by: Vec::new(),
                described_by: Vec::new(),
                controls: Vec::new(),
                inline_spans: Vec::new(),
            },
            SemanticsNode {
                id: target,
                parent: Some(root),
                role: SemanticsRole::TextField,
                bounds,
                flags: SemanticsFlags::default(),
                test_id: None,
                active_descendant: None,
                pos_in_set: None,
                set_size: None,
                label: None,
                value: Some("a🦾b".to_owned()),
                extra,
                text_selection: Some((0, 0)),
                text_composition: None,
                actions,
                labelled_by: Vec::new(),
                described_by: Vec::new(),
                controls: Vec::new(),
                inline_spans: Vec::new(),
            },
        ],
    })
}

fn decode(
    request: &ActionRequest,
    snapshot: &Arc<SemanticsSnapshot>,
) -> Result<fret_core::SemanticsActionRequest, AccessKitActionDecodeError> {
    let published = publication(Arc::clone(snapshot));
    decode_action_request(request, &published)
}

fn publication(snapshot: Arc<SemanticsSnapshot>) -> PublishedSemanticsSnapshot {
    PublishedSemanticsSnapshot::new(
        SemanticsTreeId::from_raw(41).expect("non-zero tree ID"),
        SemanticsRevision::from_raw(9).expect("non-zero revision"),
        snapshot,
    )
}

fn request(action: Action, data: Option<ActionData>) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: to_accesskit_id(node(2)),
        data,
    }
}

#[test]
fn unified_decode_echoes_the_published_coordinates() {
    let published = publication(snapshot(SemanticsActions {
        focus: true,
        ..SemanticsActions::default()
    }));

    let update = tree_update_from_published_snapshot(&published, 1.0);
    assert!(
        update
            .nodes
            .iter()
            .any(|(id, _)| *id == to_accesskit_id(node(2)))
    );

    let decoded =
        decode_action_request(&request(Action::Focus, None), &published).expect("focus action");

    assert_eq!(decoded.window, published.window());
    assert_eq!(
        decoded.tree,
        SemanticsTreeId::from_raw(41).expect("non-zero tree ID")
    );
    assert_eq!(
        decoded.revision,
        SemanticsRevision::from_raw(9).expect("non-zero revision")
    );
    assert_eq!(decoded.target, node(2));
    assert_eq!(decoded.action, SemanticsAction::Focus);
}

#[test]
fn unified_decode_covers_the_portable_action_vocabulary() {
    let snapshot = snapshot(SemanticsActions {
        focus: true,
        invoke: true,
        set_value: true,
        decrement: true,
        increment: true,
        scroll_by: true,
        set_text_selection: true,
        replace_selected_text: true,
    });

    let cases = [
        (request(Action::Focus, None), SemanticsAction::Focus),
        (request(Action::Click, None), SemanticsAction::Invoke),
        (
            request(Action::SetValue, Some(ActionData::Value("next".into()))),
            SemanticsAction::SetValue(SemanticsActionValue::Text("next".to_owned())),
        ),
        (
            request(Action::SetValue, Some(ActionData::NumericValue(42.0))),
            SemanticsAction::SetValue(SemanticsActionValue::Numeric(
                SemanticsNumericValue::new(42.0).expect("finite value"),
            )),
        ),
        (request(Action::Decrement, None), SemanticsAction::Decrement),
        (request(Action::Increment, None), SemanticsAction::Increment),
        (
            request(
                Action::ReplaceSelectedText,
                Some(ActionData::Value("x".into())),
            ),
            SemanticsAction::ReplaceSelectedText("x".to_owned()),
        ),
    ];

    for (native, expected) in cases {
        assert_eq!(
            decode(&native, &snapshot).expect("decoded action").action,
            expected
        );
    }
}

#[test]
fn unified_decode_translates_scroll_and_text_coordinates() {
    let snapshot = snapshot(SemanticsActions {
        scroll_by: true,
        set_text_selection: true,
        ..SemanticsActions::default()
    });

    let scroll = decode(
        &request(
            Action::SetScrollOffset,
            Some(ActionData::SetScrollOffset(accesskit::Point {
                x: 10.0,
                y: 13.0,
            })),
        ),
        &snapshot,
    )
    .expect("scroll action");
    let SemanticsAction::ScrollBy(delta) = scroll.action else {
        panic!("expected portable scroll delta");
    };
    assert_eq!((delta.x(), delta.y()), (7.0, 8.0));

    let page_scroll = decode(
        &request(
            Action::ScrollDown,
            Some(ActionData::ScrollUnit(accesskit::ScrollUnit::Page)),
        ),
        &snapshot,
    )
    .expect("page scroll action");
    let SemanticsAction::ScrollBy(delta) = page_scroll.action else {
        panic!("expected portable page scroll delta");
    };
    assert_eq!((delta.x(), delta.y()), (0.0, 72.0));

    let selection = decode(
        &request(
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: crate::ids::text_run_id_for(node(2)),
                    character_index: 1,
                },
                focus: accesskit::TextPosition {
                    node: crate::ids::text_run_id_for(node(2)),
                    character_index: 2,
                },
            })),
        ),
        &snapshot,
    )
    .expect("selection action");
    let SemanticsAction::SetTextSelection(selection) = selection.action else {
        panic!("expected portable text selection");
    };
    assert_eq!((selection.anchor(), selection.focus()), (1, 5));
    let value = snapshot.nodes[1].value.as_deref().expect("text value");
    assert!(value.is_char_boundary(selection.anchor() as usize));
    assert!(value.is_char_boundary(selection.focus() as usize));

    let out_of_range = request(
        Action::SetTextSelection,
        Some(ActionData::SetTextSelection(accesskit::TextSelection {
            anchor: accesskit::TextPosition {
                node: crate::ids::text_run_id_for(node(2)),
                character_index: 4,
            },
            focus: accesskit::TextPosition {
                node: crate::ids::text_run_id_for(node(2)),
                character_index: 4,
            },
        })),
    );
    assert_eq!(
        decode(&out_of_range, &snapshot),
        Err(AccessKitActionDecodeError::InvalidPayload)
    );
}

#[test]
fn unified_decode_rejects_malformed_native_requests() {
    let snapshot = snapshot(SemanticsActions::default());

    let wrong_tree = ActionRequest {
        target_tree: TreeId(accesskit::Uuid::from_u128(7)),
        ..request(Action::Focus, None)
    };
    assert_eq!(
        decode(&wrong_tree, &snapshot),
        Err(AccessKitActionDecodeError::UnsupportedTargetTree)
    );

    assert_eq!(
        decode(
            &request(Action::SetValue, Some(ActionData::NumericValue(f64::NAN))),
            &snapshot,
        ),
        Err(AccessKitActionDecodeError::InvalidPayload)
    );

    assert_eq!(
        decode(&request(Action::SetValue, None), &snapshot),
        Err(AccessKitActionDecodeError::MissingPayload)
    );

    assert_eq!(
        decode(
            &request(Action::Focus, Some(ActionData::NumericValue(1.0))),
            &snapshot,
        ),
        Err(AccessKitActionDecodeError::UnexpectedPayload)
    );

    let invalid_target = ActionRequest {
        target_node: accesskit::NodeId(0),
        ..request(Action::Focus, None)
    };
    assert_eq!(
        decode(&invalid_target, &snapshot),
        Err(AccessKitActionDecodeError::InvalidTarget)
    );

    assert_eq!(
        decode(&request(Action::Blur, None), &snapshot),
        Err(AccessKitActionDecodeError::UnsupportedAction)
    );

    let missing_scroll_target = ActionRequest {
        target_node: to_accesskit_id(node(99)),
        ..request(Action::ScrollDown, None)
    };
    assert_eq!(
        decode(&missing_scroll_target, &snapshot),
        Err(AccessKitActionDecodeError::TargetDataUnavailable)
    );
}

#[test]
fn adapter_preserves_ui_owned_liveness_and_composition_validation() {
    let mut snapshot = snapshot(SemanticsActions {
        focus: true,
        replace_selected_text: true,
        ..SemanticsActions::default()
    });
    Arc::get_mut(&mut snapshot)
        .expect("unique test snapshot")
        .nodes[1]
        .text_composition = Some((1, 5));

    let replacement = decode(
        &request(
            Action::ReplaceSelectedText,
            Some(ActionData::Value("x".into())),
        ),
        &snapshot,
    )
    .expect("adapter leaves composition validation to UI");
    assert_eq!(
        replacement.action,
        SemanticsAction::ReplaceSelectedText("x".to_owned())
    );

    let stale_native = ActionRequest {
        target_node: to_accesskit_id(node(99)),
        ..request(Action::Focus, None)
    };
    let stale = decode(&stale_native, &snapshot).expect("adapter preserves stale target");
    assert_eq!(stale.target, node(99));
    assert_eq!(stale.action, SemanticsAction::Focus);
}

#[test]
fn replace_selected_text_is_advertised_only_by_its_own_capability() {
    let inferred_snapshot = snapshot(SemanticsActions {
        set_value: true,
        ..SemanticsActions::default()
    });
    let inferred_update = tree_update_from_snapshot(&inferred_snapshot, 1.0);
    let inferred_node = inferred_update
        .nodes
        .iter()
        .find_map(|(id, mapped)| (*id == to_accesskit_id(node(2))).then_some(mapped))
        .expect("mapped target");
    assert!(!inferred_node.supports_action(Action::ReplaceSelectedText));

    let explicit_snapshot = snapshot(SemanticsActions {
        replace_selected_text: true,
        ..SemanticsActions::default()
    });
    let explicit_update = tree_update_from_snapshot(&explicit_snapshot, 1.0);
    let explicit_node = explicit_update
        .nodes
        .iter()
        .find_map(|(id, mapped)| (*id == to_accesskit_id(node(2))).then_some(mapped))
        .expect("mapped target");
    assert!(explicit_node.supports_action(Action::ReplaceSelectedText));
}

#[test]
fn adapter_public_surface_has_no_per_action_compatibility_ingress() {
    let public_surface = include_str!("../lib.rs");
    let actions = include_str!("../actions.rs");
    for forbidden in [
        "focus_target_from_action",
        "invoke_target_from_action",
        "stepper_target_from_action",
        "set_value_from_action",
        "scroll_by_from_action",
        "replace_selected_text_from_action",
        "set_text_selection_from_action",
        "StepperAction",
        "SetValueData",
        "ScrollByData",
        "SetTextSelectionData",
    ] {
        assert!(
            !public_surface.contains(forbidden) && !actions.contains(forbidden),
            "legacy accessibility ingress `{forbidden}` must stay deleted"
        );
    }
    assert!(public_surface.contains("decode_action_request"));
    assert!(public_surface.contains("tree_update_from_published_snapshot"));
    assert!(!public_surface.contains("tree_update_from_snapshot"));
}
