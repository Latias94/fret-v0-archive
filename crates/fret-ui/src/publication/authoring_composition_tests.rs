use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::resource::ScopeKey;
use fret_runtime::window_publication::{
    ViewPlacementId, WindowPublicationError, WindowPublicationId,
};
use fret_runtime::{Application, Entity, RuntimeRestartReason};

use super::{WindowUiProductInventory, WindowUiPublication, WindowUiRuntime};
use crate::action::ActivateReason;
use crate::authoring::{
    ActivateOutcome, AuthoringError, EitherElement, ElementNode, Fragment, ParentElement,
    prepare_window_placement_authoring_patch, pressable,
};
use crate::element::{PressableProps, SpacerProps, StackProps, TextProps, VirtualListOptions};
use crate::element_key::IntoElementKey;
use crate::{
    ComponentCx, ElementKey, GlobalElementId, IntoElement, RenderOnce, View, ViewCx,
    VirtualListScrollHandle,
};

const WINDOW_KEY: ScopeKey = ScopeKey::from_u128(0x8a_c11d_0001);

#[path = "sealed_frame_tests.rs"]
mod sealed_frame_tests;
#[path = "shared_description_tests.rs"]
mod shared_description_tests;
#[path = "virtual_scroll_input_tests.rs"]
mod virtual_scroll_input_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ViewCoordinate {
    element: GlobalElementId,
    placement: ViewPlacementId,
}

fn setup() -> (Application, AppWindowId, WindowUiRuntime, Rect) {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(WINDOW_KEY, "authoring composition", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let windows = WindowUiRuntime::attach(&mut app).unwrap();
    (app, window, windows, bounds)
}

#[derive(Default)]
struct FakeUiServices;

impl fret_core::TextService for FakeUiServices {
    fn prepare(
        &mut self,
        _input: &fret_core::TextInput,
        _constraints: fret_core::TextConstraints,
    ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
        (
            fret_core::TextBlobId::default(),
            fret_core::TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: fret_core::TextBlobId) {}
}

impl fret_core::PathService for FakeUiServices {
    fn prepare(
        &mut self,
        _commands: &[fret_core::PathCommand],
        _style: fret_core::PathStyle,
        _constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        (
            fret_core::PathId::default(),
            fret_core::PathMetrics::default(),
        )
    }

    fn release(&mut self, _path: fret_core::PathId) {}
}

impl fret_core::SvgService for FakeUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
        fret_core::SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for FakeUiServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        Err(fret_core::MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        false
    }
}

fn current_product<'a>(
    windows: &'a WindowUiRuntime,
    app: &Application,
    window: AppWindowId,
) -> &'a WindowUiPublication {
    windows.current_product(app, window).unwrap().unwrap()
}

#[test]
fn default_published_environment_keeps_layout_and_paint_code_free() {
    use super::{WindowUiFrameCosts, WindowUiInventoryVisits, with_current_product_phase};
    use fret_runtime::restart::UiWindowExecutionPhase;

    let (mut app, window, mut windows, bounds) = setup();
    let child = app
        .new_entity(ConditionalChild("default environment"))
        .unwrap();
    let root = app
        .new_entity(OptionalParent {
            optional: None,
            tail: child.clone(),
        })
        .unwrap();
    let publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "default-published-environment",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let child_coordinate = coordinate_for_entity(product, &child).unwrap();
    let child_binding = product.placements[&child_coordinate.element];
    let window_scope = product.window_scope;
    let records = product.candidate.frame.instances.len() as u64;
    let mut before_visits = WindowUiInventoryVisits::default();
    assert_eq!(
        product.retained_field_inventory(Some(&mut before_visits)),
        WindowUiProductInventory::Complete
    );
    assert!(records > 0);
    assert!(before_visits.tree_nodes > 0);
    assert_eq!(before_visits.frame_code_free_records, records);
    assert_eq!(before_visits.element_state_full_calls, 1);
    assert!(before_visits.element_state_catalog_entries > 0);
    let environment = product.candidate.frame.environment.as_ref().unwrap();
    assert_eq!(environment.scope(), window_scope);
    assert!(
        environment
            .dependencies()
            .iter()
            .all(|dependency| dependency.resolved_slot().is_none())
    );

    let mut costs = WindowUiFrameCosts::default();
    with_current_product_phase(
        &mut windows.publications,
        &mut app,
        windows.authority.as_ref().unwrap(),
        window,
        UiWindowExecutionPhase::Layout,
        Some(&mut costs),
        |tree, app, phase| tree.layout_all_in_phase(app, &mut FakeUiServices, phase, bounds, 1.0),
    )
    .unwrap()
    .expect("the typed View completes its first layout");
    assert!(costs.node_work.layout_performed > 0);
    assert_eq!(costs.phase_retained_inventory.calls, 1);
    assert_eq!(costs.phase_retained_inventory.incomplete, 0);
    assert_eq!(
        costs.phase_retained_inventory.visits,
        WindowUiInventoryVisits {
            tree_nodes: before_visits.tree_nodes,
            frame_data_proof_uses: 1,
            element_state_normal_calls: 1,
            ..Default::default()
        }
    );
    let product = current_product(&windows, &app, window);
    assert_eq!(
        product
            .candidate
            .tree
            .legacy_global_observation_ids_for_test(),
        [HashSet::new(), HashSet::new()]
    );
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );

    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), window_scope)
        .unwrap();
    let shell = current_product(&windows, &app, window)
        .prepare_preserved_window_ui_shell(
            &app,
            draft.id(),
            child_binding,
            vec![child_binding.placement],
            None,
        )
        .unwrap();
    assert!(
        shell.is_some(),
        "ordinary layout no longer forces a legacy-environment fallback"
    );
    drop(shell);
    drop(draft);

    let mut scene = fret_core::Scene::default();
    with_current_product_phase(
        &mut windows.publications,
        &mut app,
        windows.authority.as_ref().unwrap(),
        window,
        UiWindowExecutionPhase::Paint,
        Some(&mut costs),
        |tree, app, phase| {
            tree.paint_all_in_phase(app, &mut FakeUiServices, phase, bounds, &mut scene, 1.0)
        },
    )
    .unwrap()
    .expect("the current product paints through the same captured environment");
    assert!(!scene.ops().is_empty());
    assert_eq!(costs.phase_retained_inventory.calls, 2);
    assert_eq!(costs.phase_retained_inventory.incomplete, 0);
    let product = current_product(&windows, &app, window);
    assert_eq!(product.id, publication);
    assert_eq!(
        product
            .candidate
            .tree
            .legacy_global_observation_ids_for_test(),
        [HashSet::new(), HashSet::new()]
    );
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    assert_eq!(app.restart_reason(), None);
    let status = windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(status.closed_windows(), 1);
    assert_eq!(status.retired_publications(), 1);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn node_work_observes_cached_measurement_without_changing_products() {
    let mut observed_products = Vec::new();
    for enabled in [false, true] {
        let (mut app, window, mut windows, bounds) = setup();
        windows
            .publish_window(
                &mut app,
                &mut FakeUiServices,
                window,
                bounds,
                "node-work",
                Fragment::new().children((TextProps::new("first"), TextProps::new("second"))),
            )
            .unwrap();
        let before_inventory =
            current_product(&windows, &app, window).retained_field_inventory(None);
        let root = current_product(&windows, &app, window).root;
        let mut costs = super::WindowUiFrameCosts::default();
        let authority = windows.authority.as_ref().unwrap();
        super::with_current_product_phase(
            &mut windows.publications,
            &mut app,
            authority,
            window,
            fret_runtime::restart::UiWindowExecutionPhase::Layout,
            enabled.then_some(&mut costs),
            |tree, app, phase| {
                let constraints = crate::layout_constraints::LayoutConstraints::new(
                    crate::layout_constraints::LayoutSize::new(None, None),
                    crate::layout_constraints::LayoutSize::new(
                        crate::layout_constraints::AvailableSpace::MinContent,
                        crate::layout_constraints::AvailableSpace::MinContent,
                    ),
                );
                let first =
                    tree.measure_in_phase(app, &mut FakeUiServices, phase, root, constraints, 1.0);
                let first_work = phase.node_work().copied();
                let cached =
                    tree.measure_in_phase(app, &mut FakeUiServices, phase, root, constraints, 1.0);
                assert_eq!(first, cached);
                if let Some(first_work) = first_work {
                    let cached_work = phase.node_work().copied().unwrap();
                    assert!(first_work.measure_performed > 0);
                    assert!(first_work.measure_calls >= first_work.measure_performed);
                    assert_eq!(cached_work.measure_calls, first_work.measure_calls + 1);
                    assert_eq!(cached_work.measure_performed, first_work.measure_performed);
                } else {
                    assert!(!enabled);
                    assert!(phase.node_work().is_none());
                }
                tree.layout_all_in_phase(app, &mut FakeUiServices, phase, bounds, 1.0);
            },
        )
        .unwrap();
        let mut scene = fret_core::Scene::default();
        super::with_current_product_phase(
            &mut windows.publications,
            &mut app,
            windows.authority.as_ref().unwrap(),
            window,
            fret_runtime::restart::UiWindowExecutionPhase::Paint,
            enabled.then_some(&mut costs),
            |tree, app, phase| {
                tree.paint_all_in_phase(app, &mut FakeUiServices, phase, bounds, &mut scene, 1.0);
            },
        )
        .unwrap();
        if enabled {
            assert!(costs.node_work.layout_calls >= 3);
            assert!(costs.node_work.layout_performed >= 3);
            assert!(costs.node_work.prepaint_calls >= 3);
            assert!(costs.node_work.paint_calls >= 3);
            assert!(costs.node_work.paint_performed >= 3);
        } else {
            assert_eq!(costs.node_work, super::WindowUiNodeWork::default());
        }
        let product = current_product(&windows, &app, window);
        assert!(!product.candidate.tree.debug_enabled());
        observed_products.push((
            before_inventory,
            product.retained_field_inventory(None),
            scene.ops().len(),
            scene.fingerprint(),
        ));
        let status = windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }
    assert!(observed_products[0].2 > 0);
    assert_eq!(observed_products[0], observed_products[1]);
}

#[test]
fn construction_and_storage_observe_full_rebuild_without_changing_admission() {
    let mut observed_products = Vec::new();
    for enabled in [false, true] {
        let (mut app, window, mut windows, bounds) = setup();
        let mut costs = super::WindowUiFrameCosts::default();
        let mut published = Vec::new();
        for label in ["first", "second"] {
            published.push(
                super::publish_window_into(
                    &mut windows.publications,
                    None,
                    &mut windows.placement_authoring_routes,
                    &mut app,
                    &mut FakeUiServices,
                    windows.authority.as_ref(),
                    window,
                    bounds,
                    "construction-work",
                    enabled.then_some(&mut costs),
                    Fragment::new().children((TextProps::new(label), TextProps::new("unchanged"))),
                )
                .unwrap(),
            );
        }

        if enabled {
            assert_eq!(costs.construction.frame_record_writes, 6);
            assert_eq!(costs.construction.frame_record_replacements, 0);
            assert_eq!(costs.construction.preserved_record_clones, 0);
            assert_eq!(costs.construction.shell_probe_kind_clones, 0);
            assert_eq!(costs.construction.shell_lower_kind_clones, 0);
            assert_eq!(costs.construction.child_slice_constructions, 6);
            assert_eq!(costs.construction.child_slice_elements, 4);
            assert_eq!(
                costs.construction.child_slice_payload_bytes,
                4 * size_of::<fret_core::NodeId>() as u64
            );
            assert_eq!(costs.full_rebuild_frame_elements, 6);
            let storage = costs.storage;
            let before = storage.current_before.unwrap();
            let candidate = storage.candidate_before_commit.unwrap();
            let committed = storage.current_at_commit.unwrap();
            let retired = storage.retired_before_destroy.unwrap();
            assert_eq!(before.publication, published[0]);
            assert_eq!(candidate.publication, published[1]);
            assert_eq!(committed, candidate);
            assert_eq!(retired.publication, published[0]);
            assert_eq!(committed.frame.records.records, 3);
            assert_eq!(committed.frame.records.element_identities, 3);
            assert!(committed.frame.records.record_slots_capacity >= 3);
            assert_eq!(committed.frame.child_directories, 3);
            assert_eq!(storage.retirements_completed, 1);
            assert_eq!(storage.pending_or_failed_retirements, 0);
        } else {
            assert_eq!(costs, super::WindowUiFrameCosts::default());
        }
        let current = current_product(&windows, &app, window);
        assert_eq!(current.id, published[1]);
        assert!(!current.candidate.tree.debug_enabled());
        observed_products.push((
            current.retained_field_inventory(None),
            current.candidate.frame.instances.len(),
        ));
        let status = windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
        assert_eq!(status.retired_publications(), 1);
    }
    assert_eq!(observed_products[0], observed_products[1]);
    assert_eq!(observed_products[0].0, WindowUiProductInventory::Complete);
}

fn coordinate_for_key(
    product: &WindowUiPublication,
    expected: impl IntoElementKey,
) -> ViewCoordinate {
    let expected = expected.into_element_key();
    let element = product
        ._element_state
        .canonical_key_identities()
        .iter()
        .find_map(|(element, identity)| (identity.key() == &expected).then_some(*element))
        .expect("the current publication retains the expected canonical key");
    let placement = product
        .placements
        .get(&element)
        .expect("the canonical keyed Entity has one placement")
        .placement;
    ViewCoordinate { element, placement }
}

fn coordinate_for_entity<V: 'static>(
    product: &WindowUiPublication,
    entity: &Entity<V>,
) -> Option<ViewCoordinate> {
    product.placements.iter().find_map(|(element, binding)| {
        (binding.entity == entity.id()).then_some(ViewCoordinate {
            element: *element,
            placement: binding.placement,
        })
    })
}

fn keyed_coordinates(
    product: &WindowUiPublication,
    keys: &[&'static str],
) -> HashMap<&'static str, ViewCoordinate> {
    keys.iter()
        .copied()
        .map(|key| (key, coordinate_for_key(product, key)))
        .collect()
}

fn focus_first_pressable(
    windows: &mut WindowUiRuntime,
    app: &Application,
    window: AppWindowId,
) -> GlobalElementId {
    let product = windows.current_product_mut(app, window).unwrap().unwrap();
    let (node, element) = product
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(node, record)| {
            matches!(
                record.instance,
                crate::declarative::frame::ElementInstance::Pressable(_)
            )
            .then_some((node, record.element))
        })
        .expect("the current publication contains a Pressable");
    product.candidate.tree.set_focus(Some(node));
    element
}

fn current_focus_element(
    windows: &WindowUiRuntime,
    app: &Application,
    window: AppWindowId,
) -> Option<GlobalElementId> {
    let product = current_product(windows, app, window);
    product
        .candidate
        .tree
        .focus()
        .and_then(|node| product.candidate.tree.node_element_record(node))
        .map(|record| record.element())
}

struct KeyedChild {
    label: &'static str,
    activations: u32,
}

impl View for KeyedChild {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        pressable(PressableProps::default())
            .on_activate(cx.listener(|child, _reason, _cx| {
                child.activations += 1;
                Ok(ActivateOutcome::none())
            }))
            .child(TextProps::new(self.label))
    }
}

fn invoke_keyed_activation(
    windows: &WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    key: impl IntoElementKey,
) {
    let key = key.into_element_key();
    let (target, binding) = {
        let product = current_product(windows, app, window);
        product
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                (matches!(
                    record.instance,
                    crate::declarative::frame::ElementInstance::Pressable(_)
                ) && product
                    .interaction_targets
                    .target_is_within_canonical_key(record.element, &key))
                .then(|| {
                    (
                        record.element,
                        product
                            .candidate
                            .tree
                            .activation_handler_for_node(node)
                            .expect("the keyed Pressable has a sealed activation handler"),
                    )
                })
            })
            .expect("the canonical key has one current Pressable handler")
    };

    let outcome = binding
        .invoke_activate(app, window, target, ActivateReason::Pointer)
        .expect("the current keyed handler must admit its exact target")
        .expect("the keyed listener must return a successful outcome");
    drop(outcome);
}

#[derive(Clone)]
struct KeyedItem {
    key: &'static str,
    child: Entity<KeyedChild>,
}

struct KeyedList {
    items: Vec<KeyedItem>,
}

impl View for KeyedList {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let items = self
            .items
            .iter()
            .map(|item| (item.key, item.child.clone()))
            .collect::<Vec<_>>();
        Fragment::new().keyed_children(items)
    }
}

#[test]
fn keyboard_and_unhandled_command_keep_plain_published_controls_code_free() {
    use fret_core::{Event, KeyCode};
    use fret_runtime::{CommandId, restart::UiWindowExecutionPhase};

    let (mut app, window, mut windows, bounds) = setup();
    let child = app
        .new_entity(KeyedChild {
            label: "keyboard control",
            activations: 0,
        })
        .unwrap();
    let root = app
        .new_entity(KeyedList {
            items: vec![KeyedItem {
                key: "child",
                child: child.clone(),
            }],
        })
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyboard-inventory",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    focus_first_pressable(&mut windows, &app, window);
    let product = current_product(&windows, &app, window);
    let coordinate = coordinate_for_entity(product, &child).unwrap();
    let binding = product.placements[&coordinate.element];
    let scope = product.window_scope;
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );

    for event in [
        Event::KeyDown {
            key: KeyCode::Enter,
            modifiers: Default::default(),
            repeat: false,
        },
        Event::KeyUp {
            key: KeyCode::Enter,
            modifiers: Default::default(),
        },
        Event::Timer {
            token: fret_core::TimerToken(7),
        },
    ] {
        windows
            .dispatch_window_event(&mut app, window, &mut FakeUiServices, &event)
            .unwrap();
        assert_eq!(
            current_product(&windows, &app, window).retained_field_inventory(None),
            WindowUiProductInventory::Complete
        );
    }
    assert_eq!(child.read(&app, |child| child.activations).unwrap(), 1);
    let invalidations = app.take_invalidated_view_placements();
    assert_eq!(invalidations.len(), 1);
    assert_eq!(invalidations[0].placement_id(), binding.placement);
    let handled = super::with_current_product_phase(
        &mut windows.publications,
        &mut app,
        windows.authority.as_ref().unwrap(),
        window,
        UiWindowExecutionPhase::Dispatch,
        None,
        |tree, app, phase| {
            tree.dispatch_command_in_phase(
                app,
                &mut FakeUiServices,
                phase,
                &CommandId::from("test.unhandled-no-hooks"),
            )
        },
    )
    .unwrap()
    .unwrap();
    assert!(!handled);
    assert_eq!(
        current_product(&windows, &app, window).retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    assert!(
        current_product(&windows, &app, window)
            .prepare_preserved_window_ui_shell(
                &app,
                draft.id(),
                binding,
                vec![binding.placement],
                None
            )
            .unwrap()
            .is_some()
    );
    drop(draft);
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn existing_legacy_timer_hook_stays_live_after_optional_lookup() {
    let (mut app, window, mut windows, bounds) = setup();
    let root = app
        .new_entity(KeyedChild {
            label: "timer",
            activations: 0,
        })
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "timer-hook",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let element = current_product(&windows, &app, window)
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(_, record)| {
            matches!(
                record.instance,
                crate::declarative::frame::ElementInstance::Pressable(_)
            )
            .then_some(record.element)
        })
        .unwrap();
    let calls = Rc::new(Cell::new(0));
    let hits = Rc::clone(&calls);
    let kind = app.legacy_element_state_kind_id::<crate::action::TimerActionHooks>();
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_state_mut(
            element,
            kind,
            crate::action::TimerActionHooks::default,
            |hooks| {
                hooks.on_timer = Some(Arc::new(move |_cx, token| {
                    assert_eq!(token, fret_core::TimerToken(7));
                    hits.set(hits.get() + 1);
                    true
                }));
            },
        );
    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut FakeUiServices,
            &fret_core::Event::Timer {
                token: fret_core::TimerToken(7),
            },
        )
        .unwrap();
    assert_eq!(calls.get(), 1);
    let product = windows.current_product_mut(&app, window).unwrap().unwrap();
    assert_eq!(
        product
            ._element_state
            .try_with_state_mut::<crate::action::TimerActionHooks, _>(element, kind, |hooks| hooks
                .on_timer
                .is_some()),
        Some(true)
    );
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Incomplete(super::WindowUiProductInventoryGap::LegacyTypedState)
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn existing_legacy_pointer_hook_stays_executable_and_refuses_shell_sharing() {
    use fret_core::{Event, MouseButton, PointerEvent, PointerId, PointerType};

    let (mut app, window, mut windows, bounds) = setup();
    let child = app
        .new_entity(KeyedChild {
            label: "legacy hook",
            activations: 0,
        })
        .unwrap();
    let root = app
        .new_entity(KeyedList {
            items: vec![KeyedItem {
                key: "child",
                child: child.clone(),
            }],
        })
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "existing-hook",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let product = current_product(&windows, &app, window);
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let coordinate = coordinate_for_entity(product, &child).unwrap();
    let binding = product.placements[&coordinate.element];
    let (node, element) = product
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(node, record)| {
            matches!(
                record.instance,
                crate::declarative::frame::ElementInstance::Pressable(_)
            )
            .then_some((node, record.element))
        })
        .unwrap();
    let rect = product.candidate.tree.node_bounds(node).unwrap();
    assert!(rect.size.width.0 > 0.0 && rect.size.height.0 > 0.0);
    let scope = product.window_scope;
    let calls = Rc::new(Cell::new(0));
    let hook_calls = Rc::clone(&calls);
    let kind = app.legacy_element_state_kind_id::<crate::action::PressableActionHooks>();
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_state_mut(
            element,
            kind,
            crate::action::PressableActionHooks::default,
            |hooks| {
                hooks.on_pointer_down = Some(Arc::new(move |_cx, _down| {
                    hook_calls.set(hook_calls.get() + 1);
                    crate::action::PressablePointerDownResult::Continue
                }))
            },
        );
    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut FakeUiServices,
            &Event::Pointer(PointerEvent::Down {
                pointer_id: PointerId(1),
                position: Point::new(rect.origin.x + Px(1.0), rect.origin.y + Px(1.0)),
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap();
    assert_eq!(calls.get(), 1);
    let product = windows.current_product_mut(&app, window).unwrap().unwrap();
    assert_eq!(
        product
            ._element_state
            .try_with_state_mut::<crate::action::PressableActionHooks, _>(element, kind, |hooks| {
                hooks.on_pointer_down.is_some()
            }),
        Some(true)
    );
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Incomplete(super::WindowUiProductInventoryGap::LegacyTypedState)
    );
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    assert!(
        current_product(&windows, &app, window)
            .prepare_preserved_window_ui_shell(
                &app,
                draft.id(),
                binding,
                vec![binding.placement],
                None
            )
            .unwrap()
            .is_none()
    );
    drop(draft);
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn keyed_entity_insert_remove_and_reorder_preserve_survivor_identity() {
    let (mut app, window, mut windows, bounds) = setup();
    let a = app
        .new_entity(KeyedChild {
            label: "a",
            activations: 0,
        })
        .unwrap();
    let b = app
        .new_entity(KeyedChild {
            label: "b",
            activations: 0,
        })
        .unwrap();
    let c = app
        .new_entity(KeyedChild {
            label: "c",
            activations: 0,
        })
        .unwrap();
    let item = |key, child| KeyedItem { key, child };
    let list = app
        .new_entity(KeyedList {
            items: vec![item("b", b.clone()), item("c", c.clone())],
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-list",
            list.clone(),
        )
        .unwrap();
    let initial = keyed_coordinates(current_product(&windows, &app, window), &["b", "c"]);
    let focused = focus_first_pressable(&mut windows, &app, window);

    list.update(&mut app, |list, _cx| {
        list.items = vec![
            item("a", a.clone()),
            item("b", b.clone()),
            item("c", c.clone()),
        ];
    })
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-list",
            list.clone(),
        )
        .unwrap();
    let inserted = keyed_coordinates(current_product(&windows, &app, window), &["a", "b", "c"]);
    assert_eq!(inserted["b"], initial["b"]);
    assert_eq!(inserted["c"], initial["c"]);
    assert_eq!(current_focus_element(&windows, &app, window), Some(focused));

    list.update(&mut app, |list, _cx| {
        list.items = vec![
            item("c", c.clone()),
            item("b", b.clone()),
            item("a", a.clone()),
        ];
    })
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-list",
            list.clone(),
        )
        .unwrap();
    let reordered_all =
        keyed_coordinates(current_product(&windows, &app, window), &["c", "b", "a"]);
    assert_eq!(reordered_all["a"], inserted["a"]);
    assert_eq!(reordered_all["b"], inserted["b"]);
    assert_eq!(reordered_all["c"], inserted["c"]);
    invoke_keyed_activation(&windows, &mut app, window, "b");
    assert_eq!(a.read(&app, |child| child.activations).unwrap(), 0);
    assert_eq!(b.read(&app, |child| child.activations).unwrap(), 1);
    assert_eq!(c.read(&app, |child| child.activations).unwrap(), 0);

    list.update(&mut app, |list, _cx| {
        list.items = vec![item("a", a.clone()), item("c", c.clone())];
    })
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-list",
            list.clone(),
        )
        .unwrap();
    let removed = keyed_coordinates(current_product(&windows, &app, window), &["a", "c"]);
    assert_eq!(removed["a"], reordered_all["a"]);
    assert_eq!(removed["c"], reordered_all["c"]);
    assert!(matches!(
        app.view_placement_rank(initial["b"].placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));

    list.update(&mut app, |list, _cx| {
        list.items = vec![item("c", c.clone()), item("a", a.clone())];
    })
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-list",
            list.clone(),
        )
        .unwrap();
    let reordered = keyed_coordinates(current_product(&windows, &app, window), &["c", "a"]);
    assert_eq!(reordered["a"], removed["a"]);
    assert_eq!(reordered["c"], removed["c"]);

    list.update(&mut app, |list, _cx| {
        list.items = vec![
            item("c", c.clone()),
            item("b", b.clone()),
            item("a", a.clone()),
        ];
    })
    .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-list",
            list.clone(),
        )
        .unwrap();
    let reinserted = keyed_coordinates(current_product(&windows, &app, window), &["c", "b", "a"]);
    assert_eq!(reinserted["b"].element, initial["b"].element);
    assert_ne!(reinserted["b"].placement, initial["b"].placement);
    assert_eq!(reinserted["a"], reordered["a"]);
    assert_eq!(reinserted["c"], reordered["c"]);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

struct CountingChild {
    renders: Rc<Cell<u32>>,
}

impl RenderOnce for CountingChild {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new("counted")
    }
}

fn publish_baseline(
    app: &mut Application,
    windows: &mut WindowUiRuntime,
    window: AppWindowId,
    bounds: Rect,
) -> fret_runtime::window_publication::WindowPublicationId {
    windows
        .publish_window(
            app,
            &mut FakeUiServices,
            window,
            bounds,
            "key-preflight",
            TextProps::new("baseline"),
        )
        .unwrap()
}

#[test]
fn duplicate_keys_fail_before_child_lowering_and_preserve_current_head() {
    let (mut app, window, mut windows, bounds) = setup();
    let current = publish_baseline(&mut app, &mut windows, window, bounds);
    let renders = Rc::new(Cell::new(0));
    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "key-preflight",
            Fragment::new().keyed_children(vec![
                (
                    "duplicate",
                    CountingChild {
                        renders: renders.clone(),
                    },
                ),
                (
                    "duplicate",
                    CountingChild {
                        renders: renders.clone(),
                    },
                ),
            ]),
        )
        .unwrap_err();

    match error {
        AuthoringError::DuplicateElementKey {
            file,
            line,
            column,
            fingerprint,
            first_index,
            duplicate_index,
        } => {
            assert!(file.ends_with("authoring_composition_tests.rs"));
            assert!(line > 0);
            assert!(column > 0);
            assert_eq!(fingerprint, "duplicate".into_element_key().fingerprint());
            assert_eq!(first_index, 0);
            assert_eq!(duplicate_index, 1);
        }
        other => panic!("expected duplicate ElementKey failure, got {other:?}"),
    }
    assert_eq!(renders.get(), 0);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn colliding_keys_in_one_batch_fail_before_child_lowering() {
    let (mut app, window, mut windows, bounds) = setup();
    let current = publish_baseline(&mut app, &mut windows, window, bounds);
    let renders = Rc::new(Cell::new(0));
    let first = ElementKey::from_stable_bytes("tests.collision", [1])
        .with_fingerprint_for_test(0xdead_beef);
    let second = ElementKey::from_stable_bytes("tests.collision", [2])
        .with_fingerprint_for_test(0xdead_beef);
    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "key-preflight",
            Fragment::new().keyed_children(vec![
                (
                    first,
                    CountingChild {
                        renders: renders.clone(),
                    },
                ),
                (
                    second,
                    CountingChild {
                        renders: renders.clone(),
                    },
                ),
            ]),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::ElementKeyCollision {
            fingerprint: 0xdead_beef,
            conflicting_fingerprint: 0xdead_beef,
            ..
        }
    ));
    assert_eq!(renders.get(), 0);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

fn colliding_key_root(key: ElementKey, renders: Rc<Cell<u32>>) -> impl IntoElement {
    Fragment::new().keyed_child(key, CountingChild { renders })
}

#[test]
fn cross_publication_key_collision_preserves_the_previous_product() {
    let (mut app, window, mut windows, bounds) = setup();
    let renders = Rc::new(Cell::new(0));
    let first = ElementKey::from_stable_bytes("tests.cross-frame", [1])
        .with_fingerprint_for_test(0x1234_5678);
    let current = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "cross-frame-collision",
            colliding_key_root(first, renders.clone()),
        )
        .unwrap();
    assert_eq!(renders.get(), 1);
    app.advance_frame();
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .prepare_detached_for_frame(app.frame_id())
        .resume_primary_if_panicked();

    let second = ElementKey::from_stable_bytes("tests.cross-frame", [2])
        .with_fingerprint_for_test(0x1234_5678);
    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "cross-frame-collision",
            colliding_key_root(second, renders.clone()),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::ElementKeyCollision {
            fingerprint: 0x1234_5678,
            conflicting_fingerprint: 0x1234_5678,
            ..
        }
    ));
    assert_eq!(renders.get(), 1);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

struct PlacementVirtualList {
    keys: Arc<[crate::ItemKey]>,
    scroll: VirtualListScrollHandle,
    options: VirtualListOptions,
    row_renders: Rc<Cell<usize>>,
    panic_on_row: bool,
    spacer_rows: bool,
    stack_spacer_rows: bool,
    spacer_min: Px,
    stack_gap: Px,
}

enum PlacementVirtualRow {
    Spacer(SpacerProps),
    StackSpacers(Box<PlacementVirtualStackSpacers>),
    Text(Box<TextProps>),
}

struct PlacementVirtualStackSpacers {
    stack: StackProps,
    first: SpacerProps,
    second: SpacerProps,
}

impl IntoElement for PlacementVirtualRow {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl crate::authoring::Element for PlacementVirtualRow {
    fn lower(
        self,
        cx: &mut crate::authoring::ElementLoweringCx<'_, '_, '_>,
        output: &mut crate::authoring::ElementOutput<'_>,
    ) {
        let kind = match self {
            Self::Spacer(props) => crate::element::ElementKind::Spacer(props),
            Self::StackSpacers(props) => {
                let PlacementVirtualStackSpacers {
                    stack,
                    first,
                    second,
                } = *props;
                let stack = ElementNode::new(crate::element::ElementKind::Stack(stack))
                    .child(PlacementVirtualRow::Spacer(first))
                    .child(PlacementVirtualRow::Spacer(second));
                crate::authoring::Element::lower(stack, cx, output);
                return;
            }
            Self::Text(props) => crate::element::ElementKind::Text(*props),
        };
        output.emit(cx.element(kind, Vec::new()));
    }
}

impl PlacementVirtualList {
    fn new(keys: impl Into<Arc<[crate::ItemKey]>>, row_renders: Rc<Cell<usize>>) -> Self {
        Self {
            keys: keys.into(),
            scroll: VirtualListScrollHandle::new(),
            options: VirtualListOptions::fixed(Px(20.0), 1),
            row_renders,
            panic_on_row: false,
            spacer_rows: false,
            stack_spacer_rows: false,
            spacer_min: Px(0.0),
            stack_gap: Px(0.0),
        }
    }

    fn with_spacer_rows(mut self) -> Self {
        self.spacer_rows = true;
        self
    }

    fn with_stack_spacer_rows(mut self) -> Self {
        self.stack_spacer_rows = true;
        self
    }
}

impl View for PlacementVirtualList {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let row_renders = Rc::clone(&self.row_renders);
        let panic_on_row = self.panic_on_row;
        let spacer_rows = self.spacer_rows;
        let stack_spacer_rows = self.stack_spacer_rows;
        let spacer_min = self.spacer_min;
        let stack_gap = self.stack_gap;
        cx.virtual_list(
            Arc::clone(&self.keys),
            self.options.clone(),
            &self.scroll,
            move |index, key| {
                row_renders.set(row_renders.get().saturating_add(1));
                assert!(
                    !panic_on_row,
                    "intentional placement virtual-list row panic"
                );
                if stack_spacer_rows {
                    let mut stack = StackProps::default();
                    stack.layout.margin.right = stack_gap.into();
                    PlacementVirtualRow::StackSpacers(Box::new(PlacementVirtualStackSpacers {
                        stack,
                        first: SpacerProps {
                            min: spacer_min,
                            ..SpacerProps::default()
                        },
                        second: SpacerProps {
                            min: Px(2.0),
                            ..SpacerProps::default()
                        },
                    }))
                } else if spacer_rows {
                    PlacementVirtualRow::Spacer(SpacerProps {
                        min: spacer_min,
                        ..SpacerProps::default()
                    })
                } else {
                    PlacementVirtualRow::Text(Box::new(TextProps::new(format!(
                        "row {index}:{key}"
                    ))))
                }
            },
        )
    }
}

#[test]
fn placement_virtual_list_rejects_duplicate_keys_before_any_row_builder() {
    let (mut app, window, mut windows, bounds) = setup();
    let current = publish_baseline(&mut app, &mut windows, window, bounds);
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([11, 22, 11]),
            Rc::clone(&row_renders),
        ))
        .unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "placement-virtual-list-duplicate",
            list,
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::DuplicateElementKey {
            first_index: 0,
            duplicate_index: 2,
            ..
        }
    ));
    assert_eq!(row_renders.get(), 0);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn placement_virtual_list_rejects_invalid_extents_before_any_row_builder() {
    let (mut app, window, mut windows, bounds) = setup();
    let current = publish_baseline(&mut app, &mut windows, window, bounds);
    let row_renders = Rc::new(Cell::new(0));
    let mut invalid = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from([11, 22, 33]),
        Rc::clone(&row_renders),
    );
    invalid.options.estimate_row_height = Px(f32::NAN);
    let list = app.new_entity(invalid).unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "placement-virtual-list-invalid-extent",
            list,
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::InvalidVirtualListSpec {
            reason: "the estimated row extent must be finite and positive"
        }
    ));
    assert_eq!(row_renders.get(), 0);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn placement_virtual_list_rejects_out_of_range_pins_before_any_row_builder() {
    let (mut app, window, mut windows, bounds) = setup();
    let current = publish_baseline(&mut app, &mut windows, window, bounds);
    let row_renders = Rc::new(Cell::new(0));
    let mut invalid = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from([11, 22, 33]),
        Rc::clone(&row_renders),
    );
    invalid.options = invalid.options.pinned_indices([1, 3]);
    let list = app.new_entity(invalid).unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "placement-virtual-list-invalid-pin",
            list,
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::InvalidVirtualListSpec {
            reason: "pinned row indices must be inside the item range"
        }
    ));
    assert_eq!(row_renders.get(), 0);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn placement_virtual_list_normalizes_and_renders_pinned_membership() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut pinned = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..100),
        Rc::clone(&row_renders),
    );
    pinned.options = VirtualListOptions::fixed(Px(20.0), 0).pinned_indices([99, 0, 99]);
    let list = app.new_entity(pinned).unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "placement-virtual-list-pinned-membership",
            list.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the publication owns one pinned virtual Window product");

    assert_eq!(virtual_window.pinned_indices.as_ref(), &[0, 99]);
    assert_eq!(
        virtual_window
            .active
            .iter()
            .map(|membership| membership.index)
            .collect::<Vec<_>>(),
        vec![0, 99]
    );
    assert_eq!(row_renders.get(), 2);
    assert!(virtual_window.has_exact_rendered_membership());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

struct TwoPlacementVirtualList {
    list: Entity<PlacementVirtualList>,
    show_second: bool,
}

impl View for TwoPlacementVirtualList {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        Fragment::new()
            .keyed_child("first", self.list.clone())
            .optional_child(self.show_second.then(|| self.list.clone()))
    }
}

struct PlacementPatchWithPreservedSiblings {
    source: Entity<ConditionalChild>,
    handler: Entity<KeyedChild>,
    list: Entity<PlacementVirtualList>,
}

impl View for PlacementPatchWithPreservedSiblings {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        Fragment::new()
            .keyed_child("source", self.source.clone())
            .keyed_child("handler", self.handler.clone())
            .keyed_child("list", self.list.clone())
    }
}

fn publish_and_request_deep_virtual_window(
    app: &mut Application,
    window: AppWindowId,
    windows: &mut WindowUiRuntime,
    bounds: Rect,
    root_name: &str,
    root: &Entity<TwoPlacementVirtualList>,
    scroll: &VirtualListScrollHandle,
    offset: Px,
) -> (
    WindowPublicationId,
    crate::virtual_list::VirtualListBinding,
    crate::virtual_list::VirtualRange,
) {
    let publication = windows
        .publish_window(
            app,
            &mut FakeUiServices,
            window,
            bounds,
            root_name,
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();
    scroll.set_offset(Point::new(Px(0.0), offset));
    app.advance_frame();
    windows
        .layout_window(app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let product = current_product(windows, app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the current publication owns one virtual Window product");
    let node = product
        .candidate
        .frame
        .instances
        .node_for_element(virtual_window.binding.element)
        .expect("the current list element remains indexed");
    let output = product
        .candidate
        .tree
        .virtual_list_prepaint_window(node)
        .expect("prepaint publishes the deep requested window");
    assert!(!output.membership_covers_requested_range);
    (
        publication,
        virtual_window.binding,
        output
            .window_range
            .expect("the deep viewport produces one requested range"),
    )
}

#[test]
fn one_list_entity_has_independent_code_free_products_in_two_placements() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([10, 20, 30, 40, 50]),
            Rc::clone(&row_renders),
        ))
        .unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: true,
        })
        .unwrap();

    let publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "two-placement-virtual-list",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let list_placements = product
        .placements
        .values()
        .filter_map(|binding| (binding.entity == list.id()).then_some(binding.placement))
        .collect::<Vec<_>>();
    let virtual_windows = product
        .candidate
        .virtual_windows
        .values()
        .collect::<Vec<_>>();

    assert_eq!(list_placements.len(), 2);
    assert_eq!(virtual_windows.len(), 2);
    assert_ne!(
        virtual_windows[0].binding.element,
        virtual_windows[1].binding.element
    );
    assert_ne!(
        virtual_windows[0].binding.placement,
        virtual_windows[1].binding.placement
    );
    assert!(virtual_windows.iter().all(|window| {
        window.binding.publication == publication
            && list_placements.contains(&window.binding.placement)
            && window.item_count == 5
            && window.keep_alive_budget == 0
            && window.geometry.axis == fret_core::Axis::Vertical
            && window.geometry.measure_mode == crate::element::VirtualListMeasureMode::Fixed
            && window.geometry.requested_overscan == 1
            && window.geometry.rendered_range.is_some()
            && window.active.len() == 3
            && window.membership_covers(None)
            && window.has_exact_rendered_membership()
            && window.retained_product_is_code_free()
    }));
    assert_eq!(row_renders.get(), 6);
    assert_eq!(
        product.placement_authoring_seeds.len(),
        product.placements.len()
    );
    assert_eq!(
        product.retained_field_inventory(None),
        super::WindowUiProductInventory::Complete
    );
    let mut tampered_seeds = product.placement_authoring_seeds.clone();
    let seed = tampered_seeds
        .values_mut()
        .next()
        .expect("the non-empty placement product retains one authoring seed");
    seed.context_lineage = seed.context_lineage.poison();
    assert_eq!(
        super::retained_product_inventory(
            product.id,
            product.window_scope,
            &product.candidate,
            &product.placements,
            &tampered_seeds,
            &product.interaction_targets,
            &product.overlay_focus_restores,
            &product._element_state,
            &product.scroll_bindings,
            None,
            None,
        ),
        super::WindowUiProductInventory::Incomplete(
            super::WindowUiProductInventoryGap::PublicationField
        )
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn placement_patch_preserves_virtual_window_range_extent_and_receiver_state() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let source_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "placement-patch-virtual-window",
            list.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();
    scroll.set_offset(Point::new(Px(0.0), Px(4_000.0)));
    let consumed_command = scroll.current_command_id();
    app.advance_frame();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let (binding, expected_window, expected_state, requested_range) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .values()
            .next()
            .expect("the current publication owns one virtual Window product");
        let node = product
            .candidate
            .frame
            .instances
            .node_for_element(virtual_window.binding.element)
            .expect("the current virtual Window remains indexed");
        let requested_range = product
            .candidate
            .tree
            .virtual_list_prepaint_window(node)
            .and_then(|output| output.window_range)
            .expect("the deep viewport retains one exact requested range");
        let state = product
            ._element_state
            .virtual_list_state(virtual_window.binding.element)
            .expect("the current publication owns placement-local virtual-list state");
        (
            virtual_window.binding,
            virtual_window.snapshot(),
            (
                state.offset_x,
                state.offset_y,
                state.viewport_w,
                state.viewport_h,
                state.window_range,
                state.render_window_range,
                state.items_revision,
                state.key_cache,
                state.metrics.extent_revision(),
                state.metrics.count(),
                state.last_scroll_command_id,
            ),
            requested_range,
        )
    };
    assert!(requested_range.start_index > 100);
    assert_eq!(expected_state.10, Some(consumed_command));

    let window_scope = app.window_scope_for_platform_window(window).unwrap();
    {
        let super::WindowUiRuntime {
            authority,
            publications,
            placement_authoring_routes,
            ..
        } = &mut windows;
        let authority = authority
            .as_ref()
            .expect("the test runtime retains Window UI authority");
        let current = publications
            .get(&source_publication)
            .expect("the source publication remains current");
        let snapshot = current.capture_placement_authoring_snapshot().unwrap();
        let route = placement_authoring_routes
            .get_mut(&binding.placement)
            .expect("the current placement retains one counted authoring route");
        let draft = app
            .begin_window_publication(authority, window_scope)
            .unwrap();
        let attempt = app.begin_view_render(&draft, binding.placement).unwrap();
        let patch = prepare_window_placement_authoring_patch(
            route, attempt, &mut app, window, bounds, &draft, &snapshot,
        )
        .unwrap();

        let replacement = patch
            .lowering()
            .virtual_windows
            .get(&binding.element)
            .expect("the placement patch retains the exact virtual Window product");
        assert_eq!(replacement.binding.element, binding.element);
        assert_eq!(replacement.binding.placement, binding.placement);
        assert_eq!(replacement.binding.publication, draft.id());
        assert_eq!(replacement.items_revision, expected_window.items_revision);
        assert_eq!(replacement.item_count, expected_window.item_count);
        assert_eq!(replacement.keys, expected_window.keys);
        assert_eq!(replacement.geometry.axis, expected_window.geometry.axis);
        assert_eq!(
            replacement.geometry.measure_mode,
            expected_window.geometry.measure_mode
        );
        assert_eq!(
            replacement.geometry.extent_revision,
            expected_window.geometry.extent_revision
        );
        assert_eq!(replacement.geometry.rendered_range, Some(requested_range));
        assert!(replacement.membership_covers(Some(requested_range)));

        let state = patch
            .element_state_for_test()
            .virtual_list_state(binding.element)
            .expect("the patch owns exact placement-local virtual-list state");
        assert_eq!(
            (
                state.offset_x,
                state.offset_y,
                state.viewport_w,
                state.viewport_h,
                state.items_revision,
                state.key_cache,
                state.metrics.extent_revision(),
                state.metrics.count(),
                state.last_scroll_command_id,
            ),
            (
                expected_state.0,
                expected_state.1,
                expected_state.2,
                expected_state.3,
                expected_state.6,
                expected_state.7,
                expected_state.8,
                expected_state.9,
                expected_state.10,
            )
        );
        assert_eq!(state.window_range, None);
        assert_eq!(state.render_window_range, Some(requested_range));
        drop(patch);
        drop(draft);
    }

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn complete_root_placement_patch_composes_one_detached_window_candidate() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([10, 20, 30, 40, 50]),
            row_renders,
        ))
        .unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: true,
        })
        .unwrap();
    let source_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "complete-placement-patch",
            root.clone(),
        )
        .unwrap();
    let window_scope = app.window_scope_for_platform_window(window).unwrap();

    let super::WindowUiRuntime {
        authority,
        publications,
        placement_authoring_routes,
        ..
    } = &mut windows;
    let authority = authority
        .as_ref()
        .expect("the test runtime retains Window UI authority");
    let current = publications
        .get(&source_publication)
        .expect("the source publication remains current");
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let root_seed = current
        .placement_authoring_seeds
        .values()
        .find(|seed| {
            seed.context_placement == crate::interaction_snapshot::InteractionPlacement::WindowRoot
        })
        .expect("the current publication retains one Window-root placement seed")
        .clone();
    let replacement_bounds = Rect::new(
        Point::new(Px(4.0), Px(8.0)),
        Size::new(Px(720.0), Px(540.0)),
    );
    let mut frame_scope = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(authority, window_scope)
        .unwrap();
    let target_publication = draft.id();
    app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)
        .unwrap();
    let route = placement_authoring_routes
        .get_mut(&root_seed.binding.placement)
        .expect("the Window-root placement retains one counted authoring route");
    let attempt = app
        .begin_view_render(&draft, root_seed.binding.placement)
        .unwrap();
    let patch = prepare_window_placement_authoring_patch(
        route,
        attempt,
        &mut app,
        window,
        replacement_bounds,
        &draft,
        &snapshot,
    )
    .unwrap();
    let candidate = current
        .compose_complete_placement_patch(&app, &mut frame_scope, patch, None)
        .unwrap();

    assert_eq!(candidate.source_publication, source_publication);
    assert_eq!(candidate.target_publication, target_publication);
    assert_eq!(candidate.window_scope, window_scope);
    assert_eq!(candidate.root_element, root_seed.element);
    assert_eq!(candidate.root_binding, root_seed.binding);
    assert_eq!(candidate.rebuilt.len(), current.placements.len());
    assert!(candidate.new.is_empty());
    assert!(candidate.retired.is_empty());
    assert_eq!(
        candidate.root_route.anchor_publication(),
        source_publication
    );
    let product = candidate.build.product.as_ref().unwrap();
    assert_eq!(product.id, target_publication);
    assert_eq!(product.bounds, replacement_bounds);
    assert_eq!(product.placements.len(), current.placements.len());
    assert_eq!(product.candidate.virtual_windows.len(), 2);
    assert!(product.candidate.virtual_windows.values().all(|product| {
        product.binding.publication == target_publication
            && candidate.rebuilt.contains(&product.binding.placement)
    }));
    let nested_routes = candidate.build.placement_authoring_routes.as_ref().unwrap();
    assert_eq!(nested_routes.len() + 1, current.placements.len());
    assert!(nested_routes.values().all(|route| {
        route.anchor_publication() == target_publication
            && route.placement_id() != root_seed.binding.placement
    }));
    assert!(
        !nested_routes.contains_key(&root_seed.binding.placement),
        "the reused Window-root route remains outside the detached candidate"
    );
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    assert_eq!(
        app.window_publication_head(window_scope).unwrap(),
        Some(source_publication)
    );

    drop(candidate);
    drop(draft);
    frame_scope.finish().unwrap();
    assert_eq!(
        app.window_publication_head(window_scope).unwrap(),
        Some(source_publication)
    );
    assert_eq!(
        placement_authoring_routes
            .get(&root_seed.binding.placement)
            .unwrap()
            .anchor_publication(),
        source_publication
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn nested_placement_patch_composes_one_detached_window_with_preserved_siblings() {
    let (mut app, window, mut windows, bounds) = setup();
    let source = app.new_entity(ConditionalChild("source")).unwrap();
    let handler = app
        .new_entity(KeyedChild {
            label: "preserved handler",
            activations: 0,
        })
        .unwrap();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([10, 20, 30, 40, 50]),
            row_renders,
        ))
        .unwrap();
    let root = app
        .new_entity(PlacementPatchWithPreservedSiblings {
            source: source.clone(),
            handler,
            list,
        })
        .unwrap();
    let source_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "nested-placement-patch",
            root.clone(),
        )
        .unwrap();
    let window_scope = app.window_scope_for_platform_window(window).unwrap();

    let super::WindowUiRuntime {
        authority,
        publications,
        placement_authoring_routes,
        ..
    } = &mut windows;
    let authority = authority
        .as_ref()
        .expect("the test runtime retains Window UI authority");
    let current = publications
        .get(&source_publication)
        .expect("the source publication remains current");
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let nested_seed = current
        .placement_authoring_seeds
        .values()
        .find(|seed| seed.binding.entity == source.id())
        .expect("the current publication retains one nested placement seed")
        .clone();
    let source_placements = snapshot
        .source_placement_ids(nested_seed.binding.placement)
        .unwrap();
    assert!(
        !snapshot
            .covers_complete_window(nested_seed.binding.placement)
            .unwrap()
    );
    let mut frame_scope = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(authority, window_scope)
        .unwrap();
    let target_publication = draft.id();
    app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)
        .unwrap();
    let mut construction = super::WindowUiConstructionWork::default();
    let expected_owned_preserved = current
        .candidate
        .frame
        .instances
        .iter()
        .filter(|(node, record)| {
            record.element != crate::elements::global_root(window, "nested-placement-patch")
                && !current.candidate.frame.instances.is_shared(*node)
                && !source_placements.iter().any(|placement| {
                    current
                        .candidate
                        .view_placement_elements
                        .contains(*placement, record.element)
                })
        })
        .count() as u64;
    assert!(
        expected_owned_preserved > 0,
        "the VirtualList subtree remains owned"
    );
    let shell = current
        .prepare_preserved_window_ui_shell(
            &app,
            target_publication,
            nested_seed.binding,
            source_placements,
            Some(&mut construction),
        )
        .unwrap()
        .expect("one nested placement leaves one exact preserved-sibling shell hole");
    let route = placement_authoring_routes
        .get_mut(&nested_seed.binding.placement)
        .expect("the nested placement retains one counted authoring route");
    let attempt = app
        .begin_view_render(&draft, nested_seed.binding.placement)
        .unwrap();
    let patch = prepare_window_placement_authoring_patch(
        route, attempt, &mut app, window, bounds, &draft, &snapshot,
    )
    .unwrap();
    let candidate = shell
        .compose(&app, &mut frame_scope, patch, None, Some(&mut construction))
        .unwrap();
    assert_eq!(
        construction.preserved_record_clones,
        expected_owned_preserved
    );
    assert_eq!(
        construction.shell_probe_kind_clones,
        expected_owned_preserved
    );
    assert_eq!(
        construction.shell_lower_kind_clones,
        expected_owned_preserved
    );
    assert_eq!(
        construction.frame_record_writes,
        candidate
            .build
            .product
            .as_ref()
            .unwrap()
            .candidate
            .frame
            .instances
            .len() as u64
    );
    assert_eq!(construction.frame_record_replacements, 0);

    assert_eq!(candidate.source_publication, source_publication);
    assert_eq!(candidate.target_publication, target_publication);
    assert_eq!(candidate.window_scope, window_scope);
    assert_eq!(candidate.root_element, nested_seed.element);
    assert_eq!(candidate.root_binding, nested_seed.binding);
    assert_eq!(
        candidate.rebuilt.len() + candidate.retired.len() + candidate.preserved.len(),
        candidate.source_route_ids.len()
    );
    assert!(!candidate.preserved.is_empty());
    assert!(
        candidate
            .preserved
            .iter()
            .all(|placement| candidate.source_route_ids.contains(placement))
    );
    assert_eq!(
        candidate
            .source_route_ids
            .iter()
            .copied()
            .collect::<HashSet<_>>()
            .len(),
        candidate.source_route_ids.len()
    );
    let product = candidate.build.product.as_ref().unwrap();
    assert_eq!(product.id, target_publication);
    assert_eq!(product.placements.len(), current.placements.len());
    assert_eq!(candidate.activation_handlers.len(), 1);
    assert!(candidate.overlay_dismiss_handlers.is_empty());
    assert_eq!(
        product.candidate.virtual_windows.len(),
        current.candidate.virtual_windows.len()
    );
    assert!(product.candidate.virtual_windows.values().all(|product| {
        product.binding.publication == target_publication
            && (candidate.rebuilt.contains(&product.binding.placement)
                || candidate.preserved.contains(&product.binding.placement))
    }));
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    assert_eq!(
        app.window_publication_head(window_scope).unwrap(),
        Some(source_publication)
    );
    assert_eq!(current.id, source_publication);

    drop(candidate);
    drop(draft);
    frame_scope.finish().unwrap();
    assert_eq!(
        placement_authoring_routes
            .get(&nested_seed.binding.placement)
            .unwrap()
            .anchor_publication(),
        source_publication
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn nested_placement_patch_introduces_first_overlay_without_reexecuting_views() {
    use crate::authoring::overlay::publication_overlay;
    use crate::element::ElementKind;

    struct DialogChild {
        open: bool,
        renders: Rc<Cell<u32>>,
    }

    impl View for DialogChild {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get() + 1);
            let open = cx.listener(|child, _, _| {
                child.open = true;
                Ok(ActivateOutcome::none())
            });
            let close = cx.listener(|child, _, _| {
                child.open = false;
                Ok(ActivateOutcome::none())
            });
            let dismiss = cx.listener(|child, _, _| {
                child.open = false;
                Ok(ActivateOutcome::none())
            });
            ElementNode::new(ElementKind::Stack(StackProps::default())).child(
                publication_overlay(
                    self.open,
                    pressable(PressableProps::default())
                        .child(TextProps::new("Open child Dialog"))
                        .on_activate(open),
                    TextProps::new("Child Dialog backdrop"),
                    pressable(PressableProps::default())
                        .child(TextProps::new("Close child Dialog"))
                        .on_activate(close),
                )
                .dismiss_on_outside_press(false)
                .on_dismiss(dismiss),
            )
        }
    }

    struct PreservedSibling {
        renders: Rc<Cell<u32>>,
    }

    impl View for PreservedSibling {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get() + 1);
            TextProps::new("Preserved sibling")
        }
    }

    struct DialogParent {
        child: Entity<DialogChild>,
        sibling: Entity<PreservedSibling>,
        renders: Rc<Cell<u32>>,
    }

    impl View for DialogParent {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.renders.set(self.renders.get() + 1);
            ElementNode::new(ElementKind::Stack(StackProps::default()))
                .child(self.child.clone())
                .child(self.sibling.clone())
        }
    }

    let (mut app, window, mut windows, bounds) = setup();
    let parent_renders = Rc::new(Cell::new(0));
    let child_renders = Rc::new(Cell::new(0));
    let sibling_renders = Rc::new(Cell::new(0));
    let child = app
        .new_entity(DialogChild {
            open: false,
            renders: Rc::clone(&child_renders),
        })
        .unwrap();
    let sibling = app
        .new_entity(PreservedSibling {
            renders: Rc::clone(&sibling_renders),
        })
        .unwrap();
    let root = app
        .new_entity(DialogParent {
            child: child.clone(),
            sibling: sibling.clone(),
            renders: Rc::clone(&parent_renders),
        })
        .unwrap();
    let source_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "child-dialog-patch",
            root.clone(),
        )
        .unwrap();
    assert_eq!(parent_renders.get(), 1);
    assert_eq!(child_renders.get(), 1);
    assert_eq!(sibling_renders.get(), 1);
    child
        .update(&mut app, |child, _| child.open = true)
        .unwrap();
    let window_scope = app.window_scope_for_platform_window(window).unwrap();

    let super::WindowUiRuntime {
        authority,
        publications,
        placement_authoring_routes,
        ..
    } = &mut windows;
    let authority = authority.as_ref().unwrap();
    let current = publications.get(&source_publication).unwrap();
    assert!(current.overlay_focus_restores.is_empty());
    assert_eq!(current.candidate.tree.layer_ids_in_paint_order().len(), 1);
    assert_eq!(
        current.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let child_coordinate = coordinate_for_entity(current, &child).unwrap();
    let sibling_coordinate = coordinate_for_entity(current, &sibling).unwrap();
    let nested_seed = current.placement_authoring_seeds[&child_coordinate.placement].clone();
    let source_placements = snapshot
        .source_placement_ids(child_coordinate.placement)
        .unwrap();
    assert_eq!(source_placements, [child_coordinate.placement]);
    assert!(
        !snapshot
            .covers_complete_window(child_coordinate.placement)
            .unwrap()
    );
    let sibling_elements: Vec<_> = current
        .candidate
        .frame
        .instances
        .iter()
        .filter_map(|(_, record)| {
            current
                .candidate
                .view_placement_elements
                .contains(sibling_coordinate.placement, record.element)
                .then_some(record.element)
        })
        .collect();
    assert!(!sibling_elements.is_empty());
    let source_route_anchors: HashMap<_, _> = placement_authoring_routes
        .iter()
        .map(|(&placement, route)| (placement, route.anchor_publication()))
        .collect();
    let mut frame_scope = app.begin_window_publication_frame_scope();
    let draft = app
        .begin_window_publication(authority, window_scope)
        .unwrap();
    let target_publication = draft.id();
    app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)
        .unwrap();
    let shell = current
        .prepare_preserved_window_ui_shell(
            &app,
            target_publication,
            nested_seed.binding,
            source_placements,
            None,
        )
        .unwrap()
        .expect("the overlay-free current child has one exact base-tree hole");
    assert_eq!(parent_renders.get(), 1);
    assert_eq!(
        child_renders.get(),
        1,
        "shell preparation runs no child author"
    );
    assert_eq!(sibling_renders.get(), 1);

    let route = placement_authoring_routes
        .get_mut(&child_coordinate.placement)
        .unwrap();
    let attempt = app
        .begin_view_render(&draft, child_coordinate.placement)
        .unwrap();
    let patch = prepare_window_placement_authoring_patch(
        route, attempt, &mut app, window, bounds, &draft, &snapshot,
    )
    .unwrap();
    assert_eq!(parent_renders.get(), 1);
    assert_eq!(child_renders.get(), 2);
    assert_eq!(sibling_renders.get(), 1);
    let lowering = patch.lowering();
    assert_eq!(lowering.elements.len(), 1);
    assert_eq!(lowering.overlays.len(), 1);
    assert_eq!(lowering.attempts.len(), 1);
    assert_eq!(lowering.placements.len(), 1);
    let overlay = &lowering.overlays[0];
    let overlay_roots = [overlay.backdrop_root, overlay.content_root];
    let child_members = lowering
        .view_placement_elements
        .members(child_coordinate.placement)
        .unwrap()
        .to_vec();
    for element in overlay_roots {
        assert!(child_members.contains(&element));
        assert!(
            lowering
                .view_placement_elements
                .contains(child_coordinate.placement, element)
        );
    }

    // Preserve the concrete compose error until abort checks and normal teardown have completed.
    let compose_error = match shell.compose(&app, &mut frame_scope, patch, None, None) {
        Ok(candidate) => {
            assert_eq!(candidate.source_publication, source_publication);
            assert_eq!(candidate.target_publication, target_publication);
            assert_eq!(candidate.root_binding, nested_seed.binding);
            assert_eq!(candidate.rebuilt, [child_coordinate.placement]);
            assert!(candidate.new.is_empty());
            assert!(candidate.retired.is_empty());
            assert!(candidate.preserved.contains(&sibling_coordinate.placement));
            let product = candidate.build.product.as_ref().unwrap();
            assert_eq!(product.id, target_publication);
            assert_eq!(product.placements, current.placements);
            assert_eq!(product.overlay_focus_restores.len(), 1);
            assert_eq!(product.candidate.tree.layer_ids_in_paint_order().len(), 3);
            for binding in product.placements.values() {
                let expected = if binding.placement == child_coordinate.placement {
                    Some(child_members.as_slice())
                } else {
                    current
                        .candidate
                        .view_placement_elements
                        .members(binding.placement)
                };
                let actual = product
                    .candidate
                    .view_placement_elements
                    .members(binding.placement);
                assert_eq!(actual, expected);
                for &element in actual.unwrap() {
                    assert_eq!(
                        product
                            .candidate
                            .view_placement_elements
                            .placement_for_element(element),
                        Some(binding.placement)
                    );
                }
            }
            for element in sibling_elements.iter().copied().chain(overlay_roots) {
                assert!(
                    product
                        .candidate
                        .frame
                        .instances
                        .node_for_element(element)
                        .is_some()
                );
            }
            assert_eq!(
                product.retained_field_inventory(None),
                WindowUiProductInventory::Complete
            );
            assert_eq!(
                app.window_publication_head(window_scope).unwrap(),
                Some(source_publication)
            );
            drop(candidate);
            None
        }
        Err(error) => Some(error),
    };
    drop(draft);
    frame_scope.finish().unwrap();

    assert_eq!(parent_renders.get(), 1);
    assert_eq!(
        child_renders.get(),
        2,
        "the dirty child is authored exactly once"
    );
    assert_eq!(sibling_renders.get(), 1);
    assert_eq!(
        app.window_publication_head(window_scope).unwrap(),
        Some(source_publication)
    );
    assert_eq!(publications.len(), 1);
    assert_eq!(publications[&source_publication].id, source_publication);
    let aborted_route_anchors: HashMap<_, _> = placement_authoring_routes
        .iter()
        .map(|(&placement, route)| (placement, route.anchor_publication()))
        .collect();
    assert_eq!(aborted_route_anchors, source_route_anchors);
    let route = &placement_authoring_routes[&child_coordinate.placement];
    assert_eq!(route.placement_id(), child_coordinate.placement);
    assert_eq!(route.entity_id(), child.id());
    assert_eq!(route.window_scope(), window_scope);
    assert_eq!(
        publications[&source_publication].retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert!(
        compose_error.is_none(),
        "one already-authored nested patch must compose its first overlay; got {compose_error:?}"
    );
}

#[test]
fn complete_placement_patch_rejects_a_foreign_publication_frame_before_mount() {
    let (mut app, window, mut windows, bounds) = setup();
    let root = app
        .new_entity(KeyedChild {
            label: "frame",
            activations: 0,
        })
        .unwrap();
    let source_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "complete-placement-patch-frame",
            root.clone(),
        )
        .unwrap();
    let window_scope = app.window_scope_for_platform_window(window).unwrap();

    let super::WindowUiRuntime {
        authority,
        publications,
        placement_authoring_routes,
        ..
    } = &mut windows;
    let authority = authority
        .as_ref()
        .expect("the test runtime retains Window UI authority");
    let current = publications
        .get(&source_publication)
        .expect("the source publication remains current");
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let root_seed = current
        .placement_authoring_seeds
        .values()
        .find(|seed| {
            seed.context_placement == crate::interaction_snapshot::InteractionPlacement::WindowRoot
        })
        .expect("the current publication retains one Window-root placement seed")
        .clone();

    let mut target_frame = app.begin_window_publication_frame_scope();
    let target = app
        .begin_window_publication(authority, window_scope)
        .unwrap();
    let target_publication = target.id();
    app.bind_window_publication_frame_scope(authority, &target, &mut target_frame)
        .unwrap();
    let route = placement_authoring_routes
        .get_mut(&root_seed.binding.placement)
        .expect("the Window-root placement retains one counted authoring route");
    let attempt = app
        .begin_view_render(&target, root_seed.binding.placement)
        .unwrap();
    let patch = prepare_window_placement_authoring_patch(
        route, attempt, &mut app, window, bounds, &target, &snapshot,
    )
    .unwrap();

    let mut foreign_frame = app.begin_window_publication_frame_scope();
    let foreign = app
        .begin_window_publication(authority, window_scope)
        .unwrap();
    app.bind_window_publication_frame_scope(authority, &foreign, &mut foreign_frame)
        .unwrap();
    let error =
        match current.compose_complete_placement_patch(&app, &mut foreign_frame, patch, None) {
            Ok(_) => panic!("a foreign publication frame cannot own candidate cleanup"),
            Err(error) => error,
        };

    assert!(matches!(
        error,
        AuthoringError::WindowPublication(
            WindowPublicationError::PublicationFrameCodeScopeMismatch { publication }
        ) if publication == target_publication
    ));
    assert_eq!(
        app.window_publication_head(window_scope).unwrap(),
        Some(source_publication)
    );
    assert_eq!(
        route.anchor_publication(),
        source_publication,
        "frame mismatch leaves the current route reusable"
    );
    let target_guard = target
        .sibling_cleanup_guard_from_publication_frame(&mut target_frame)
        .expect("the exact target frame remains usable after mismatch");
    let foreign_guard = foreign
        .sibling_cleanup_guard_from_publication_frame(&mut foreign_frame)
        .expect("the foreign frame was not consumed by mismatch");
    drop(target_guard);
    drop(foreign_guard);
    drop(target);
    drop(foreign);
    target_frame.finish().unwrap();
    foreign_frame.finish().unwrap();

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn virtual_window_seed_requires_exact_view_placement_element_membership() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([10, 20, 30, 40, 50]),
            row_renders,
        ))
        .unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: true,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-window-placement-membership",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let (element, placement, foreign_placement) = {
        let product = current_product(&windows, &app, window);
        let mut bindings = product
            .candidate
            .virtual_windows
            .values()
            .map(|product| product.binding)
            .collect::<Vec<_>>();
        bindings.sort_unstable_by_key(|binding| binding.element.0);
        let [binding, foreign] = bindings.as_slice() else {
            panic!("two View placements must publish two virtual Window products");
        };
        assert!(
            product
                .candidate
                .view_placement_elements
                .members(binding.placement)
                .is_some_and(|members| members.contains(&binding.element))
        );
        (binding.element, binding.placement, foreign.placement)
    };

    let product = windows.current_product_mut(&app, window).unwrap().unwrap();
    product
        .candidate
        .virtual_windows
        .get_mut(&element)
        .expect("the selected virtual Window remains current")
        .binding
        .placement = foreign_placement;
    product.candidate.tree.set_debug_enabled(true);
    let seeds = product.capture_virtual_window_render_seeds().unwrap();

    assert_ne!(placement, foreign_placement);
    assert!(
        !seeds.contains_key(&element),
        "a product cannot carry its seed through a placement that does not own the list element"
    );

    app.take_invalidated_view_placements();
    app.advance_frame();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let stats = current_product(&windows, &app, window)
        .candidate
        .tree
        .debug_stats();
    assert_eq!(stats.virtual_window_product_index_hits, 1);
    assert_eq!(stats.virtual_window_product_index_misses, 1);
    let _ = app.take_invalidated_view_placements();

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn one_list_entity_republishes_independent_windows_after_one_placement_moves() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..100),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: true,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "two-placement-independent-window",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();
    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "two-placement-independent-window",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();

    let (first_binding, second_binding) = {
        let product = current_product(&windows, &app, window);
        let first_placement = coordinate_for_key(product, "first").placement;
        let first = product
            .candidate
            .virtual_windows
            .values()
            .find(|virtual_window| virtual_window.binding.placement == first_placement)
            .expect("the keyed occurrence owns one virtual Window product")
            .binding;
        let second = product
            .candidate
            .virtual_windows
            .values()
            .find(|virtual_window| virtual_window.binding.placement != first_placement)
            .expect("the sibling occurrence owns one virtual Window product")
            .binding;
        (first, second)
    };

    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_virtual_list_state(second_binding.element, |state| {
            state.offset_y = Px(200.0);
        });
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].publication_id(), first_binding.publication);
    assert_eq!(invalidated[0].placement_id(), second_binding.placement);

    let (first_requested, second_requested) = {
        let product = current_product(&windows, &app, window);
        let requested = |binding: crate::virtual_list::VirtualListBinding| {
            let node = product
                .candidate
                .frame
                .instances
                .node_for_element(binding.element)
                .expect("the exact virtual-list element remains indexed");
            product
                .candidate
                .tree
                .virtual_list_prepaint_window(node)
                .and_then(|output| output.window_range)
                .expect("prepaint computes one placement-local requested Window")
        };
        (requested(first_binding), requested(second_binding))
    };
    assert_ne!(first_requested, second_requested);
    assert_eq!(first_requested.start_index, 0);
    assert!(second_requested.start_index > 0);

    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "two-placement-independent-window",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let first = product
        .candidate
        .virtual_windows
        .values()
        .find(|virtual_window| virtual_window.binding.placement == first_binding.placement)
        .expect("the keyed placement survives republication");
    let second = product
        .candidate
        .virtual_windows
        .values()
        .find(|virtual_window| virtual_window.binding.placement == second_binding.placement)
        .expect("the moved placement survives republication");

    assert_eq!(first.geometry.rendered_range, Some(first_requested));
    assert_eq!(second.geometry.rendered_range, Some(second_requested));
    assert_ne!(first.active.as_ref(), second.active.as_ref());
    assert!(first.has_exact_rendered_membership());
    assert!(second.has_exact_rendered_membership());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn pending_virtual_list_scroll_command_survives_ordinary_republication() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-scroll-command-republication",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();

    let target = 50;
    scroll.scroll_to_item(target, crate::scroll::ScrollStrategy::Start);
    let command_id = scroll.current_command_id();
    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-scroll-command-republication",
            root.clone(),
        )
        .unwrap();

    let binding = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement retains one virtual Window")
        .binding;
    let rendered = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .get(&binding.element)
        .and_then(|window| window.geometry.rendered_range)
        .expect("the pending command selects a replacement render Window");
    assert!(rendered.start_index <= target && target <= rendered.end_index);
    assert_eq!(
        scroll.deferred_scroll_to_item(),
        Some((target, crate::scroll::ScrollStrategy::Start))
    );

    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    assert!(scroll.deferred_scroll_to_item().is_none());
    let state = current_product(&windows, &app, window)
        ._element_state
        .virtual_list_state(binding.element)
        .expect("the replacement retains exact placement-local state");
    assert_eq!(state.offset_y, Px(1_000.0));
    assert_eq!(state.last_scroll_command_id, Some(command_id));

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn virtual_list_scroll_commands_remain_exact_across_environment_changes() {
    use crate::environment::TEXT_FONT_STACK;
    use crate::scroll::ScrollStrategy;
    use fret_runtime::TextFontStackKey;

    for item_command in [false, true] {
        let (mut app, window, mut windows, bounds) = setup();
        let scope = app.window_scope_for_platform_window(window).unwrap();
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(7))
            .unwrap();
        let mut list_view = PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from_iter(0..1_000),
            Rc::new(Cell::new(0)),
        );
        list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
        let scroll = list_view.scroll.clone();
        let list = app.new_entity(list_view).unwrap();
        let root = app
            .new_entity(TwoPlacementVirtualList {
                list,
                show_second: false,
            })
            .unwrap();
        let (_, binding, _) = publish_and_request_deep_virtual_window(
            &mut app,
            window,
            &mut windows,
            bounds,
            "virtual-command-environment-change",
            &root,
            &scroll,
            Px(4_000.0),
        );
        let consumed_command = scroll.current_command_id();
        let source_key = current_product(&windows, &app, window)
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .cache_key();
        let target = 50;
        if item_command {
            scroll.scroll_to_item(target, ScrollStrategy::Start);
        } else {
            scroll.set_offset(Point::new(Px(0.0), Px(1_000.0)));
        }
        let pending_command = scroll.current_command_id();
        app.update_resource(scope, TEXT_FONT_STACK, |key, _| key.0 = 8)
            .unwrap();
        app.advance_frame();
        windows
            .publish_window(
                &mut app,
                &mut FakeUiServices,
                window,
                bounds,
                "virtual-command-environment-change",
                root.clone(),
            )
            .unwrap();

        let product = current_product(&windows, &app, window);
        assert_ne!(
            product
                .candidate
                .frame
                .environment
                .as_ref()
                .unwrap()
                .cache_key(),
            source_key
        );
        let virtual_window = &product.candidate.virtual_windows[&binding.element];
        assert_eq!(virtual_window.binding.placement, binding.placement);
        let rendered = virtual_window.geometry.rendered_range.unwrap();
        assert_eq!(rendered.start_index, target);
        assert!(virtual_window.has_exact_rendered_membership());
        let state = product
            ._element_state
            .virtual_list_state(binding.element)
            .unwrap();
        assert_eq!(state.offset_y, Px(4_000.0));
        assert_eq!(state.last_scroll_command_id, Some(consumed_command));
        let mut receiver = state.clone();
        assert_eq!(
            receiver
                .pending_scroll_command(&scroll, app.frame_id())
                .map(|(id, _)| id),
            Some(pending_command),
            "the candidate must retain the source receiver watermark without consuming the command"
        );
        if item_command {
            assert_eq!(
                scroll.deferred_scroll_to_item(),
                Some((target, ScrollStrategy::Start))
            );
        }

        windows
            .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
            .unwrap();
        let state = current_product(&windows, &app, window)
            ._element_state
            .virtual_list_state(binding.element)
            .unwrap();
        assert_eq!(state.offset_y, Px(1_000.0));
        assert_eq!(state.last_scroll_command_id, Some(pending_command));
        assert!(scroll.deferred_scroll_to_item().is_none());

        app.update_resource(scope, TEXT_FONT_STACK, |key, _| key.0 = 9)
            .unwrap();
        app.advance_frame();
        windows
            .publish_window(
                &mut app,
                &mut FakeUiServices,
                window,
                bounds,
                "virtual-command-environment-change",
                root.clone(),
            )
            .unwrap();
        let product = current_product(&windows, &app, window);
        let state = product
            ._element_state
            .virtual_list_state(binding.element)
            .unwrap();
        assert_eq!(state.offset_y, Px(1_000.0));
        assert_eq!(state.last_scroll_command_id, Some(pending_command));
        let mut receiver = state.clone();
        assert!(
            receiver
                .pending_scroll_command(&scroll, app.frame_id())
                .is_none(),
            "a consumed command must not become pending again after another environment change"
        );
        assert_eq!(
            product.candidate.virtual_windows[&binding.element]
                .geometry
                .rendered_range
                .unwrap()
                .start_index,
            target
        );

        windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    }
}

#[test]
fn pending_virtual_list_command_survives_extent_spec_drift_for_the_same_placement() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-command-extent-spec-drift",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();
    let initial_placement = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the initial publication retains one virtual Window")
        .binding
        .placement;

    let target = 50;
    scroll.scroll_to_item(target, crate::scroll::ScrollStrategy::Start);
    let command_id = scroll.current_command_id();
    list.update(&mut app, |list, _cx| {
        list.options = VirtualListOptions::fixed(Px(24.0), 0);
    })
    .unwrap();
    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-command-extent-spec-drift",
            root.clone(),
        )
        .unwrap();

    let binding = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement retains the existing virtual Window placement")
        .binding;
    assert_eq!(binding.placement, initial_placement);
    app.take_invalidated_view_placements();

    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    assert!(scroll.deferred_scroll_to_item().is_none());
    let state = current_product(&windows, &app, window)
        ._element_state
        .virtual_list_state(binding.element)
        .expect("the replacement retains exact placement-local state");
    assert_eq!(state.offset_y, Px(1_200.0));
    assert_eq!(state.last_scroll_command_id, Some(command_id));
    assert!(
        app.take_invalidated_view_placements()
            .into_iter()
            .any(|invalidation| invalidation.placement_id() == initial_placement),
        "the extent-drift layout must queue the same exact placement for its target Window"
    );

    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-command-extent-spec-drift",
            root.clone(),
        )
        .unwrap();
    let replacement = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the settled replacement retains one virtual Window");
    let rendered = replacement
        .geometry
        .rendered_range
        .expect("the settled replacement renders the commanded target Window");
    assert_eq!(replacement.binding.placement, initial_placement);
    assert!(rendered.start_index <= target && target <= rendered.end_index);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn initial_virtual_list_placement_does_not_consume_a_prepublication_command() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    scroll.scroll_to_item(50, crate::scroll::ScrollStrategy::Start);
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "prepublication-scroll-command",
            root.clone(),
        )
        .unwrap();

    let binding = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the initial placement publishes one bounded Window")
        .binding;
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let state = current_product(&windows, &app, window)
        ._element_state
        .virtual_list_state(binding.element)
        .expect("the initial placement retains exact local state");
    assert_eq!(state.offset_y, Px(0.0));

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn replacement_scroll_handle_registers_a_fresh_command_namespace() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "replacement-scroll-handle",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let placement = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the initial publication retains one virtual Window")
        .binding
        .placement;

    let replacement = VirtualListScrollHandle::new();
    replacement.scroll_to_item(50, crate::scroll::ScrollStrategy::Start);
    list.update(&mut app, |list, _cx| {
        list.scroll = replacement.clone();
    })
    .unwrap();
    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "replacement-scroll-handle",
            root.clone(),
        )
        .unwrap();

    let binding = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement retains the existing virtual Window placement")
        .binding;
    assert_eq!(binding.placement, placement);
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let state = current_product(&windows, &app, window)
        ._element_state
        .virtual_list_state(binding.element)
        .expect("the replacement handle registers exact receiver state");
    assert_eq!(state.offset_y, Px(0.0));
    assert_eq!(state.last_scroll_command_id, None);

    replacement.scroll_to_item(40, crate::scroll::ScrollStrategy::Start);
    let command_id = replacement.current_command_id();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let state = current_product(&windows, &app, window)
        ._element_state
        .virtual_list_state(binding.element)
        .expect("the replacement handle keeps its committed receiver state");
    assert_eq!(state.offset_y, Px(800.0));
    assert_eq!(state.last_scroll_command_id, Some(command_id));

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn pending_virtual_list_command_targets_only_the_preexisting_placement() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-command-existing-placement",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();

    let target = 50;
    scroll.scroll_to_item(target, crate::scroll::ScrollStrategy::Start);
    root.update(&mut app, |root, _cx| root.show_second = true)
        .unwrap();
    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "pending-command-existing-placement",
            root.clone(),
        )
        .unwrap();

    let product = current_product(&windows, &app, window);
    let first_placement = coordinate_for_key(product, "first").placement;
    let first = product
        .candidate
        .virtual_windows
        .values()
        .find(|window| window.binding.placement == first_placement)
        .expect("the preexisting placement survives republication");
    let second = product
        .candidate
        .virtual_windows
        .values()
        .find(|window| window.binding.placement != first_placement)
        .expect("the new placement joins the replacement publication");
    let first_range = first
        .geometry
        .rendered_range
        .expect("the preexisting placement consumes the pending command");
    let second_range = second
        .geometry
        .rendered_range
        .expect("the new placement starts with one bounded Window");

    assert!(first_range.start_index <= target && target <= first_range.end_index);
    assert_eq!(second_range.start_index, 0);

    let first_element = first.binding.element;
    let second_element = second.binding.element;
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let product = current_product(&windows, &app, window);
    let first_state = product
        ._element_state
        .virtual_list_state(first_element)
        .expect("the preexisting placement retains exact local state");
    let second_state = product
        ._element_state
        .virtual_list_state(second_element)
        .expect("the new placement retains exact local state");
    assert_eq!(first_state.offset_y, Px(1_000.0));
    assert_eq!(second_state.offset_y, Px(0.0));

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn consumed_virtual_list_scroll_command_is_not_replayed_into_a_later_placement() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "consumed-scroll-command-new-placement",
            root.clone(),
        )
        .unwrap();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();

    let target = 50;
    scroll.scroll_to_item(target, crate::scroll::ScrollStrategy::Start);
    app.advance_frame();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    assert!(scroll.deferred_scroll_to_item().is_none());
    app.take_invalidated_view_placements();

    root.update(&mut app, |root, _cx| root.show_second = true)
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "consumed-scroll-command-new-placement",
            root.clone(),
        )
        .unwrap();

    let product = current_product(&windows, &app, window);
    let first_placement = coordinate_for_key(product, "first").placement;
    let first = product
        .candidate
        .virtual_windows
        .values()
        .find(|window| window.binding.placement == first_placement)
        .expect("the existing placement survives");
    let second = product
        .candidate
        .virtual_windows
        .values()
        .find(|window| window.binding.placement != first_placement)
        .expect("the later placement is published");
    let first_range = first
        .geometry
        .rendered_range
        .expect("the existing placement preserves its requested Window");
    let second_range = second
        .geometry
        .rendered_range
        .expect("the new placement starts with one bounded Window");

    assert!(first_range.start_index <= target && target <= first_range.end_index);
    assert_eq!(second_range.start_index, 0);
    assert_ne!(first.active.as_ref(), second.active.as_ref());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn removing_one_list_placement_clears_only_its_virtual_window_product() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([10, 20, 30]),
            row_renders,
        ))
        .unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: true,
        })
        .unwrap();

    let first_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "remove-one-virtual-list-placement",
            root.clone(),
        )
        .unwrap();
    let first_product = current_product(&windows, &app, window);
    let survivor = coordinate_for_key(first_product, "first");
    let retired = first_product
        .candidate
        .virtual_windows
        .values()
        .find_map(|window| {
            (window.binding.placement != survivor.placement).then_some(window.binding.placement)
        })
        .expect("the second placement has an independent virtual Window product");

    root.update(&mut app, |root, _cx| root.show_second = false)
        .unwrap();
    let replacement = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "remove-one-virtual-list-placement",
            root.clone(),
        )
        .unwrap();
    let current = current_product(&windows, &app, window);

    assert_ne!(replacement, first_publication);
    assert!(!windows.publications.contains_key(&first_publication));
    assert_eq!(current.candidate.virtual_windows.len(), 1);
    assert_eq!(
        current
            .candidate
            .virtual_windows
            .values()
            .next()
            .map(|window| window.binding.placement),
        Some(survivor.placement)
    );
    assert!(matches!(
        app.view_placement_rank(retired),
        Err(WindowPublicationError::StalePlacement { .. })
    ));

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn virtual_list_prepaint_shift_invalidates_the_exact_list_placement() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "exact-virtual-list-prepaint-invalidation",
            root.clone(),
        )
        .unwrap();
    assert!(app.take_invalidated_view_placements().is_empty());

    let (binding, root_placement) = {
        let product = current_product(&windows, &app, window);
        let binding = product
            .candidate
            .virtual_windows
            .values()
            .next()
            .expect("the publication retains one virtual Window product")
            .binding;
        let root_placement = coordinate_for_entity(product, &root)
            .expect("the shell root has its own placement")
            .placement;
        (binding, root_placement)
    };
    assert_ne!(binding.placement, root_placement);

    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].publication_id(), publication);
    assert_eq!(invalidated[0].placement_id(), binding.placement);
    assert_ne!(invalidated[0].placement_id(), root_placement);

    let product = current_product(&windows, &app, window);
    let node = product
        .candidate
        .frame
        .instances
        .node_for_element(binding.element)
        .expect("the exact list binding resolves through the current frame index");
    assert_eq!(
        product
            .candidate
            .tree
            .virtual_list_prepaint_window(node)
            .and_then(|output| output.binding),
        Some(binding)
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn published_virtual_list_prepaint_uses_product_geometry_over_stale_kernel_range() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view =
        PlacementVirtualList::new(Arc::<[crate::ItemKey]>::from_iter(0..100), row_renders);
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "product-owned-virtual-list-prepaint",
            root.clone(),
        )
        .unwrap();
    let (binding, geometry) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .values()
            .next()
            .expect("the publication owns one virtual Window product");
        (virtual_window.binding, virtual_window.geometry)
    };
    let stale_kernel_range = crate::virtual_list::VirtualRange {
        start_index: 90,
        end_index: 90,
        overscan: 0,
        count: 100,
    };
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_virtual_list_state(binding.element, |state| {
            state.render_window_range = Some(stale_kernel_range);
        });

    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let product = current_product(&windows, &app, window);
    let node = product
        .candidate
        .frame
        .instances
        .node_for_element(binding.element)
        .expect("the exact list element remains indexed");
    let output = product
        .candidate
        .tree
        .virtual_list_prepaint_window(node)
        .expect("published prepaint records one exact virtual window");
    let virtual_window = product
        .candidate
        .virtual_windows
        .get(&binding.element)
        .expect("the product remains current");

    assert_eq!(output.binding, Some(binding));
    assert_eq!(output.rendered_range, geometry.rendered_range);
    assert_ne!(output.rendered_range, Some(stale_kernel_range));
    assert_eq!(
        output.membership_covers_requested_range,
        virtual_window.membership_covers(output.window_range)
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn warmed_ten_thousand_item_prepaint_uses_bounded_product_membership_without_scans() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from_iter(0..10_000),
            Rc::clone(&row_renders),
        ))
        .unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "ten-thousand-product-membership",
            root.clone(),
        )
        .unwrap();
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        .candidate
        .tree
        .set_debug_enabled(true);

    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    app.take_invalidated_view_placements();
    app.advance_frame();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();

    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the 10k list retains one bounded product");
    let stats = product.candidate.tree.debug_stats();

    assert_eq!(virtual_window.item_count, 10_000);
    assert_eq!(virtual_window.active.len(), 3);
    assert_eq!(row_renders.get(), 3);
    assert_eq!(stats.virtual_window_product_index_hits, 1);
    assert_eq!(stats.virtual_window_product_index_misses, 0);
    assert!(
        stats.virtual_window_membership_index_lookups <= 64,
        "membership probes must scale with the viewport window, not 10k keys: {stats:?}"
    );
    assert_eq!(stats.retained_subtree_membership_scan_roots, 0);
    assert_eq!(stats.retained_subtree_membership_scan_nodes, 0);
    assert_eq!(stats.parent_pointer_repair_passes, 0);
    assert_eq!(stats.retained_virtual_list_reconciles, 0);
    assert!(
        app.legacy_element_state_kind_id_if_registered::<
            crate::windowed_surface_host::RetainedVirtualListHostCallbacks,
        >()
        .is_none(),
        "the placement-owned path must not register the retained callback type"
    );
    assert!(
        !product
            ._element_state
            .has_retained_virtual_list_host_state(virtual_window.binding.element),
        "the placement-owned path must not create a mini-reconcile host"
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn next_normal_render_consumes_the_exact_prepaint_requested_window() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    let (current, binding, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "prepaint-window-render-seed",
        &root,
        &scroll,
        Px(100_000.0),
    );
    assert_eq!(row_renders.get(), 1);
    assert!(requested.start_index > 1_000);
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].publication_id(), current);
    assert_eq!(invalidated[0].placement_id(), binding.placement);

    let rows_before_republication = row_renders.get();
    let replacement = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "prepaint-window-render-seed",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement owns one virtual Window product");
    let expected_indices = crate::virtual_list::default_range_extractor(requested);
    let active_indices = virtual_window
        .active
        .iter()
        .map(|membership| membership.index)
        .collect::<Vec<_>>();

    assert_ne!(replacement, current);
    assert_eq!(virtual_window.geometry.rendered_range, Some(requested));
    assert_eq!(active_indices, expected_indices);
    assert_eq!(
        row_renders.get(),
        rows_before_republication.saturating_add(active_indices.len())
    );
    assert!(virtual_window.has_exact_rendered_membership());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn committed_virtual_window_moves_retired_leaf_rows_into_bounded_detached_custody() {
    let (mut app, window, mut windows, bounds) = setup();
    let detached_drops_before = crate::virtual_list::detached_virtual_row_drop_count_for_test();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    )
    .with_spacer_rows();
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0).keep_alive(1);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, binding, first_requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-detached-custody",
        &root,
        &scroll,
        Px(10_000.0),
    );
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-custody",
            root.clone(),
        )
        .unwrap();
    let first_detached = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .get(&binding.element)
        .expect("the first shifted publication retains its exact virtual Window")
        .detached_membership_for_test();
    let first_detached_count = first_detached.len();
    assert_eq!(
        current_product(&windows, &app, window)
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the first shifted publication retains its exact virtual Window")
            .geometry
            .rendered_range,
        Some(first_requested)
    );
    assert!(
        !first_detached.is_empty(),
        "the initial active row must become real detached custody after the first shift"
    );

    app.take_invalidated_view_placements();
    scroll.set_offset(Point::new(Px(0.0), Px(20_000.0)));
    app.advance_frame();
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let (second_requested, active_before_second_commit) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the current publication retains the exact virtual Window");
        let node = product
            .candidate
            .frame
            .instances
            .node_for_element(binding.element)
            .expect("the current list element remains indexed");
        let output = product
            .candidate
            .tree
            .virtual_list_prepaint_window(node)
            .expect("the second deep viewport publishes one requested Window");
        (
            output
                .window_range
                .expect("the second viewport produces one non-empty Window"),
            virtual_window.active.clone(),
        )
    };
    assert_ne!(second_requested, first_requested);
    assert!(
        root.read(&app, |_| ()).is_ok(),
        "the root Entity must remain live before the second shifted publication"
    );
    assert!(
        list.read(&app, |_| ()).is_ok(),
        "the virtual-list Entity must remain live before the second shifted publication"
    );

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-custody",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .get(&binding.element)
        .expect("the replacement retains the exact virtual Window");
    let active_keys = virtual_window
        .active
        .iter()
        .map(|membership| membership.key)
        .collect::<Vec<_>>();
    let mut expected = first_detached;
    expected.extend(
        active_before_second_commit
            .iter()
            .filter(|membership| !active_keys.contains(&membership.key))
            .map(|membership| (membership.key, membership.index, membership.element)),
    );
    let keep_from = expected
        .len()
        .saturating_sub(virtual_window.keep_alive_budget);
    let expected = expected.split_off(keep_from);

    assert_eq!(virtual_window.detached_membership_for_test(), expected);
    assert!(
        virtual_window.detached_membership_for_test().len() <= virtual_window.keep_alive_budget
    );
    assert_eq!(
        virtual_window.detached_node_count_for_test(),
        virtual_window.detached_membership_for_test().len(),
        "this Spacer fixture retains one real sealed leaf node per row"
    );
    assert!(virtual_window.detached_rows_are_code_free_for_test());

    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        detached_drops_before.saturating_add(first_detached_count),
        "budget eviction must destroy each previously detached row exactly once"
    );
    let current_detached_count = virtual_window.detached_node_count_for_test();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-custody",
            TextProps::new("virtual list removed"),
        )
        .unwrap();
    assert!(
        current_product(&windows, &app, window)
            .candidate
            .virtual_windows
            .is_empty(),
        "removing the list host must remove its detached membership owner"
    );
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        detached_drops_before
            .saturating_add(first_detached_count)
            .saturating_add(current_detached_count),
        "host removal must destroy every remaining detached row exactly once"
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        detached_drops_before
            .saturating_add(first_detached_count)
            .saturating_add(current_detached_count),
        "shutdown cannot destroy already retired detached rows again"
    );
}

#[test]
fn resource_bearing_virtual_rows_do_not_enter_service_free_detached_custody() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0).keep_alive(1);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    let (_, binding, _) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-resource-bearing-active-only",
        &root,
        &scroll,
        Px(10_000.0),
    );
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-resource-bearing-active-only",
            root.clone(),
        )
        .unwrap();

    let virtual_window = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .get(&binding.element)
        .expect("the replacement retains the exact virtual Window");
    assert!(virtual_window.detached_membership_for_test().is_empty());
    assert_eq!(virtual_window.detached_node_count_for_test(), 0);
    assert!(row_renders.get() > 0);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

struct DetachedSpacerRowFixture {
    list: Entity<PlacementVirtualList>,
    root: Entity<TwoPlacementVirtualList>,
    scroll: VirtualListScrollHandle,
    binding: crate::virtual_list::VirtualListBinding,
    membership: crate::virtual_list::VirtualRowMembership,
    marker: Size,
    current: WindowPublicationId,
    row_renders: Rc<Cell<usize>>,
    detached_drops_before: usize,
}

struct DetachedStackRowFixture {
    list: Entity<PlacementVirtualList>,
    root: Entity<TwoPlacementVirtualList>,
    scroll: VirtualListScrollHandle,
    binding: crate::virtual_list::VirtualListBinding,
    membership: crate::virtual_list::VirtualRowMembership,
    root_marker: Size,
    first_child: GlobalElementId,
    first_child_marker: Size,
    second_child: GlobalElementId,
    second_child_marker: Size,
    current: WindowPublicationId,
    row_renders: Rc<Cell<usize>>,
    detached_drops_before: usize,
}

fn publish_detached_spacer_row_fixture(
    app: &mut Application,
    window: AppWindowId,
    windows: &mut WindowUiRuntime,
    bounds: Rect,
    root_name: &str,
) -> DetachedSpacerRowFixture {
    let detached_drops_before = crate::virtual_list::detached_virtual_row_drop_count_for_test();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    )
    .with_spacer_rows();
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0).keep_alive(1);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, binding, _) = publish_and_request_deep_virtual_window(
        app,
        window,
        windows,
        bounds,
        root_name,
        &root,
        &scroll,
        Px(10_000.0),
    );
    let (membership, node) = {
        let product = current_product(windows, app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the initial publication owns one exact virtual Window");
        let membership = *virtual_window
            .active
            .first()
            .expect("the initial one-row Window owns one active membership");
        let node = product
            .candidate
            .frame
            .instances
            .node_for_element(membership.element)
            .expect("the initial active row remains indexed");
        (membership, node)
    };
    let marker = Size::new(Px(321.0), Px(654.0));
    windows
        .current_product_mut(app, window)
        .unwrap()
        .unwrap()
        .candidate
        .tree
        .set_virtual_row_measured_size_for_test(node, marker);

    let current = windows
        .publish_window(
            app,
            &mut FakeUiServices,
            window,
            bounds,
            root_name,
            root.clone(),
        )
        .unwrap();
    let virtual_window = current_product(windows, app, window)
        .candidate
        .virtual_windows
        .get(&binding.element)
        .expect("the shifted publication owns the exact virtual Window");
    assert_eq!(
        virtual_window.detached_measured_size_for_test(membership),
        Some(marker),
        "the first commit must move the exact measured state into detached custody"
    );
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        detached_drops_before,
        "moving a row into detached custody cannot release its sealed state"
    );

    DetachedSpacerRowFixture {
        list,
        root,
        scroll,
        binding,
        membership,
        marker,
        current,
        row_renders,
        detached_drops_before,
    }
}

fn publish_detached_stack_row_fixture(
    app: &mut Application,
    window: AppWindowId,
    windows: &mut WindowUiRuntime,
    bounds: Rect,
    root_name: &str,
) -> DetachedStackRowFixture {
    let detached_drops_before = crate::virtual_list::detached_virtual_row_drop_count_for_test();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    )
    .with_stack_spacer_rows();
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0).keep_alive(1);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, binding, _) = publish_and_request_deep_virtual_window(
        app,
        window,
        windows,
        bounds,
        root_name,
        &root,
        &scroll,
        Px(10_000.0),
    );
    let (membership, node, first_child, second_child) = {
        let product = current_product(windows, app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the initial publication owns one exact virtual Window");
        let membership = *virtual_window
            .active
            .first()
            .expect("the initial one-row Window owns one active membership");
        let node = product
            .candidate
            .frame
            .instances
            .node_for_element(membership.element)
            .expect("the initial active row remains indexed");
        let children = product
            .candidate
            .frame
            .children
            .get(node)
            .expect("the Stack row retains its exact child edge order");
        let [first_child, second_child] = children.as_ref() else {
            panic!("the sealed Stack row must own exactly two Spacer children");
        };
        let first_child = product
            .candidate
            .frame
            .instances
            .get(*first_child)
            .expect("the first Spacer child retains a frame record")
            .element;
        let second_child = product
            .candidate
            .frame
            .instances
            .get(*second_child)
            .expect("the second Spacer child retains a frame record")
            .element;
        (membership, node, first_child, second_child)
    };
    let root_marker = Size::new(Px(321.0), Px(654.0));
    let first_child_marker = Size::new(Px(111.0), Px(222.0));
    let second_child_marker = Size::new(Px(333.0), Px(444.0));
    let (first_child_node, second_child_node) = {
        let product = windows.current_product(app, window).unwrap().unwrap();
        (
            product
                .candidate
                .frame
                .instances
                .node_for_element(first_child)
                .expect("the first child remains indexed"),
            product
                .candidate
                .frame
                .instances
                .node_for_element(second_child)
                .expect("the second child remains indexed"),
        )
    };
    {
        let tree = &mut windows
            .current_product_mut(app, window)
            .unwrap()
            .unwrap()
            .candidate
            .tree;
        tree.set_virtual_row_measured_size_for_test(node, root_marker);
        tree.set_virtual_row_measured_size_for_test(first_child_node, first_child_marker);
        tree.set_virtual_row_measured_size_for_test(second_child_node, second_child_marker);
    }

    let current = windows
        .publish_window(
            app,
            &mut FakeUiServices,
            window,
            bounds,
            root_name,
            root.clone(),
        )
        .unwrap();
    let virtual_window = current_product(windows, app, window)
        .candidate
        .virtual_windows
        .get(&binding.element)
        .expect("the shifted publication owns the exact virtual Window");
    assert_eq!(virtual_window.detached_node_count_for_test(), 3);
    assert_eq!(
        virtual_window.detached_measured_size_for_test(membership),
        Some(root_marker)
    );
    assert_eq!(
        virtual_window.detached_measured_size_for_element_for_test(membership, first_child),
        Some(first_child_marker)
    );
    assert_eq!(
        virtual_window.detached_measured_size_for_element_for_test(membership, second_child),
        Some(second_child_marker)
    );

    DetachedStackRowFixture {
        list,
        root,
        scroll,
        binding,
        membership,
        root_marker,
        first_child,
        first_child_marker,
        second_child,
        second_child_marker,
        current,
        row_renders,
        detached_drops_before,
    }
}

fn request_virtual_window_start(
    app: &mut Application,
    window: AppWindowId,
    windows: &mut WindowUiRuntime,
    bounds: Rect,
    binding: crate::virtual_list::VirtualListBinding,
    scroll: &VirtualListScrollHandle,
) {
    app.take_invalidated_view_placements();
    scroll.set_offset(Point::new(Px(0.0), Px(0.0)));
    app.advance_frame();
    windows
        .layout_window(app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let product = current_product(windows, app, window);
    let node = product
        .candidate
        .frame
        .instances
        .node_for_element(binding.element)
        .expect("the current list element remains indexed");
    let requested = product
        .candidate
        .tree
        .virtual_list_prepaint_window(node)
        .expect("prepaint publishes the requested start Window")
        .window_range
        .expect("the start viewport produces one non-empty Window");
    assert_eq!(requested.start_index, 0);
}

#[test]
fn exact_detached_virtual_row_reattaches_sealed_warm_state() {
    let (mut app, window, mut windows, bounds) = setup();
    let fixture = publish_detached_spacer_row_fixture(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-detached-reattach",
    );
    request_virtual_window_start(
        &mut app,
        window,
        &mut windows,
        bounds,
        fixture.binding,
        &fixture.scroll,
    );
    let renders_before = fixture.row_renders.get();

    let replacement = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-reattach",
            fixture.root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .get(&fixture.binding.element)
        .expect("the replacement owns the exact virtual Window");
    let target = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.membership.element)
        .expect("the reattached row remains indexed in the current frame");

    assert_ne!(replacement, fixture.current);
    assert!(virtual_window.active_contains_exact(fixture.membership));
    assert_eq!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(target),
        Some(fixture.marker)
    );
    assert_eq!(
        virtual_window.detached_measured_size_for_test(fixture.membership),
        None,
        "an active reattached row cannot remain duplicated in detached custody"
    );
    assert!(
        fixture.row_renders.get() > renders_before,
        "normal View rendering must still validate the current row before state reuse"
    );
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture.detached_drops_before,
        "reattachment transfers rather than releases the detached state"
    );

    let detached_after_reattach = virtual_window.detached_node_count_for_test();
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture
            .detached_drops_before
            .saturating_add(detached_after_reattach),
        "shutdown releases only rows that remain detached"
    );
}

#[test]
fn same_value_environment_slot_replacement_releases_archived_virtual_row_state() {
    use crate::environment::{TEXT_FONT_STACK, THEME};
    use crate::theme::Theme;
    use fret_runtime::TextFontStackKey;

    for replace_theme in [true, false] {
        let (mut app, window, mut windows, bounds) = setup();
        let scope = app.window_scope_for_platform_window(window).unwrap();
        let theme = Theme::framework_default();
        app.provide_resource(scope, THEME, theme.clone()).unwrap();
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(7))
            .unwrap();
        let fixture = publish_detached_spacer_row_fixture(
            &mut app,
            window,
            &mut windows,
            bounds,
            "virtual-detached-environment-slot-replacement",
        );
        let source_environment = current_product(&windows, &app, window)
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .clone();
        let (viewport, offset) = current_product(&windows, &app, window)
            ._element_state
            .virtual_list_state(fixture.binding.element)
            .unwrap()
            .axis_viewport_and_offset(fret_core::Axis::Vertical);

        if replace_theme {
            app.remove_resource(scope, THEME).unwrap();
            app.provide_resource(scope, THEME, theme).unwrap();
        } else {
            app.remove_resource(scope, TEXT_FONT_STACK).unwrap();
            app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(7))
                .unwrap();
        }
        windows
            .publish_window(
                &mut app,
                &mut FakeUiServices,
                window,
                bounds,
                "virtual-detached-environment-slot-replacement",
                fixture.root.clone(),
            )
            .unwrap();
        let product = current_product(&windows, &app, window);
        let environment = product.candidate.frame.environment.as_ref().unwrap();
        let dependency_index = usize::from(!replace_theme);
        let old_dependency = source_environment.dependencies()[dependency_index];
        let new_dependency = environment.dependencies()[dependency_index];
        assert_ne!(
            old_dependency.resolved_slot(),
            new_dependency.resolved_slot()
        );
        assert_eq!(old_dependency.revision(), new_dependency.revision());
        assert_ne!(source_environment.cache_key(), environment.cache_key());
        assert_eq!(
            source_environment.theme().revision(),
            environment.theme().revision()
        );
        assert_eq!(
            source_environment.font_stack_key(),
            environment.font_stack_key()
        );
        let virtual_window = &product.candidate.virtual_windows[&fixture.binding.element];
        assert_eq!(virtual_window.binding.placement, fixture.binding.placement);
        assert!(!virtual_window.active_contains_exact(fixture.membership));
        assert!(virtual_window.detached_membership_for_test().is_empty());
        assert_eq!(virtual_window.detached_node_count_for_test(), 0);
        assert_eq!(
            virtual_window.detached_measured_size_for_test(fixture.membership),
            None
        );
        assert_eq!(
            product
                ._element_state
                .virtual_list_state(fixture.binding.element)
                .unwrap()
                .axis_viewport_and_offset(fret_core::Axis::Vertical),
            (viewport, offset)
        );
        assert_eq!(
            crate::virtual_list::detached_virtual_row_drop_count_for_test(),
            fixture.detached_drops_before.saturating_add(1),
            "replacing either environment slot must release the exact archived Spacer row"
        );

        request_virtual_window_start(
            &mut app,
            window,
            &mut windows,
            bounds,
            fixture.binding,
            &fixture.scroll,
        );
        let renders_before = fixture.row_renders.get();
        windows
            .publish_window(
                &mut app,
                &mut FakeUiServices,
                window,
                bounds,
                "virtual-detached-environment-slot-replacement",
                fixture.root.clone(),
            )
            .unwrap();
        let product = current_product(&windows, &app, window);
        let virtual_window = &product.candidate.virtual_windows[&fixture.binding.element];
        assert!(virtual_window.active_contains_exact(fixture.membership));
        let target = product
            .candidate
            .frame
            .instances
            .node_for_element(fixture.membership.element)
            .unwrap();
        assert_ne!(
            product
                .candidate
                .tree
                .virtual_row_measured_size_for_test(target),
            Some(fixture.marker),
            "returning to the viewport must rebuild the row without its retired measured marker"
        );
        assert_eq!(
            virtual_window.detached_measured_size_for_test(fixture.membership),
            None
        );
        assert_eq!(
            crate::virtual_list::detached_virtual_row_drop_count_for_test(),
            fixture.detached_drops_before.saturating_add(1)
        );
        assert!(virtual_window.has_exact_rendered_membership());
        assert_eq!(
            fixture.row_renders.get(),
            renders_before + virtual_window.active.len()
        );

        windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    }
}

#[test]
fn exact_detached_virtual_row_subtree_reattaches_every_sealed_node() {
    let (mut app, window, mut windows, bounds) = setup();
    let fixture = publish_detached_stack_row_fixture(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-detached-subtree-reattach",
    );
    request_virtual_window_start(
        &mut app,
        window,
        &mut windows,
        bounds,
        fixture.binding,
        &fixture.scroll,
    );
    let renders_before = fixture.row_renders.get();

    let replacement = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-subtree-reattach",
            fixture.root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .get(&fixture.binding.element)
        .expect("the replacement owns the exact virtual Window");
    let root = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.membership.element)
        .expect("the reattached Stack row remains indexed");
    let first_child = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.first_child)
        .expect("the reattached first Spacer remains indexed");
    let second_child = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.second_child)
        .expect("the reattached second Spacer remains indexed");

    assert_ne!(replacement, fixture.current);
    assert!(virtual_window.active_contains_exact(fixture.membership));
    assert_eq!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(root),
        Some(fixture.root_marker)
    );
    assert_eq!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(first_child),
        Some(fixture.first_child_marker)
    );
    assert_eq!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(second_child),
        Some(fixture.second_child_marker)
    );
    assert_eq!(
        virtual_window.detached_measured_size_for_test(fixture.membership),
        None,
        "an active multi-node row cannot remain duplicated in detached custody"
    );
    assert!(
        fixture.row_renders.get() > renders_before,
        "the current row builder remains the compatibility authority before subtree reuse"
    );
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture.detached_drops_before,
        "subtree reattachment transfers rather than releases the archived row"
    );

    let detached_rows_after_reattach = virtual_window.detached_membership_for_test().len();
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture
            .detached_drops_before
            .saturating_add(detached_rows_after_reattach)
    );
}

#[test]
fn changed_nested_props_reject_detached_virtual_row_subtree_reuse() {
    let (mut app, window, mut windows, bounds) = setup();
    let fixture = publish_detached_stack_row_fixture(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-detached-subtree-prop-mismatch",
    );
    fixture
        .list
        .update(&mut app, |list, _cx| list.spacer_min = Px(9.0))
        .unwrap();
    request_virtual_window_start(
        &mut app,
        window,
        &mut windows,
        bounds,
        fixture.binding,
        &fixture.scroll,
    );

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-subtree-prop-mismatch",
            fixture.root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .get(&fixture.binding.element)
        .expect("the replacement owns the exact virtual Window");
    let root = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.membership.element)
        .expect("the rebuilt Stack row remains indexed");
    let first_child = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.first_child)
        .expect("the rebuilt first Spacer remains indexed");

    assert!(virtual_window.active_contains_exact(fixture.membership));
    assert_ne!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(root),
        Some(fixture.root_marker)
    );
    assert_ne!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(first_child),
        Some(fixture.first_child_marker),
        "one incompatible descendant must reject the entire subtree transfer"
    );
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture.detached_drops_before.saturating_add(1),
        "the incompatible archived subtree must release as one exact row"
    );

    let detached_rows_after_rebuild = virtual_window.detached_membership_for_test().len();
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture
            .detached_drops_before
            .saturating_add(1)
            .saturating_add(detached_rows_after_rebuild)
    );
}

#[test]
fn changed_spacer_props_reject_detached_virtual_row_reuse() {
    let (mut app, window, mut windows, bounds) = setup();
    let fixture = publish_detached_spacer_row_fixture(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-detached-prop-mismatch",
    );
    fixture
        .list
        .update(&mut app, |list, _cx| list.spacer_min = Px(1.0))
        .unwrap();
    request_virtual_window_start(
        &mut app,
        window,
        &mut windows,
        bounds,
        fixture.binding,
        &fixture.scroll,
    );

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-prop-mismatch",
            fixture.root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .get(&fixture.binding.element)
        .expect("the replacement owns the exact virtual Window");
    let target = product
        .candidate
        .frame
        .instances
        .node_for_element(fixture.membership.element)
        .expect("the rebuilt row remains indexed in the current frame");

    assert!(virtual_window.active_contains_exact(fixture.membership));
    assert_ne!(
        product
            .candidate
            .tree
            .virtual_row_measured_size_for_test(target),
        Some(fixture.marker),
        "changed row props must keep the new candidate state authoritative"
    );
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture.detached_drops_before.saturating_add(1),
        "an incompatible detached row must release exactly once"
    );

    let detached_after_rebuild = virtual_window.detached_node_count_for_test();
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture
            .detached_drops_before
            .saturating_add(1)
            .saturating_add(detached_after_rebuild)
    );
}

#[test]
fn panicking_reattach_candidate_preserves_current_detached_custody() {
    let (mut app, window, mut windows, bounds) = setup();
    let fixture = publish_detached_stack_row_fixture(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-detached-reattach-panic",
    );
    request_virtual_window_start(
        &mut app,
        window,
        &mut windows,
        bounds,
        fixture.binding,
        &fixture.scroll,
    );
    fixture
        .list
        .update(&mut app, |list, _cx| list.panic_on_row = true)
        .unwrap();
    let renders_before = fixture.row_renders.get();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = windows.publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-detached-reattach-panic",
            fixture.root.clone(),
        );
    }));

    assert!(panic.is_err());
    assert_eq!(fixture.row_renders.get(), renders_before.saturating_add(1));
    assert_eq!(
        windows
            .publications
            .get(&fixture.current)
            .map(|product| product.id),
        Some(fixture.current)
    );
    let virtual_window = windows
        .publications
        .get(&fixture.current)
        .expect("the failed reattachment candidate preserves the current publication")
        .candidate
        .virtual_windows
        .get(&fixture.binding.element)
        .expect("the failed candidate preserves the current virtual Window");
    assert_eq!(
        virtual_window.detached_measured_size_for_test(fixture.membership),
        Some(fixture.root_marker)
    );
    assert_eq!(
        virtual_window
            .detached_measured_size_for_element_for_test(fixture.membership, fixture.first_child,),
        Some(fixture.first_child_marker),
        "the failed candidate must preserve descendant custody in the current publication"
    );
    assert_eq!(virtual_window.detached_node_count_for_test(), 3);
    assert_eq!(
        crate::virtual_list::detached_virtual_row_drop_count_for_test(),
        fixture.detached_drops_before
    );
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    drop(windows);
}

#[test]
fn environment_change_discards_measured_virtual_list_extents_and_requested_range() {
    use crate::environment::TEXT_FONT_STACK;
    use fret_runtime::TextFontStackKey;

    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(7))
        .unwrap();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    )
    .with_spacer_rows();
    list_view.options = VirtualListOptions::new(Px(20.0), 0);
    list_view.spacer_min = Px(20.0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();
    let (_, binding, _) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-measured-environment-change",
        &root,
        &scroll,
        Px(10_000.0),
    );
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_virtual_list_state(binding.element, |state| {
            assert!(state.metrics.set_measured_height(0, Px(100_000.0)));
        });
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-measured-environment-change",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let source_range = product.candidate.virtual_windows[&binding.element]
        .geometry
        .rendered_range
        .unwrap();
    let state = product
        ._element_state
        .virtual_list_state(binding.element)
        .unwrap();
    assert_eq!(state.metrics.height_at(0), Px(100_000.0));
    assert!(state.metrics.is_measured(0));
    assert_eq!(source_range.start_index, 0);
    let source_extent_revision = state.metrics.extent_revision();
    let source_viewport = state.viewport_h;
    let source_offset = state.offset_y;
    assert_eq!(source_offset, Px(10_000.0));
    let consumed_command = state.last_scroll_command_id;
    assert_eq!(consumed_command, Some(scroll.current_command_id()));
    let rows_before = row_renders.get();

    app.update_resource(scope, TEXT_FONT_STACK, |key, _| key.0 = 8)
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-measured-environment-change",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = &product.candidate.virtual_windows[&binding.element];
    let state = product
        ._element_state
        .virtual_list_state(binding.element)
        .unwrap();
    assert_eq!(virtual_window.binding.placement, binding.placement);
    assert_eq!(state.viewport_h, source_viewport);
    assert_eq!(state.offset_y, source_offset);
    assert_eq!(state.last_scroll_command_id, consumed_command);
    assert_eq!(state.metrics.height_at(0), Px(20.0));
    assert!(!state.metrics.is_measured(0));
    assert!(!state.metrics.is_measured(500));
    assert_eq!(state.metrics.total_height(), Px(200_000.0));
    assert_ne!(state.metrics.extent_revision(), source_extent_revision);
    let rendered = virtual_window.geometry.rendered_range.unwrap();
    assert_eq!(
        Some(rendered),
        state
            .metrics
            .visible_range(source_offset, source_viewport, 0)
    );
    assert_eq!(rendered.start_index, 500);
    assert_ne!(rendered, source_range);
    assert!(state.window_range.is_none());
    assert!(virtual_window.has_exact_rendered_membership());
    assert!(virtual_window.active.len() <= 64);
    assert_eq!(row_renders.get(), rows_before + virtual_window.active.len());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn environment_change_recomputes_known_extents_even_when_extent_revisions_coincide() {
    use crate::environment::THEME;
    use crate::theme::{Theme, ThemeConfig};

    let (mut app, window, mut windows, bounds) = setup();
    let scope = app.window_scope_for_platform_window(window).unwrap();
    app.provide_resource(scope, THEME, Theme::framework_default())
        .unwrap();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    )
    .with_spacer_rows();
    list_view.options = VirtualListOptions::known(Px(20.0), 0, |_| Px(20.0));
    list_view.spacer_min = Px(20.0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();
    let (_, binding, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "virtual-known-environment-change",
        &root,
        &scroll,
        Px(10_000.0),
    );
    let source = current_product(&windows, &app, window);
    let source_state = source
        ._element_state
        .virtual_list_state(binding.element)
        .unwrap();
    assert_eq!(source_state.metrics.height_at(500), Px(20.0));
    assert_eq!(requested.start_index, 500);
    let source_extent_revision = source_state.metrics.extent_revision();
    let source_viewport = source_state.viewport_h;
    let source_offset = source_state.offset_y;
    let source_items_revision = source_state.items_revision;
    let source_environment = source
        .candidate
        .frame
        .environment
        .as_ref()
        .unwrap()
        .cache_key();
    list.update(&mut app, |list, _cx| {
        list.options.known_row_height_at = Some(Arc::new(|_| Px(40.0)));
        list.spacer_min = Px(40.0);
    })
    .unwrap();
    app.update_resource(scope, THEME, |theme, _| {
        theme.apply_config(&ThemeConfig {
            metrics: HashMap::from([("font.size".to_owned(), 24.0)]),
            ..ThemeConfig::default()
        });
    })
    .unwrap();
    let rows_before = row_renders.get();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "virtual-known-environment-change",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = &product.candidate.virtual_windows[&binding.element];
    let state = product
        ._element_state
        .virtual_list_state(binding.element)
        .unwrap();
    assert_ne!(
        product
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .cache_key(),
        source_environment
    );
    assert_eq!(virtual_window.binding.placement, binding.placement);
    assert_eq!(state.viewport_h, source_viewport);
    assert_eq!(state.offset_y, source_offset);
    assert_eq!(state.items_revision, source_items_revision);
    assert_eq!(state.metrics.estimate(), Px(20.0));
    assert_eq!(state.metrics.height_at(0), Px(40.0));
    assert_eq!(state.metrics.height_at(9_999), Px(40.0));
    assert_eq!(state.metrics.total_height(), Px(400_000.0));
    assert_eq!(state.metrics.extent_revision(), source_extent_revision);
    let rendered = virtual_window.geometry.rendered_range.unwrap();
    assert_eq!(
        Some(rendered),
        state
            .metrics
            .visible_range(source_offset, source_viewport, 0)
    );
    assert_eq!(rendered.start_index, 250);
    assert_ne!(rendered, requested);
    assert!(state.window_range.is_none());
    assert!(virtual_window.has_exact_rendered_membership());
    assert!(virtual_window.active.len() <= 64);
    assert_eq!(row_renders.get(), rows_before + virtual_window.active.len());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn measured_prepaint_seed_requires_the_exact_extent_revision() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::new(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, binding, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "measured-prepaint-extent-revision",
        &root,
        &scroll,
        Px(10_000.0),
    );
    assert!(requested.start_index > 100);
    let (virtual_window, output, extent, placement) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the current publication owns the measured virtual Window")
            .snapshot();
        let node = product
            .candidate
            .frame
            .instances
            .node_for_element(binding.element)
            .expect("the measured list element remains indexed");
        let output = *product
            .candidate
            .tree
            .virtual_list_prepaint_window(node)
            .expect("prepaint publishes the measured extent revision");
        let state = product
            ._element_state
            .virtual_list_state(binding.element)
            .expect("the measured list retains its exact extent authority");
        let extent = state.extent_snapshot();
        let placement = state
            .placement_seed(virtual_window.geometry.axis, virtual_window.keys.as_ref())
            .expect("the committed measured list retains its receiver registration");
        (virtual_window, output, extent, placement)
    };
    assert_eq!(output.binding, Some(binding));
    assert_eq!(
        output.render_extent_revision,
        virtual_window.geometry.extent_revision
    );
    assert_ne!(output.extent_revision, output.render_extent_revision);

    let options = list
        .read(&app, |list| list.options.clone())
        .expect("the measured list remains live");
    let requested_range = output.window_range.map(|range| {
        crate::virtual_list::SealedVirtualRange::new(
            range,
            output.items_revision,
            output.extent_revision,
        )
    });
    let seed = virtual_window.render_seed(requested_range, extent, placement);
    assert_eq!(
        seed.compatible_range(
            binding.element,
            binding.placement,
            1_000,
            &options,
            crate::element::VirtualListKeyCacheMode::AllKeys,
            output.extent_revision,
        ),
        output.window_range
    );

    let drifted_extent_revision = windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_virtual_list_state(binding.element, |state| {
            assert!(state.metrics.set_measured_height(0, Px(100_000.0)));
            state.metrics.extent_revision()
        });
    assert_ne!(drifted_extent_revision, output.extent_revision);
    assert!(
        seed.compatible_range(
            binding.element,
            binding.placement,
            1_000,
            &options,
            crate::element::VirtualListKeyCacheMode::AllKeys,
            drifted_extent_revision,
        )
        .is_none()
    );

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "measured-prepaint-extent-revision",
            root.clone(),
        )
        .unwrap();
    let replacement = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement owns one measured virtual Window product");
    assert_eq!(
        replacement.geometry.extent_revision,
        drifted_extent_revision
    );
    assert_eq!(
        current_product(&windows, &app, window)
            ._element_state
            .virtual_list_state(binding.element)
            .expect("the replacement adopts the exact measured extent authority")
            .metrics
            .height_at(0),
        Px(100_000.0)
    );
    assert_ne!(replacement.geometry.rendered_range, Some(requested));
    assert_eq!(
        replacement
            .geometry
            .rendered_range
            .map(|range| range.start_index),
        Some(0)
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn changed_items_revision_remaps_a_prepaint_render_seed_by_stable_key() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, _, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "stale-prepaint-window-render-seed",
        &root,
        &scroll,
        Px(10_000.0),
    );
    assert!(requested.start_index > 100);
    app.take_invalidated_view_placements();

    list.update(&mut app, |list, _cx| {
        list.options.items_revision = list.options.items_revision.saturating_add(1);
    })
    .unwrap();
    let rows_before_republication = row_renders.get();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "stale-prepaint-window-render-seed",
            root.clone(),
        )
        .unwrap();
    let virtual_window = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement owns one virtual Window product");

    assert_eq!(virtual_window.items_revision, 1);
    assert_eq!(virtual_window.geometry.rendered_range, Some(requested));
    assert_eq!(
        row_renders.get(),
        rows_before_republication + crate::virtual_list::default_range_extractor(requested).len()
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn unchanged_items_revision_rejects_key_drift_before_any_row_builder() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from([10, 20, 30, 40]),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let current = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "unchanged-revision-key-drift",
            root.clone(),
        )
        .unwrap();
    let rows_before_rejection = row_renders.get();

    list.update(&mut app, |list, _cx| {
        list.keys = Arc::from([20, 10, 30, 40]);
    })
    .unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "unchanged-revision-key-drift",
            root.clone(),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::InvalidVirtualListSpec {
            reason: "items_revision must change when the keyed item sequence changes"
        }
    ));
    assert_eq!(row_renders.get(), rows_before_rejection);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn unchanged_items_revision_rejects_key_count_change_before_any_row_builder() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from([10, 20, 30, 40]),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let current = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "unchanged-revision-key-count-drift",
            root.clone(),
        )
        .unwrap();
    let rows_before_rejection = row_renders.get();

    list.update(&mut app, |list, _cx| {
        list.keys = Arc::from([10, 20, 30, 40, 50]);
    })
    .unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "unchanged-revision-key-count-drift",
            root.clone(),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::InvalidVirtualListSpec {
            reason: "items_revision must change when the keyed item sequence changes"
        }
    ));
    assert_eq!(row_renders.get(), rows_before_rejection);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn visible_only_key_cache_rejects_unchanged_revision_key_drift_before_row_code() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from([10, 20, 30, 40]),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    list_view.options.key_cache = crate::element::VirtualListKeyCacheMode::VisibleOnly;
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let current = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "visible-only-unchanged-revision-key-drift",
            root.clone(),
        )
        .unwrap();
    let rows_before_rejection = row_renders.get();

    list.update(&mut app, |list, _cx| {
        list.keys = Arc::from([20, 10, 30, 40]);
    })
    .unwrap();

    let error = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "visible-only-unchanged-revision-key-drift",
            root.clone(),
        )
        .unwrap_err();

    assert!(matches!(
        error,
        AuthoringError::InvalidVirtualListSpec {
            reason: "items_revision must change when the keyed item sequence changes"
        }
    ));
    assert_eq!(row_renders.get(), rows_before_rejection);
    assert_eq!(current_product(&windows, &app, window).id, current);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn keyed_mutation_without_a_surviving_seed_member_uses_a_fresh_bounded_window() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, _, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "keyed-mutation-without-survivor",
        &root,
        &scroll,
        Px(10_000.0),
    );
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-mutation-without-survivor",
            root.clone(),
        )
        .unwrap();
    assert!(requested.start_index > 100);

    list.update(&mut app, |list, _cx| {
        list.keys = Arc::from_iter(10_000..11_000);
        list.options.items_revision = list.options.items_revision.saturating_add(1);
    })
    .unwrap();

    let rows_before_republication = row_renders.get();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "keyed-mutation-without-survivor",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement owns one virtual Window product");
    let rendered = virtual_window
        .geometry
        .rendered_range
        .expect("the replacement falls back to one fresh bounded Window");
    let state = product
        ._element_state
        .virtual_list_state(virtual_window.binding.element)
        .expect("the replacement retains exact placement geometry");
    let expected = state
        .metrics
        .visible_range(state.offset_y, state.viewport_h, 0)
        .expect("the retained viewport produces one bounded Window");

    assert_ne!(rendered, requested);
    assert_eq!(state.offset_y, Px(0.0));
    assert_eq!(rendered, expected);
    assert_eq!(rendered.start_index, 0);
    assert_eq!(
        row_renders.get(),
        rows_before_republication + rendered.end_index + 1
    );
    assert!(virtual_window.has_exact_rendered_membership());

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn warmed_ten_thousand_keyed_mutation_preserves_anchor_measurement_and_pins_without_scans() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..10_000),
        Rc::clone(&row_renders),
    );
    list_view.options = VirtualListOptions::new(Px(20.0), 0).pinned_indices([9_999, 0, 9_999]);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();

    let (_, _, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "warmed-keyed-mutation",
        &root,
        &scroll,
        Px(100_000.0),
    );
    assert!(requested.start_index > 1_000);
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "warmed-keyed-mutation",
            root.clone(),
        )
        .unwrap();

    let (element, anchor_index, anchor_key, anchor_local_offset) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .values()
            .next()
            .expect("the warmed publication owns one virtual Window product");
        assert_eq!(virtual_window.geometry.rendered_range, Some(requested));
        assert_eq!(virtual_window.pinned_indices.as_ref(), &[0, 9_999]);
        let anchor_index = requested.start_index;
        let anchor_key = list
            .read(&app, |list| list.keys[anchor_index])
            .expect("the list Entity remains live");
        let state = product
            ._element_state
            .virtual_list_state(virtual_window.binding.element)
            .expect("the warmed publication retains exact placement geometry");
        let anchor_start = state.metrics.offset_for_index(anchor_index);
        let anchor_local_offset = Px((state.offset_y.0 - anchor_start.0).max(0.0));
        (
            virtual_window.binding.element,
            anchor_index,
            anchor_key,
            anchor_local_offset,
        )
    };
    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        ._element_state
        .with_virtual_list_state(element, |state| {
            assert!(state.metrics.set_measured_height(anchor_index, Px(37.0)));
            assert_eq!(state.metrics.height_at(anchor_index), Px(37.0));
        });

    let mut next_keys = (0..10_000).collect::<Vec<crate::ItemKey>>();
    next_keys.remove(123);
    next_keys.rotate_left(137);
    next_keys.insert(0, 20_000);
    let expected_anchor_index = next_keys
        .iter()
        .position(|key| *key == anchor_key)
        .expect("the stable anchor key survives the mutation");
    list.update(&mut app, |list, _cx| {
        list.keys = Arc::from(next_keys);
        list.options.items_revision = list.options.items_revision.saturating_add(1);
        list.options.pinned_indices = Arc::from([9_998, 1, 9_998]);
    })
    .unwrap();

    let rows_before_republication = row_renders.get();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "warmed-keyed-mutation",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let virtual_window = product
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the mutated publication owns one virtual Window product");
    let remapped = virtual_window
        .geometry
        .rendered_range
        .expect("the stable anchor remaps the warmed Window");
    let active_indices = virtual_window
        .active
        .iter()
        .map(|membership| membership.index)
        .collect::<Vec<_>>();
    let state = product
        ._element_state
        .virtual_list_state(virtual_window.binding.element)
        .expect("the replacement keeps exact virtual-list state");
    let remapped_anchor_start = state.metrics.offset_for_index(expected_anchor_index);
    let remapped_local_offset = Px((state.offset_y.0 - remapped_anchor_start.0).max(0.0));
    let expected_range = state
        .metrics
        .visible_range(state.offset_y, state.viewport_h, 0)
        .expect("the remapped anchor produces one bounded Window");

    assert_eq!(remapped.start_index, expected_anchor_index);
    assert_eq!(remapped.count, 10_000);
    assert_eq!(remapped, expected_range);
    assert!((remapped_local_offset.0 - anchor_local_offset.0).abs() <= 0.01);
    assert_eq!(virtual_window.pinned_indices.as_ref(), &[1, 9_998]);
    assert!(active_indices.contains(&1));
    assert!(active_indices.contains(&9_998));
    assert!(active_indices.contains(&expected_anchor_index));
    assert!(virtual_window.has_exact_rendered_membership());
    assert!(active_indices.len() <= 64);
    assert_eq!(
        row_renders.get(),
        rows_before_republication.saturating_add(active_indices.len())
    );
    assert_eq!(
        product
            ._element_state
            .virtual_list_state(virtual_window.binding.element)
            .expect("the replacement keeps exact virtual-list state")
            .metrics
            .height_at(expected_anchor_index),
        Px(37.0)
    );

    windows
        .current_product_mut(&app, window)
        .unwrap()
        .unwrap()
        .candidate
        .tree
        .set_debug_enabled(true);
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let stats = current_product(&windows, &app, window)
        .candidate
        .tree
        .debug_stats();
    assert!(
        stats.virtual_window_membership_index_lookups <= 256,
        "the 10k mutation must stay bounded by the mounted Window, not the item count: {} lookups",
        stats.virtual_window_membership_index_lookups
    );
    assert_eq!(stats.retained_subtree_membership_scan_roots, 0);
    assert_eq!(stats.retained_subtree_membership_scan_nodes, 0);
    assert_eq!(stats.parent_pointer_repair_passes, 0);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn replacement_view_placement_cannot_consume_a_prepaint_render_seed() {
    let (mut app, window, mut windows, bounds) = setup();
    let original_renders = Rc::new(Cell::new(0));
    let mut original_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&original_renders),
    );
    original_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let scroll = original_view.scroll.clone();
    let original = app.new_entity(original_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: original,
            show_second: false,
        })
        .unwrap();

    let (_, binding, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "foreign-placement-prepaint-window-render-seed",
        &root,
        &scroll,
        Px(10_000.0),
    );
    let original_placement = binding.placement;
    assert!(requested.start_index > 100);
    app.take_invalidated_view_placements();

    let replacement_renders = Rc::new(Cell::new(0));
    let mut replacement_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&replacement_renders),
    );
    replacement_view.options = VirtualListOptions::fixed(Px(20.0), 0);
    let replacement = app.new_entity(replacement_view).unwrap();
    root.update(&mut app, |root, _cx| root.list = replacement.clone())
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "foreign-placement-prepaint-window-render-seed",
            root.clone(),
        )
        .unwrap();
    let virtual_window = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement owns one virtual Window product");

    assert_ne!(virtual_window.binding.placement, original_placement);
    assert_eq!(
        virtual_window.geometry.rendered_range,
        Some(crate::virtual_list::VirtualRange {
            start_index: 0,
            end_index: 0,
            overscan: 0,
            count: 1_000,
        })
    );
    assert_ne!(virtual_window.geometry.rendered_range, Some(requested));
    assert_eq!(original_renders.get(), 1);
    assert_eq!(replacement_renders.get(), 1);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn seeded_virtual_list_row_panic_preserves_the_previous_publication() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let mut list_view = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from_iter(0..1_000),
        Rc::clone(&row_renders),
    );
    list_view = list_view.with_spacer_rows();
    list_view.options = VirtualListOptions::fixed(Px(20.0), 0).keep_alive(2);
    let scroll = list_view.scroll.clone();
    let list = app.new_entity(list_view).unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list: list.clone(),
            show_second: false,
        })
        .unwrap();
    let (_, binding, requested) = publish_and_request_deep_virtual_window(
        &mut app,
        window,
        &mut windows,
        bounds,
        "seeded-virtual-list-panic",
        &root,
        &scroll,
        Px(10_000.0),
    );
    assert!(requested.start_index > 100);
    let current = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "seeded-virtual-list-panic",
            root.clone(),
        )
        .unwrap();

    let (virtual_window_before, detached_before, state_before) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the current publication owns the seeded virtual Window")
            .snapshot();
        let detached = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the current publication owns the seeded virtual Window")
            .detached_membership_for_test();
        let state = product
            ._element_state
            .virtual_list_state(binding.element)
            .expect("the current publication owns placement-local virtual-list state");
        (
            virtual_window,
            detached,
            (
                state.offset_x,
                state.offset_y,
                state.viewport_w,
                state.viewport_h,
                state.window_range,
                state.render_window_range,
                state.items_revision,
                state.key_cache,
                state.metrics.extent_revision(),
                state.metrics.count(),
                state.last_scroll_command_id,
            ),
        )
    };
    assert!(
        !detached_before.is_empty(),
        "the failed candidate must be tested against an already populated detached archive"
    );

    list.update(&mut app, |list, _cx| list.panic_on_row = true)
        .unwrap();
    let rows_before_republication = row_renders.get();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = windows.publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "seeded-virtual-list-panic",
            root.clone(),
        );
    }));

    assert!(panic.is_err());
    assert_eq!(row_renders.get(), rows_before_republication + 1);
    assert_eq!(
        windows.publications.get(&current).map(|product| product.id),
        Some(current)
    );
    let product = windows
        .publications
        .get(&current)
        .expect("the failed candidate leaves the exact old publication retained");
    assert_eq!(
        product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .map(crate::virtual_list::VirtualWindowProduct::snapshot),
        Some(virtual_window_before)
    );
    assert_eq!(
        product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the failed candidate leaves detached custody current")
            .detached_membership_for_test(),
        detached_before
    );
    let state = product
        ._element_state
        .virtual_list_state(binding.element)
        .expect("the failed candidate cannot retire current placement state");
    assert_eq!(
        (
            state.offset_x,
            state.offset_y,
            state.viewport_w,
            state.viewport_h,
            state.window_range,
            state.render_window_range,
            state.items_revision,
            state.key_cache,
            state.metrics.extent_revision(),
            state.metrics.count(),
            state.last_scroll_command_id,
        ),
        state_before
    );
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    drop(windows);
}

#[test]
fn stale_virtual_list_binding_cannot_invalidate_a_replacement_publication() {
    let (mut app, window, mut windows, bounds) = setup();
    let row_renders = Rc::new(Cell::new(0));
    let list = app
        .new_entity(PlacementVirtualList::new(
            Arc::<[crate::ItemKey]>::from([10, 20, 30]),
            row_renders,
        ))
        .unwrap();
    let root = app
        .new_entity(TwoPlacementVirtualList {
            list,
            show_second: false,
        })
        .unwrap();

    let stale_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "stale-virtual-list-binding",
            root.clone(),
        )
        .unwrap();
    let stale_binding = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the first publication retains its virtual Window binding")
        .binding;

    let current_publication = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "stale-virtual-list-binding",
            root.clone(),
        )
        .unwrap();
    let current_binding = current_product(&windows, &app, window)
        .candidate
        .virtual_windows
        .values()
        .next()
        .expect("the replacement retains its virtual Window binding")
        .binding;

    assert_ne!(current_publication, stale_publication);
    assert_eq!(stale_binding.publication, stale_publication);
    assert_eq!(current_binding.publication, current_publication);
    assert!(!app.invalidate_current_view_placement_for_ui(
        stale_binding.publication,
        stale_binding.placement,
    ));
    assert!(app.take_invalidated_view_placements().is_empty());

    assert!(app.invalidate_current_view_placement_for_ui(
        current_binding.publication,
        current_binding.placement,
    ));
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].publication_id(), current_publication);
    assert_eq!(invalidated[0].placement_id(), current_binding.placement);

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

#[test]
fn placement_virtual_list_row_panic_preserves_the_previous_publication() {
    let (mut app, window, mut windows, bounds) = setup();
    let current = publish_baseline(&mut app, &mut windows, window, bounds);
    let row_renders = Rc::new(Cell::new(0));
    let mut panicking = PlacementVirtualList::new(
        Arc::<[crate::ItemKey]>::from([1, 2, 3]),
        Rc::clone(&row_renders),
    );
    panicking.panic_on_row = true;
    let list = app.new_entity(panicking).unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = windows.publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "placement-virtual-list-panic",
            list,
        );
    }));

    assert!(panic.is_err());
    assert_eq!(row_renders.get(), 1);
    assert_eq!(
        windows.publications.get(&current).map(|product| product.id),
        Some(current)
    );
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::UiPlacementWorkFailed)
    );
    drop(windows);
}

struct ConditionalChild(&'static str);

impl View for ConditionalChild {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new(self.0)
    }
}

struct OptionalParent {
    optional: Option<Entity<ConditionalChild>>,
    tail: Entity<ConditionalChild>,
}

impl View for OptionalParent {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        Fragment::new()
            .optional_child(self.optional.clone())
            .child(self.tail.clone())
    }
}

#[test]
fn optional_child_has_no_phantom_placement_and_does_not_shift_later_siblings() {
    let (mut app, window, mut windows, bounds) = setup();
    let optional = app.new_entity(ConditionalChild("optional")).unwrap();
    let tail = app.new_entity(ConditionalChild("tail")).unwrap();
    let parent = app
        .new_entity(OptionalParent {
            optional: Some(optional.clone()),
            tail: tail.clone(),
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "optional",
            parent.clone(),
        )
        .unwrap();
    let first_optional =
        coordinate_for_entity(current_product(&windows, &app, window), &optional).unwrap();
    let first_tail = coordinate_for_entity(current_product(&windows, &app, window), &tail).unwrap();

    parent
        .update(&mut app, |parent, _cx| parent.optional = None)
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "optional",
            parent.clone(),
        )
        .unwrap();
    let without_optional = current_product(&windows, &app, window);
    assert_eq!(coordinate_for_entity(without_optional, &optional), None);
    assert_eq!(
        coordinate_for_entity(without_optional, &tail),
        Some(first_tail)
    );
    assert!(matches!(
        app.view_placement_rank(first_optional.placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));

    parent
        .update(&mut app, |parent, _cx| {
            parent.optional = Some(optional.clone());
        })
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "optional",
            parent.clone(),
        )
        .unwrap();
    let restored_optional =
        coordinate_for_entity(current_product(&windows, &app, window), &optional).unwrap();
    assert_eq!(restored_optional.element, first_optional.element);
    assert_ne!(restored_optional.placement, first_optional.placement);
    assert_eq!(
        coordinate_for_entity(current_product(&windows, &app, window), &tail),
        Some(first_tail)
    );

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

struct LeftChild;

impl View for LeftChild {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("left")
    }
}

struct RightChild;

impl View for RightChild {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        TextProps::new("right")
    }
}

struct EitherParent {
    show_left: bool,
    left: Entity<LeftChild>,
    right: Entity<RightChild>,
    tail: Entity<ConditionalChild>,
}

impl View for EitherParent {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let branch = if self.show_left {
            EitherElement::left(self.left.clone())
        } else {
            EitherElement::right(self.right.clone())
        };
        Fragment::new().child(branch).child(self.tail.clone())
    }
}

#[test]
fn either_branch_switch_retires_the_old_branch_without_shifting_the_tail() {
    let (mut app, window, mut windows, bounds) = setup();
    let left = app.new_entity(LeftChild).unwrap();
    let right = app.new_entity(RightChild).unwrap();
    let tail = app.new_entity(ConditionalChild("tail")).unwrap();
    let parent = app
        .new_entity(EitherParent {
            show_left: true,
            left: left.clone(),
            right: right.clone(),
            tail: tail.clone(),
        })
        .unwrap();

    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "either",
            parent.clone(),
        )
        .unwrap();
    let first_left = coordinate_for_entity(current_product(&windows, &app, window), &left).unwrap();
    let first_tail = coordinate_for_entity(current_product(&windows, &app, window), &tail).unwrap();

    parent
        .update(&mut app, |parent, _cx| parent.show_left = false)
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "either",
            parent.clone(),
        )
        .unwrap();
    let right_coordinate =
        coordinate_for_entity(current_product(&windows, &app, window), &right).unwrap();
    assert_ne!(right_coordinate.element, first_left.element);
    assert_eq!(
        coordinate_for_entity(current_product(&windows, &app, window), &left),
        None
    );
    assert_eq!(
        coordinate_for_entity(current_product(&windows, &app, window), &tail),
        Some(first_tail)
    );
    assert!(matches!(
        app.view_placement_rank(first_left.placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));

    parent
        .update(&mut app, |parent, _cx| parent.show_left = true)
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "either",
            parent.clone(),
        )
        .unwrap();
    let restored_left =
        coordinate_for_entity(current_product(&windows, &app, window), &left).unwrap();
    assert_eq!(restored_left.element, first_left.element);
    assert_ne!(restored_left.placement, first_left.placement);
    assert_eq!(
        coordinate_for_entity(current_product(&windows, &app, window), &tail),
        Some(first_tail)
    );
    assert!(matches!(
        app.view_placement_rank(right_coordinate.placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}
