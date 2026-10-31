//! Numerical layout and paint equivalence through the real physical publication transaction.

use super::*;

use crate::element::{ContainerProps, CrossAlign, FlexProps, LayoutStyle, Overflow, SpacingEdges};
use fret_core::scene::PaintBindingV1;
use fret_core::{Color, Corners, Edges, SceneOp};

const GEOMETRY_ROOT_NAME: &str = "physical-geometry-differential";
const GEOMETRY_PATHS: [(&str, &[usize]); 8] = [
    ("synthetic root", &[]),
    ("fixed row", &[0]),
    ("dirty pressable", &[0, 0]),
    ("dirty chrome", &[0, 0, 0]),
    ("dirty marker", &[0, 0, 0, 0]),
    ("dirty text", &[0, 0, 0, 0, 0]),
    ("clean container", &[0, 1]),
    ("clean text", &[0, 1, 0]),
];

#[derive(Clone, Copy)]
struct GeometryRevision {
    padding_x: f32,
    padding_y: f32,
    background: Option<Color>,
    clip: bool,
    radius: f32,
    foreground: Color,
}

fn geometry_revision(revision: usize) -> GeometryRevision {
    let (padding_x, padding_y, background, clip, radius, foreground) = match revision {
        0 => (4.0, 5.0, None, true, 0.0, 0xc03030),
        1 => (14.0, 11.0, Some(0xe0d090), false, 6.0, 0x3050c0),
        2 => (22.0, 17.0, None, true, 8.0, 0x208040),
        _ => panic!("unknown geometry fixture revision"),
    };
    GeometryRevision {
        padding_x,
        padding_y,
        background: background.map(Color::from_srgb_hex_rgb),
        clip,
        radius,
        foreground: Color::from_srgb_hex_rgb(foreground),
    }
}

fn geometry_layout(width: f32, height: f32) -> LayoutStyle {
    let mut layout = LayoutStyle::default();
    layout.size.width = Length::Px(Px(width));
    layout.size.height = Length::Px(Px(height));
    layout.flex.shrink = 0.0;
    layout
}

struct GeometryChrome(GeometryRevision);

impl IntoElement for GeometryChrome {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for GeometryChrome {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let revision = self.0;
        let mut props = ContainerProps::default();
        props.layout.size.width = Length::Fill;
        props.layout.size.height = Length::Fill;
        props.layout.overflow = if revision.clip {
            Overflow::Clip
        } else {
            Overflow::Visible
        };
        props.padding =
            SpacingEdges::symmetric(Px(revision.padding_x).into(), Px(revision.padding_y).into());
        props.background = revision.background;
        props.corner_radii = Corners::all(Px(revision.radius));
        let marker = ContainerProps {
            layout: geometry_layout(112.0, 40.0),
            background: Some(Color::from_srgb_hex_rgb(0x90b0d0)),
            ..Default::default()
        };
        // Keep foreground as layout-transparent metadata at the same authored occurrence.
        let mut roots = Vec::new();
        cx.lower_current(
            ElementNode::new(ElementKind::Container(props)).child(
                ElementNode::new(ElementKind::Container(marker)).child(text("geometry dirty")),
            ),
            &mut roots,
        );
        assert_eq!(roots.len(), 1);
        output.emit(roots.pop().unwrap().inherit_foreground(revision.foreground));
    }
}

struct GeometryView {
    revision: usize,
    renders: Cell<usize>,
}

impl View for GeometryView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let props = PressableProps {
            layout: geometry_layout(180.0, 96.0),
            ..Default::default()
        };
        pressable(props)
            .on_activate(cx.listener(|_, _, _| Ok(ActivateOutcome::none())))
            .child(GeometryChrome(geometry_revision(self.revision)))
    }
}

struct GeometryCleanView(Cell<usize>);

impl View for GeometryCleanView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.0.set(self.0.get() + 1);
        let props = ContainerProps {
            layout: geometry_layout(144.0, 64.0),
            padding: Edges::all(Px(6.0)).into(),
            background: Some(Color::from_srgb_hex_rgb(0xd0d0d0)),
            ..Default::default()
        };
        let mut label = text("geometry clean");
        label.color = Some(Color::from_srgb_hex_rgb(0x404040));
        ElementNode::new(ElementKind::Container(props)).child(label)
    }
}

struct GeometryRoot {
    dirty: Entity<GeometryView>,
    clean: Entity<GeometryCleanView>,
    renders: Cell<usize>,
}

impl View for GeometryRoot {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let props = FlexProps {
            layout: geometry_layout(440.0, 132.0),
            padding: Edges::all(Px(12.0)).into(),
            gap: Px(20.0).into(),
            align: CrossAlign::Start,
            ..Default::default()
        };
        ElementNode::new(ElementKind::Flex(props))
            .child(self.dirty.clone())
            .child(self.clean.clone())
    }
}

struct GeometryPublication {
    app: Application,
    windows: WindowUiRuntime,
    services: TrackedServices,
    reporters: Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    dirty: Entity<GeometryView>,
    clean: Entity<GeometryCleanView>,
    root: Entity<GeometryRoot>,
    scope: ScopeId,
    current: WindowPublicationId,
    bounds: Rect,
}

impl GeometryPublication {
    fn new() -> Self {
        let mut app = Application::new();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x27_5700_0045),
                GEOMETRY_ROOT_NAME,
                None,
            )
            .unwrap();
        let window = AppWindowId::default();
        app.bind_platform_window(window, scope).unwrap();
        let dirty = app
            .new_entity(GeometryView {
                revision: 0,
                renders: Cell::new(0),
            })
            .unwrap();
        let clean = app.new_entity(GeometryCleanView(Cell::new(0))).unwrap();
        let root = app
            .new_entity(GeometryRoot {
                dirty: dirty.clone(),
                clean: clean.clone(),
                renders: Cell::new(0),
            })
            .unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(640.0), Px(480.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut services = TrackedServices::default();
        let mut reporters = Vec::new();
        let current = publish_window_into(
            &mut windows.publications,
            Some(&mut reporters),
            &mut windows.placement_authoring_routes,
            &mut app,
            &mut services,
            windows.authority.as_ref(),
            window,
            bounds,
            GEOMETRY_ROOT_NAME,
            None,
            root.clone(),
        )
        .unwrap();
        Self {
            app,
            windows,
            services,
            reporters,
            dirty,
            clean,
            root,
            scope,
            current,
            bounds,
        }
    }

    fn commit_revision(&mut self, revision: usize, physical: bool) {
        let window = AppWindowId::default();
        let source = self.current;
        let placement = self.windows.publications[&source]
            .placements
            .values()
            .find(|binding| binding.entity == self.dirty.id())
            .unwrap()
            .placement;
        self.dirty
            .update(&mut self.app, |view, _| view.revision = revision)
            .unwrap();
        let mut frame = self.app.begin_window_publication_frame_scope();
        let draft = self
            .app
            .begin_window_publication(self.windows.authority.as_ref().unwrap(), self.scope)
            .unwrap();
        self.app
            .bind_window_publication_frame_scope(
                self.windows.authority.as_ref().unwrap(),
                &draft,
                &mut frame,
            )
            .unwrap();
        let target = draft.id();
        let mut route = self
            .windows
            .placement_authoring_routes
            .remove(&placement)
            .unwrap();
        let mut costs = WindowUiFrameCosts::default();
        // true supplies Some(current) to compose; false keeps the original detached oracle.
        let candidate = prepare_partial_storage_measured(
            &self.windows.publications[&source],
            &mut route,
            &mut self.app,
            &draft,
            &mut frame,
            physical,
            Some(&mut costs.construction),
        );
        assert_eq!(candidate.physical.is_some(), physical);
        let product = candidate.build.product.as_ref().unwrap();
        assert_eq!(product.candidate.physical_pending, physical);
        if let Some(plan) = candidate.physical.as_ref() {
            assert_eq!(plan.source_nodes_for_test().len(), 4);
        }
        let parts = candidate.into_parts();
        assert_eq!(
            publish_partial_placement_patch_into(
                &mut self.windows.publications,
                &mut self.reporters,
                &mut self.windows.placement_authoring_routes,
                &mut self.app,
                &mut self.services,
                self.windows.authority.as_ref().unwrap(),
                window,
                source,
                &[placement],
                draft,
                parts,
                Some(&mut costs),
            )
            .unwrap(),
            target
        );
        assert_eq!(route.anchor_publication(), target);
        assert!(
            self.windows
                .placement_authoring_routes
                .insert(placement, route)
                .is_none()
        );
        frame.finish().unwrap();
        self.current = target;
        assert_eq!(
            self.app.window_publication_head(self.scope).unwrap(),
            Some(target)
        );
        assert!(!self.windows.publications.contains_key(&source));
        assert_eq!(self.reporters.len(), 1);
        assert_eq!(self.reporters[0].0, target);
        let current = &self.windows.publications[&target];
        assert!(!current.candidate.physical_pending);
        assert_eq!(current.candidate.physical_geometry_pending, physical);
        assert_eq!(
            costs.construction.physical_owner_handoffs,
            u64::from(physical)
        );
        if physical {
            assert_eq!(costs.construction.physical_reused_nodes, 8);
            assert_eq!(costs.construction.physical_dirty_kernel_replacements, 4);
        } else {
            assert_eq!(costs.construction.physical_reused_nodes, 0);
            assert!(costs.construction.pending_kernel_constructions > 0);
        }
        assert_eq!(
            self.root
                .read(&self.app, |view| view.renders.get())
                .unwrap(),
            1
        );
        assert_eq!(self.clean.read(&self.app, |view| view.0.get()).unwrap(), 1);
        assert!(self.app.restart_reason().is_none());
    }

    fn layout_and_paint(&mut self) -> ([Rect; 8], Scene) {
        let window = AppWindowId::default();
        self.windows
            .layout_window(&mut self.app, window, &mut self.services, self.bounds, 1.0)
            .unwrap();
        let mut scene = Scene::default();
        self.windows
            .paint_window(
                &mut self.app,
                window,
                &mut self.services,
                self.bounds,
                &mut scene,
                1.0,
            )
            .unwrap();
        let current = &self.windows.publications[&self.current];
        assert!(!current.candidate.physical_geometry_pending);
        assert_eq!(
            current.candidate.frame.instances.len(),
            GEOMETRY_PATHS.len()
        );
        let rects = GEOMETRY_PATHS.map(|(role, path)| {
            let node = path.iter().fold(current.root, |node, &index| {
                current.candidate.tree.children_ref(node)[index]
            });
            let rect = current.candidate.tree.node_bounds(node).unwrap();
            assert!(
                rect.size.width.0 > 0.0 && rect.size.height.0 > 0.0,
                "{role}"
            );
            rect
        });
        assert_eq!(scene.text_blob_ids().len(), 2);
        assert!(
            scene
                .text_blob_ids()
                .iter()
                .all(|blob| self.services.live.contains(blob))
        );
        (rects, scene)
    }
}

fn assert_geometry_scene_matches(physical: &Scene, detached: &Scene) {
    assert_eq!(physical.ops_len(), detached.ops_len());
    // Only these five operations belong to this fixed fixture. Compare the actual ordered
    // recording directly; text resource handles are authenticated in their own namespaces.
    for (index, (actual, expected)) in physical.ops().iter().zip(detached.ops()).enumerate() {
        match (actual, expected) {
            (
                SceneOp::Quad {
                    order: actual_order,
                    rect: actual_rect,
                    background: actual_background,
                    border: actual_border,
                    border_paint: actual_border_paint,
                    corner_radii: actual_radii,
                },
                SceneOp::Quad {
                    order: expected_order,
                    rect: expected_rect,
                    background: expected_background,
                    border: expected_border,
                    border_paint: expected_border_paint,
                    corner_radii: expected_radii,
                },
            ) => assert_eq!(
                (
                    actual_order,
                    actual_rect,
                    actual_background,
                    actual_border,
                    actual_border_paint,
                    actual_radii,
                ),
                (
                    expected_order,
                    expected_rect,
                    expected_background,
                    expected_border,
                    expected_border_paint,
                    expected_radii,
                ),
                "quad op {index}"
            ),
            (
                SceneOp::Text {
                    order: actual_order,
                    origin: actual_origin,
                    paint: actual_paint,
                    outline: actual_outline,
                    shadow: actual_shadow,
                    ..
                },
                SceneOp::Text {
                    order: expected_order,
                    origin: expected_origin,
                    paint: expected_paint,
                    outline: expected_outline,
                    shadow: expected_shadow,
                    ..
                },
            ) => assert_eq!(
                (
                    actual_order,
                    actual_origin,
                    actual_paint,
                    actual_outline,
                    actual_shadow,
                ),
                (
                    expected_order,
                    expected_origin,
                    expected_paint,
                    expected_outline,
                    expected_shadow,
                ),
                "text op {index}"
            ),
            (SceneOp::PushClipRect { rect: actual }, SceneOp::PushClipRect { rect: expected }) => {
                assert_eq!(actual, expected, "rect clip op {index}");
            }
            (
                SceneOp::PushClipRRect {
                    rect: actual_rect,
                    corner_radii: actual_radii,
                },
                SceneOp::PushClipRRect {
                    rect: expected_rect,
                    corner_radii: expected_radii,
                },
            ) => assert_eq!(
                (actual_rect, actual_radii),
                (expected_rect, expected_radii),
                "rounded clip op {index}"
            ),
            (SceneOp::PopClip, SceneOp::PopClip) => {}
            _ => panic!("unexpected operation or paint order mismatch at op {index}"),
        }
    }
}

#[test]
fn fixed_physical_partial_geometry_and_chrome_match_the_detached_oracle_across_commits() {
    let mut physical = GeometryPublication::new();
    let mut detached = GeometryPublication::new();
    // Both sources first obtain ordinary solved geometry, passthrough state and live text.
    let (initial, initial_scene) = physical.layout_and_paint();
    let (oracle_initial, oracle_scene) = detached.layout_and_paint();
    assert_eq!(initial, oracle_initial);
    assert_geometry_scene_matches(&initial_scene, &oracle_scene);
    assert_eq!(initial[1].size, Size::new(Px(440.0), Px(132.0)));
    assert_eq!(initial[2].size, Size::new(Px(180.0), Px(96.0)));
    assert!(initial[6].origin.x.0 > initial[2].origin.x.0 + initial[2].size.width.0);

    for (commit, revision) in [1, 2, 2].into_iter().enumerate() {
        physical.commit_revision(revision, true);
        detached.commit_revision(revision, false);
        let (rects, scene) = physical.layout_and_paint();
        let (oracle_rects, oracle_scene) = detached.layout_and_paint();
        for (index, (role, _)) in GEOMETRY_PATHS.iter().enumerate() {
            assert_eq!(rects[index], oracle_rects[index], "{role}, commit {commit}");
        }
        assert_geometry_scene_matches(&scene, &oracle_scene);
        for index in [0, 1, 2, 3, 6, 7] {
            assert_eq!(
                rects[index], initial[index],
                "fixed outer/clean role {}",
                GEOMETRY_PATHS[index].0
            );
        }
        let expected = geometry_revision(revision);
        assert_eq!(
            rects[4].origin,
            Point::new(
                Px(rects[3].origin.x.0 + expected.padding_x),
                Px(rects[3].origin.y.0 + expected.padding_y),
            )
        );
        assert_ne!(rects[4].origin, initial[4].origin);
        assert_eq!(rects[4].size, Size::new(Px(112.0), Px(40.0)));
        assert_eq!(rects[5].origin, rects[4].origin);
        let quads = scene
            .ops()
            .iter()
            .filter_map(|op| match op {
                SceneOp::Quad {
                    rect,
                    background,
                    corner_radii,
                    ..
                } => Some((*rect, *background, *corner_radii)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut expected_quads: Vec<(Rect, PaintBindingV1, Corners)> = Vec::new();
        if let Some(background) = expected.background {
            expected_quads.push((
                rects[3],
                background.into(),
                Corners::all(Px(expected.radius)),
            ));
        }
        expected_quads.push((
            rects[4],
            Color::from_srgb_hex_rgb(0x90b0d0).into(),
            Corners::all(Px(0.0)),
        ));
        expected_quads.push((
            rects[6],
            Color::from_srgb_hex_rgb(0xd0d0d0).into(),
            Corners::all(Px(0.0)),
        ));
        assert_eq!(quads, expected_quads);
        let clips = scene
            .ops()
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    SceneOp::PushClipRect { .. } | SceneOp::PushClipRRect { .. }
                )
            })
            .collect::<Vec<_>>();
        if expected.clip {
            assert_eq!(clips.len(), 1);
            assert!(matches!(
                clips[0],
                SceneOp::PushClipRRect { rect, corner_radii }
                    if *rect == rects[3] && *corner_radii == Corners::all(Px(expected.radius))
            ));
        } else {
            assert!(clips.is_empty());
        }
        let text_paints = scene
            .ops()
            .iter()
            .filter_map(|op| match op {
                SceneOp::Text { paint, .. } => Some(*paint),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            text_paints,
            [
                PaintBindingV1::from(expected.foreground),
                PaintBindingV1::from(Color::from_srgb_hex_rgb(0x404040)),
            ]
        );
        for fixture in [&physical, &detached] {
            assert_eq!(
                fixture
                    .dirty
                    .read(&fixture.app, |view| view.renders.get())
                    .unwrap(),
                commit + 2
            );
        }
    }

    for fixture in [&mut physical, &mut detached] {
        let status = fixture
            .windows
            .shutdown(&mut fixture.app, &mut fixture.services)
            .unwrap();
        assert_eq!(status.closed_windows, 1);
        assert_eq!(status.retired_publications, 1);
        assert!(!status.recovery_required);
        assert!(fixture.services.live.is_empty());
        assert!(fixture.app.restart_reason().is_none());
    }
}
