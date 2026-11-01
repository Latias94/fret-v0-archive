use super::*;
use fret_core::scene::EffectStep;

#[test]
fn u28_new_input_nonempty_effect_pixels_match_ordered_scene() {
    let context = required_context();
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    renderer.set_intermediate_budget_bytes(u64::MAX);
    let (blob, _) = renderer.prepare(
        &TextInput::plain(
            "M",
            TextStyle {
                size: Px(20.0),
                ..Default::default()
            },
        ),
        TextConstraints::default(),
    );
    let red = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let blue = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let green = Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    let yellow = Color {
        r: 1.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let black = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    // Keep the nonempty steps and computation bounds from the existing effect fixtures.
    let blur = EffectStep::GaussianBlur {
        radius_px: Px(4.0),
        downsample: 2,
    };
    let adjust = EffectStep::ColorAdjust {
        saturation: 0.0,
        brightness: 1.0,
        contrast: 1.0,
    };
    for (name, mode, step, left, right, left_pixel, right_pixel) in [
        (
            "filter-content blur",
            EffectMode::FilterContent,
            blur,
            red,
            blue,
            [255, 0, 0, 255],
            [0, 0, 255, 255],
        ),
        (
            "backdrop blur",
            EffectMode::Backdrop,
            blur,
            white,
            black,
            [255; 4],
            [0, 0, 0, 255],
        ),
        (
            "backdrop color adjust",
            EffectMode::Backdrop,
            adjust,
            red,
            blue,
            [255, 0, 0, 255],
            [0, 0, 255, 255],
        ),
    ] {
        let chain = EffectChain::from_steps(&[step]);
        assert!(!chain.is_empty(), "{name}: exercise a real effect pass");
        let filter_content = matches!(mode, EffectMode::FilterContent);
        let mut effect_ops = Vec::new();
        if !filter_content {
            effect_ops.push(quad(rect(0.0, 0.0, 32.0, 64.0), left));
            effect_ops.push(quad(rect(32.0, 0.0, 32.0, 64.0), right));
        }
        effect_ops.push(SceneOp::PushEffect {
            bounds: rect(24.0, 0.0, 16.0, 64.0),
            mode,
            chain,
            quality: EffectQuality::Auto,
        });
        if filter_content {
            effect_ops.push(quad(rect(0.0, 0.0, 32.0, 64.0), left));
            effect_ops.push(quad(rect(32.0, 0.0, 32.0, 64.0), right));
        } else {
            effect_ops.push(quad(rect(26.0, 48.0, 12.0, 12.0), green));
        }
        effect_ops.push(SceneOp::PopEffect);
        if filter_content {
            effect_ops.push(quad(rect(26.0, 48.0, 12.0, 12.0), green));
        }

        let mut manifest = SceneChunkManifest::default();
        manifest.push(entry(
            &[
                quad(rect(0.0, 0.0, 64.0, 64.0), black),
                text(blob, 2.0, 20.0, white),
            ],
            8.0,
            8.0,
        ));
        manifest.push(entry(&effect_ops, 8.0, 8.0));
        manifest.push(entry(
            &[
                quad(rect(40.0, 0.0, 8.0, 8.0), yellow),
                text(blob, 2.0, 62.0, green),
            ],
            8.0,
            8.0,
        ));
        let actual = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("effect diagnostics");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1, "{name}");
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0, "{name}");
        assert_eq!(
            perf.render_scene_source_flat_compat_unsupported_frames, 0,
            "{name}",
        );
        assert_eq!(perf.scene_chunk_input_chunks, 3, "{name}");
        assert_eq!(
            perf.scene_chunk_input_fingerprint,
            manifest.fingerprint(),
            "{name}",
        );
        assert_fixture_encoding_cache(&renderer, &perf, 0, 1);
        assert!(perf.text_draw_calls > 0, "{name}: mixed text must draw");
        assert_eq!(
            perf.text_scene_resource_missing_glyph_resources, 0,
            "{name}"
        );
        let warm = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        assert_eq!(warm, actual, "{name}: warm effect pixels");
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("warm effect diagnostics");
        assert_fixture_encoding_cache(&renderer, &perf, 1, 0);

        // Author absolute positions independently of entry replay and its placement transform.
        let mut reference = Scene::default();
        reference.push(quad(rect(8.0, 8.0, 64.0, 64.0), black));
        reference.push(text(blob, 10.0, 28.0, white));
        if !filter_content {
            reference.push(quad(rect(8.0, 8.0, 32.0, 64.0), left));
            reference.push(quad(rect(40.0, 8.0, 32.0, 64.0), right));
        }
        reference.push(SceneOp::PushEffect {
            bounds: rect(32.0, 8.0, 16.0, 64.0),
            mode,
            chain,
            quality: EffectQuality::Auto,
        });
        if filter_content {
            reference.push(quad(rect(8.0, 8.0, 32.0, 64.0), left));
            reference.push(quad(rect(40.0, 8.0, 32.0, 64.0), right));
        } else {
            reference.push(quad(rect(34.0, 56.0, 12.0, 12.0), green));
        }
        reference.push(SceneOp::PopEffect);
        if filter_content {
            reference.push(quad(rect(34.0, 56.0, 12.0, 12.0), green));
        }
        reference.push(quad(rect(48.0, 8.0, 8.0, 8.0), yellow));
        reference.push(text(blob, 10.0, 70.0, green));
        let expected = render_rgba(
            &context,
            &mut renderer,
            RenderFrameSource::FlatCompat { scene: &reference },
        );
        assert_literal_encoding_route(&mut renderer);
        assert_eq!(actual, expected, "{name}: exact ordered flat reference");
        assert_eq!(pixel(&actual, 2, 2), [0; 4], "{name}: clear sentinel");
        assert_eq!(pixel(&actual, 80, 40), [0; 4], "{name}: outside content");
        assert_eq!(
            pixel(&actual, 16, 40),
            left_pixel,
            "{name}: unfiltered left",
        );
        assert_eq!(
            pixel(&actual, 64, 40),
            right_pixel,
            "{name}: unfiltered right",
        );
        assert_eq!(
            pixel(&actual, 40, 64),
            [0, 255, 0, 255],
            "{name}: foreground order",
        );
        assert_eq!(
            pixel(&actual, 52, 12),
            [255, 255, 0, 255],
            "{name}: following quad",
        );
        if matches!(step, EffectStep::ColorAdjust { .. }) {
            for x in [36, 44] {
                let p = pixel(&actual, x, 40);
                assert!(
                    p[0] > 40
                        && p[0] < 200
                        && p[0].abs_diff(p[1]) <= 2
                        && p[1].abs_diff(p[2]) <= 2
                        && p[3] == 255,
                    "{name}: both colored sides must desaturate inside bounds at x={x}: {p:?}",
                );
            }
        } else {
            let p = pixel(&actual, 40, 40);
            assert!(
                p[0] > 40 && p[0] < 245 && p[2] > 40 && p[2] < 245 && p[3] > 240,
                "{name}: the hard edge must visibly blur: {p:?}",
            );
            if filter_content {
                // Transparent blur/quad edges can expose the neutral underlay.
                assert!(
                    p[1] < p[0] && p[1] < p[2],
                    "{name}: blurred red/blue content must dominate the underlay: {p:?}",
                );
            } else {
                assert!(
                    p[0].abs_diff(p[1]) <= 2 && p[1].abs_diff(p[2]) <= 2,
                    "{name}: gray edge",
                );
            }
        }
        assert!(
            (54..70).any(|y| (10..28).any(|x| {
                let p = pixel(&actual, x, y);
                p[1] > 100 && p[0] < 180 && p[2] < 180 && p[3] > 240
            })),
            "{name}: following green text must remain visible",
        );
    }
    renderer.release(blob);
}

#[test]
fn u28_new_input_image_mask_switches_keep_mixed_draw_order() {
    let context = required_context();
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    // Complementary alpha images exercise actual resource/bind-group changes between scopes.
    let [(image_a, _uploaded_a), (image_b, _uploaded_b)] = [false, true].map(|left_opaque| {
        let mask = crate::SvgAlphaMask {
            size_px: (8, 8),
            alpha: (0..64)
                .map(|index| {
                    if (index % 8 < 4) == left_opaque {
                        255
                    } else {
                        0
                    }
                })
                .collect(),
        };
        let uploaded = crate::upload_alpha_mask(&context.device, &context.queue, &mask);
        let image = renderer.register_image(ImageDescriptor {
            view: uploaded.view.clone(),
            size: uploaded.size_px,
            format: wgpu::TextureFormat::R8Unorm,
            color_space: ImageColorSpace::Linear,
            alpha_mode: AlphaMode::Premultiplied,
        });
        (image, uploaded)
    });
    assert_ne!(image_a, image_b, "the scopes must select distinct images");
    let (blob, _) = renderer.prepare(
        &TextInput::plain(
            "M",
            TextStyle {
                size: Px(20.0),
                ..Default::default()
            },
        ),
        TextConstraints::default(),
    );
    let red = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let blue = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let green = Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    let yellow = Color {
        r: 1.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let mut manifest = SceneChunkManifest::default();
    manifest.push(entry(
        &[
            quad(rect(0.0, 0.0, 64.0, 64.0), blue),
            text(blob, 66.0, 22.0, white),
        ],
        8.0,
        8.0,
    ));
    manifest.push(entry(
        &[
            SceneOp::PushMask {
                bounds: rect(0.0, 0.0, 64.0, 64.0),
                mask: Mask::image(image_a, UvRect::FULL),
            },
            quad(rect(0.0, 0.0, 64.0, 32.0), red),
            text(blob, 6.0, 26.0, white),
            text(blob, 42.0, 26.0, white),
            SceneOp::PopMask,
        ],
        8.0,
        8.0,
    ));
    manifest.push(entry(
        &[
            quad(rect(24.0, 28.0, 24.0, 8.0), yellow),
            text(blob, 66.0, 40.0, white),
        ],
        8.0,
        8.0,
    ));
    manifest.push(entry(
        &[
            SceneOp::PushMask {
                bounds: rect(0.0, 0.0, 64.0, 64.0),
                mask: Mask::image(image_b, UvRect::FULL),
            },
            quad(rect(0.0, 32.0, 64.0, 32.0), green),
            text(blob, 6.0, 58.0, white),
            text(blob, 42.0, 58.0, white),
            SceneOp::PopMask,
        ],
        8.0,
        8.0,
    ));
    manifest.push(entry(
        &[
            quad(rect(48.0, 58.0, 8.0, 6.0), yellow),
            text(blob, 66.0, 58.0, white),
        ],
        8.0,
        8.0,
    ));
    let actual = render_rgba(&context, &mut renderer, manifest_source(&manifest));
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("image mask diagnostics");
    assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
    assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
    assert_eq!(perf.render_scene_source_flat_compat_unsupported_frames, 0);
    assert_eq!(perf.scene_chunk_input_chunks, 5);
    assert_eq!(perf.scene_chunk_input_fingerprint, manifest.fingerprint());
    assert_fixture_encoding_route(&renderer, &perf);
    assert!(perf.text_draw_calls > 0);
    assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
    let warm = render_rgba(&context, &mut renderer, manifest_source(&manifest));
    assert_eq!(warm, actual, "warm image-mask pixels");
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("warm image mask diagnostics");
    assert_fixture_encoding_cache(&renderer, &perf, 1, 0);

    let mut reference = Scene::default();
    reference.push(quad(rect(8.0, 8.0, 64.0, 64.0), blue));
    reference.push(text(blob, 74.0, 30.0, white));
    reference.push(SceneOp::PushMask {
        bounds: rect(8.0, 8.0, 64.0, 64.0),
        mask: Mask::image(image_a, UvRect::FULL),
    });
    reference.push(quad(rect(8.0, 8.0, 64.0, 32.0), red));
    reference.push(text(blob, 14.0, 34.0, white));
    reference.push(text(blob, 50.0, 34.0, white));
    reference.push(SceneOp::PopMask);
    reference.push(quad(rect(32.0, 36.0, 24.0, 8.0), yellow));
    reference.push(text(blob, 74.0, 48.0, white));
    reference.push(SceneOp::PushMask {
        bounds: rect(8.0, 8.0, 64.0, 64.0),
        mask: Mask::image(image_b, UvRect::FULL),
    });
    reference.push(quad(rect(8.0, 40.0, 64.0, 32.0), green));
    reference.push(text(blob, 14.0, 66.0, white));
    reference.push(text(blob, 50.0, 66.0, white));
    reference.push(SceneOp::PopMask);
    reference.push(quad(rect(56.0, 66.0, 8.0, 6.0), yellow));
    reference.push(text(blob, 74.0, 66.0, white));
    let expected = render_rgba(
        &context,
        &mut renderer,
        RenderFrameSource::FlatCompat { scene: &reference },
    );
    assert_literal_encoding_route(&mut renderer);
    assert_eq!(
        actual, expected,
        "mask switches must match the exact ordered flat scene",
    );
    for (x, y, expected) in [
        (2, 2, [0; 4]),
        (20, 12, [0, 0, 255, 255]),
        (60, 12, [255, 0, 0, 255]),
        (20, 44, [0, 255, 0, 255]),
        (60, 44, [0, 0, 255, 255]),
        (36, 38, [255, 255, 0, 255]),
        (44, 38, [255, 255, 0, 255]),
        (34, 42, [0, 255, 0, 255]),
        (50, 42, [255, 255, 0, 255]),
        (60, 69, [255, 255, 0, 255]),
    ] {
        assert_eq!(
            pixel(&actual, x, y),
            expected,
            "mask/order sample ({x}, {y})"
        );
    }
    assert!(
        (16..34).all(|y| (14..30).all(|x| pixel(&actual, x, y) == [0, 0, 255, 255])),
        "mask A must hide its left quad and text",
    );
    assert!(
        (50..64).all(|y| (50..68).all(|x| pixel(&actual, x, y) == [0, 0, 255, 255])),
        "mask B must hide its right quad and text",
    );
    for (x0, y0, y1, label) in [
        (50, 16, 34, "mask A visible text"),
        (14, 50, 64, "mask B visible text"),
        (74, 14, 30, "ordinary text before masks"),
        (74, 32, 48, "ordinary text between masks"),
        (74, 50, 66, "ordinary text after masks"),
    ] {
        assert!(
            (y0..y1).any(|y| (x0..x0 + 18).any(|x| {
                let p = pixel(&actual, x, y);
                p[0] > 120 && p[1] > 120 && p[2] > 120 && p[3] > 120
            })),
            "{label} must be visible",
        );
    }
    renderer.release(blob);
    assert!(renderer.unregister_image(image_a));
    assert!(renderer.unregister_image(image_b));
}
