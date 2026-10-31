use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, Location, catch_unwind};
use std::rc::{Rc, Weak};

use fret_core::{Point, Px, Size};
use fret_runtime::Application;

use super::*;
use crate::element_key::ElementKey;

fn key_identity(value: u8) -> CanonicalElementKeyIdentity {
    CanonicalElementKeyIdentity::new(
        GlobalElementId(9),
        Location::caller(),
        ElementKey::from_stable_bytes("closed-catalog-test", [value]).with_fingerprint_for_test(7),
    )
}

fn populated_catalogs() -> WindowElementState {
    let mut state = WindowElementState::default();
    state
        .prepare_detached_for_frame(FrameId(1))
        .resume_primary_if_panicked();
    state.set_committed_prefers_reduced_motion(Some(true));
    state.set_committed_text_scale_factor(Some(1.25));
    state.set_committed_prefers_reduced_transparency(Some(true));
    state.set_committed_accent_color(Some(Color::TRANSPARENT));
    state.set_committed_color_scheme(Some(ColorScheme::Dark));
    state.set_committed_contrast_preference(Some(ContrastPreference::More));
    state.set_committed_forced_colors_mode(Some(ForcedColorsMode::Active));
    state.record_committed_primary_pointer_type(PointerType::Touch);
    state.record_committed_safe_area_insets(Some(Edges::all(Px(2.0))));
    state.record_committed_occlusion_insets(Some(Edges::all(Px(4.0))));
    state.record_committed_viewport_bounds(Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(100.0), Px(80.0)),
    ));
    state.record_committed_scale_factor(2.0);
    for id in [1, 2] {
        state.set_node_entry(
            GlobalElementId(id),
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root: GlobalElementId(9),
            },
        );
        state.record_canonical_key_identity(GlobalElementId(id), key_identity(id as u8));
    }
    state
        .timer_targets
        .insert(TimerToken(1), TimerTarget::Element(GlobalElementId(1)));
    state
        .timer_targets
        .insert(TimerToken(2), TimerTarget::Node(NodeId::default()));
    state.replace_element_root_bounds([1, 2].map(|id| {
        (
            GlobalElementId(id),
            NodeId::default(),
            NodeId::default(),
            Rect::default(),
        )
    }));
    state
}

fn assert_audits(state: &WindowElementState, expected: bool, examined_entries: u64) {
    let mut full_visits = 7;
    let mut normal_visits = 7;
    assert_eq!(
        state.retained_product_is_code_free_with_catalog_visits(Some(&mut full_visits)),
        expected,
    );
    assert_eq!(
        state.retained_product_is_code_free_for_normal_phase(Some(&mut normal_visits)),
        expected,
    );
    assert_eq!(full_visits, 7 + examined_entries);
    assert_eq!(
        normal_visits, 7,
        "normal phases must not walk catalog entries",
    );
    assert_eq!(state.retained_product_is_code_free(), expected);
    assert_eq!(
        state.retained_product_is_code_free_for_normal_phase(None),
        expected,
    );
}

#[test]
fn normal_phase_skips_only_the_six_populated_catalog_walks() {
    assert_audits(&WindowElementState::default(), true, 0);
    let state = populated_catalogs();
    assert_eq!(state.environment_revisions.len(), 12);
    assert_eq!(state.environment_changed_this_frame.len(), 12);
    assert_eq!(state.timer_targets.len(), 2);
    assert_eq!(state.nodes.len(), 2);
    assert_eq!(state.element_root_bounds.len(), 2);
    assert_eq!(state.canonical_key_identities.len(), 2);
    assert_audits(&state, true, 32);

    let mut full_visits = 0;
    let mut normal_visits = 0;
    assert!(state.retained_product_is_code_free_with_catalog_visits(Some(&mut full_visits)));
    assert!(state.retained_product_is_code_free_for_normal_phase(Some(&mut normal_visits)));
    assert_eq!(full_visits, 32);
    assert_eq!(normal_visits, 0);

    let mut saturated = u64::MAX - 1;
    assert!(state.retained_product_is_code_free_with_catalog_visits(Some(&mut saturated)));
    assert_eq!(saturated, u64::MAX);
}

#[test]
fn catalog_mutation_and_frame_aging_do_not_reuse_an_old_audit() {
    let mut state = populated_catalogs();
    assert_audits(&state, true, 32);

    state.timer_targets.remove(&TimerToken(1));
    state
        .timer_targets
        .insert(TimerToken(2), TimerTarget::Element(GlobalElementId(2)));
    state.retain_nodes(|id, entry| {
        entry.last_seen_frame = FrameId(2);
        *id == GlobalElementId(1)
    });
    state.replace_element_root_bounds([(
        GlobalElementId(1),
        NodeId::default(),
        NodeId::default(),
        Rect::default(),
    )]);
    let preserved = HashSet::from([GlobalElementId(3)]);
    let source = HashMap::from([(GlobalElementId(3), key_identity(3))]);
    assert_eq!(
        state.seed_preserved_authoring_identities(&source, &preserved),
        Ok(()),
    );
    assert_eq!(
        state.seed_preserved_authoring_identities(&source, &preserved),
        Ok(()),
    );
    let conflicting = HashMap::from([(GlobalElementId(3), key_identity(4))]);
    assert_eq!(
        state.seed_preserved_authoring_identities(&conflicting, &preserved),
        Err(()),
        "equal fingerprints must not replace exact canonical identity",
    );
    assert_eq!(
        state.canonical_key_identities().get(&GlobalElementId(3)),
        source.get(&GlobalElementId(3)),
    );
    state.set_committed_color_scheme(Some(ColorScheme::Dark));
    assert_eq!(
        state.environment_revision(EnvironmentQueryKey::ColorScheme),
        1,
    );
    state.set_committed_color_scheme(Some(ColorScheme::Light));
    assert_eq!(
        state.environment_revision(EnvironmentQueryKey::ColorScheme),
        2,
    );
    assert_audits(&state, true, 30);

    state
        .prepare_detached_for_frame(FrameId(2))
        .resume_primary_if_panicked();
    assert!(state.environment_changed_this_frame.is_empty());
    assert_audits(&state, true, 18);
    state.record_committed_scale_factor(1.0);
    assert_audits(&state, true, 19);
}

#[test]
fn partial_catalog_mutation_on_panic_stays_closed_without_hiding_the_panic() {
    let mut state = populated_catalogs();
    assert_audits(&state, true, 32);
    let result = catch_unwind(AssertUnwindSafe(|| {
        state.retain_nodes(|_, entry| {
            entry.last_seen_frame = FrameId(3);
            panic!("catalog retain callback panic");
        });
    }));
    assert!(result.is_err());
    assert!(
        state
            .nodes
            .values()
            .any(|entry| entry.last_seen_frame == FrameId(3))
    );
    assert_audits(&state, true, 32);

    let result = catch_unwind(AssertUnwindSafe(|| {
        state.replace_element_root_bounds(
            std::iter::once((
                GlobalElementId(3),
                NodeId::default(),
                NodeId::default(),
                Rect::default(),
            ))
            .chain(std::iter::from_fn(|| panic!("bounds input iterator panic"))),
        );
    }));
    assert!(result.is_err());
    assert_eq!(state.element_root_bounds.len(), 1);
    assert!(state.element_root_bounds.contains_key(&GlobalElementId(3)));
    assert_audits(&state, true, 31);
}

#[test]
fn opaque_state_still_blocks_both_audits_after_callback_panic_and_frame_advance() {
    let mut state = populated_catalogs();
    let mut app = Application::new();
    let kind = app.legacy_element_state_kind_id::<u32>();
    let element = GlobalElementId(1);
    assert_eq!(
        state.try_with_state_mut::<u32, _>(element, kind, |_| ()),
        None,
    );
    assert_audits(&state, true, 32);

    let result = catch_unwind(AssertUnwindSafe(|| {
        state.with_state_mut::<u32, _>(element, kind, || panic!("state initializer panic"), |_| ());
    }));
    assert!(result.is_err());
    assert_audits(&state, true, 32);

    let result = catch_unwind(AssertUnwindSafe(|| {
        state.with_state_mut::<u32, ()>(
            element,
            kind,
            || 7_u32,
            |value| {
                *value = 9;
                panic!("typed state callback panic");
            },
        );
    }));
    assert!(result.is_err());
    assert_audits(&state, false, 0);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let _ = state.try_with_state_mut::<u32, ()>(element, kind, |value| {
            *value = 10;
            panic!("optional typed state callback panic");
        });
    }));
    assert!(result.is_err());
    assert_eq!(
        state.try_with_current_frame_state::<u32, _>(element, kind, |value| *value),
        Some(10),
    );
    assert_audits(&state, false, 0);

    state
        .prepare_detached_for_frame(FrameId(2))
        .resume_primary_if_panicked();
    assert_audits(&state, false, 0);
    state
        .prepare_detached_for_frame(FrameId(3))
        .resume_primary_if_panicked();
    assert_audits(&state, true, 20);
}

#[test]
fn every_legacy_observation_map_blocks_even_without_a_presence_index() {
    let mut state = populated_catalogs();
    let element = GlobalElementId(1);
    assert!(state.observed_deps_rendered.is_empty());
    assert!(state.observed_deps_next.is_empty());
    state.observed_models_rendered.insert(element, Vec::new());
    assert_audits(&state, false, 0);
    state.observed_models_rendered.clear();
    state.observed_models_next.insert(element, Vec::new());
    assert_audits(&state, false, 0);
    state.observed_models_next.clear();
    state.observed_globals_rendered.insert(element, Vec::new());
    assert_audits(&state, false, 0);
    state.observed_globals_rendered.clear();
    state.observed_globals_next.insert(element, Vec::new());
    assert_audits(&state, false, 0);
    state.observed_globals_next.clear();
    assert_audits(&state, true, 32);
}

#[test]
fn concrete_kernel_state_and_retained_membership_keep_their_own_lifetimes() {
    let mut state = populated_catalogs();
    let element = GlobalElementId(1);
    let boundary = GlobalElementId(100);
    let handle = crate::scroll::ScrollHandle::default();
    state.begin_retained_subtree_scope(boundary);
    state.with_selectable_text_state(element, |text| {
        text.pending_span_activation = Some(crate::action::SelectableTextSpanActivation {
            tag: Arc::from("closed span"),
            range: 1..3,
        });
    });
    state.with_virtual_list_state(element, |list| {
        list.metrics.ensure_with_mode(
            crate::element::VirtualListMeasureMode::Fixed,
            2,
            Px(10.0),
            Px(0.0),
            Px(0.0),
        );
    });
    state.with_retained_virtual_list_host_state(element, |host| {
        host.by_key.insert(1, NodeId::default());
        host.order.push_back(1);
    });
    state.with_scroll_state(element, |scroll| scroll.scroll_handle = handle.clone());
    state.with_scrollbar_state(element, |scrollbar| scrollbar.dragging_thumb = true);
    state.record_retained_subtree_membership(boundary, vec![element], Vec::new());
    state.end_retained_subtree_scope(boundary);
    assert_audits(&state, true, 32);

    handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
    handle.set_content_size(Size::new(Px(10.0), Px(100.0)));
    handle.set_offset(Point::new(Px(0.0), Px(15.0)));
    assert_eq!(state.scroll_offset(element), Some(handle.offset()));
    assert_audits(&state, true, 32);

    state
        .prepare_detached_for_frame(FrameId(2))
        .resume_primary_if_panicked();
    assert!(state.touch_retained_subtree_products_if_recorded(
        boundary,
        FrameId(2),
        GlobalElementId(9),
        |candidate, _| (candidate == element).then_some(NodeId::default()),
    ));
    assert_eq!(
        state.virtual_list_state(element).unwrap().metrics.count(),
        2
    );
    assert!(state.has_retained_virtual_list_host_state(element));
    assert_eq!(
        state
            .selectable_text_state(element)
            .unwrap()
            .pending_span_activation
            .as_ref()
            .unwrap()
            .range,
        1..3,
    );
    assert!(state.scrollbar_state.get(element).unwrap().dragging_thumb);
    assert_eq!(state.scroll_offset(element), Some(handle.offset()));
    assert_audits(&state, true, 20);

    state
        .prepare_detached_for_frame(FrameId(3))
        .resume_primary_if_panicked();
    state
        .prepare_detached_for_frame(FrameId(4))
        .resume_primary_if_panicked();
    assert!(state.selectable_text_state(element).is_none());
    assert!(state.virtual_list_state(element).is_none());
    assert!(!state.has_retained_virtual_list_host_state(element));
    assert!(state.scroll_handle(element).is_none());
    assert!(state.scrollbar_state.get(element).is_none());
    assert_audits(&state, true, 20);
}

#[test]
fn opaque_state_replayed_by_retained_membership_still_blocks_the_normal_phase() {
    struct DropProbe(Rc<Cell<usize>>);
    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    let mut state = populated_catalogs();
    let mut app = Application::new();
    let kind = app.legacy_element_state_kind_id::<DropProbe>();
    let element = GlobalElementId(1);
    let boundary = GlobalElementId(100);
    let drops = Rc::new(Cell::new(0));
    state.begin_retained_subtree_scope(boundary);
    state.record_element_identity_state_access(element, kind, element);
    state.with_state_mut(element, kind, || DropProbe(Rc::clone(&drops)), |_| {});
    state.record_retained_subtree_membership(boundary, vec![element], Vec::new());
    state.end_retained_subtree_scope(boundary);
    assert_audits(&state, false, 0);

    state
        .prepare_detached_for_frame(FrameId(2))
        .resume_primary_if_panicked();
    assert!(state.touch_retained_subtree_products_if_recorded(
        boundary,
        FrameId(2),
        GlobalElementId(9),
        |candidate, _| (candidate == element).then_some(NodeId::default()),
    ));
    assert!(state.has_current_frame_state(element, kind));
    assert_eq!(drops.get(), 0);
    assert_audits(&state, false, 0);
    state
        .prepare_detached_for_frame(FrameId(3))
        .resume_primary_if_panicked();
    state
        .prepare_detached_for_frame(FrameId(4))
        .resume_primary_if_panicked();
    assert_eq!(drops.get(), 1);
    assert_audits(&state, true, 20);
}

#[test]
fn detached_drop_can_reenter_the_empty_owner_without_losing_the_primary_panic() {
    struct ReentrantDrop {
        owner: Weak<RefCell<WindowElementState>>,
        drops: Rc<Cell<usize>>,
        panics: bool,
    }
    impl Drop for ReentrantDrop {
        fn drop(&mut self) {
            let owner = self.owner.upgrade().unwrap();
            assert_audits(&owner.borrow(), true, 32);
            self.drops.set(self.drops.get() + 1);
            if self.panics {
                panic!("detached state destructor panic");
            }
        }
    }

    let owner = Rc::new(RefCell::new(populated_catalogs()));
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let kind = app.legacy_element_state_kind_id::<ReentrantDrop>();
    for (element, panics) in [(GlobalElementId(1), true), (GlobalElementId(2), false)] {
        owner.borrow_mut().with_state_mut(
            element,
            kind,
            || ReentrantDrop {
                owner: Rc::downgrade(&owner),
                drops: Rc::clone(&drops),
                panics,
            },
            |_| {},
        );
    }
    assert_audits(&owner.borrow(), false, 0);
    let values = owner.borrow_mut().take_legacy_typed_values();
    // Empty owner maps do not acknowledge successful destruction of the detached values.
    assert_audits(&owner.borrow(), true, 32);
    let outcome = drop_legacy_typed_values_preserving_primary(values);
    assert_eq!(drops.get(), 2);
    assert!(outcome.panicked());
    let result = catch_unwind(AssertUnwindSafe(|| outcome.resume_primary_if_panicked()));
    let payload = result.expect_err("the first destructor panic must still propagate");
    assert_eq!(
        payload.downcast_ref::<&str>(),
        Some(&"detached state destructor panic"),
    );
    assert_audits(&owner.borrow(), true, 32);
}
