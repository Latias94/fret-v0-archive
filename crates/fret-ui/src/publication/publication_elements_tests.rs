//! Exact-publication observations through the existing lifecycle owner, in either feature mode.

use super::*;

use fret_core::Color;

use crate::publication::WindowUiPublicationElements;

struct ProjectionView {
    marker: &'static str,
    text: &'static str,
    color: Color,
    extra: bool,
    drops: Rc<Cell<usize>>,
}

impl View for ProjectionView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut props = PressableProps::default();
        props.a11y.test_id = Some(Arc::from(self.marker));
        let mut text = TextProps::new(self.text);
        text.color = Some(self.color);
        pressable(props).child(text).optional_child(
            self.extra
                .then(|| ElementNode::new(ElementKind::Spacer(SpacerProps::default()))),
        )
    }
}

impl Drop for ProjectionView {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

fn lifecycle() -> ApplicationLifecycle<LifecycleUiPort> {
    let port = LifecycleUiPort::new(
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
        Rc::new(Cell::new(0)),
    );
    ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("one real lifecycle UI authority"))
}

fn open(
    lifecycle: &mut ApplicationLifecycle<LifecycleUiPort>,
    raw: u64,
    marker: &'static str,
    extra: bool,
    drops: Rc<Cell<usize>>,
) -> LifecycleWindowId {
    let bounds = Rect::new(Point::default(), Size::new(Px(320.0), Px(180.0)));
    let windows = open_lifecycle_ui_batch_with_requests(
        lifecycle,
        bounds,
        vec![LifecycleInitialWindowRequest::new(
            lifecycle_ui_request(raw),
            ProjectionView {
                marker,
                text: "committed offscreen text",
                color: Color::from_srgb_hex_rgb(0x12_78_ab),
                extra,
                drops,
            },
        )],
    );
    assert_eq!(windows.len(), 1);
    windows[0]
}

fn observe(
    lifecycle: &mut ApplicationLifecycle<LifecycleUiPort>,
    window: LifecycleWindowId,
    full: bool,
) -> WindowUiPublicationElements {
    let (publication, observed) = lifecycle
        .with_window_target(window, |port, _| {
            // Like the existing lifecycle owner tests, select the sole committed product for
            // this exact Window. This fixture never stages a replacement publication, and its
            // input-only port does not implement frame admission or lend App/UI authority here.
            let mut products = port.ui.publications.values().filter(|product| {
                product.platform_window == window.platform_window()
                    && product.window_scope == window.scope()
            });
            let publication = products
                .next()
                .expect("the actual committed fixture product exists")
                .id;
            assert!(
                products.next().is_none(),
                "the fixture has one product per Window"
            );
            let observed = port
                .ui
                .publication_elements(publication, full)
                .expect("its exact publication product exists");
            (publication, observed)
        })
        .expect("the exact Window remains admissible");
    assert_eq!(observed.publication_id(), publication);
    assert_eq!(observed.platform_window(), window.platform_window());
    assert_eq!(observed.window_scope(), window.scope());
    observed
}

fn exit(lifecycle: ApplicationLifecycle<LifecycleUiPort>) {
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
}

#[test]
fn exact_id_selects_distinct_publications_and_closed_id_is_missing() {
    let mut lifecycle = lifecycle();
    let drops = Rc::new(Cell::new(0));
    let first = open(&mut lifecycle, 0x26_8101, "first", false, Rc::clone(&drops));
    let second = open(&mut lifecycle, 0x26_8102, "second", true, Rc::clone(&drops));
    let first_observation = observe(&mut lifecycle, first, false);
    let second_observation = observe(&mut lifecycle, second, false);
    assert_eq!(first_observation.record_count(), 3);
    assert_eq!(second_observation.record_count(), 4);
    assert_ne!(
        first_observation.publication_id(),
        second_observation.publication_id()
    );
    assert!(first_observation.inspection().is_none());
    assert!(second_observation.inspection().is_none());

    // The store selects an ID, not the target borrow's head. Host binding admission stays outside
    // this read-only projection even when both genuine publications share the same owner store.
    let selected = lifecycle
        .with_window_target(first, |port, _| {
            port.ui
                .publication_elements(second_observation.publication_id(), false)
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        selected.publication_id(),
        second_observation.publication_id()
    );
    assert_eq!(selected.platform_window(), second.platform_window());
    assert_eq!(selected.window_scope(), second.scope());
    assert_eq!(selected.record_count(), 4);

    let retired = first_observation.publication_id();
    assert!(matches!(
        lifecycle.close_window(first),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert_eq!(drops.get(), 1);
    for full in [false, true] {
        let error = lifecycle
            .with_window_target(second, |port, _| {
                port.ui.publication_elements(retired, full)
            })
            .unwrap()
            .expect_err("a real retired publication cannot fall back to the remaining head");
        assert!(
            matches!(error, AuthoringError::MissingWindowPublication { publication } if publication == retired)
        );
    }
    assert_eq!(observe(&mut lifecycle, second, false).record_count(), 4);
    exit(lifecycle);
    assert_eq!(drops.get(), 2);
}

#[test]
fn full_projection_includes_scaffold_unlabelled_text_and_survives_actual_owner_exit() {
    let mut lifecycle = lifecycle();
    let drops = Rc::new(Cell::new(0));
    let window = open(
        &mut lifecycle,
        0x26_8111,
        "content",
        false,
        Rc::clone(&drops),
    );
    // This test has no diagnostics cfg: both count and full observations are usable in plain builds.
    let count = observe(&mut lifecycle, window, false);
    let full = observe(&mut lifecycle, window, true);
    assert_eq!(count.record_count(), 3);
    assert_eq!(full.record_count(), count.record_count());
    assert_eq!(full.root(), count.root());
    let inspection = full
        .inspection()
        .expect("explicitly requested complete records");
    assert_eq!(inspection.publication_id(), full.publication_id());
    let scaffold = inspection
        .node(full.root())
        .expect("the scaffold is an occupied record");
    assert_eq!(scaffold.node(), full.root());
    assert!(scaffold.test_id().is_none());
    assert!(scaffold.text().is_none());
    assert!(scaffold.text_color().is_none());
    assert!(scaffold.actual_tree_matches());
    assert_eq!(scaffold.children(), inspection.roots());
    assert_eq!(scaffold.children().len(), 1);
    let button = inspection.node(scaffold.children()[0]).unwrap();
    assert_eq!(button.kind(), "Pressable");
    assert_eq!(button.test_id(), Some("content"));
    assert_eq!(button.children().len(), 1);
    assert!(button.text().is_none());
    assert!(button.text_color().is_none());
    let text_id = button.children()[0];
    let text = inspection.node(text_id).unwrap();
    assert_eq!(text.kind(), "Text");
    assert!(
        text.test_id().is_none(),
        "unlabelled records still belong to the census"
    );
    assert_eq!(text.text(), Some("committed offscreen text"));
    assert_eq!(
        text.text_color(),
        Some(Color::from_srgb_hex_rgb(0x12_78_ab))
    );
    assert!(text.children().is_empty());
    assert_ne!(scaffold.element(), button.element());
    assert_ne!(button.element(), text.element());
    for node in [scaffold, button, text] {
        assert!(node.actual_tree_matches());
        assert!(node.is_attached());
    }
    lifecycle
        .with_window_target(window, |port, _| {
            let frame = &port.ui.publications[&full.publication_id()].candidate.frame;
            for node in [full.root(), button.node(), text_id] {
                assert!(
                    frame.children.get(node).is_some(),
                    "the real committed fixture records explicit children even for its leaf"
                );
            }
        })
        .unwrap();
    assert_eq!(drops.get(), 0);
    exit(lifecycle);
    assert_eq!(
        drops.get(),
        1,
        "owned diagnostic data must not pin the authored root"
    );
    let text = full.inspection().unwrap().node(text_id).unwrap();
    assert_eq!(text.text(), Some("committed offscreen text"));
    assert_eq!(
        text.text_color(),
        Some(Color::from_srgb_hex_rgb(0x12_78_ab))
    );
}

#[test]
fn full_projection_reports_child_edge_mismatch_and_detachment_without_repairing_the_tree() {
    let mut lifecycle = lifecycle();
    let drops = Rc::new(Cell::new(0));
    let window = open(&mut lifecycle, 0x26_8121, "edge", false, Rc::clone(&drops));
    let before = observe(&mut lifecycle, window, true);
    let inspection = before.inspection().unwrap();
    let button = inspection.node(before.root()).unwrap().children()[0];
    let text = inspection.node(button).unwrap().children()[0];
    lifecycle
        .with_window_target(window, |port, _| {
            let product = port
                .ui
                .publications
                .get_mut(&before.publication_id())
                .unwrap();
            product.candidate.tree.set_children(button, Vec::new());
        })
        .unwrap();

    let observed = observe(&mut lifecycle, window, true);
    assert_eq!(
        observed.record_count(),
        3,
        "directory counts alone cannot detect detachment"
    );
    let inspection = observed.inspection().unwrap();
    assert_eq!(inspection.node(button).unwrap().children(), &[text]);
    assert!(!inspection.node(button).unwrap().actual_tree_matches());
    assert!(inspection.node(button).unwrap().is_attached());
    assert!(inspection.node(text).unwrap().actual_tree_matches());
    assert!(
        !inspection.node(text).unwrap().is_attached(),
        "the occupied Text record is an orphan of the actual layer forest"
    );
    lifecycle
        .with_window_target(window, |port, _| {
            let product = port
                .ui
                .publications
                .get_mut(&before.publication_id())
                .unwrap();
            assert!(product.candidate.tree.children_ref(button).is_empty());
            product.candidate.tree.set_children(button, vec![text]);
        })
        .unwrap();
    let restored = observe(&mut lifecycle, window, true);
    assert!(
        restored
            .inspection()
            .unwrap()
            .node(button)
            .unwrap()
            .actual_tree_matches()
    );
    assert!(
        restored
            .inspection()
            .unwrap()
            .node(text)
            .unwrap()
            .is_attached()
    );
    exit(lifecycle);
    assert_eq!(drops.get(), 1);
}

#[test]
fn full_projection_reports_actual_tree_element_or_kind_mismatch_with_unchanged_frame_ids() {
    let mut lifecycle = lifecycle();
    let drops = Rc::new(Cell::new(0));
    let window = open(
        &mut lifecycle,
        0x26_8131,
        "identity",
        false,
        Rc::clone(&drops),
    );
    let before = observe(&mut lifecycle, window, true);
    let inspection = before.inspection().unwrap();
    let button = inspection.node(before.root()).unwrap().children()[0];
    let text = inspection.node(button).unwrap().children()[0];
    for change_element in [true, false] {
        let original = lifecycle
            .with_window_target(window, |port, _| {
                let product = port
                    .ui
                    .publications
                    .get_mut(&before.publication_id())
                    .unwrap();
                let tree = &mut product.candidate.tree;
                let original = tree.node_element_record(text).unwrap();
                let other = tree.node_element_record(button).unwrap();
                let mismatched = if change_element {
                    ElementRecord::new(other.element(), original.kind())
                } else {
                    ElementRecord::new(original.element(), other.kind())
                };
                tree.set_node_element_record(text, mismatched);
                original
            })
            .unwrap();
        let observed = observe(&mut lifecycle, window, true);
        assert_eq!(observed.record_count(), before.record_count());
        let actual = observed.inspection().unwrap().node(text).unwrap();
        assert_eq!(actual.element(), inspection.node(text).unwrap().element());
        assert_eq!(actual.kind(), "Text");
        assert_eq!(actual.children(), inspection.node(text).unwrap().children());
        assert!(!actual.actual_tree_matches());
        assert!(actual.is_attached());
        lifecycle
            .with_window_target(window, |port, _| {
                port.ui
                    .publications
                    .get_mut(&before.publication_id())
                    .unwrap()
                    .candidate
                    .tree
                    .set_node_element_record(text, original);
            })
            .unwrap();
    }
    exit(lifecycle);
    assert_eq!(drops.get(), 1);
}

#[test]
fn missing_leaf_child_directory_is_not_treated_as_an_expected_empty_slice() {
    let mut lifecycle = lifecycle();
    let drops = Rc::new(Cell::new(0));
    let window = open(&mut lifecycle, 0x26_8141, "leaf", false, Rc::clone(&drops));
    let before = observe(&mut lifecycle, window, true);
    let inspection = before.inspection().unwrap();
    let button = inspection.node(before.root()).unwrap().children()[0];
    let text = inspection.node(button).unwrap().children()[0];
    assert!(inspection.node(text).unwrap().actual_tree_matches());
    let children = lifecycle
        .with_window_target(window, |port, _| {
            port.ui
                .publications
                .get_mut(&before.publication_id())
                .unwrap()
                .candidate
                .frame
                .staging_mut()
                .children
                .remove(text)
                .expect("the real leaf has an explicit frame child entry")
        })
        .unwrap();
    assert!(children.is_empty());
    let missing = observe(&mut lifecycle, window, true);
    assert_eq!(missing.record_count(), before.record_count());
    let leaf = missing.inspection().unwrap().node(text).unwrap();
    assert!(leaf.children().is_empty());
    assert!(leaf.is_attached());
    assert!(!leaf.actual_tree_matches());
    lifecycle
        .with_window_target(window, |port, _| {
            let replaced = port
                .ui
                .publications
                .get_mut(&before.publication_id())
                .unwrap()
                .candidate
                .frame
                .staging_mut()
                .children
                .insert(text, children);
            assert!(replaced.is_none());
        })
        .unwrap();
    assert!(
        observe(&mut lifecycle, window, true)
            .inspection()
            .unwrap()
            .node(text)
            .unwrap()
            .actual_tree_matches()
    );
    exit(lifecycle);
    assert_eq!(drops.get(), 1);
}
