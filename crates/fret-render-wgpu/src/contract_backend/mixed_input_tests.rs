//! Required-adapter renderer input tests. These submit offscreen work, without a native surface.

#[path = "mixed_effect_tests.rs"]
mod mixed_effect_tests;
#[path = "mixed_viewport_tests.rs"]
mod mixed_viewport_tests;

use super::{clear_color, source_selection};
use crate::{
    ImageDescriptor, RenderSceneParams, RenderTargetColorSpace, RenderTargetDescriptor, Renderer,
    TextFontFamilyConfig, WgpuContext,
};
use fret_core::scene::{ImageSamplingHint, Mask};
use fret_core::{
    AlphaMode, BlendMode, Color, CompositeGroupDesc, Corners, DrawOrder, Edges, EffectChain,
    EffectMode, EffectQuality, FillStyle, FrameId, ImageColorSpace, PathCommand, PathConstraints,
    PathStyle, Point, Px, Rect, Scene, SceneChunk, SceneChunkManifest, SceneChunkManifestEntry,
    SceneOp, Size, SvgFit, SvgService, TextBlobId, TextConstraints, TextInput, TextService,
    TextStyle, UvRect,
};
use fret_render::{
    ClearColor, RenderFrame, RenderFrameId, RenderFrameSource, SurfaceBindingGeneration,
    SurfaceCoordinates, SurfaceMetrics, SurfaceTargetGeneration, SurfaceTargetId,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, mpsc};

const SIZE: (u32, u32) = (96, 80);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GREEN_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect width="12" height="12" fill="#00ff00"/></svg>"##;

fn required_context() -> WgpuContext {
    // The fixed-font evidence run sets FRET_TEXT_SYSTEM_FONTS=0 in its parent process.
    // Ordinary library tests also run with system fonts; neither path mutates shared env.
    let backends = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::PRIMARY
    };
    let context = pollster::block_on(WgpuContext::new_with_backends(backends))
        .expect("U28 new-input pixels require a working hardware adapter and device");
    let info = context.adapter.get_info();
    eprintln!("U28 new-input offscreen adapter: {info:?}");
    #[cfg(target_os = "macos")]
    assert_eq!(info.backend, wgpu::Backend::Metal);
    assert!(
        matches!(
            info.device_type,
            wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
        ),
        "a software/CPU or unidentified adapter is not hardware pixel evidence: {info:?}",
    );
    context
}

fn bundled_renderer(context: &WgpuContext) -> Renderer {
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
    eprintln!(
        "U28 new-input system font policy: {}",
        renderer
            .text_fallback_policy_snapshot(FrameId(1))
            .system_fonts_enabled
    );
    renderer.set_perf_enabled(true);
    renderer
}

fn configure_fixture_renderer(renderer: &mut Renderer) {
    static DIRECT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let direct = *DIRECT.get_or_init(
        || match std::env::var("FRET_U28_DIRECT_COMPACT_REFERENCE") {
            Ok(value) if value == "0" => false,
            Ok(value) if value == "1" => true,
            Err(std::env::VarError::NotPresent) => false,
            value => panic!("FRET_U28_DIRECT_COMPACT_REFERENCE must be 0 or 1: {value:?}"),
        },
    );
    #[cfg(feature = "scene-encoding-reference")]
    {
        assert!(!renderer.direct_compact_reference_enabled());
        if direct {
            assert!(renderer.enable_direct_compact_reference());
        }
        assert_eq!(renderer.direct_compact_reference_enabled(), direct);
    }
    #[cfg(not(feature = "scene-encoding-reference"))]
    {
        let _ = renderer;
        assert!(
            !direct,
            "direct fixture mode requires scene-encoding-reference"
        );
    }
    eprintln!("U28 manifest fixture direct compact reference: {direct}");
}

fn fixture_is_direct(renderer: &Renderer) -> bool {
    #[cfg(feature = "scene-encoding-reference")]
    {
        renderer.direct_compact_reference_enabled()
    }
    #[cfg(not(feature = "scene-encoding-reference"))]
    {
        let _ = renderer;
        false
    }
}

fn assert_fixture_encoding_route(renderer: &Renderer, perf: &crate::RenderPerfSnapshot) {
    #[cfg(feature = "scene-encoding-reference")]
    {
        let boundaries = [
            perf.scene_encoding_direct_frames,
            perf.scene_encoding_full_encode_calls,
            perf.scene_encoding_context_builds,
            perf.scene_encoding_key_builds,
            perf.scene_encoding_fragment_maintenance_calls,
            perf.scene_encoding_payload_alignment_calls,
            perf.scene_encoding_reusable_stores,
        ];
        if fixture_is_direct(renderer) {
            assert_eq!(boundaries, [1, 1, 0, 0, 0, 0, 0]);
            assert_eq!(perf.scene_encoding_cache_hits, 0);
            assert_eq!(perf.scene_encoding_cache_misses, 0);
            assert_eq!(perf.scene_encoding_cache_last_miss_reasons, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_entries, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_hits, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_misses, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_stale_entries, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_context_fingerprint, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_cache_hits, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_cache_misses, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_chunks_encoded, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_entries_live, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_bytes_estimate, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_plan_candidate_segments, 0);
            assert_eq!(
                perf.scene_chunk_encoding_payload_reassembly_dry_run_candidates,
                0
            );
            assert_eq!(perf.geometry_upload.resident_stream_candidates, 0);
            assert_eq!(perf.geometry_upload.resident_stream_hits, 0);
        } else {
            assert_eq!(boundaries[0], 0);
            assert_eq!(&boundaries[2..], &[1, 1, 1, 1, 1]);
        }
    }
    #[cfg(not(feature = "scene-encoding-reference"))]
    let _ = (renderer, perf);
}

fn assert_fixture_encoding_cache(
    renderer: &Renderer,
    perf: &crate::RenderPerfSnapshot,
    current_hits: u64,
    current_misses: u64,
) {
    assert_fixture_encoding_route(renderer, perf);
    if !fixture_is_direct(renderer) {
        assert_eq!(perf.scene_encoding_cache_hits, current_hits);
        assert_eq!(perf.scene_encoding_cache_misses, current_misses);
    }
}

fn assert_literal_encoding_route(renderer: &mut Renderer) {
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("completed literal frame diagnostics");
    assert_eq!(perf.render_scene_source_chunk_manifest_frames, 0);
    assert_eq!(perf.render_scene_source_flat_compat_frames, 1);
    assert_fixture_encoding_route(renderer, &perf);
    if fixture_is_direct(renderer) {
        assert!(perf.encode_scene_quad_ops > 0);
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(Px(x), Px(y)), Size::new(Px(width), Px(height)))
}

fn quad(rect: Rect, color: Color) -> SceneOp {
    SceneOp::Quad {
        order: DrawOrder(0),
        rect,
        background: color.into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    }
}

fn text(text: TextBlobId, x: f32, y: f32, color: Color) -> SceneOp {
    SceneOp::Text {
        order: DrawOrder(0),
        origin: Point::new(Px(x), Px(y)),
        text,
        paint: color.into(),
        outline: None,
        shadow: None,
    }
}

fn entry(ops: &[SceneOp], x: f32, y: f32) -> SceneChunkManifestEntry {
    SceneChunkManifestEntry::new(
        SceneChunk::from_ops(Arc::from(ops)),
        rect(0.0, 0.0, 80.0, 64.0),
        Point::new(Px(x), Px(y)),
    )
}

fn manifest_source(manifest: &SceneChunkManifest) -> RenderFrameSource<'_> {
    RenderFrameSource::ChunkManifest {
        manifest,
        debug_scene: None,
    }
}

fn frame(source: RenderFrameSource<'_>) -> RenderFrame<'_> {
    RenderFrame::new(
        SurfaceCoordinates::new(
            SurfaceTargetId::allocate(),
            SurfaceTargetGeneration::first(),
            SurfaceBindingGeneration::first(),
        ),
        RenderFrameId::first(),
        source,
        ClearColor {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 0.0,
        },
        SurfaceMetrics::initial(SIZE.0, SIZE.1),
    )
}

fn target(context: &WgpuContext) -> wgpu::Texture {
    context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("U28 new-input offscreen output"),
        size: wgpu::Extent3d {
            width: SIZE.0,
            height: SIZE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn render_rgba(
    context: &WgpuContext,
    renderer: &mut Renderer,
    source: RenderFrameSource<'_>,
) -> Vec<u8> {
    let validation = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let texture = target(context);
    // A visible sentinel makes clear-only assertions independent of zero-initialized textures.
    context.queue.write_texture(
        texture.as_image_copy(),
        &[255, 0, 255, 255].repeat((SIZE.0 * SIZE.1) as usize),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE.0 * 4),
            rows_per_image: Some(SIZE.1),
        },
        texture.size(),
    );
    let view = texture.create_view(&Default::default());
    let frame = frame(source);
    let selection = source_selection(frame.source());
    if let RenderFrameSource::ChunkManifest { manifest, .. } = source {
        assert!(matches!(
            selection.source(),
            crate::RenderSceneSource::ChunkManifest {
                manifest: selected,
                debug_scene: None,
            } if std::ptr::eq(selected, manifest)
        ));
    }
    let commands = renderer.render_scene(
        &context.device,
        &context.queue,
        RenderSceneParams {
            format: FORMAT,
            target_view: &view,
            source: selection,
            clear: clear_color(frame.clear()),
            scale_factor: frame.metrics().scale_factor() as f32,
            viewport_size: frame.metrics().physical_size(),
        },
    );
    context.queue.submit([commands]);

    // Reuse the conformance readback layout, but require polling and mapping to succeed.
    let row_bytes = (SIZE.0 * 4).div_ceil(256) * 256;
    let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("U28 new-input readback"),
        size: u64::from(row_bytes) * u64::from(SIZE.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(SIZE.1),
            },
        },
        texture.size(),
    );
    context.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).expect("readback receiver");
    });
    context
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("GPU submission/readback polling must succeed");
    rx.recv()
        .expect("readback callback must run")
        .expect("offscreen pixels must map successfully");
    let mapped = slice.get_mapped_range();
    let pixels = mapped
        .chunks_exact(row_bytes as usize)
        .flat_map(|row| row[..SIZE.0 as usize * 4].iter().copied())
        .collect();
    drop(mapped);
    buffer.unmap();
    let error = pollster::block_on(validation.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
    pixels
}

fn pixel(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * SIZE.0 + x) * 4) as usize;
    pixels[offset..offset + 4].try_into().expect("RGBA pixel")
}

fn assert_rejected_before_preparation(
    context: &WgpuContext,
    renderer: &mut Renderer,
    manifest: &SceneChunkManifest,
    name: &str,
) {
    let text_resources = |renderer: &Renderer| {
        let text = renderer.text_diagnostics_snapshot(FrameId(1));
        [text.mask_atlas, text.color_atlas, text.subpixel_atlas].map(|atlas| {
            [
                atlas.entries,
                atlas.frame_pending_uploads,
                atlas.frame_pending_upload_bytes,
                atlas.frame_upload_bytes,
            ]
        })
    };
    let before = text_resources(renderer);
    let svg_before = renderer.take_svg_perf_snapshot().expect("SVG diagnostics");
    // Only a newly completed frame would be evidence that rejection happened too late.
    let _ = renderer.take_last_frame_perf_snapshot();
    let texture = target(context);
    let view = texture.create_view(&Default::default());
    let rejected = catch_unwind(AssertUnwindSafe(|| {
        let frame = frame(manifest_source(manifest));
        renderer.render_scene(
            &context.device,
            &context.queue,
            RenderSceneParams {
                format: FORMAT,
                target_view: &view,
                source: source_selection(frame.source()),
                clear: clear_color(frame.clear()),
                scale_factor: 1.0,
                viewport_size: SIZE,
            },
        )
    }))
    .expect_err("invalid manifest must reject before returning commands");
    let message = rejected
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| rejected.downcast_ref::<&str>().copied())
        .expect("panic message");
    assert!(
        message.starts_with("invalid scene chunk manifest"),
        "{name}: {message}"
    );
    assert_eq!(
        text_resources(renderer),
        before,
        "{name}: no glyph preparation/upload"
    );
    let svg_after = renderer.take_svg_perf_snapshot().expect("SVG diagnostics");
    assert_eq!(svg_after.frames, 0, "{name}: no SVG preparation");
    assert_eq!(
        svg_after.svg_rasters_live, svg_before.svg_rasters_live,
        "{name}: no SVG rasterization"
    );
    assert!(renderer.take_last_frame_perf_snapshot().is_none());
}

fn red_texture(context: &WgpuContext) -> wgpu::Texture {
    let texture = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("U28 opaque red image"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    context.queue.write_texture(
        texture.as_image_copy(),
        &[255, 0, 0, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        texture.size(),
    );
    texture
}

fn register_red_image(context: &WgpuContext, renderer: &mut Renderer) -> fret_core::ImageId {
    let texture = red_texture(context);
    renderer.register_image(ImageDescriptor {
        view: texture.create_view(&Default::default()),
        size: (1, 1),
        format: FORMAT,
        color_space: ImageColorSpace::Linear,
        alpha_mode: AlphaMode::Opaque,
    })
}

#[test]
fn u28_new_input_identical_admitted_quad_warms_current_and_reencodes_direct() {
    let context = required_context();
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let mut manifest = SceneChunkManifest::default();
    manifest.push(entry(&[quad(rect(0.0, 0.0, 12.0, 12.0), white)], 6.0, 7.0));
    let mut snapshots = Vec::with_capacity(4);
    let mut visible = None;
    for _ in 0..4 {
        let pixels = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        assert_eq!(pixel(&pixels, 10, 11), [255; 4]);
        assert_eq!(pixel(&pixels, 1, 1), [0; 4]);
        if let Some(first) = &visible {
            assert_eq!(&pixels, first, "identical admitted manifest pixels");
        } else {
            visible = Some(pixels);
        }
        snapshots.push(
            renderer
                .take_last_frame_perf_snapshot()
                .expect("actual frame work"),
        );
        #[cfg(feature = "scene-encoding-reference")]
        {
            let perf = snapshots.last().expect("actual admitted quad sample");
            eprintln!(
                "U28 admitted quad frame={} direct={} boundaries={:?} quad_writes={} quad_bytes={} whole_hit={} payload_hit={} resident_hit={}",
                snapshots.len(),
                fixture_is_direct(&renderer),
                [
                    perf.scene_encoding_direct_frames,
                    perf.scene_encoding_full_encode_calls,
                    perf.scene_encoding_context_builds,
                    perf.scene_encoding_key_builds,
                    perf.scene_encoding_fragment_maintenance_calls,
                    perf.scene_encoding_payload_alignment_calls,
                    perf.scene_encoding_reusable_stores,
                ],
                perf.geometry_upload.quad_instance_write_count,
                perf.geometry_upload.quad_instance_bytes,
                perf.scene_encoding_cache_hits,
                perf.scene_chunk_encoding_payload_cache_hits,
                perf.geometry_upload.resident_stream_hits,
            );
        }
    }
    // Read back all four real frames before the warm-cache assertion used for OLD RED.
    if fixture_is_direct(&renderer) {
        assert_eq!(
            snapshots[1].scene_encoding_cache_hits, 0,
            "the identical second direct frame must bypass the warmed whole-frame cache"
        );
        for perf in &snapshots {
            assert_fixture_encoding_route(&renderer, perf);
            assert_eq!(perf.encode_scene_quad_ops, 1);
            assert_eq!(perf.geometry_upload.quad_instance_write_count, 1);
            assert!(perf.geometry_upload.quad_instance_bytes > 0);
            assert_eq!(
                perf.geometry_upload.quad_instance_bytes,
                snapshots[0].geometry_upload.quad_instance_bytes
            );
        }
    } else {
        assert_eq!(snapshots[0].scene_encoding_cache_misses, 1);
        assert_eq!(snapshots[0].scene_chunk_encoding_payload_chunks_encoded, 1);
        for perf in &snapshots[1..] {
            assert_fixture_encoding_route(&renderer, perf);
            assert_eq!(perf.scene_encoding_cache_hits, 1);
            assert_eq!(perf.scene_encoding_cache_misses, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_cache_hits, 1);
            assert_eq!(perf.scene_chunk_encoding_payload_chunks_encoded, 0);
        }
        assert_eq!(snapshots[3].geometry_upload.resident_stream_hits, 1);
        assert_eq!(snapshots[3].geometry_upload.quad_instance_write_count, 0);
        assert_eq!(snapshots[3].geometry_upload.quad_instance_bytes, 0);
    }
    for perf in &snapshots {
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert_eq!(perf.scene_chunk_input_fingerprint, manifest.fingerprint());
        assert!(perf.quad_draw_calls > 0);
    }
}

#[test]
#[cfg(feature = "scene-encoding-reference")]
fn u28_new_input_direct_reference_enable_is_fresh_once_and_attempt_latched() {
    let context = required_context();
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let blue = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let mut manifest = SceneChunkManifest::default();
    manifest.push(entry(&[quad(rect(0.0, 0.0, 12.0, 12.0), white)], 6.0, 7.0));
    let mut literal = Scene::default();
    literal.push(quad(rect(30.0, 30.0, 12.0, 12.0), blue));

    let mut direct = bundled_renderer(&context);
    assert!(!direct.direct_compact_reference_enabled());
    assert!(direct.enable_direct_compact_reference());
    assert!(!direct.enable_direct_compact_reference());
    assert!(direct.direct_compact_reference_enabled());
    let mut direct_pixels = Vec::new();
    for manifest_input in [true, false, false, true] {
        let source = if manifest_input {
            manifest_source(&manifest)
        } else {
            RenderFrameSource::FlatCompat { scene: &literal }
        };
        let pixels = render_rgba(&context, &mut direct, source);
        assert_eq!(
            pixel(&pixels, 10, 11),
            if manifest_input { [255; 4] } else { [0; 4] }
        );
        assert_eq!(
            pixel(&pixels, 32, 33),
            if manifest_input {
                [0; 4]
            } else {
                [0, 0, 255, 255]
            }
        );
        let perf = direct
            .take_last_frame_perf_snapshot()
            .expect("direct attempt work");
        assert_fixture_encoding_route(&direct, &perf);
        assert_eq!(perf.encode_scene_quad_ops, 1);
        assert_eq!(perf.geometry_upload.quad_instance_write_count, 1);
        assert!(perf.geometry_upload.quad_instance_bytes > 0);
        assert_eq!(
            perf.render_scene_source_chunk_manifest_frames,
            u64::from(manifest_input)
        );
        assert_eq!(
            perf.render_scene_source_flat_compat_frames,
            u64::from(!manifest_input)
        );
        assert!(!direct.enable_direct_compact_reference());
        assert!(direct.direct_compact_reference_enabled());
        direct_pixels.push(pixels);
    }
    assert_eq!(
        direct_pixels[0], direct_pixels[3],
        "flat contents cannot survive the return to a manifest"
    );
    assert_eq!(
        direct_pixels[1], direct_pixels[2],
        "literal reencoding preserves every pixel"
    );

    for source in [
        manifest_source(&manifest),
        RenderFrameSource::FlatCompat { scene: &literal },
    ] {
        let mut current = bundled_renderer(&context);
        let first = render_rgba(&context, &mut current, source);
        current.set_perf_enabled(false);
        assert!(!current.enable_direct_compact_reference());
        current.set_perf_enabled(true);
        assert!(!current.enable_direct_compact_reference());
        assert!(!current.direct_compact_reference_enabled());
        let warm = render_rgba(&context, &mut current, source);
        assert_eq!(warm, first);
        let perf = current
            .take_last_frame_perf_snapshot()
            .expect("late-enable current work");
        assert_fixture_encoding_cache(&current, &perf, 1, 0);
    }

    let mut rejected = bundled_renderer(&context);
    rejected.set_svg_perf_enabled(true);
    let mut invalid = SceneChunkManifest::default();
    invalid.push(entry(&[SceneOp::PopOpacity], 0.0, 0.0));
    assert_rejected_before_preparation(&context, &mut rejected, &invalid, "failed first attempt");
    assert!(!rejected.enable_direct_compact_reference());
    rejected.set_perf_enabled(false);
    rejected.set_perf_enabled(true);
    assert!(!rejected.enable_direct_compact_reference());
    assert!(!rejected.direct_compact_reference_enabled());
    let pixels = render_rgba(&context, &mut rejected, manifest_source(&manifest));
    assert_eq!(pixel(&pixels, 10, 11), [255; 4]);
    let perf = rejected
        .take_last_frame_perf_snapshot()
        .expect("current work after rejected attempt");
    assert_fixture_encoding_cache(&rejected, &perf, 0, 1);
}

#[test]
fn u28_new_input_closed_mixed_pixels_match_ordered_scene() {
    let context = required_context();
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    let image = register_red_image(&context, &mut renderer);
    let svg = renderer.register_svg(GREEN_SVG);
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
    let blue = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.8,
    };
    let yellow = Color {
        r: 1.0,
        g: 1.0,
        b: 0.0,
        a: 0.8,
    };
    let overlay = Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 0.5,
    };
    let mut manifest = SceneChunkManifest::default();
    manifest.push(entry(&[quad(rect(0.0, 0.0, 64.0, 56.0), blue)], 8.0, 8.0));
    manifest.push(entry(
        &[
            SceneOp::ImageRegion {
                order: DrawOrder(0),
                rect: rect(0.0, 0.0, 24.0, 24.0),
                image,
                uv: UvRect::FULL,
                sampling: ImageSamplingHint::Nearest,
                opacity: 1.0,
            },
            text(blob, 2.0, 46.0, white),
            text(blob, 26.0, 46.0, yellow),
            SceneOp::SvgImage {
                order: DrawOrder(0),
                rect: rect(40.0, 0.0, 12.0, 12.0),
                svg,
                fit: SvgFit::Contain,
                opacity: 1.0,
            },
        ],
        16.0,
        16.0,
    ));
    manifest.push(entry(
        &[quad(rect(0.0, 0.0, 24.0, 40.0), overlay)],
        24.0,
        24.0,
    ));
    assert!(
        !source_selection(manifest_source(&manifest))
            .chunk_support()
            .is_supported()
    );

    // Submit the cold manifest first: a flat reference must not prepare its missing resources.
    let actual = render_rgba(&context, &mut renderer, manifest_source(&manifest));
    let cold = renderer
        .take_last_frame_perf_snapshot()
        .expect("cold diagnostics");
    assert_eq!(cold.render_scene_source_chunk_manifest_frames, 1);
    assert_eq!(cold.render_scene_source_flat_compat_frames, 0);
    assert_eq!(cold.render_scene_source_flat_compat_unsupported_frames, 0);
    assert_eq!(cold.scene_chunk_input_chunks, 3);
    assert_eq!(cold.scene_chunk_input_fingerprint, manifest.fingerprint());
    assert_eq!(cold.scene_chunk_encoding_payload_chunks_encoded, 0);
    assert_eq!(cold.scene_chunk_encoding_payload_entries_live, 0);
    assert_fixture_encoding_cache(&renderer, &cold, 0, 1);
    assert!(cold.prepare_text_scene_text_blobs > 0);
    assert!(cold.text_scene_resource_glyphs > 0);
    assert_eq!(cold.text_scene_resource_missing_glyph_resources, 0);
    assert!(cold.text_draw_calls > 0);

    let warm = render_rgba(&context, &mut renderer, manifest_source(&manifest));
    assert_eq!(warm, actual, "warm mixed manifest pixels");
    let warm_perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("warm diagnostics");
    assert_fixture_encoding_cache(&renderer, &warm_perf, 1, 0);
    assert_eq!(warm_perf.scene_chunk_encoding_payload_chunks_encoded, 0);

    // Independently author absolute coordinates, without replaying chunks or their transforms.
    let mut reference = Scene::default();
    reference.push(quad(rect(8.0, 8.0, 64.0, 56.0), blue));
    reference.push(SceneOp::ImageRegion {
        order: DrawOrder(0),
        rect: rect(16.0, 16.0, 24.0, 24.0),
        image,
        uv: UvRect::FULL,
        sampling: ImageSamplingHint::Nearest,
        opacity: 1.0,
    });
    reference.push(text(blob, 18.0, 62.0, white));
    reference.push(text(blob, 42.0, 62.0, yellow));
    reference.push(SceneOp::SvgImage {
        order: DrawOrder(0),
        rect: rect(56.0, 16.0, 12.0, 12.0),
        svg,
        fit: SvgFit::Contain,
        opacity: 1.0,
    });
    reference.push(quad(rect(24.0, 24.0, 24.0, 40.0), overlay));
    let expected = render_rgba(
        &context,
        &mut renderer,
        RenderFrameSource::FlatCompat { scene: &reference },
    );
    assert_literal_encoding_route(&mut renderer);
    assert_eq!(
        actual, expected,
        "manifest order/origins must match authored flat pixels"
    );
    assert_eq!(pixel(&actual, 2, 2), [0; 4]);
    assert_eq!(pixel(&actual, 10, 10), [0, 0, 255, 255]);
    assert_eq!(pixel(&actual, 20, 20), [255, 0, 0, 255]);
    assert_eq!(
        pixel(&actual, 62, 22),
        [0, 255, 0, 255],
        "SVG must rasterize"
    );
    // Linear half-intensity is encoded to sRGB by the final Rgba8Unorm output blit.
    for (x, expected) in [(28, [188u8, 188, 0, 255]), (44, [0, 188, 188, 255])] {
        let actual = pixel(&actual, x, 28);
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(&a, b)| a.abs_diff(b) <= 1),
            "equal-order overlay at x={x}: {actual:?}",
        );
    }
    assert!(
        (48..63).any(|y| (18..24).any(|x| {
            let p = pixel(&actual, x, y);
            p[0] > 60 && p[1] > 60 && p[2] > 200 && p[3] > 0
        })),
        "white text must be visible"
    );
    assert!(
        (48..63).any(|y| (49..60).any(|x| {
            let p = pixel(&actual, x, y);
            p[0] > 100 && p[1] > 100 && p[2] < 180 && p[3] > 0
        })),
        "varied yellow text paint must be visible"
    );
    renderer.release(blob);
    assert!(renderer.unregister_svg(svg));
    assert!(renderer.unregister_image(image));
}

#[test]
fn u28_new_input_effect_and_ordinary_clip_scopes_keep_independent_lifetimes() {
    let context = required_context();
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let blue = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let red = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    for mode in [EffectMode::Backdrop, EffectMode::FilterContent] {
        for rounded in [false, true] {
            let clip_rect = rect(8.0, 8.0, 24.0, 24.0);
            let clip = if rounded {
                SceneOp::PushClipRRect {
                    rect: clip_rect,
                    corner_radii: Corners::all(Px(2.0)),
                }
            } else {
                SceneOp::PushClipRect { rect: clip_rect }
            };
            let ops = [
                SceneOp::PushEffect {
                    bounds: rect(8.0, 8.0, 48.0, 48.0),
                    mode,
                    chain: EffectChain::EMPTY,
                    quality: EffectQuality::Auto,
                },
                clip,
                quad(rect(8.0, 8.0, 32.0, 16.0), white),
                SceneOp::PopEffect,
                quad(rect(20.0, 8.0, 24.0, 16.0), blue),
                SceneOp::PopClip,
                quad(rect(48.0, 8.0, 8.0, 8.0), red),
            ];
            let mut manifest = SceneChunkManifest::default();
            manifest.push(entry(&ops, 0.0, 0.0));
            let actual = render_rgba(&context, &mut renderer, manifest_source(&manifest));
            let perf = renderer
                .take_last_frame_perf_snapshot()
                .expect("completed clip/effect manifest diagnostics");
            assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
            assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
            assert_fixture_encoding_route(&renderer, &perf);
            let mut reference = Scene::default();
            for op in ops {
                reference.push(op);
            }
            let expected = render_rgba(
                &context,
                &mut renderer,
                RenderFrameSource::FlatCompat { scene: &reference },
            );
            assert_literal_encoding_route(&mut renderer);
            assert_eq!(actual, expected, "mode {mode:?}, rounded {rounded}");
            assert_eq!(pixel(&actual, 12, 12), [255; 4]);
            assert_eq!(pixel(&actual, 24, 12), [0, 0, 255, 255]);
            assert_eq!(pixel(&actual, 40, 12), [0; 4], "clip survives effect pop");
            assert_eq!(pixel(&actual, 50, 12), [255, 0, 0, 255]);
        }
    }
}

#[test]
fn u28_new_input_invalid_scope_empty_and_admitted_payload() {
    let context = required_context();
    let validation = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    renderer.set_svg_perf_enabled(true);
    let image = register_red_image(&context, &mut renderer);
    let svg = renderer.register_svg(GREEN_SVG);
    let (blob, _) = renderer.prepare(
        &TextInput::plain(
            "Z",
            TextStyle {
                size: Px(20.0),
                ..Default::default()
            },
        ),
        TextConstraints::default(),
    );
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let (path, _) = fret_core::PathService::prepare(
        &mut renderer,
        &[
            PathCommand::MoveTo(Point::new(Px(0.0), Px(0.0))),
            PathCommand::LineTo(Point::new(Px(0.0), Px(32.0))),
            PathCommand::LineTo(Point::new(Px(32.0), Px(0.0))),
            PathCommand::Close,
        ],
        PathStyle::Fill(FillStyle::default()),
        PathConstraints::default(),
    );
    let resource_entry = entry(
        &[
            text(blob, 0.0, 0.0, white),
            SceneOp::SvgImage {
                order: DrawOrder(0),
                rect: rect(24.0, 0.0, 12.0, 12.0),
                svg,
                fit: SvgFit::Contain,
                opacity: 1.0,
            },
        ],
        8.0,
        8.0,
    );
    let push = SceneOp::PushOpacity { opacity: 0.5 };
    let pop = SceneOp::PopOpacity;
    let effect = SceneOp::PushEffect {
        bounds: rect(0.0, 0.0, 32.0, 32.0),
        mode: EffectMode::FilterContent,
        chain: EffectChain::EMPTY,
        quality: EffectQuality::Auto,
    };
    let group = SceneOp::PushCompositeGroup {
        desc: CompositeGroupDesc::new(
            rect(0.0, 0.0, 32.0, 32.0),
            BlendMode::Over,
            EffectQuality::Auto,
        ),
    };
    let clip = SceneOp::PushClipPath {
        bounds: rect(0.0, 0.0, 32.0, 32.0),
        origin: Point::default(),
        path,
    };
    let crossing = [
        SceneOp::PushMask {
            bounds: rect(0.0, 0.0, 32.0, 32.0),
            mask: Mask::image(image, UvRect::FULL),
        },
        SceneOp::PushCompositeGroup {
            desc: CompositeGroupDesc::new(
                rect(0.0, 0.0, 32.0, 32.0),
                BlendMode::Over,
                EffectQuality::Auto,
            ),
        },
        SceneOp::PopMask,
        SceneOp::PopCompositeGroup,
    ];
    let cases = [
        ("open", vec![entry(&[push], 0.0, 0.0)]),
        ("inherited", vec![entry(&[pop], 0.0, 0.0)]),
        (
            "cross-entry cancellation",
            vec![entry(&[push], 0.0, 0.0), entry(&[pop], 0.0, 0.0)],
        ),
        ("mask crossing", vec![entry(&crossing, 0.0, 0.0)]),
        (
            "effect/composite crossing",
            vec![entry(
                &[
                    effect,
                    group,
                    quad(rect(0.0, 0.0, 16.0, 16.0), white),
                    SceneOp::PopEffect,
                    SceneOp::PopCompositeGroup,
                ],
                0.0,
                0.0,
            )],
        ),
        (
            "path/composite crossing",
            vec![entry(
                &[
                    clip,
                    group,
                    quad(rect(0.0, 0.0, 16.0, 16.0), white),
                    SceneOp::PopClip,
                    SceneOp::PopCompositeGroup,
                ],
                0.0,
                0.0,
            )],
        ),
        (
            "effect/path crossing",
            vec![entry(
                &[
                    effect,
                    clip,
                    quad(rect(0.0, 0.0, 16.0, 16.0), white),
                    SceneOp::PopEffect,
                    SceneOp::PopClip,
                ],
                0.0,
                0.0,
            )],
        ),
        (
            "non-finite composite opacity",
            vec![entry(
                &[
                    SceneOp::PushCompositeGroup {
                        desc: CompositeGroupDesc::new(
                            rect(0.0, 0.0, 32.0, 32.0),
                            BlendMode::Over,
                            EffectQuality::Auto,
                        )
                        .with_opacity(f32::NAN),
                    },
                    quad(rect(0.0, 0.0, 16.0, 16.0), white),
                    SceneOp::PopCompositeGroup,
                ],
                0.0,
                0.0,
            )],
        ),
        (
            "infinite composite opacity",
            vec![entry(
                &[
                    SceneOp::PushCompositeGroup {
                        desc: CompositeGroupDesc::new(
                            rect(0.0, 0.0, 32.0, 32.0),
                            BlendMode::Over,
                            EffectQuality::Auto,
                        )
                        .with_opacity(f32::INFINITY),
                    },
                    quad(rect(0.0, 0.0, 16.0, 16.0), white),
                    SceneOp::PopCompositeGroup,
                ],
                0.0,
                0.0,
            )],
        ),
        (
            "non-finite op",
            vec![entry(&[text(blob, f32::NAN, 0.0, white)], 0.0, 0.0)],
        ),
        (
            "non-finite origin",
            vec![entry(&[text(blob, 0.0, 0.0, white)], f32::INFINITY, 0.0)],
        ),
    ];
    for (name, entries) in cases {
        let mut manifest = SceneChunkManifest::default();
        manifest.push(resource_entry.clone());
        for entry in entries {
            manifest.push(entry);
        }
        assert_rejected_before_preparation(&context, &mut renderer, &manifest, name);
    }

    // All three target scopes may nest normally; following draws must return to the output.
    let blue = Color {
        r: 0.0,
        g: 0.0,
        b: 1.0,
        a: 1.0,
    };
    let mut nested = SceneChunkManifest::default();
    nested.push(entry(
        &[
            effect,
            group,
            clip,
            quad(rect(0.0, 0.0, 32.0, 32.0), white),
            SceneOp::PopClip,
            SceneOp::PopCompositeGroup,
            SceneOp::PopEffect,
            quad(rect(40.0, 0.0, 8.0, 8.0), blue),
        ],
        8.0,
        8.0,
    ));
    let pixels = render_rgba(&context, &mut renderer, manifest_source(&nested));
    assert_eq!(
        pixel(&pixels, 12, 12),
        [255; 4],
        "nested content remains visible"
    );
    assert_eq!(pixel(&pixels, 32, 32), [0; 4], "path clip must execute");
    assert_eq!(
        pixel(&pixels, 50, 10),
        [0, 0, 255, 255],
        "following output draw"
    );
    assert_eq!(pixel(&pixels, 2, 2), [0; 4]);
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("nested diagnostics");
    assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
    assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
    assert_fixture_encoding_route(&renderer, &perf);

    let mut admitted = SceneChunkManifest::default();
    admitted.push(entry(&[quad(rect(0.0, 0.0, 12.0, 12.0), white)], 6.0, 7.0));
    assert!(
        source_selection(manifest_source(&admitted))
            .chunk_support()
            .is_supported()
    );
    let visible = render_rgba(&context, &mut renderer, manifest_source(&admitted));
    assert_eq!(pixel(&visible, 10, 11), [255; 4]);
    assert_eq!(pixel(&visible, 1, 1), [0; 4]);
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("payload diagnostics");
    assert_fixture_encoding_cache(&renderer, &perf, 0, 1);
    if fixture_is_direct(&renderer) {
        assert_eq!(perf.encode_scene_quad_ops, 1);
        assert_eq!(perf.geometry_upload.quad_instance_write_count, 1);
        assert!(perf.geometry_upload.quad_instance_bytes > 0);
    } else {
        assert_eq!(perf.scene_chunk_encoding_payload_chunks_encoded, 1);
        assert_eq!(perf.scene_chunk_encoding_payload_entries_live, 1);
    }
    assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
    assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
    for repeat in 1..4 {
        let warm = render_rgba(&context, &mut renderer, manifest_source(&admitted));
        assert_eq!(warm, visible);
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("warm payload diagnostics");
        assert_fixture_encoding_cache(&renderer, &perf, 1, 0);
        if fixture_is_direct(&renderer) {
            assert_eq!(perf.encode_scene_quad_ops, 1);
            assert_eq!(perf.geometry_upload.quad_instance_write_count, 1);
            assert!(perf.geometry_upload.quad_instance_bytes > 0);
        } else {
            assert_eq!(perf.scene_chunk_encoding_payload_cache_hits, 1);
            if repeat == 3 {
                assert_eq!(perf.geometry_upload.resident_stream_hits, 1);
                assert_eq!(perf.geometry_upload.quad_instance_write_count, 0);
                assert_eq!(perf.geometry_upload.quad_instance_bytes, 0);
            }
        }
    }

    let empty = SceneChunkManifest::default();
    let cleared = render_rgba(&context, &mut renderer, manifest_source(&empty));
    assert!(
        cleared.iter().all(|&channel| channel == 0),
        "empty manifest clears the sentinel"
    );
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("clear diagnostics");
    assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
    assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
    assert_eq!(perf.render_scene_source_flat_compat_unsupported_frames, 0);
    assert_eq!(perf.scene_chunk_encoding_payload_entries_live, 0);
    assert_fixture_encoding_route(&renderer, &perf);
    renderer.release(blob);
    assert!(renderer.unregister_svg(svg));
    assert!(renderer.unregister_image(image));
    fret_core::PathService::release(&mut renderer, path);
    context
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("final GPU poll");
    let error = pollster::block_on(validation.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
}

#[test]
fn u28_new_input_warm_revoked_resources_reject_before_preparation() {
    let context = required_context();
    let validation = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    renderer.set_svg_perf_enabled(true);
    let svg = renderer.register_svg(GREEN_SVG);
    let (blob, _) = renderer.prepare(
        &TextInput::plain(
            "Z",
            TextStyle {
                size: Px(20.0),
                ..Default::default()
            },
        ),
        TextConstraints::default(),
    );
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let cold_resources = entry(
        &[
            text(blob, 0.0, 20.0, white),
            SceneOp::SvgImage {
                order: DrawOrder(0),
                rect: rect(24.0, 0.0, 12.0, 12.0),
                svg,
                fit: SvgFit::Contain,
                opacity: 1.0,
            },
        ],
        8.0,
        8.0,
    );

    for kind in ["image", "mask", "viewport"] {
        let image = register_red_image(&context, &mut renderer);
        let texture = red_texture(&context);
        let viewport = renderer.register_render_target(RenderTargetDescriptor {
            view: texture.create_view(&Default::default()),
            size: (1, 1),
            format: FORMAT,
            color_space: RenderTargetColorSpace::Linear,
            metadata: Default::default(),
        });
        let bounds = rect(0.0, 0.0, 16.0, 16.0);
        let ops = match kind {
            "image" => vec![SceneOp::ImageRegion {
                order: DrawOrder(0),
                rect: bounds,
                image,
                uv: UvRect::FULL,
                sampling: ImageSamplingHint::Nearest,
                opacity: 1.0,
            }],
            "mask" => vec![
                SceneOp::PushMask {
                    bounds,
                    mask: Mask::image(image, UvRect::FULL),
                },
                quad(bounds, white),
                SceneOp::PopMask,
            ],
            "viewport" => vec![SceneOp::ViewportSurface {
                order: DrawOrder(0),
                rect: bounds,
                target: viewport,
                opacity: 1.0,
            }],
            _ => unreachable!(),
        };
        let retained = entry(&ops, 16.0, 16.0);
        let mut manifest = SceneChunkManifest::default();
        manifest.push(retained.clone());
        let cold = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        let expected = if kind == "mask" {
            [255; 4]
        } else {
            [255, 0, 0, 255]
        };
        assert_eq!(
            pixel(&cold, 20, 20),
            expected,
            "{kind}: live resource pixels"
        );
        assert_eq!(pixel(&cold, 2, 2), [0; 4]);
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("live resource frame diagnostics");
        assert_fixture_encoding_route(&renderer, &perf);
        let warm = render_rgba(&context, &mut renderer, manifest_source(&manifest));
        assert_eq!(warm, cold, "{kind}: warm resource pixels");
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("warm diagnostics");
        assert_fixture_encoding_cache(&renderer, &perf, 1, 0);

        if kind == "viewport" {
            assert!(renderer.unregister_render_target(viewport));
        } else {
            assert!(renderer.unregister_image(image));
        }
        // The exact warmed manifest must recheck liveness, even if its operations did not change.
        assert_rejected_before_preparation(&context, &mut renderer, &manifest, kind);
        let mut later_failure = SceneChunkManifest::default();
        later_failure.push(cold_resources.clone());
        later_failure.push(retained);
        assert_rejected_before_preparation(&context, &mut renderer, &later_failure, kind);
        if kind == "viewport" {
            assert!(renderer.unregister_image(image));
        } else {
            assert!(renderer.unregister_render_target(viewport));
        }
    }
    renderer.release(blob);
    assert!(renderer.unregister_svg(svg));
    context
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("final GPU poll");
    let error = pollster::block_on(validation.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
}

#[test]
fn u28_new_input_required_svg_preparation_failure_rejects_commands() {
    let context = required_context();
    let validation = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = bundled_renderer(&context);
    configure_fixture_renderer(&mut renderer);
    renderer.set_svg_perf_enabled(true);
    let svg = renderer.register_svg(b"not an SVG document");
    let white = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    for op in [
        SceneOp::SvgImage {
            order: DrawOrder(0),
            rect: rect(0.0, 0.0, 12.0, 12.0),
            svg,
            fit: SvgFit::Contain,
            opacity: 1.0,
        },
        SceneOp::SvgMaskIcon {
            order: DrawOrder(0),
            rect: rect(0.0, 0.0, 12.0, 12.0),
            svg,
            fit: SvgFit::Contain,
            color: white,
            opacity: 1.0,
        },
    ] {
        let mut manifest = SceneChunkManifest::default();
        manifest.push(entry(&[op], 8.0, 8.0));
        let texture = target(&context);
        let view = texture.create_view(&Default::default());
        let rejected = catch_unwind(AssertUnwindSafe(|| {
            renderer.render_scene(
                &context.device,
                &context.queue,
                RenderSceneParams {
                    format: FORMAT,
                    target_view: &view,
                    source: source_selection(manifest_source(&manifest)),
                    clear: clear_color(ClearColor {
                        red: 0.0,
                        green: 0.0,
                        blue: 0.0,
                        alpha: 0.0,
                    }),
                    scale_factor: 1.0,
                    viewport_size: SIZE,
                },
            )
        }))
        .expect_err("a missing required SVG raster must not return commands");
        let message = rejected
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| rejected.downcast_ref::<&str>().copied())
            .expect("panic message");
        assert!(
            message.starts_with("invalid scene chunk manifest: required SVG preparation failed"),
            "{message}"
        );
        let perf = renderer
            .take_svg_perf_snapshot()
            .expect("SVG failure diagnostics");
        assert_eq!(perf.frames, 1, "the registered SVG reached preparation");
        assert_eq!(perf.svg_rasters_live, 0);
        assert!(renderer.take_last_frame_perf_snapshot().is_none());
    }
    assert!(renderer.unregister_svg(svg));
    let svg = renderer.register_svg(GREEN_SVG);
    let mut manifest = SceneChunkManifest::default();
    manifest.push(entry(
        &[SceneOp::SvgMaskIcon {
            order: DrawOrder(0),
            rect: rect(0.0, 0.0, 12.0, 12.0),
            svg,
            fit: SvgFit::Contain,
            color: white,
            opacity: 1.0,
        }],
        8.0,
        8.0,
    ));
    let pixels = render_rgba(&context, &mut renderer, manifest_source(&manifest));
    let perf = renderer
        .take_last_frame_perf_snapshot()
        .expect("valid SVG frame diagnostics");
    assert_fixture_encoding_route(&renderer, &perf);
    assert_eq!(
        pixel(&pixels, 12, 12),
        [255; 4],
        "valid SVG preparation still succeeds"
    );
    assert_eq!(pixel(&pixels, 2, 2), [0; 4]);
    assert!(renderer.unregister_svg(svg));
    context
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("final GPU poll");
    let error = pollster::block_on(validation.pop());
    assert!(error.is_none(), "GPU validation failed: {error:?}");
}
