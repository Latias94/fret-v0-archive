use super::*;
use fret_render::{
    RenderTargetAlphaMode, RenderTargetMetadata, RenderTargetOrientation, RenderTargetRotation,
};

#[test]
fn u28_new_input_viewport_metadata_updates_reencode_warm_ordered_pixels() {
    let context = required_context();
    let mut renderer = bundled_renderer(&context);
    let source_size = (8, 8);
    let source = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("U28 viewport straight-alpha quadrants"),
        size: wgpu::Extent3d {
            width: source_size.0,
            height: source_size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let rgba: Vec<u8> = (0..source_size.1)
        .flat_map(|y| {
            (0..source_size.0).flat_map(move |x| match (y < 4, x < 4) {
                (true, true) => [255, 0, 0, 128],
                (true, false) => [0, 255, 0, 128],
                (false, true) => [0, 0, 255, 128],
                (false, false) => [255, 255, 255, 128],
            })
        })
        .collect();
    context.queue.write_texture(
        source.as_image_copy(),
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(source_size.0 * 4),
            rows_per_image: Some(source_size.1),
        },
        source.size(),
    );
    let view = source.create_view(&Default::default());
    // Keep the same texture, view, dimensions, color space and target ID for every update.
    let descriptor = |metadata| RenderTargetDescriptor {
        view: view.clone(),
        size: source_size,
        format: FORMAT,
        color_space: RenderTargetColorSpace::Linear,
        metadata,
    };
    let straight = RenderTargetMetadata {
        alpha_mode: RenderTargetAlphaMode::Straight,
        ..Default::default()
    };
    let premultiplied = RenderTargetMetadata {
        alpha_mode: RenderTargetAlphaMode::Premultiplied,
        ..straight
    };
    let rotated = RenderTargetMetadata {
        orientation: RenderTargetOrientation {
            rotation: RenderTargetRotation::R180,
            mirror_x: false,
        },
        ..premultiplied
    };
    let mirrored = RenderTargetMetadata {
        orientation: RenderTargetOrientation {
            rotation: RenderTargetRotation::R0,
            mirror_x: true,
        },
        ..premultiplied
    };
    let target = renderer.register_render_target(descriptor(straight));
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
    let mut manifest = SceneChunkManifest::default();
    manifest.push(entry(&[quad(rect(0.0, 40.0, 72.0, 24.0), green)], 8.0, 8.0));
    manifest.push(entry(
        &[SceneOp::ViewportSurface {
            order: DrawOrder(0),
            rect: rect(0.0, 0.0, 64.0, 64.0),
            target,
            opacity: 1.0,
        }],
        8.0,
        8.0,
    ));
    manifest.push(entry(
        &[quad(rect(24.0, 24.0, 16.0, 16.0), yellow)],
        8.0,
        8.0,
    ));
    let fingerprint = manifest.fingerprint();
    // Final output encodes premultiplied linear RGB to sRGB; intentionally mislabelled
    // straight red is about 173 (not 255) at alpha 128 when sampled as premultiplied.
    let cases = [
        (
            "straight R0",
            straight,
            [128, 0, 0, 128],
            [0, 128, 0, 128],
            [0, 187, 188, 255],
        ),
        (
            "premultiplied R0",
            premultiplied,
            [173, 0, 0, 128],
            [0, 173, 0, 128],
            [0, 187, 255, 255],
        ),
        (
            "premultiplied R180",
            rotated,
            [173, 173, 173, 128],
            [0, 0, 173, 128],
            [0, 255, 0, 255],
        ),
        (
            "premultiplied mirror X",
            mirrored,
            [0, 173, 0, 128],
            [173, 0, 0, 128],
            [255; 4],
        ),
    ];
    let mut submitted = Vec::new();
    for (index, (name, metadata, top_left, top_right, covered_background)) in
        cases.iter().enumerate()
    {
        if index != 0 {
            assert!(
                renderer.update_render_target(target, descriptor(*metadata)),
                "{name}: update the same live target",
            );
        }
        // No flat render intervenes: each metadata change invalidates a warmed manifest.
        let actual = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("viewport metadata diagnostics");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1, "{name}");
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0, "{name}");
        assert_eq!(
            perf.render_scene_source_flat_compat_unsupported_frames, 0,
            "{name}",
        );
        assert_eq!(perf.scene_chunk_input_chunks, 3, "{name}");
        assert_eq!(perf.scene_chunk_input_fingerprint, fingerprint, "{name}");
        assert_eq!(perf.scene_encoding_cache_hits, 0, "{name}");
        assert_eq!(perf.scene_encoding_cache_misses, 1, "{name}: must reencode");
        assert_eq!(
            perf.scene_chunk_encoding_payload_chunks_encoded, 0,
            "{name}"
        );
        assert!(
            perf.viewport_draw_calls > 0,
            "{name}: the viewport must draw"
        );
        if index != 0 {
            assert_eq!(
                perf.scene_encoding_cache_miss_histogram
                    .render_targets_generation_changed,
                1,
                "{name}: target metadata must invalidate the cached encoding",
            );
            assert_eq!(
                perf.scene_encoding_cache_miss_histogram
                    .scene_fingerprint_changed,
                0,
                "{name}: the manifest itself is unchanged",
            );
            assert_ne!(
                submitted.last().expect("preceding metadata pixels"),
                &actual,
                "{name}: the metadata change must visibly affect manifest pixels",
            );
        }
        assert_eq!(pixel(&actual, 2, 2), [0; 4], "{name}: clear sentinel");
        assert_eq!(
            pixel(&actual, 76, 60),
            [0, 255, 0, 255],
            "{name}: ordinary background beyond the viewport",
        );
        assert_eq!(
            pixel(&actual, 40, 40),
            [255, 255, 0, 255],
            "{name}: the ordinary following quad must cover the viewport",
        );
        for (x, y, expected) in [
            (20, 20, top_left),
            (60, 20, top_right),
            (20, 60, covered_background),
        ] {
            let p = pixel(&actual, x, y);
            assert!(
                p.iter().zip(expected).all(|(&a, &b)| a.abs_diff(b) <= 2),
                "{name}: independent sample ({x}, {y}): {p:?}, expected {expected:?}",
            );
        }
        let warm = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        assert_eq!(warm, actual, "{name}: warm pixels");
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("warm viewport metadata diagnostics");
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1, "{name}");
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0, "{name}");
        assert_eq!(perf.scene_encoding_cache_hits, 1, "{name}: warmed encoding");
        assert_eq!(perf.scene_encoding_cache_misses, 0, "{name}");
        submitted.push(actual);
    }
    assert!(
        pixel(&submitted[1], 20, 20)[0] >= pixel(&submitted[0], 20, 20)[0].saturating_add(32),
        "changing alpha mode alone must brighten the same straight-alpha source",
    );

    // Only after the warm-update sequence, render an independent absolute-coordinate oracle.
    let mut reference = Scene::default();
    reference.push(quad(rect(8.0, 48.0, 72.0, 24.0), green));
    reference.push(SceneOp::ViewportSurface {
        order: DrawOrder(0),
        rect: rect(8.0, 8.0, 64.0, 64.0),
        target,
        opacity: 1.0,
    });
    reference.push(quad(rect(32.0, 32.0, 16.0, 16.0), yellow));
    for ((name, metadata, ..), actual) in cases.iter().zip(&submitted) {
        assert!(renderer.update_render_target(target, descriptor(*metadata)));
        let expected = render_rgba(
            &context,
            &mut renderer,
            RenderFrameSource::FlatCompat { scene: &reference },
        );
        assert_eq!(*actual, expected, "{name}: exact ordered flat reference");
    }
    assert!(renderer.unregister_render_target(target));
}
