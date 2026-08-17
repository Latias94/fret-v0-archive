use std::cell::Cell;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::resource::ScopeKey;
use fret_runtime::window_publication::{
    ViewPlacementId, WindowPublicationError, WindowPublicationId,
};
use fret_runtime::{Application, Entity, RuntimeRestartReason};

use super::{WindowUiPublication, WindowUiRuntime};
use crate::action::ActivateReason;
use crate::authoring::{
    ActivateOutcome, AuthoringError, EitherElement, Fragment, ParentElement, pressable,
};
use crate::element::{PressableProps, TextProps, VirtualListOptions};
use crate::element_key::IntoElementKey;
use crate::{
    ComponentCx, ElementKey, GlobalElementId, IntoElement, RenderOnce, View, ViewCx,
    VirtualListScrollHandle,
};

const WINDOW_KEY: ScopeKey = ScopeKey::from_u128(0x8a_c11d_0001);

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
        .publish_window(&mut app, window, bounds, "keyed-list", list.clone())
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
        .publish_window(&mut app, window, bounds, "keyed-list", list.clone())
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
        .publish_window(&mut app, window, bounds, "keyed-list", list.clone())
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
        .publish_window(&mut app, window, bounds, "keyed-list", list.clone())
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
        .publish_window(&mut app, window, bounds, "keyed-list", list.clone())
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
        .publish_window(&mut app, window, bounds, "keyed-list", list.clone())
        .unwrap();
    let reinserted = keyed_coordinates(current_product(&windows, &app, window), &["c", "b", "a"]);
    assert_eq!(reinserted["b"].element, initial["b"].element);
    assert_ne!(reinserted["b"].placement, initial["b"].placement);
    assert_eq!(reinserted["a"], reordered["a"]);
    assert_eq!(reinserted["c"], reordered["c"]);

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
}

struct PlacementVirtualList {
    keys: Arc<[crate::ItemKey]>,
    scroll: VirtualListScrollHandle,
    options: VirtualListOptions,
    row_renders: Rc<Cell<usize>>,
    panic_on_row: bool,
}

impl PlacementVirtualList {
    fn new(keys: impl Into<Arc<[crate::ItemKey]>>, row_renders: Rc<Cell<usize>>) -> Self {
        Self {
            keys: keys.into(),
            scroll: VirtualListScrollHandle::new(),
            options: VirtualListOptions::fixed(Px(20.0), 1),
            row_renders,
            panic_on_row: false,
        }
    }
}

impl View for PlacementVirtualList {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let row_renders = Rc::clone(&self.row_renders);
        let panic_on_row = self.panic_on_row;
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
                TextProps::new(format!("row {index}:{key}"))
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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
        .publish_window(app, window, bounds, root_name, root.clone())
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
        product.retained_field_inventory(),
        super::WindowUiProductInventory::Complete
    );

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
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
    let (virtual_window, output, extent) = {
        let product = current_product(&windows, &app, window);
        let virtual_window = product
            .candidate
            .virtual_windows
            .get(&binding.element)
            .expect("the current publication owns the measured virtual Window")
            .clone();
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
        let extent = product
            ._element_state
            .virtual_list_state(binding.element)
            .expect("the measured list retains its exact extent authority")
            .extent_snapshot();
        (virtual_window, output, extent)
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
    let seed = virtual_window.render_seed(output.window_range, extent);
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

    windows.shutdown(&mut app).unwrap();
}

#[test]
fn changed_items_revision_rejects_a_prepaint_render_seed() {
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
    assert_eq!(row_renders.get(), rows_before_republication + 1);

    windows.shutdown(&mut app).unwrap();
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

    windows.shutdown(&mut app).unwrap();
}

#[test]
fn seeded_virtual_list_row_panic_preserves_the_previous_publication() {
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
    let (current, _, requested) = publish_and_request_deep_virtual_window(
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

    list.update(&mut app, |list, _cx| list.panic_on_row = true)
        .unwrap();
    let rows_before_republication = row_renders.get();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = windows.publish_window(
            &mut app,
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

    windows.shutdown(&mut app).unwrap();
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
        .publish_window(&mut app, window, bounds, "optional", parent.clone())
        .unwrap();
    let first_optional =
        coordinate_for_entity(current_product(&windows, &app, window), &optional).unwrap();
    let first_tail = coordinate_for_entity(current_product(&windows, &app, window), &tail).unwrap();

    parent
        .update(&mut app, |parent, _cx| parent.optional = None)
        .unwrap();
    windows
        .publish_window(&mut app, window, bounds, "optional", parent.clone())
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
        .publish_window(&mut app, window, bounds, "optional", parent.clone())
        .unwrap();
    let restored_optional =
        coordinate_for_entity(current_product(&windows, &app, window), &optional).unwrap();
    assert_eq!(restored_optional.element, first_optional.element);
    assert_ne!(restored_optional.placement, first_optional.placement);
    assert_eq!(
        coordinate_for_entity(current_product(&windows, &app, window), &tail),
        Some(first_tail)
    );

    windows.shutdown(&mut app).unwrap();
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
        .publish_window(&mut app, window, bounds, "either", parent.clone())
        .unwrap();
    let first_left = coordinate_for_entity(current_product(&windows, &app, window), &left).unwrap();
    let first_tail = coordinate_for_entity(current_product(&windows, &app, window), &tail).unwrap();

    parent
        .update(&mut app, |parent, _cx| parent.show_left = false)
        .unwrap();
    windows
        .publish_window(&mut app, window, bounds, "either", parent.clone())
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
        .publish_window(&mut app, window, bounds, "either", parent.clone())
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

    windows.shutdown(&mut app).unwrap();
}
