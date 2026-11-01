//! Numerical layout and paint equivalence through the real physical publication transaction.

use super::*;

use crate::element::{ContainerProps, CrossAlign, FlexProps, LayoutStyle, Overflow, SpacingEdges};
use fret_core::scene::PaintBindingV1;
use fret_core::{
    Color, Corners, Edges, SceneOp, TextConstraints, TextInput, TextMetrics, TextStyle,
    TextStyleRefinement,
};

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

struct GeometryTextSample {
    text: Arc<str>,
    constraints: TextConstraints,
    style: TextStyle,
    metrics: TextMetrics,
}

#[derive(Default)]
struct GeometryServices {
    resources: TrackedServices,
    wrapped: bool,
    measured: Vec<GeometryTextSample>,
    prepared: Vec<(TextBlobId, GeometryTextSample)>,
}

impl GeometryServices {
    fn sample(input: &TextInput, constraints: TextConstraints) -> GeometryTextSample {
        let TextInput::Plain { text, style } = input else {
            panic!("geometry fixture contains only plain text");
        };
        let sf = constraints.scale_factor;
        let advance = (style.size.0 * 0.55 * sf).ceil() / sf;
        let longest = text
            .split_whitespace()
            .map(|word| word.chars().count() as f32 * advance)
            .fold(0.0, f32::max);
        let natural = text.chars().count() as f32 * advance;
        let width = constraints
            .max_width
            .map_or(natural, |width| natural.min(width.0.max(longest)));
        let mut lines = 1.0;
        let mut line_width = 0.0;
        for word in text.split_whitespace() {
            let word_width = word.chars().count() as f32 * advance;
            if line_width > 0.0 && line_width + advance + word_width > width {
                lines += 1.0;
                line_width = word_width;
            } else {
                line_width += word_width + if line_width > 0.0 { advance } else { 0.0 };
            }
        }
        let line_height = style.line_height.unwrap_or(Px(style.size.0 * 1.4)).0;
        GeometryTextSample {
            text: Arc::clone(text),
            constraints,
            style: style.clone(),
            metrics: TextMetrics {
                size: Size::new(Px(width), Px(line_height * lines)),
                baseline: style.size,
            },
        }
    }
}

impl fret_core::TextService for GeometryServices {
    fn prepare(
        &mut self,
        input: &TextInput,
        constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        let (blob, metrics) =
            fret_core::TextService::prepare(&mut self.resources, input, constraints);
        if !self.wrapped {
            return (blob, metrics);
        }
        let sample = Self::sample(input, constraints);
        let metrics = sample.metrics;
        self.prepared.push((blob, sample));
        (blob, metrics)
    }

    fn measure(&mut self, input: &TextInput, constraints: TextConstraints) -> TextMetrics {
        if !self.wrapped {
            return fret_core::TextService::measure(&mut self.resources, input, constraints);
        }
        let sample = Self::sample(input, constraints);
        let metrics = sample.metrics;
        self.measured.push(sample);
        metrics
    }

    fn release(&mut self, blob: TextBlobId) {
        fret_core::TextService::release(&mut self.resources, blob);
    }
}

impl fret_core::PathService for GeometryServices {
    fn prepare(
        &mut self,
        commands: &[fret_core::PathCommand],
        style: fret_core::PathStyle,
        constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        fret_core::PathService::prepare(&mut self.resources, commands, style, constraints)
    }

    fn release(&mut self, path: fret_core::PathId) {
        fret_core::PathService::release(&mut self.resources, path);
    }
}

impl fret_core::SvgService for GeometryServices {
    fn register_svg(&mut self, bytes: &[u8]) -> fret_core::SvgId {
        fret_core::SvgService::register_svg(&mut self.resources, bytes)
    }

    fn unregister_svg(&mut self, svg: fret_core::SvgId) -> bool {
        fret_core::SvgService::unregister_svg(&mut self.resources, svg)
    }
}

impl fret_core::MaterialService for GeometryServices {
    fn register_material(
        &mut self,
        desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        fret_core::MaterialService::register_material(&mut self.resources, desc)
    }

    fn unregister_material(&mut self, id: fret_core::MaterialId) -> bool {
        fret_core::MaterialService::unregister_material(&mut self.resources, id)
    }
}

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

struct GeometryChrome {
    revision: GeometryRevision,
    wrapped: bool,
}

impl IntoElement for GeometryChrome {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for GeometryChrome {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let revision = self.revision;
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
        let mut marker = ContainerProps {
            layout: geometry_layout(112.0, 40.0),
            background: Some(Color::from_srgb_hex_rgb(0x90b0d0)),
            ..Default::default()
        };
        let mut label = text("geometry dirty");
        if self.wrapped {
            marker.layout.size.width = Length::Fill;
            marker.layout.size.height = Length::Auto;
            label = TextProps::new(if revision.radius < 1.0 {
                "dirty words fit within their first narrow container"
            } else {
                "changed dirty words need a different number of wrapped lines"
            });
        }
        // Keep foreground as layout-transparent metadata at the same authored occurrence.
        let mut roots = Vec::new();
        cx.lower_current(
            ElementNode::new(ElementKind::Container(props))
                .child(ElementNode::new(ElementKind::Container(marker)).child(label)),
            &mut roots,
        );
        assert_eq!(roots.len(), 1);
        let mut root = roots.pop().unwrap().inherit_foreground(revision.foreground);
        if self.wrapped {
            root = root.inherit_text_style(TextStyleRefinement {
                size: Some(Px(12.0 + revision.radius)),
                line_height: Some(Px(18.0 + revision.radius)),
                ..Default::default()
            });
        }
        output.emit(root);
    }
}

struct GeometryView {
    revision: usize,
    renders: Cell<usize>,
    wrapped: bool,
}

impl View for GeometryView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let mut props = PressableProps {
            layout: geometry_layout(180.0, 96.0),
            ..Default::default()
        };
        if self.wrapped {
            props.layout.size.width = Length::Fraction(0.4);
            props.layout.size.height = Length::Fraction(0.4);
        }
        pressable(props)
            .on_activate(cx.listener(|_, _, _| Ok(ActivateOutcome::none())))
            .child(GeometryChrome {
                revision: geometry_revision(self.revision),
                wrapped: self.wrapped,
            })
    }
}

struct GeometryCleanView {
    renders: Cell<usize>,
    wrapped: bool,
}

impl View for GeometryCleanView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let mut props = ContainerProps {
            layout: geometry_layout(144.0, 64.0),
            padding: Edges::all(Px(6.0)).into(),
            background: Some(Color::from_srgb_hex_rgb(0xd0d0d0)),
            ..Default::default()
        };
        let mut label = text("geometry clean");
        if self.wrapped {
            props.layout.size.width = Length::Fill;
            props.layout.size.height = Length::Auto;
            props.layout.flex.shrink = 1.0;
            props.padding = SpacingEdges::default();
            label = TextProps::new(
                "clean words also wrap when the surrounding window becomes much narrower",
            );
        }
        label.color = Some(Color::from_srgb_hex_rgb(0x404040));
        ElementNode::new(ElementKind::Container(props)).child(label)
    }
}

struct GeometryRoot {
    dirty: Entity<GeometryView>,
    clean: Entity<GeometryCleanView>,
    renders: Cell<usize>,
    wrapped: bool,
}

impl View for GeometryRoot {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let mut props = FlexProps {
            layout: geometry_layout(440.0, 132.0),
            padding: Edges::all(Px(12.0)).into(),
            gap: Px(20.0).into(),
            align: CrossAlign::Start,
            ..Default::default()
        };
        if self.wrapped {
            props.layout.size.width = Length::Fill;
            props.layout.size.height = Length::Fill;
            props.padding = SpacingEdges::default();
            props.gap = Px(0.0).into();
        }
        ElementNode::new(ElementKind::Flex(props))
            .child(self.dirty.clone())
            .child(self.clean.clone())
    }
}

struct GeometryPublication {
    app: Application,
    windows: WindowUiRuntime,
    services: GeometryServices,
    reporters: Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    dirty: Entity<GeometryView>,
    clean: Entity<GeometryCleanView>,
    root: Entity<GeometryRoot>,
    scope: ScopeId,
    current: WindowPublicationId,
    bounds: Rect,
    scale_factor: f32,
    costs: WindowUiFrameCosts,
}

impl GeometryPublication {
    fn new() -> Self {
        Self::new_with_wrapping(false)
    }

    fn new_with_wrapping(wrapped: bool) -> Self {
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
                wrapped,
            })
            .unwrap();
        let clean = app
            .new_entity(GeometryCleanView {
                renders: Cell::new(0),
                wrapped,
            })
            .unwrap();
        let root = app
            .new_entity(GeometryRoot {
                dirty: dirty.clone(),
                clean: clean.clone(),
                renders: Cell::new(0),
                wrapped,
            })
            .unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(640.0), Px(480.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut services = GeometryServices {
            wrapped,
            ..Default::default()
        };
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
            scale_factor: 1.0,
            costs: WindowUiFrameCosts::default(),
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
        assert_eq!(
            self.clean
                .read(&self.app, |view| view.renders.get())
                .unwrap(),
            1
        );
        assert!(self.app.restart_reason().is_none());
    }

    fn layout_and_paint(&mut self) -> ([Rect; 8], Scene) {
        let rects = self.layout_only();
        let window = AppWindowId::default();
        let mut scene = Scene::default();
        self.windows
            .paint_window(
                &mut self.app,
                window,
                &mut self.services,
                self.bounds,
                &mut scene,
                self.scale_factor,
            )
            .unwrap();
        assert_eq!(scene.text_blob_ids().len(), 2);
        assert!(
            scene
                .text_blob_ids()
                .iter()
                .all(|blob| self.services.resources.live.contains(blob))
        );
        (rects, scene)
    }

    fn layout_only(&mut self) -> [Rect; 8] {
        let window = AppWindowId::default();
        self.app.advance_frame();
        self.costs = WindowUiFrameCosts::default();
        with_current_product_phase(
            &mut self.windows.publications,
            &mut self.app,
            self.windows.authority.as_ref().unwrap(),
            window,
            UiWindowExecutionPhase::Layout,
            Some(&mut self.costs),
            |tree, app, phase| {
                tree.layout_all_in_phase(
                    app,
                    &mut self.services,
                    phase,
                    self.bounds,
                    self.scale_factor,
                );
            },
        )
        .unwrap();
        self.windows
            .publications
            .get_mut(&self.current)
            .unwrap()
            .bounds = self.bounds;
        let current = &self.windows.publications[&self.current];
        assert!(!current.candidate.physical_geometry_pending);
        assert_eq!(
            current.candidate.frame.instances.len(),
            GEOMETRY_PATHS.len()
        );
        GEOMETRY_PATHS.map(|(role, path)| {
            let node = path.iter().fold(current.root, |node, &index| {
                current.candidate.tree.children_ref(node)[index]
            });
            let rect = current.candidate.tree.node_bounds(node).unwrap();
            assert!(
                rect.size.width.0 > 0.0 && rect.size.height.0 > 0.0,
                "{role}"
            );
            rect
        })
    }

    fn close(&mut self) {
        let status = self
            .windows
            .shutdown(&mut self.app, &mut self.services)
            .unwrap();
        assert_eq!(status.closed_windows, 1);
        assert_eq!(status.retired_publications, 1);
        assert!(!status.recovery_required);
        assert!(self.services.resources.live.is_empty());
        assert!(self.app.restart_reason().is_none());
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
            (
                SceneOp::PushTransform { transform: actual },
                SceneOp::PushTransform {
                    transform: expected,
                },
            ) => assert_eq!(actual, expected, "transform op {index}"),
            (SceneOp::PopTransform, SceneOp::PopTransform) => {}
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
        fixture.close();
    }
}

#[test]
fn sealed_wrapped_physical_handoff_revalidates_scale_before_first_layout() {
    let mut physical = GeometryPublication::new_with_wrapping(true);
    let mut detached = GeometryPublication::new_with_wrapping(true);
    let (initial, initial_scene) = physical.layout_and_paint();
    let (oracle_initial, oracle_scene) = detached.layout_and_paint();
    assert_eq!(initial, oracle_initial);
    assert_geometry_scene_matches(&initial_scene, &oracle_scene);
    assert!(initial[7].size.height.0 > 0.0);
    let clean_node = {
        let current = &physical.windows.publications[&physical.current];
        let row = current.candidate.tree.children_ref(current.root)[0];
        let clean = current.candidate.tree.children_ref(row)[1];
        current.candidate.tree.children_ref(clean)[0]
    };
    let identity = physical.windows.publications[&physical.current]
        .candidate
        .tree
        .fixed_physical_storage_identity_for_test(clean_node)
        .unwrap();
    physical.commit_revision(1, true);
    detached.commit_revision(1, false);
    let current = &physical.windows.publications[&physical.current];
    assert!(current.candidate.frame.data_proof().is_some());
    assert!(current.candidate.physical_geometry_pending);
    assert!(!current.candidate.tree.node_layout_invalidated(clean_node));
    assert_eq!(
        current
            .candidate
            .tree
            .fixed_physical_storage_identity_for_test(clean_node),
        Some(identity)
    );
    for fixture in [&mut physical, &mut detached] {
        fixture.bounds.size = Size::new(Px(320.0), Px(240.0));
        fixture.scale_factor = 2.0;
    }
    // Check solved bounds before paint can request a repair for underestimated height.
    let actual = physical.layout_only();
    let expected = detached.layout_only();
    assert_eq!(actual, expected);
    assert!(actual[7].size.height.0 > initial[7].size.height.0);
    let (_, scene) = physical.layout_and_paint();
    let (_, oracle_scene) = detached.layout_and_paint();
    assert_geometry_scene_matches(&scene, &oracle_scene);
    for fixture in [&mut physical, &mut detached] {
        fixture.close();
    }
}

#[test]
fn sealed_wrapped_physical_handoff_revokes_cached_resize_input_before_scale_round_trip() {
    check_cached_resize_scale_round_trip();
}

#[test]
fn sealed_wrapped_physical_handoff_revokes_bucketed_resize_input() {
    let mut config = crate::runtime_config::ui_runtime_config().clone();
    config.text_wrap_width_bucket_px = 32;
    let _config = crate::runtime_config::scoped_ui_runtime_config_test_override(config);
    check_cached_resize_scale_round_trip();
}

fn check_cached_resize_scale_round_trip() {
    let mut physical = GeometryPublication::new_with_wrapping(true);
    let mut detached = GeometryPublication::new_with_wrapping(true);
    let (initial, _) = physical.layout_and_paint();
    assert_eq!(initial, detached.layout_only());
    let clean_node = {
        let current = &physical.windows.publications[&physical.current];
        let row = current.candidate.tree.children_ref(current.root)[0];
        let clean = current.candidate.tree.children_ref(row)[1];
        let text = current.candidate.tree.children_ref(clean)[0];
        assert!(
            !current
                .candidate
                .tree
                .node_subtree_layout_dirty(current.root)
        );
        text
    };
    let identity = physical.windows.publications[&physical.current]
        .candidate
        .tree
        .fixed_physical_storage_identity_for_test(clean_node)
        .unwrap();
    let prepared_before = physical.services.prepared.len();
    for fixture in [&mut physical, &mut detached] {
        fixture.bounds.size = Size::new(Px(320.0), Px(240.0));
        fixture.scale_factor = 2.0;
    }
    let resized = physical.layout_only();
    let oracle_resized = detached.layout_only();
    assert_eq!(resized, oracle_resized);
    let current = &physical.windows.publications[&physical.current];
    assert!(current.candidate.tree.interactive_resize_active());
    assert!(
        !current
            .candidate
            .tree
            .node_subtree_layout_dirty(current.root)
    );
    assert_eq!(
        current
            .candidate
            .tree
            .fixed_physical_storage_identity_for_test(clean_node),
        Some(identity)
    );
    assert!(
        physical.services.prepared[prepared_before..]
            .iter()
            .any(|(_, sample)| sample.text.starts_with("clean words")
                && sample.constraints.scale_factor == 2.0)
    );
    physical.commit_revision(1, true);
    detached.commit_revision(1, false);
    let current = &physical.windows.publications[&physical.current];
    assert!(!current.candidate.tree.interactive_resize_active());
    assert!(!current.candidate.tree.node_layout_invalidated(clean_node));
    assert_eq!(
        current
            .candidate
            .tree
            .fixed_physical_storage_identity_for_test(clean_node),
        Some(identity)
    );
    for fixture in [&mut physical, &mut detached] {
        fixture.bounds.size = Size::new(Px(640.0), Px(480.0));
        fixture.scale_factor = 1.0;
    }
    // B's cached physical constraints equal A's, so a stale A label must not authorize B's size.
    let actual = physical.layout_only();
    let expected = detached.layout_only();
    assert_eq!(actual, expected);
    assert_eq!(actual[7], initial[7]);
    for fixture in [&mut physical, &mut detached] {
        fixture.close();
    }
}

#[test]
fn sealed_wrapped_physical_local_updates_preserve_clean_measurements_and_geometry() {
    let mut physical = GeometryPublication::new_with_wrapping(true);
    let mut detached = GeometryPublication::new_with_wrapping(true);
    assert_eq!(physical.layout_only(), detached.layout_only());
    let (initial, initial_scene) = physical.layout_and_paint();
    let (_, oracle_scene) = detached.layout_and_paint();
    assert_geometry_scene_matches(&initial_scene, &oracle_scene);
    for revision in [1, 2, 2] {
        physical.services.measured.clear();
        detached.services.measured.clear();
        let physical_prepared = physical.services.prepared.len();
        let detached_prepared = detached.services.prepared.len();
        physical.commit_revision(revision, true);
        detached.commit_revision(revision, false);
        let (actual, scene) = physical.layout_and_paint();
        let (expected, oracle_scene) = detached.layout_and_paint();
        assert_eq!(actual, expected);
        assert_eq!(actual[7], initial[7]);
        assert_geometry_scene_matches(&scene, &oracle_scene);
        assert!(
            physical
                .services
                .measured
                .iter()
                .any(|sample| sample.text.starts_with("changed dirty"))
                || physical.services.prepared[physical_prepared..]
                    .iter()
                    .any(|(_, sample)| sample.text.starts_with("changed dirty"))
        );
        assert!(
            !physical
                .services
                .measured
                .iter()
                .any(|sample| sample.text.starts_with("clean words")),
            "an unchanged wrapping sibling must retain its Taffy measurements"
        );
        assert!(
            !physical.services.prepared[physical_prepared..]
                .iter()
                .any(|(_, sample)| sample.text.starts_with("clean words")),
            "an unchanged wrapping sibling must retain its prepared text"
        );
        assert!(
            detached
                .services
                .measured
                .iter()
                .any(|sample| sample.text.starts_with("clean words"))
                || detached.services.prepared[detached_prepared..]
                    .iter()
                    .any(|(_, sample)| sample.text.starts_with("clean words"))
        );
        assert!(
            physical.costs.node_work.measure_performed < detached.costs.node_work.measure_performed,
            "physical {:?}, detached {:?}",
            physical.costs.node_work,
            detached.costs.node_work
        );
        for blob in scene.text_blob_ids() {
            let (_, sample) = physical
                .services
                .prepared
                .iter()
                .find(|(prepared, _)| prepared == blob)
                .unwrap();
            let index = if sample.text.starts_with("clean") {
                7
            } else {
                5
            };
            assert_eq!(sample.constraints.wrap, TextWrap::Word);
            assert_eq!(sample.constraints.max_width, Some(actual[index].size.width));
            assert_eq!(sample.metrics.size.height, actual[index].size.height);
            assert_eq!(
                sample.style.size,
                if index == 7 {
                    crate::text_props::default_text_style(
                        crate::Theme::framework_default().snapshot(),
                    )
                    .size
                } else {
                    Px(12.0 + geometry_revision(revision).radius)
                }
            );
        }
    }
    for fixture in [&mut physical, &mut detached] {
        fixture.close();
    }
}

#[test]
fn sealed_wrapped_physical_layout_revalidates_width_and_scoped_environment() {
    use crate::environment::{TEXT_FONT_STACK, THEME};
    use crate::theme::{Theme, ThemeConfig};
    use fret_runtime::TextFontStackKey;

    let mut physical = GeometryPublication::new_with_wrapping(true);
    let mut detached = GeometryPublication::new_with_wrapping(true);
    let (initial, _) = physical.layout_and_paint();
    assert_eq!(initial, detached.layout_only());
    physical.commit_revision(1, true);
    detached.commit_revision(1, false);
    for width in [320.0, 900.0, 640.0] {
        for fixture in [&mut physical, &mut detached] {
            fixture.bounds.size.width = Px(width);
        }
        let (actual, scene) = physical.layout_and_paint();
        let (expected, oracle_scene) = detached.layout_and_paint();
        assert_eq!(actual, expected, "window width {width}");
        assert_geometry_scene_matches(&scene, &oracle_scene);
        if width == 320.0 {
            assert!(actual[7].size.height.0 > initial[7].size.height.0);
        }
    }
    let mut theme = Theme::framework_default();
    theme.apply_config(&ThemeConfig {
        name: "wrapped resource replacement".to_owned(),
        metrics: HashMap::from([
            ("font.size".to_owned(), 23.0),
            ("font.line_height".to_owned(), 31.0),
        ]),
        ..ThemeConfig::default()
    });
    for replace_same_values in [false, true] {
        for fixture in [&mut physical, &mut detached] {
            let old_key = fixture.windows.publications[&fixture.current]
                .candidate
                .frame
                .environment
                .as_ref()
                .unwrap()
                .cache_key();
            if replace_same_values {
                fixture.app.remove_resource(fixture.scope, THEME).unwrap();
                fixture
                    .app
                    .remove_resource(fixture.scope, TEXT_FONT_STACK)
                    .unwrap();
            }
            fixture
                .app
                .provide_resource(fixture.scope, THEME, theme.clone())
                .unwrap();
            fixture
                .app
                .provide_resource(fixture.scope, TEXT_FONT_STACK, TextFontStackKey(42))
                .unwrap();
            assert!(matches!(
                fixture.windows.layout_window(
                    &mut fixture.app,
                    AppWindowId::default(),
                    &mut fixture.services,
                    fixture.bounds,
                    fixture.scale_factor,
                ),
                Err(AuthoringError::StaleWindowEnvironment { .. })
            ));
            fixture.services.measured.clear();
            let prepared_before = fixture.services.prepared.len();
            fixture.current = publish_window_into(
                &mut fixture.windows.publications,
                Some(&mut fixture.reporters),
                &mut fixture.windows.placement_authoring_routes,
                &mut fixture.app,
                &mut fixture.services,
                fixture.windows.authority.as_ref(),
                AppWindowId::default(),
                fixture.bounds,
                GEOMETRY_ROOT_NAME,
                None,
                fixture.root.clone(),
            )
            .unwrap();
            let new_environment = fixture.windows.publications[&fixture.current]
                .candidate
                .frame
                .environment
                .as_ref()
                .unwrap();
            assert_ne!(old_key, new_environment.cache_key());
            assert_eq!(new_environment.font_stack_key(), 42);
            let (rects, scene) = fixture.layout_and_paint();
            assert!(fixture.services.prepared.len() > prepared_before);
            let clean_blob = scene.text_blob_ids().iter().find(|blob| {
                fixture.services.prepared.iter().any(|(prepared, sample)| {
                    prepared == *blob && sample.text.starts_with("clean words")
                })
            });
            let (_, sample) = fixture
                .services
                .prepared
                .iter()
                .find(|(blob, _)| Some(blob) == clean_blob)
                .unwrap();
            assert_eq!(sample.style.size, Px(23.0));
            assert_eq!(sample.style.line_height, Some(Px(31.0)));
            assert_eq!(sample.metrics.size.height, rects[7].size.height);
        }
        let (actual, scene) = physical.layout_and_paint();
        let (expected, oracle_scene) = detached.layout_and_paint();
        assert_eq!(actual, expected);
        assert_geometry_scene_matches(&scene, &oracle_scene);
    }
    for fixture in [&mut physical, &mut detached] {
        fixture.close();
    }
}

#[test]
fn sealed_wrapped_physical_text_keeps_paint_growth_repair() {
    let mut physical = GeometryPublication::new_with_wrapping(true);
    let mut detached = GeometryPublication::new_with_wrapping(true);
    physical.layout_and_paint();
    detached.layout_and_paint();
    physical.commit_revision(1, true);
    detached.commit_revision(1, false);
    let (expected, _) = detached.layout_and_paint();
    assert_eq!(physical.layout_only(), expected);
    for fixture in [&mut physical, &mut detached] {
        let current = &fixture.windows.publications[&fixture.current];
        let row = current.candidate.tree.children_ref(current.root)[0];
        let clean = current.candidate.tree.children_ref(row)[1];
        let text = current.candidate.tree.children_ref(clean)[0];
        assert!(!current.candidate.tree.node_layout_invalidated(text));
        let mut narrow = expected[7];
        narrow.size.width = Px(narrow.size.width.0 / 2.0);
        let mut scene = Scene::default();
        with_current_product_phase(
            &mut fixture.windows.publications,
            &mut fixture.app,
            fixture.windows.authority.as_ref().unwrap(),
            AppWindowId::default(),
            UiWindowExecutionPhase::Paint,
            None,
            |tree, app, phase| {
                tree.paint_in_phase(
                    app,
                    &mut fixture.services,
                    phase,
                    text,
                    narrow,
                    &mut scene,
                    fixture.scale_factor,
                );
            },
        )
        .unwrap();
        assert!(
            fixture.windows.publications[&fixture.current]
                .candidate
                .tree
                .node_layout_invalidated(text),
            "paint preparation with a taller wrapped result must still dirty Layout"
        );
        let (repaired, _) = fixture.layout_and_paint();
        assert_eq!(repaired, expected);
        assert!(
            !fixture.windows.publications[&fixture.current]
                .candidate
                .tree
                .node_layout_invalidated(text)
        );
    }
    for fixture in [&mut physical, &mut detached] {
        fixture.close();
    }
}
