//! Owner coverage for the first immutable description slice; no kernel or geometry reuse.

use super::*;
use crate::authoring::{Element, ElementLoweringCx, ElementOutput};
use crate::declarative::frame::{
    ElementInstance, FrameElementRecord, FrameElementRecordStore, FrameRecordHandle,
};
use crate::element::{ContainerProps, ElementKind, FlexProps};
use crate::publication::{
    DetachedWindowUiCandidate, DetachedWindowUiPublication, WindowUiConstructionWork,
};

struct Refined<E>(E);

impl<E: IntoElement> IntoElement for Refined<E> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<E: IntoElement> Element for Refined<E> {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let mut lowered = Vec::new();
        cx.lower_current(self.0, &mut lowered);
        assert_eq!(lowered.len(), 1);
        let mut element = lowered.pop().unwrap();
        element.inherited_text_style = Some(fret_core::TextStyleRefinement {
            features: vec![fret_core::TextFontFeatureSetting {
                tag: "liga".into(),
                value: 0,
            }],
            axes: vec![fret_core::TextFontAxisSetting {
                tag: "wght".into(),
                value: 550.0,
            }],
            ..Default::default()
        });
        output.emit(element);
    }
}

struct ChangingLeaf {
    unsupported: bool,
    renders: Rc<Cell<usize>>,
}

impl View for ChangingLeaf {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        ElementNode::new(if self.unsupported {
            ElementKind::Spacer(SpacerProps::default())
        } else {
            ElementKind::Text(TextProps::new("fresh supported"))
        })
    }
}

struct ContainerWorkbench {
    source: Entity<ChangingLeaf>,
    repeated: Entity<KeyedChild>,
    renders: Rc<Cell<usize>>,
}

impl View for ContainerWorkbench {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let rows = (0..32_u64).map(|row| {
            let contents = ElementNode::new(ElementKind::Flex(FlexProps::default()))
                .children((TextProps::new("●"), TextProps::new(format!("row {row}"))));
            (
                row,
                ElementNode::new(ElementKind::Container(ContainerProps::default())).child(contents),
            )
        });
        let contents = ElementNode::new(ElementKind::Flex(FlexProps::default()))
            .keyed_child("source", self.source.clone())
            .keyed_child("first", self.repeated.clone())
            .keyed_child("second", self.repeated.clone())
            .keyed_children(rows);
        Refined(ElementNode::new(ElementKind::Container(ContainerProps::default())).child(contents))
    }
}

// Run the existing owner prepare/compose path, then abort the candidate. The callback cannot
// return a reference into either product; an explicit immutable data pin may outlive them.
fn inspect_aborted_patch<T>(
    app: &mut Application,
    windows: &mut WindowUiRuntime,
    window: AppWindowId,
    bounds: Rect,
    entity: fret_runtime::entity::EntityId,
    inspect: impl FnOnce(
        &WindowUiPublication,
        &DetachedWindowUiPublication,
        &WindowUiConstructionWork,
        &mut Application,
    ) -> T,
) -> T {
    let scope = app.window_scope_for_platform_window(window).unwrap();
    let source = app.window_publication_head(scope).unwrap().unwrap();
    let WindowUiRuntime {
        authority,
        publications,
        placement_authoring_routes,
        ..
    } = windows;
    let authority = authority.as_ref().unwrap();
    let current = publications.get(&source).unwrap();
    assert_eq!(
        current.retained_field_inventory(None),
        WindowUiProductInventory::Complete,
        "the source fixture must admit the existing retained-product gate",
    );
    let snapshot = current.capture_placement_authoring_snapshot().unwrap();
    let seed = current
        .placement_authoring_seeds
        .values()
        .find(|seed| seed.binding.entity == entity)
        .unwrap()
        .clone();
    let mut frame_scope = app.begin_window_publication_frame_scope();
    let draft = app.begin_window_publication(authority, scope).unwrap();
    app.bind_window_publication_frame_scope(authority, &draft, &mut frame_scope)
        .unwrap();
    let mut construction = WindowUiConstructionWork::default();
    let shell = current
        .prepare_preserved_window_ui_shell(
            app,
            draft.id(),
            seed.binding,
            snapshot
                .source_placement_ids(seed.binding.placement)
                .unwrap(),
            Some(&mut construction),
        )
        .unwrap()
        .unwrap_or_else(|| {
            panic!(
                "the fixture must admit a one-hole shell: stale={}, layers={}, source_seed={:?}, source_members={:?}",
                current.candidate.frame.environment.as_ref().unwrap().is_stale(app).unwrap(),
                current.candidate.tree.layer_ids_in_paint_order().len(),
                seed.element,
                current.candidate.view_placement_elements.members(seed.binding.placement),
            )
        });
    let route = placement_authoring_routes
        .get_mut(&seed.binding.placement)
        .unwrap();
    let attempt = app
        .begin_view_render(&draft, seed.binding.placement)
        .unwrap();
    let patch = prepare_window_placement_authoring_patch(
        route, attempt, app, window, bounds, &draft, &snapshot,
    )
    .unwrap();
    let candidate = shell
        .compose(app, &mut frame_scope, patch, None, Some(&mut construction))
        .unwrap();
    let product = candidate.build.product.as_ref().unwrap();
    assert_eq!(
        product.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    let result = inspect(current, product, &construction, app);
    drop(candidate);
    drop(draft);
    frame_scope.finish().unwrap();
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
    result
}

#[test]
fn container_occurrences_keep_payload_identity_through_mount_phase_and_abort() {
    let (mut app, window, mut windows, bounds) = setup();
    let source_renders = Rc::new(Cell::new(0));
    let root_renders = Rc::new(Cell::new(0));
    let source = app
        .new_entity(ChangingLeaf {
            unsupported: false,
            renders: source_renders.clone(),
        })
        .unwrap();
    let repeated = app
        .new_entity(KeyedChild {
            label: "shared handler",
            activations: 0,
        })
        .unwrap();
    let root = app
        .new_entity(ContainerWorkbench {
            source: source.clone(),
            repeated: repeated.clone(),
            renders: root_renders.clone(),
        })
        .unwrap();
    let source_id = windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "shared-description",
            root.clone(),
        )
        .unwrap();
    let before = current_product(&windows, &app, window);
    let occurrences: Vec<_> = before
        .placement_authoring_seeds
        .values()
        .filter(|seed| seed.binding.entity == repeated.id())
        .map(|seed| seed.binding.placement)
        .collect();
    assert_eq!(occurrences.len(), 2);
    assert_ne!(occurrences[0], occurrences[1]);
    let handles: Vec<_> = occurrences
        .iter()
        .map(|placement| {
            let (node, _) = before
                .candidate
                .frame
                .instances
                .iter()
                .find(|(_, record)| {
                    before
                        .candidate
                        .view_placement_elements
                        .contains(*placement, record.element)
                        && matches!(&record.instance, ElementInstance::Pressable(_))
                })
                .unwrap();
            before.candidate.frame.instances.pin(node).unwrap()
        })
        .collect();
    let (
        FrameRecordHandle::Shared { block: first, .. },
        FrameRecordHandle::Shared { block: second, .. },
    ) = (&handles[0], &handles[1])
    else {
        panic!("Container descendants must actually enter shared storage");
    };
    assert!(
        !Arc::ptr_eq(first, second),
        "one Entity's occurrences never share a block"
    );
    let pin = before.candidate.frame.instances.iter().find_map(|(node, record)| {
        matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "shared handler")
            .then(|| before.candidate.frame.instances.pin(node).unwrap())
    }).unwrap();
    let binding = before
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(node, record)| {
            (record.element == handles[0].element).then(|| {
                before
                    .candidate
                    .tree
                    .activation_handler_for_node(node)
                    .unwrap()
            })
        })
        .unwrap();

    let candidate_only = inspect_aborted_patch(
        &mut app,
        &mut windows,
        window,
        bounds,
        source.id(),
        |current, candidate, work, app| {
            assert_eq!(work.preserved_record_clones, 0);
            assert_eq!(work.shell_probe_kind_clones, 0);
            assert_eq!(work.shell_lower_kind_clones, 0);
            assert_eq!(current.id, source_id);
            for expected in &handles {
                let node = candidate
                    .candidate
                    .frame
                    .instances
                    .node_for_element(expected.element)
                    .unwrap();
                assert!(expected.same_shared_description(
                    &candidate.candidate.frame.instances.pin(node).unwrap()
                ));
            }
            for (old_node, record) in current.candidate.frame.instances.iter() {
                let new_node = candidate
                    .candidate
                    .frame
                    .instances
                    .node_for_element(record.element)
                    .unwrap();
                let child_elements = |candidate: &DetachedWindowUiCandidate, node| {
                    candidate
                        .tree
                        .children_ref(node)
                        .iter()
                        .map(|child| candidate.frame.instances.get(*child).unwrap().element)
                        .collect::<Vec<_>>()
                };
                assert_eq!(
                    child_elements(&current.candidate, old_node),
                    child_elements(&candidate.candidate, new_node)
                );
            }
            let node = candidate
                .candidate
                .frame
                .instances
                .node_for_element(pin.element)
                .unwrap();
            let mut elements = crate::elements::WindowElementState::default();
            let mut rejection = None;
            let mut phase = crate::window_phase::WindowUiPhase::published(
                window,
                candidate.id,
                &candidate.candidate.frame,
                &mut elements,
                &mut rejection,
            );
            let phase_pin = phase.frame_record_for_node(app, window, node).unwrap();
            assert!(std::ptr::eq(&*pin, &*phase_pin));
            let before_style = pin.inherited_text_style.as_ref().unwrap();
            let after_style = phase_pin.inherited_text_style.as_ref().unwrap();
            assert_eq!(
                after_style.features.len(),
                1,
                "effective inherited style is not merged twice"
            );
            assert_eq!(after_style.axes.len(), 1);
            assert_eq!(
                before_style.features.as_ptr(),
                after_style.features.as_ptr()
            );
            assert_eq!(before_style.axes.as_ptr(), after_style.axes.as_ptr());
            // The owning data pin must permit a fresh mutable phase borrow before using it again.
            phase.with_window_state(app, window, |_state| ());
            assert_eq!(
                phase_pin
                    .inherited_text_style
                    .as_ref()
                    .unwrap()
                    .features
                    .as_ptr(),
                before_style.features.as_ptr()
            );
            let fresh = candidate.candidate.frame.instances.iter().find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::Text(props) if props.text.as_ref() == "fresh supported")
                .then(|| candidate.candidate.frame.instances.pin(node).unwrap())
        }).unwrap();
            let FrameRecordHandle::Shared { block, .. } = &fresh else {
                panic!("fresh eligible output is sealed")
            };
            Arc::downgrade(block)
        },
    );
    assert!(
        candidate_only.upgrade().is_none(),
        "aborting drops candidate-only blocks"
    );
    assert_eq!((root_renders.get(), source_renders.get()), (1, 2));
    windows
        .layout_window(&mut app, window, &mut FakeUiServices, bounds, 1.0)
        .unwrap();
    let mut scene = fret_core::Scene::default();
    windows
        .paint_window(
            &mut app,
            window,
            &mut FakeUiServices,
            bounds,
            &mut scene,
            1.0,
        )
        .unwrap();
    let current = current_product(&windows, &app, window);
    let node = current
        .candidate
        .frame
        .instances
        .node_for_element(pin.element)
        .unwrap();
    assert!(pin.same_shared_description(&current.candidate.frame.instances.pin(node).unwrap()));
    assert_eq!(
        current.retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    assert_eq!(
        pin.inherited_text_style.as_ref().unwrap().features.len(),
        1,
        "data pins survive source retirement"
    );
    assert!(
        binding
            .invoke_activate(
                &mut app,
                window,
                handles[0].element,
                ActivateReason::Pointer
            )
            .is_err(),
        "data retention grants no retired handler authority"
    );
}

#[test]
fn first_unsupported_dirty_output_stays_owned_without_reauthoring_the_root() {
    let (mut app, window, mut windows, bounds) = setup();
    let source_renders = Rc::new(Cell::new(0));
    let root_renders = Rc::new(Cell::new(0));
    let source = app
        .new_entity(ChangingLeaf {
            unsupported: false,
            renders: source_renders.clone(),
        })
        .unwrap();
    let repeated = app
        .new_entity(KeyedChild {
            label: "clean",
            activations: 0,
        })
        .unwrap();
    let root = app
        .new_entity(ContainerWorkbench {
            source: source.clone(),
            repeated,
            renders: root_renders.clone(),
        })
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "late-unsupported",
            root.clone(),
        )
        .unwrap();
    source
        .update(&mut app, |source, _| source.unsupported = true)
        .unwrap();
    inspect_aborted_patch(
        &mut app,
        &mut windows,
        window,
        bounds,
        source.id(),
        |_, candidate, _, _| {
            let (node, _) = candidate
                .candidate
                .frame
                .instances
                .iter()
                .find(|(_, record)| matches!(&record.instance, ElementInstance::Spacer(_)))
                .unwrap();
            assert!(!candidate.candidate.frame.instances.is_shared(node));
        },
    );
    assert_eq!((root_renders.get(), source_renders.get()), (1, 2));
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

fn stack_record(element: GlobalElementId) -> FrameElementRecord {
    FrameElementRecord {
        element,
        instance: ElementInstance::Stack(StackProps::default()),
        inherited_foreground: None,
        inherited_text_style: None,
        semantics_decoration: None,
        key_context: None,
        layout_direction: Default::default(),
    }
}

#[test]
fn single_store_transitions_keep_reverse_lookup_and_audit_unindexed_block_payloads() {
    let (mut app, window, mut windows, bounds) = setup();
    let root = app.new_entity(ConditionalChild("membership")).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "store-membership",
            root.clone(),
        )
        .unwrap();
    let placement = current_product(&windows, &app, window)
        .placement_authoring_seeds
        .values()
        .next()
        .unwrap()
        .binding
        .placement;
    let mut nodes = slotmap::SlotMap::<fret_core::NodeId, ()>::with_key();
    let a = nodes.insert(());
    let b = nodes.insert(());
    let missing = nodes.insert(());
    let raw = nodes.insert(());
    let mut records = FrameElementRecordStore::default();
    for (node, element) in [(a, 11), (b, 12), (missing, 13), (raw, 14)] {
        let mut record = stack_record(GlobalElementId(element));
        if node == raw {
            let mut props = PressableProps::default();
            props.a11y.active_descendant = Some(a);
            record.instance = ElementInstance::Pressable(props);
        }
        records.insert(node, record);
    }
    let membership = crate::interaction_snapshot::ViewPlacementElementIndex::from_observations(
        [11, 12, 14]
            .into_iter()
            .map(|element| (GlobalElementId(element), Some(placement)))
            .collect(),
    );
    records
        .seal_placement_descriptions(&membership, &HashSet::from([a, b, missing, raw]))
        .unwrap();
    assert!(records.is_shared(a) && records.is_shared(b));
    assert!(!records.is_shared(missing) && !records.is_shared(raw));
    let retained = records.pin(a).unwrap();
    let other = records.remove(b).unwrap();
    assert_eq!(other.element, GlobalElementId(12));
    assert_eq!(records.node_for_element(GlobalElementId(12)), None);
    let storage = records.storage_measurements();
    assert_eq!(
        (
            storage.records,
            storage.retained_records,
            storage.shared_records,
            storage.shared_blocks
        ),
        (3, 4, 2, 1)
    );
    let mut visits = 0;
    assert!(records.retained_product_is_code_free(Some(&mut visits)));
    assert_eq!(
        visits, 4,
        "the no-longer-indexed record in the shared block is still audited"
    );

    records.insert(a, stack_record(GlobalElementId(15)));
    assert_eq!(records.node_for_element(GlobalElementId(11)), None);
    assert_eq!(records.node_for_element(GlobalElementId(15)), Some(a));
    assert!(!records.is_shared(a));
    records.insert(a, retained.clone());
    assert_eq!(records.node_for_element(GlobalElementId(15)), None);
    assert_eq!(records.node_for_element(GlobalElementId(11)), Some(a));
    records.insert(b, retained.clone());
    assert_eq!(
        records.node_for_element(GlobalElementId(11)),
        None,
        "duplicate identities still fail closed"
    );
    records.remove(a);
    assert_eq!(records.node_for_element(GlobalElementId(11)), Some(b));
    // Shared -> shared replacement with a different element on the same node.
    records.insert(b, other);
    assert_eq!(records.node_for_element(GlobalElementId(11)), None);
    assert_eq!(records.node_for_element(GlobalElementId(12)), Some(b));
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            records.insert(a, retained);
            let _ = records.instance_mut(a);
        }))
        .is_err(),
        "shared mutation is an explicit invariant failure"
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}

struct StackOnly;

impl View for StackOnly {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        ElementNode::new(ElementKind::Stack(StackProps::default()))
            .child(ElementNode::new(ElementKind::Stack(StackProps::default())))
    }
}

#[test]
fn shared_stack_rejects_row_custody_before_mutation_and_virtual_rows_stay_owned() {
    let (mut app, window, mut windows, bounds) = setup();
    let root = app.new_entity(StackOnly).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "shared-row-rejection",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let root_node = product.candidate.tree.base_root().unwrap();
    assert!(
        !product.candidate.frame.instances.is_shared(root_node),
        "the synthetic root is owned"
    );
    let child = product.candidate.tree.children_ref(root_node)[0];
    let leaf = product.candidate.tree.children_ref(child)[0];
    let before = product.candidate.frame.instances.pin(leaf).unwrap();
    let count = product.candidate.frame.instances.len();
    let tree_proof = product
        .candidate
        .tree
        .prepare_detached_virtual_row_subtree(leaf)
        .unwrap()
        .unwrap();
    assert!(
        product
            .candidate
            .frame
            .prepare_detached_virtual_row_subtree(&tree_proof)
            .unwrap()
            .is_none()
    );
    assert_eq!(product.candidate.frame.instances.len(), count);
    assert!(before.same_shared_description(&product.candidate.frame.instances.pin(leaf).unwrap()));

    let rows = app
        .new_entity(
            PlacementVirtualList::new(
                Arc::<[crate::ItemKey]>::from([10, 20, 30]),
                Rc::new(Cell::new(0)),
            )
            .with_stack_spacer_rows(),
        )
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "owned-virtual-rows",
            rows.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    let host = product
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(node, record)| {
            matches!(&record.instance, ElementInstance::VirtualList(_)).then_some(node)
        })
        .unwrap();
    let mut pending = vec![host];
    let mut row_stack = None;
    while let Some(node) = pending.pop() {
        assert!(!product.candidate.frame.instances.is_shared(node));
        if matches!(
            &product
                .candidate
                .frame
                .instances
                .get(node)
                .unwrap()
                .instance,
            ElementInstance::Stack(_)
        ) {
            row_stack = Some(node);
        }
        pending.extend(product.candidate.tree.children_ref(node).iter().copied());
    }
    let row = row_stack.expect("the actual VirtualList output includes a Stack row");
    let tree_proof = product
        .candidate
        .tree
        .prepare_detached_virtual_row_subtree(row)
        .unwrap()
        .unwrap();
    assert!(
        product
            .candidate
            .frame
            .prepare_detached_virtual_row_subtree(&tree_proof)
            .unwrap()
            .is_some()
    );
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}
