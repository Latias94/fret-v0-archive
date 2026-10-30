use fret_core::geometry::{Corners, Edges, Point, Px, Rect, Size, Transform2D};
use fret_core::scene::{Color, DrawOrder, EffectQuality, Paint, Scene, SceneOp, TextOutlineV1};
use fret_core::{
    FrameId, TextConstraints, TextInput, TextPaintStyle, TextService, TextSpan, TextStyle,
};
use fret_render_wgpu::{Renderer, TextFontFamilyConfig, WgpuContext};

mod support;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Boundary {
    None,
    Quad,
    BackdropSource,
    Clip,
}

fn push_label(
    scene: &mut Scene,
    blob: fret_core::TextBlobId,
    index: u32,
    outlined: bool,
    spacing: f32,
) {
    scene.push(SceneOp::Text {
        order: DrawOrder(index * 2),
        origin: Point::new(
            Px(4.0 + (index % 10) as f32 * spacing),
            Px(18.0 + (index / 10) as f32 * spacing),
        ),
        text: blob,
        paint: Paint::Solid(Color {
            r: (index % 3) as f32 * 0.4 + 0.1,
            g: (index % 5) as f32 * 0.2 + 0.1,
            b: (index % 7) as f32 * 0.1 + 0.2,
            a: 0.8,
        })
        .into(),
        outline: outlined.then_some(TextOutlineV1 {
            width_px: Px(1.0 + (index % 2) as f32),
            paint: Paint::Solid(Color::from_srgb_hex_rgb(0x8844dd)).into(),
        }),
        shadow: None,
    });
}

fn labels(
    blob: fret_core::TextBlobId,
    outlined: bool,
    boundary: Boundary,
    spacing: f32,
    reference: bool,
) -> Scene {
    let mut scene = Scene::default();
    scene.push(SceneOp::PushClipRect {
        rect: Rect::new(
            Point::new(Px(3.0), Px(2.0)),
            Size::new(Px(207.0), Px(207.0)),
        ),
    });
    for index in 0..100 {
        if index == 50 {
            match boundary {
                Boundary::None => {}
                Boundary::Quad => scene.push(SceneOp::Quad {
                    order: DrawOrder(99),
                    rect: Rect::new(
                        Point::new(Px(0.0), Px(80.0)),
                        Size::new(Px(224.0), Px(32.0)),
                    ),
                    background: Color {
                        r: 0.2,
                        g: 0.5,
                        b: 0.8,
                        a: 0.4,
                    }
                    .into(),
                    border: Edges::all(Px(0.0)),
                    border_paint: Color::TRANSPARENT.into(),
                    corner_radii: Corners::all(Px(0.0)),
                }),
                Boundary::BackdropSource => scene.push(SceneOp::PushBackdropSourceGroupV1 {
                    bounds: Rect::new(Point::default(), Size::new(Px(224.0), Px(224.0))),
                    pyramid: None,
                    quality: EffectQuality::Auto,
                }),
                Boundary::Clip => scene.push(SceneOp::PushClipRect {
                    rect: Rect::new(
                        Point::new(Px(12.0), Px(0.0)),
                        Size::new(Px(180.0), Px(208.0)),
                    ),
                }),
            }
        }
        if reference {
            // Identity scopes keep ordered pixels while forcing distinct uniform snapshots.
            scene.push(SceneOp::PushTransform {
                transform: Transform2D::IDENTITY,
            });
        }
        push_label(&mut scene, blob, index, outlined, spacing);
        if reference {
            scene.push(SceneOp::PopTransform);
        }
    }
    match boundary {
        Boundary::BackdropSource => scene.push(SceneOp::PopBackdropSourceGroup),
        Boundary::Clip => scene.push(SceneOp::PopClip),
        Boundary::None | Boundary::Quad => {}
    }
    scene.push(SceneOp::PopClip);
    scene
}

#[test]
fn compatible_visible_text_batches_keep_varied_paints_outlines_and_ordered_pixels() {
    // This binary has one test; set the process font policy before creating any renderer.
    unsafe {
        std::env::set_var("FRET_TEXT_SYSTEM_FONTS", "0");
    }
    let context = pollster::block_on(WgpuContext::new())
        .expect("a real adapter is required; missing GPU is not a passing conformance result");
    eprintln!("U28 text-batch adapter: {:?}", context.adapter.get_info());
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    assert_eq!(
        renderer.add_fonts(fret_fonts::test_support::face_blobs(
            fret_fonts::default_profile().faces.iter()
        )),
        fret_fonts::default_profile().faces.len(),
    );
    renderer.set_text_font_families(&TextFontFamilyConfig {
        ui_sans: vec!["Inter".to_string()],
        ..Default::default()
    });
    assert!(
        !renderer
            .text_fallback_policy_snapshot(FrameId(1))
            .system_fonts_enabled
    );
    renderer.set_perf_enabled(true);
    let (blob, _) = renderer.prepare(
        &TextInput::plain(
            "A",
            TextStyle {
                size: Px(12.0),
                ..Default::default()
            },
        ),
        TextConstraints::default(),
    );
    let (palette_blob, _) = renderer.prepare(
        &TextInput::attributed(
            "AB",
            TextStyle {
                size: Px(12.0),
                ..Default::default()
            },
            vec![
                TextSpan {
                    len: 1,
                    paint: TextPaintStyle {
                        fg: Some(Color::from_srgb_hex_rgb(0xdd4422)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                TextSpan {
                    len: 1,
                    paint: TextPaintStyle {
                        fg: Some(Color::from_srgb_hex_rgb(0x44dd88)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ],
        ),
        TextConstraints::default(),
    );
    for (sample_blob, outlined, boundary, spacing) in [
        (blob, false, Boundary::None, 20.0),
        (blob, true, Boundary::None, 20.0),
        (blob, false, Boundary::Quad, 20.0),
        (blob, false, Boundary::BackdropSource, 20.0),
        (blob, false, Boundary::Clip, 20.0),
        (palette_blob, false, Boundary::None, 20.0),
        (palette_blob, true, Boundary::None, 20.0),
        (blob, false, Boundary::None, 0.0),
    ] {
        let reference = labels(sample_blob, outlined, boundary, spacing, true);
        let expected =
            support::render_scene_rgba8(&context, &mut renderer, &reference, (224, 224), 1.0);
        let reference_perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("reference diagnostics");
        if boundary == Boundary::Clip {
            assert!((90..=100).contains(&reference_perf.text_draw_calls));
        } else {
            assert_eq!(reference_perf.text_draw_calls, 100);
        }
        let compact = labels(sample_blob, outlined, boundary, spacing, false);
        let actual =
            support::render_scene_rgba8(&context, &mut renderer, &compact, (224, 224), 1.0);
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("batch diagnostics");
        eprintln!(
            "blob={sample_blob:?} outlined={outlined} boundary={boundary:?} spacing={spacing}: reference_text_draws={} batched_text_draws={}",
            reference_perf.text_draw_calls, perf.text_draw_calls
        );
        assert!(actual.chunks_exact(4).any(|pixel| pixel[3] > 0));
        assert_eq!(support::pixel_rgba(&actual, 224, 0, 0), [0; 4]);
        assert_eq!(
            actual, expected,
            "ordered pixels: outline={outlined}, boundary={boundary:?}, spacing={spacing}"
        );
        assert_eq!(
            perf.text_draw_calls,
            if boundary == Boundary::None { 1 } else { 2 }
        );
    }
    renderer.release(blob);
    renderer.release(palette_blob);
}
