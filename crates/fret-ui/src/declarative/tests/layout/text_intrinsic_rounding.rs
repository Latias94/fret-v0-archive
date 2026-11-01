#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::layout_constraints::{AvailableSpace, LayoutConstraints, LayoutSize};
    use fret_core::{TextBlobId, TextLineMetrics, TextWrap};
    use slotmap::SlotMap;

    const LABEL: &str = "Retained row 00004 — scene 1";
    const NATURAL_WIDTH: f32 = 191.56;
    const BULLET_WIDTH: f32 = 11.88;
    const LAST_GLYPH_WIDTH: f32 = 5.2876;
    const LINE_HEIGHT: f32 = 16.0;

    struct PreparedText {
        label: bool,
        metrics: TextMetrics,
        constraints: TextConstraints,
        last_glyph: Rect,
    }

    #[derive(Default)]
    struct FractionalTextService {
        blobs: SlotMap<TextBlobId, PreparedText>,
        label_prepares: usize,
    }

    impl TextService for FractionalTextService {
        fn prepare(
            &mut self,
            input: &fret_core::TextInput,
            constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            let label = input.text() == LABEL;
            assert!(label || input.text() == "●", "unexpected fixture text");
            self.label_prepares += usize::from(label);
            // Match the renderer's half-physical-pixel Word-wrap tolerance. The final
            // glyph moves to line two only when the actual prepared width requires it.
            let wrapped = label
                && constraints.wrap == TextWrap::Word
                && constraints.max_width.is_some_and(|width| {
                    (NATURAL_WIDTH - width.0) * constraints.scale_factor > 0.5
                });
            let width = if !label {
                BULLET_WIDTH
            } else if wrapped {
                constraints
                    .max_width
                    .expect("wrapped text has a finite width")
                    .0
                    .clamp(LAST_GLYPH_WIDTH, NATURAL_WIDTH - LAST_GLYPH_WIDTH)
            } else {
                NATURAL_WIDTH
            };
            let metrics = TextMetrics {
                size: Size::new(Px(width), Px(if wrapped { 32.0 } else { LINE_HEIGHT })),
                baseline: Px(12.0),
            };
            let last_glyph = Rect::new(
                Point::new(
                    Px(if wrapped {
                        0.0
                    } else {
                        width - LAST_GLYPH_WIDTH
                    }),
                    Px(if wrapped { LINE_HEIGHT } else { 0.0 }),
                ),
                Size::new(Px(LAST_GLYPH_WIDTH), Px(LINE_HEIGHT)),
            );
            let blob = self.blobs.insert(PreparedText {
                label,
                metrics,
                constraints,
                last_glyph,
            });
            (blob, metrics)
        }

        fn release(&mut self, blob: TextBlobId) {
            assert!(
                self.blobs.remove(blob).is_some(),
                "release a live text blob"
            );
        }

        fn selection_rects(
            &mut self,
            blob: TextBlobId,
            range: (usize, usize),
            out: &mut Vec<Rect>,
        ) {
            let prepared = self.blobs.get(blob).expect("selection uses a live blob");
            assert!(prepared.label, "only the terminal label glyph is queried");
            assert_eq!(range, (LABEL.len() - 1, LABEL.len()));
            out.push(prepared.last_glyph);
        }

        fn first_line_metrics(&mut self, blob: TextBlobId) -> Option<TextLineMetrics> {
            assert!(self.blobs.contains_key(blob));
            Some(TextLineMetrics {
                ascent: Px(12.0),
                descent: Px(4.0),
                line_height: Px(LINE_HEIGHT),
            })
        }
    }

    impl fret_core::PathService for FractionalTextService {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            panic!("the text fixture does not prepare paths")
        }

        fn release(&mut self, _path: fret_core::PathId) {
            panic!("the text fixture does not own paths")
        }
    }

    impl fret_core::SvgService for FractionalTextService {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            panic!("the text fixture does not register SVGs")
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            panic!("the text fixture does not own SVGs")
        }
    }

    impl fret_core::MaterialService for FractionalTextService {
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

    fn mount_fractional_row(
        ui: &mut UiTree,
        app: &mut TestHost,
        services: &mut FractionalTextService,
        bounds: Rect,
        label_width: Option<Px>,
    ) -> NodeId {
        let root = render_root(
            ui,
            app,
            services,
            AppWindowId::default(),
            bounds,
            "fractional-intrinsic-word-text",
            |cx| {
                let mut shell = crate::element::ContainerProps::default();
                // Keep the ordinary container Grid path used by the colored workload rows.
                shell.background = Some(Color::from_srgb_hex_rgb(0x293140));
                shell.layout.size.width = Length::Fill;
                shell.layout.size.height =
                    Length::Px(Px(if label_width.is_some() { 80.0 } else { 22.0 }));
                vec![cx.container(shell, |cx| {
                    vec![cx.row(crate::element::RowProps::default(), |cx| {
                        let mut label = crate::element::TextProps::new(LABEL);
                        if let Some(width) = label_width {
                            label.layout.size.width = Length::Px(width);
                        }
                        vec![cx.text("●"), cx.text_props(label)]
                    })]
                })]
            },
        );
        ui.set_root(root);
        let shell = ui.children(root)[0];
        let row = ui.children(shell)[0];
        assert_eq!(ui.children(row).len(), 2);
        ui.children(row)[1]
    }

    fn transformed_rect(transform: Transform2D, rect: Rect) -> Rect {
        assert_eq!(transform.a, 1.0, "the fixture uses translations only");
        assert_eq!(transform.d, 1.0);
        assert_eq!(transform.b, 0.0);
        assert_eq!(transform.c, 0.0);
        Rect::new(transform.apply_point(rect.origin), rect.size)
    }

    fn contains_rect(outer: Rect, inner: Rect) -> bool {
        const FLOAT_TOLERANCE: f32 = 0.0001;
        inner.origin.x.0 + FLOAT_TOLERANCE >= outer.origin.x.0
            && inner.origin.y.0 + FLOAT_TOLERANCE >= outer.origin.y.0
            && inner.origin.x.0 + inner.size.width.0
                <= outer.origin.x.0 + outer.size.width.0 + FLOAT_TOLERANCE
            && inner.origin.y.0 + inner.size.height.0
                <= outer.origin.y.0 + outer.size.height.0 + FLOAT_TOLERANCE
    }

    fn assert_painted_terminal_glyph(
        scene: &Scene,
        services: &mut FractionalTextService,
        label_bounds: Rect,
        expected_height: f32,
    ) {
        let mut transforms = vec![Transform2D::IDENTITY];
        let mut clips = Vec::new();
        let mut labels = 0;
        for op in scene.ops() {
            let transform = *transforms.last().expect("scene transform stack");
            match op {
                SceneOp::PushTransform { transform: local } => transforms.push(transform * *local),
                SceneOp::PopTransform => {
                    assert!(transforms.len() > 1);
                    transforms.pop();
                }
                SceneOp::PushClipRect { rect } | SceneOp::PushClipRRect { rect, .. } => {
                    clips.push(transformed_rect(transform, *rect));
                }
                SceneOp::PopClip => {
                    clips.pop().expect("balanced scene clip stack");
                }
                SceneOp::Text { text, origin, .. } => {
                    let prepared = services.blobs.get(*text).expect("paint uses a live blob");
                    if !prepared.label {
                        continue;
                    }
                    labels += 1;
                    let metrics = prepared.metrics;
                    let constraints = prepared.constraints;
                    let mut last_glyph = Vec::new();
                    services.selection_rects(
                        *text,
                        (LABEL.len() - 1, LABEL.len()),
                        &mut last_glyph,
                    );
                    assert_eq!(last_glyph.len(), 1);
                    let glyph = last_glyph[0];
                    let glyph = transformed_rect(
                        transform,
                        Rect::new(
                            Point::new(
                                Px(origin.x.0 + glyph.origin.x.0),
                                Px(origin.y.0 - metrics.baseline.0 + glyph.origin.y.0),
                            ),
                            glyph.size,
                        ),
                    );
                    assert!(
                        clips.iter().all(|clip| contains_rect(*clip, glyph)),
                        "the first painted terminal glyph must survive every scene clip: glyph={glyph:?}, clips={clips:?}, bounds={label_bounds:?}, prepared={metrics:?}, constraints={constraints:?}"
                    );
                    assert!(
                        contains_rect(label_bounds, glyph),
                        "the terminal glyph must fit its actual layout: glyph={glyph:?}, bounds={label_bounds:?}, prepared={metrics:?}, constraints={constraints:?}"
                    );
                    assert_eq!(metrics.size.height, Px(expected_height));
                }
                SceneOp::PushClipPath { .. } => panic!("the fixture has no path clips"),
                _ => {}
            }
        }
        assert_eq!(labels, 1, "paint the actual label exactly once");
        assert!(clips.is_empty());
        assert_eq!(transforms, [Transform2D::IDENTITY]);
    }

    #[test]
    fn intrinsic_word_text_survives_fractional_flex_edges_and_warm_measure_cache() {
        for scale in [1.0, 1.25] {
            let mut app = TestHost::new();
            let mut ui = UiTree::new();
            ui.set_window(AppWindowId::default());
            let mut services = FractionalTextService::default();
            let bounds = Rect::new(Point::default(), Size::new(Px(320.0), Px(80.0)));
            let label = mount_fractional_row(&mut ui, &mut app, &mut services, bounds, None);
            let intrinsic = LayoutConstraints::new(
                LayoutSize::new(None, None),
                LayoutSize::new(AvailableSpace::MaxContent, AvailableSpace::MaxContent),
            );
            let fresh = ui.measure_in(&mut app, &mut services, label, intrinsic, scale);
            let prepares = services.label_prepares;
            assert!(prepares > 0);
            // Change the height constraint to bypass full-constraint memoization while
            // preserving the Word-text width fingerprint and intrinsic width query.
            let changed_height = LayoutConstraints::new(
                LayoutSize::new(None, None),
                LayoutSize::new(
                    AvailableSpace::MaxContent,
                    AvailableSpace::Definite(Px(80.0)),
                ),
            );
            let cached = ui.measure_in(&mut app, &mut services, label, changed_height, scale);
            assert_eq!(services.label_prepares, prepares, "reuse the measured run");

            ui.layout_all(&mut app, &mut services, bounds, scale);
            let label_bounds = ui.node_bounds(label).expect("laid out label");
            assert_eq!(
                label_bounds.origin.x,
                Px(12.0),
                "real Flex layout must place the label after the fractional bullet"
            );
            let mut scene = Scene::default();
            ui.paint_all(&mut app, &mut services, bounds, &mut scene, scale);
            assert_painted_terminal_glyph(&scene, &mut services, label_bounds, LINE_HEIGHT);

            let expected = Px((NATURAL_WIDTH * scale).ceil() / scale);
            assert_eq!(fresh, Size::new(expected, Px(LINE_HEIGHT)));
            assert_eq!(cached, fresh, "cache hits preserve intrinsic allocation");
            assert!(label_bounds.size.width.0 + 0.0001 >= NATURAL_WIDTH);
            assert!(
                !ui.node_layout_invalidated(label),
                "a later repair frame must not supply the missing terminal glyph"
            );
        }
    }

    #[test]
    fn finite_word_text_constraints_still_wrap_and_allocate_both_lines() {
        let mut app = TestHost::new();
        let mut ui = UiTree::new();
        ui.set_window(AppWindowId::default());
        let mut services = FractionalTextService::default();
        let bounds = Rect::new(Point::default(), Size::new(Px(320.0), Px(80.0)));
        let label = mount_fractional_row(&mut ui, &mut app, &mut services, bounds, Some(Px(120.0)));
        for known_width in [None, Some(Px(120.0))] {
            let constraints = LayoutConstraints::new(
                LayoutSize::new(known_width, None),
                LayoutSize::new(
                    AvailableSpace::Definite(Px(120.0)),
                    AvailableSpace::MaxContent,
                ),
            );
            let measured = ui.measure_in(&mut app, &mut services, label, constraints, 1.0);
            assert_eq!(measured, Size::new(Px(120.0), Px(32.0)));
        }
        ui.layout_all(&mut app, &mut services, bounds, 1.0);
        let label_bounds = ui.node_bounds(label).expect("laid out constrained label");
        assert_eq!(label_bounds.size, Size::new(Px(120.0), Px(32.0)));
        let mut scene = Scene::default();
        ui.paint_all(&mut app, &mut services, bounds, &mut scene, 1.0);
        assert_painted_terminal_glyph(&scene, &mut services, label_bounds, 32.0);
        assert!(!ui.node_layout_invalidated(label));
    }
}
