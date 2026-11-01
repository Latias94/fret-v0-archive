use super::*;
use fret_core::DrawOrder;
use fret_core::geometry::Corners;

#[test]
fn chunk_frame_cache_hit_precedes_assembly_and_failed_miss_preserves_cache() {
    let ctx = pollster::block_on(crate::WgpuContext::new()).expect("wgpu context");
    eprintln!("U28 cache-order adapter: {:?}", ctx.adapter.get_info());
    let mut renderer = crate::renderer::Renderer::new(&ctx.adapter, &ctx.device);
    renderer.set_perf_enabled(true);

    let format = wgpu::TextureFormat::Bgra8UnormSrgb;
    let viewport_size = (32, 32);
    let scale_factor = 1.0;
    let target = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("chunk frame cache ordering test target"),
        size: wgpu::Extent3d {
            width: viewport_size.0,
            height: viewport_size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let target_view = target.create_view(&Default::default());

    let mut scene = Scene::default();
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect: Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
        background: Color {
            r: 0.25,
            g: 0.5,
            b: 0.75,
            a: 1.0,
        }
        .into(),
        border: fret_core::Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });
    let chunk = fret_core::SceneChunk::from_scene(&scene);
    let mut manifest = fret_core::SceneChunkManifest::default();
    for origin in [Point::new(Px(2.0), Px(3.0)), Point::new(Px(16.0), Px(12.0))] {
        manifest.push(fret_core::SceneChunkManifestEntry::new(
            chunk.clone(),
            Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
            origin,
        ));
    }
    let selection = crate::renderer::select_render_scene_source(
        &scene,
        &manifest,
        crate::renderer::RenderSceneSourcePolicy::chunk_manifest_when_supported(),
    );
    assert!(matches!(
        selection.source(),
        crate::renderer::RenderSceneSource::ChunkManifest { .. }
    ));
    let crate::renderer::ChunkLaunchSupport::Supported { stream_class } = selection.chunk_support()
    else {
        panic!("the nonempty quad manifest must have launch support");
    };
    assert_eq!(
        stream_class,
        crate::renderer::ChunkLaunchStreamClass::ResourceFreeQuad
    );

    let _ = renderer.render_scene(
        &ctx.device,
        &ctx.queue,
        crate::renderer::RenderSceneParams {
            format,
            target_view: &target_view,
            source: selection,
            clear: crate::renderer::ClearColor::default(),
            scale_factor,
            viewport_size,
        },
    );
    let warmed_perf = renderer
        .diagnostics_state
        .last_frame_perf
        .expect("warm frame perf");
    assert_eq!(warmed_perf.scene_encoding_cache_hits, 0);
    assert_eq!(warmed_perf.scene_encoding_cache_misses, 1);
    assert_eq!(warmed_perf.render_scene_source_chunk_manifest_frames, 1);
    assert_eq!(warmed_perf.scene_chunk_encoding_payload_entries_live, 2);

    let key = renderer.build_scene_encoding_cache_key_for_scene_chunks(
        format,
        viewport_size,
        scale_factor,
        &manifest,
        0,
    );
    let context = renderer.build_scene_chunk_encoding_context(format, viewport_size, scale_factor);
    assert_eq!(renderer.scene_encoding_state.cache_key(), Some(key));
    assert_eq!(renderer.scene_encoding_state.cache().instances.len(), 2);
    assert_eq!(renderer.scene_encoding_state.cache().ordered_draws.len(), 2);
    assert!(!renderer.scene_encoding_state.cache().uniforms.is_empty());
    assert!(
        !renderer
            .scene_encoding_state
            .cache()
            .uniform_mask_images
            .is_empty()
    );

    // Snapshot actual stream contents and the allocations borrowed by the frame-cache protocol.
    let streams = |encoding: &crate::renderer::types::SceneEncoding| {
        let draws = encoding
            .ordered_draws
            .iter()
            .map(|draw| {
                let crate::renderer::types::OrderedDraw::Quad(draw) = draw else {
                    panic!("the warmed frame contains only quad draws");
                };
                (
                    draw.scissor,
                    draw.uniform_index,
                    draw.first_instance,
                    draw.instance_count,
                    draw.pipeline,
                )
            })
            .collect::<Vec<_>>();
        (
            bytemuck::cast_slice::<_, u8>(&encoding.instances).to_vec(),
            bytemuck::cast_slice::<_, u8>(&encoding.uniforms).to_vec(),
            encoding.uniform_mask_images.clone(),
            draws,
            [
                (
                    encoding.instances.as_ptr().cast::<u8>(),
                    encoding.instances.capacity(),
                ),
                (
                    encoding.uniforms.as_ptr().cast::<u8>(),
                    encoding.uniforms.capacity(),
                ),
                (
                    encoding.uniform_mask_images.as_ptr().cast::<u8>(),
                    encoding.uniform_mask_images.capacity(),
                ),
                (
                    encoding.ordered_draws.as_ptr().cast::<u8>(),
                    encoding.ordered_draws.capacity(),
                ),
            ],
        )
    };
    let warmed_streams = streams(renderer.scene_encoding_state.cache());

    // Remove only per-chunk payloads. Neither direct acquire below may repopulate them.
    renderer.frame_assembler = Default::default();
    let changed_viewport = (48, 32);
    let changed_key = renderer.build_scene_encoding_cache_key_for_scene_chunks(
        format,
        changed_viewport,
        scale_factor,
        &manifest,
        0,
    );
    let changed_context =
        renderer.build_scene_chunk_encoding_context(format, changed_viewport, scale_factor);
    assert_ne!(changed_key, key);
    assert_ne!(changed_context, context);
    let span = tracing::Span::none();
    let mut frame_perf = crate::renderer::types::RenderPerfStats::default();
    let untouched_perf = format!("{frame_perf:?}");
    let untouched_miss_histogram = format!("{:?}", frame_perf.scene_encoding_cache_miss_histogram);
    assert!(
        renderer
            .acquire_scene_encoding_from_chunk_payloads_for_frame(
                changed_key,
                &manifest,
                changed_context,
                stream_class,
                true,
                false,
                &span,
                &mut frame_perf,
            )
            .is_none(),
        "a real viewport miss cannot consume the old encoding or assemble absent payloads"
    );
    assert_eq!(renderer.scene_encoding_state.cache_key(), Some(key));
    assert_eq!(
        streams(renderer.scene_encoding_state.cache()),
        warmed_streams
    );
    assert_eq!(format!("{frame_perf:?}"), untouched_perf);

    let (encoding, cache_hit) = renderer
        .acquire_scene_encoding_from_chunk_payloads_for_frame(
            key,
            &manifest,
            context,
            stream_class,
            true,
            false,
            &span,
            &mut frame_perf,
        )
        .expect("a valid complete-frame hit must not require per-chunk assembly payloads");
    assert!(cache_hit);
    assert_eq!(streams(&encoding), warmed_streams);
    assert_eq!(renderer.scene_encoding_state.cache_key(), Some(key));
    assert!(renderer.scene_encoding_state.cache().instances.is_empty());
    assert_eq!(frame_perf.scene_encoding_cache_hits, 1);
    assert_eq!(frame_perf.scene_encoding_cache_misses, 0);
    assert_eq!(frame_perf.scene_encoding_cache_last_miss_reasons, 0);
    assert_eq!(
        format!("{:?}", frame_perf.scene_encoding_cache_miss_histogram),
        untouched_miss_histogram
    );

    renderer
        .scene_encoding_state
        .store_after_frame(key, cache_hit, encoding);
    assert_eq!(renderer.scene_encoding_state.cache_key(), Some(key));
    assert_eq!(
        streams(renderer.scene_encoding_state.cache()),
        warmed_streams
    );
}

#[cfg(feature = "scene-encoding-reference")]
#[test]
fn direct_compact_frames_recycle_unkeyed_encoding_storage() {
    let backends = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::PRIMARY
    };
    let ctx = pollster::block_on(crate::WgpuContext::new_with_backends(backends))
        .expect("required hardware context");
    let adapter = ctx.adapter.get_info();
    eprintln!("U28 direct scratch adapter: {adapter:?}");
    assert!(matches!(
        adapter.device_type,
        wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
    ));
    let validation = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut renderer = Renderer::new(&ctx.adapter, &ctx.device);
    assert!(renderer.enable_direct_compact_reference());
    renderer.set_perf_enabled(true);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let viewport_size = (32, 32);
    let target = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("direct scratch owner test"),
        size: wgpu::Extent3d {
            width: viewport_size.0,
            height: viewport_size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut scene = Scene::default();
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect: Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
        background: Color {
            r: 0.25,
            g: 0.5,
            b: 0.75,
            a: 1.0,
        }
        .into(),
        border: fret_core::Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });
    let mut manifest = fret_core::SceneChunkManifest::default();
    manifest.push(fret_core::SceneChunkManifestEntry::new(
        fret_core::SceneChunk::from_scene(&scene),
        Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
        Point::new(Px(2.0), Px(3.0)),
    ));
    let mut previous_storage = None;
    for _ in 0..3 {
        let command = renderer.render_scene(
            &ctx.device,
            &ctx.queue,
            RenderSceneParams {
                format,
                target_view: &view,
                source: RenderSceneSourceSelection::chunk_manifest(&manifest, None),
                clear: ClearColor::default(),
                scale_factor: 1.0,
                viewport_size,
            },
        );
        ctx.queue.submit([command]);
        ctx.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("complete direct scratch frame");
        assert!(renderer.scene_encoding_state.cache_key().is_none());
        assert!(renderer.scene_encoding_state.cache().instances.is_empty());
        assert!(
            renderer
                .scene_encoding_state
                .cache()
                .ordered_draws
                .is_empty()
        );
        let scratch = renderer.scene_encoding_state.direct_scratch();
        assert_eq!(scratch.instances.len(), 1);
        assert!(!scratch.uniforms.is_empty());
        let storage = (
            scratch.instances.as_ptr(),
            scratch.instances.capacity(),
            scratch.uniforms.as_ptr(),
            scratch.uniforms.capacity(),
        );
        if let Some(previous) = previous_storage {
            assert_eq!(
                storage, previous,
                "the actual encoded streams reuse their allocations"
            );
        }
        previous_storage = Some(storage);
        let perf = renderer
            .take_last_frame_perf_snapshot()
            .expect("frame work");
        assert_eq!(perf.scene_encoding_direct_frames, 1);
        assert_eq!(perf.scene_encoding_full_encode_calls, 1);
        assert_eq!(perf.scene_encoding_key_builds, 0);
        assert_eq!(perf.scene_encoding_reusable_stores, 0);
    }
    let total = renderer.take_perf_snapshot().expect("aggregate work");
    assert_eq!(total.scene_encoding_direct_frames, 3);
    assert_eq!(total.scene_encoding_full_encode_calls, 3);
    assert_eq!(total.scene_encoding_cache_hits, 0);
    assert_eq!(total.scene_encoding_reusable_stores, 0);
    assert!(pollster::block_on(validation.pop()).is_none());
}
