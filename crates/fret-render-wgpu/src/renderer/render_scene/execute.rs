use super::super::*;
use super::helpers::render_plan_trace_fingerprint;
use super::uploads::FrameUploadResources;

impl Renderer {
    pub(super) fn render_scene_execute(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        params: RenderSceneParams<'_>,
    ) -> wgpu::CommandBuffer {
        let frame_index = self.diagnostics_state.next_render_scene_frame_index();
        self.custom_effect_v3_pyramid.reset_frame_local_caches();

        let RenderSceneParams {
            format,
            target_view,
            source,
            clear,
            scale_factor,
            viewport_size,
        } = params;
        let source_selection = source;
        let source = source_selection.source();
        let assembly_manifest = source_selection.assembly_manifest();

        let trace_enabled = tracing::enabled!(tracing::Level::TRACE);
        let render_scene_span = if trace_enabled {
            tracing::trace_span!(
                "fret.renderer.render_scene",
                frame_index,
                ops = render_scene_source_ops_len(source_selection),
                scene_chunk_inputs = assembly_manifest.map_or(0, |manifest| manifest.len()),
                viewport_w = viewport_size.0,
                viewport_h = viewport_size.1,
                scale_factor,
                format = ?format,
                encoding_cache_hit = tracing::field::Empty,
                encoding_cache_miss_reasons = tracing::field::Empty,
                encoding_cache_miss_reason = tracing::field::Empty,
                plan_passes = tracing::field::Empty,
                plan_segments = tracing::field::Empty,
                plan_degradations = tracing::field::Empty,
                plan_estimated_peak_intermediate_bytes = tracing::field::Empty,
                plan_fingerprint = tracing::field::Empty,
            )
        } else {
            tracing::Span::none()
        };
        let _render_scene_guard = render_scene_span.enter();

        let perf_enabled = self.diagnostics_state.perf_enabled();
        let mut frame_perf = RenderPerfStats::default();
        if perf_enabled {
            self.begin_frame_perf_collection(&mut frame_perf);
            record_render_scene_source_perf(source_selection, &mut frame_perf);
            record_scene_chunk_input_perf(assembly_manifest, &mut frame_perf);
        }

        #[cfg(debug_assertions)]
        {
            let validation_scene = match source {
                RenderSceneSource::FlatCompat { scene } => Some(scene),
                RenderSceneSource::ChunkManifest { debug_scene, .. } => debug_scene,
            };
            if let Some(scene) = validation_scene
                && let Err(e) = scene.validate()
            {
                panic!("invalid scene: {e}");
            }
        }

        let payload_route_supported = source_selection.chunk_support().is_supported();
        #[cfg(feature = "scene-encoding-reference")]
        let payload_route_supported =
            payload_route_supported && !self.direct_compact_reference_enabled();
        let compact_scene = match source {
            RenderSceneSource::ChunkManifest { manifest, .. } if !payload_route_supported => {
                Some(assemble_closed_manifest(self, manifest))
            }
            _ => None,
        };
        let encoding_scene = match source {
            RenderSceneSource::FlatCompat { scene } => Some(scene),
            RenderSceneSource::ChunkManifest { .. } => compact_scene.as_ref(),
        };

        let path_samples = self.ensure_frame_pipelines_and_path_samples(
            device,
            queue,
            format,
            viewport_size,
            perf_enabled,
            trace_enabled,
            &mut frame_perf,
        );

        let text_frame_resources = match encoding_scene {
            Some(scene) => {
                let text_frame_resources = self.prepare_text_for_frame(
                    queue,
                    scene,
                    scale_factor,
                    viewport_size,
                    frame_index,
                    perf_enabled,
                    trace_enabled,
                    &mut frame_perf,
                );
                self.prepare_svg_for_frame(
                    device,
                    queue,
                    scene,
                    scale_factor,
                    frame_index,
                    perf_enabled,
                    trace_enabled,
                    &mut frame_perf,
                );
                if compact_scene.is_some() {
                    self.assert_compact_svg_prepared(scene, scale_factor);
                }
                text_frame_resources
            }
            None => PreparedTextFrameResources {
                scene_resource_fingerprint: 0,
            },
        };
        let (encoding, cached_frame) = match () {
            #[cfg(feature = "scene-encoding-reference")]
            () if self.direct_compact_reference_enabled() => {
                let scene = encoding_scene.expect("direct encoding requires a resolved scene");
                let mut encoding = self.scene_encoding_state.take_direct_frame_scratch();
                self.encode_complete_scene_for_frame(
                    frame_index,
                    scene,
                    scale_factor,
                    viewport_size,
                    format.is_srgb(),
                    &mut encoding,
                    perf_enabled,
                    trace_enabled,
                    &mut frame_perf,
                );
                if perf_enabled {
                    frame_perf.scene_encoding_direct_frames += 1;
                }
                (encoding, None)
            }
            () => {
                let scene_chunk_encoding_context =
                    self.build_scene_chunk_encoding_context(format, viewport_size, scale_factor);
                #[cfg(feature = "scene-encoding-reference")]
                if perf_enabled {
                    frame_perf.scene_encoding_context_builds += 1;
                }
                // Compact encoding owns this frame's streams; do not build speculative entry payloads.
                let payload_manifest = if compact_scene.is_some() {
                    None
                } else {
                    assembly_manifest
                };
                self.record_scene_chunk_encoding_key_cache_for_frame(
                    payload_manifest,
                    scene_chunk_encoding_context,
                    scale_factor,
                    perf_enabled,
                    &mut frame_perf,
                );

                let (key, encoding, cache_hit) = match source {
                    RenderSceneSource::ChunkManifest { manifest, .. }
                        if compact_scene.is_none() =>
                    {
                        let ChunkLaunchSupport::Supported { stream_class } =
                            source_selection.chunk_support()
                        else {
                            panic!(
                                "authoritative scene chunk manifest selected without launch support: {:?}",
                                source_selection.chunk_support()
                            );
                        };
                        let key = self.build_scene_encoding_cache_key_for_scene_chunks(
                            format,
                            viewport_size,
                            scale_factor,
                            manifest,
                            text_frame_resources.scene_resource_fingerprint,
                        );
                        #[cfg(feature = "scene-encoding-reference")]
                        if perf_enabled {
                            frame_perf.scene_encoding_key_builds += 1;
                        }
                        if let Some((encoding, cache_hit)) = self
                            .acquire_scene_encoding_from_chunk_payloads_for_frame(
                                key,
                                manifest,
                                scene_chunk_encoding_context,
                                stream_class,
                                perf_enabled,
                                trace_enabled,
                                &render_scene_span,
                                &mut frame_perf,
                            )
                        {
                            (key, encoding, cache_hit)
                        } else {
                            panic!(
                                "authoritative resource-free quad scene chunks could not be assembled"
                            );
                        }
                    }
                    _ => {
                        let scene =
                            encoding_scene.expect("complete encoding requires a resolved scene");
                        let key = match source {
                            RenderSceneSource::FlatCompat { .. } => self
                                .build_scene_encoding_cache_key(
                                    format,
                                    viewport_size,
                                    scale_factor,
                                    scene,
                                    text_frame_resources.scene_resource_fingerprint,
                                ),
                            RenderSceneSource::ChunkManifest { manifest, .. } => self
                                .build_scene_encoding_cache_key_for_scene_chunks(
                                    format,
                                    viewport_size,
                                    scale_factor,
                                    manifest,
                                    text_frame_resources.scene_resource_fingerprint,
                                ),
                        };
                        #[cfg(feature = "scene-encoding-reference")]
                        if perf_enabled {
                            frame_perf.scene_encoding_key_builds += 1;
                        }
                        let (encoding, cache_hit) = self.acquire_scene_encoding_for_frame(
                            key,
                            frame_index,
                            scene,
                            scale_factor,
                            viewport_size,
                            format.is_srgb(),
                            perf_enabled,
                            trace_enabled,
                            &render_scene_span,
                            &mut frame_perf,
                        );
                        (key, encoding, cache_hit)
                    }
                };

                (encoding, Some((key, cache_hit)))
            }
        };

        self.maybe_dump_render_text_json(frame_index, viewport_size, &encoding);

        if perf_enabled {
            frame_perf.material_quad_ops = frame_perf
                .material_quad_ops
                .saturating_add(encoding.material_quad_ops);
            frame_perf.material_sampled_quad_ops = frame_perf
                .material_sampled_quad_ops
                .saturating_add(encoding.material_sampled_quad_ops);
            frame_perf.material_distinct = frame_perf
                .material_distinct
                .saturating_add(encoding.material_distinct);
            frame_perf.material_unknown_ids = frame_perf
                .material_unknown_ids
                .saturating_add(encoding.material_unknown_ids);
            frame_perf.material_degraded_due_to_budget = frame_perf
                .material_degraded_due_to_budget
                .saturating_add(encoding.material_degraded_due_to_budget);
            frame_perf.path_material_paints_degraded_to_solid_base = frame_perf
                .path_material_paints_degraded_to_solid_base
                .saturating_add(encoding.path_material_paints_degraded_to_solid_base);
        }

        let postprocess = self.pick_debug_postprocess(viewport_size, format);
        let plan = self.compile_render_plan_for_scene(
            frame_index,
            perf_enabled,
            trace_enabled,
            &encoding,
            scale_factor,
            viewport_size,
            format,
            clear.0,
            path_samples,
            postprocess,
            &mut frame_perf,
        );
        self.sync_path_intermediate_for_plan(
            device,
            viewport_size,
            format,
            path_samples,
            &plan.passes,
        );
        plan.debug_validate();
        if self
            .render_scene_config_state
            .render_plan_strict_output_clear()
        {
            plan.debug_validate_first_output_write_is_clear();
        }
        render_scene_span.record("plan_passes", plan.passes.len() as u64);
        render_scene_span.record("plan_segments", plan.segments.len() as u64);
        render_scene_span.record("plan_degradations", plan.degradations.len() as u64);
        render_scene_span.record(
            "plan_estimated_peak_intermediate_bytes",
            plan.compile_stats.estimated_peak_intermediate_bytes,
        );
        if trace_enabled {
            render_scene_span.record(
                "plan_fingerprint",
                render_plan_trace_fingerprint(&plan.passes),
            );
        }
        self.record_render_plan_diagnostics_for_frame(
            perf_enabled,
            &plan,
            viewport_size,
            format,
            frame_index,
            postprocess,
            encoding.ordered_draws.len(),
            &encoding.effect_markers,
            &mut frame_perf,
        );
        let payload_alignment = match () {
            #[cfg(feature = "scene-encoding-reference")]
            () if self.direct_compact_reference_enabled() => {
                super::super::scene_chunk_encoding_cache::SceneChunkPayloadPlanAlignment::default()
            }
            () => self.record_scene_chunk_payload_plan_alignment_for_frame(
                &plan,
                &encoding,
                perf_enabled,
                &mut frame_perf,
            ),
        };

        let (upload_resources, upload_elapsed) = fret_perf::measure_span(
            perf_enabled,
            trace_enabled,
            || {
                tracing::trace_span!(
                    "fret.renderer.upload",
                    frame_index,
                    passes = plan.passes.len() as u32,
                    uniforms = encoding.uniforms.len() as u32,
                    clips = encoding.clips.len() as u32,
                    masks = encoding.masks.len() as u32,
                )
            },
            || {
                self.ensure_effect_pipelines_for_plan(device, format, path_samples, &plan);
                self.upload_frame_uniforms_and_prepare_bind_groups(
                    device,
                    queue,
                    &encoding.uniforms,
                    &encoding.clips,
                    &encoding.masks,
                    &encoding.ordered_draws,
                    &encoding.uniform_mask_images,
                    perf_enabled,
                    &mut frame_perf,
                );

                self.upload_frame_geometry(
                    device,
                    queue,
                    &plan,
                    &payload_alignment,
                    viewport_size,
                    &encoding.instances,
                    &encoding.path_paints,
                    &encoding.text_paints,
                    &encoding.viewport_vertices,
                    &encoding.text_glyph_instances,
                    &encoding.text_vertices,
                    &encoding.path_vertices,
                    perf_enabled,
                    &mut frame_perf,
                )
            },
        );
        let FrameUploadResources {
            quad_instance_bind_group,
            text_paint_bind_group,
            path_paint_bind_group,
            viewport_vertex_buffer,
            text_glyph_instance_buffer,
            text_vertex_buffer,
            path_vertex_buffer,
            quad_vertex_bases,
        } = upload_resources;
        if let Some(upload_elapsed) = upload_elapsed {
            frame_perf.upload += upload_elapsed;
        }

        self.upload_render_space_uniforms_for_plan(queue, &plan);

        let cmd = self.dispatch_render_plan(
            device,
            queue,
            frame_index,
            format,
            target_view,
            viewport_size,
            &plan,
            &encoding,
            &quad_vertex_bases,
            &viewport_vertex_buffer,
            &text_glyph_instance_buffer,
            &text_vertex_buffer,
            &path_vertex_buffer,
            &quad_instance_bind_group,
            &text_paint_bind_group,
            &path_paint_bind_group,
            perf_enabled,
            trace_enabled,
            &mut frame_perf,
        );

        self.frame_scratch_state
            .store_plan_quad_bases(quad_vertex_bases);

        match cached_frame {
            Some((key, cache_hit)) => {
                self.scene_encoding_state
                    .store_after_frame(key, cache_hit, encoding);
                #[cfg(feature = "scene-encoding-reference")]
                if perf_enabled {
                    frame_perf.scene_encoding_reusable_stores += 1;
                }
            }
            #[cfg(feature = "scene-encoding-reference")]
            None => self
                .scene_encoding_state
                .recycle_direct_frame_scratch(encoding),
            #[cfg(not(feature = "scene-encoding-reference"))]
            None => unreachable!("only the reference feature can select unkeyed scratch"),
        }
        if perf_enabled {
            self.finalize_frame_perf_after_dispatch(&mut frame_perf);
        }
        cmd
    }

    fn assert_compact_svg_prepared(&self, scene: &Scene, scale_factor: f32) {
        let mut transforms = vec![Transform2D::IDENTITY];
        for (index, op) in scene.ops().iter().enumerate() {
            let (rect, svg, fit, kind) = match *op {
                SceneOp::PushTransform { transform } => {
                    let current = *transforms.last().expect("validated transform stack");
                    transforms.push(current * transform);
                    continue;
                }
                SceneOp::PopTransform => {
                    transforms.pop();
                    continue;
                }
                SceneOp::SvgMaskIcon { rect, svg, fit, .. } => {
                    (rect, svg, fit, SvgRasterKind::AlphaMask)
                }
                SceneOp::SvgImage { rect, svg, fit, .. } => (rect, svg, fit, SvgRasterKind::Rgba),
                _ => continue,
            };
            // Match the existing SVG preparation and draw key, including nested entry transforms.
            let transform = *transforms.last().expect("validated transform stack");
            let scale = if let Some((scale, _)) = transform.as_translation_uniform_scale()
                && scale.is_finite()
                && scale > 0.0
            {
                scale
            } else {
                let sx = (transform.a * transform.a + transform.b * transform.b).sqrt();
                let sy = (transform.c * transform.c + transform.d * transform.d).sqrt();
                let scale = sx.max(sy);
                if scale.is_finite() && scale > 0.0 {
                    scale
                } else {
                    1.0
                }
            };
            let key_rect = Rect::new(
                rect.origin,
                Size::new(
                    Px(rect.size.width.0 * scale),
                    Px(rect.size.height.0 * scale),
                ),
            );
            let key = self.svg_raster_key(svg, key_rect, scale_factor, kind, fit);
            assert!(
                self.svg_raster_state
                    .rasters
                    .get(&key)
                    .is_some_and(|raster| {
                        self.gpu_resources.image_view(raster.image).is_some()
                    }),
                "invalid scene chunk manifest: required SVG preparation failed at op {index} ({svg:?})",
            );
        }
    }
}

fn assemble_closed_manifest(
    renderer: &Renderer,
    manifest: &fret_core::SceneChunkManifest,
) -> Scene {
    use fret_core::SceneChunkScopeKind;

    // Check every entry before replay: separately open/inherited entries must not cancel out.
    for entry in manifest.entries() {
        assert!(
            entry.chunk().closure().is_scope_closed(),
            "invalid scene chunk manifest entry {}: {:?}",
            entry.order_index(),
            entry.chunk().closure().scope_unsupported_reasons(),
        );
        let origin = entry.scene_origin();
        let bounds = entry.local_bounds();
        assert!(
            origin.x.0.is_finite()
                && origin.y.0.is_finite()
                && bounds.origin.x.0.is_finite()
                && bounds.origin.y.0.is_finite()
                && bounds.size.width.0.is_finite()
                && bounds.size.height.0.is_finite(),
            "invalid scene chunk manifest entry {}: non-finite placement",
            entry.order_index(),
        );
        // Check the complete directory on every frame, before preparation or a warm cache lookup.
        let resources = entry.chunk().closure().resources();
        for (kind, present) in [
            (
                "image",
                resources
                    .images()
                    .iter()
                    .all(|&id| renderer.gpu_resources.image_view(id).is_some()),
            ),
            (
                "SVG",
                resources
                    .svgs()
                    .iter()
                    .all(|&id| renderer.svg_registry_state.bytes_arc(id).is_some()),
            ),
            (
                "path",
                resources
                    .paths()
                    .iter()
                    .all(|&id| renderer.path_state.prepared(id).is_some()),
            ),
            // This query only looks up the blob's shape; it does not materialize render glyphs.
            (
                "text blob",
                resources
                    .text_blobs()
                    .iter()
                    .all(|&id| renderer.text_system.caret_stops(id).is_some()),
            ),
            (
                "material",
                resources
                    .materials()
                    .iter()
                    .all(|&id| renderer.material_effect_state.materials.contains_key(id)),
            ),
            (
                "effect",
                resources.effects().iter().all(|&id| {
                    renderer
                        .material_effect_state
                        .custom_effects
                        .contains_key(id)
                }),
            ),
            (
                "render target",
                resources
                    .render_targets()
                    .iter()
                    .all(|&id| renderer.gpu_resources.render_target_view(id).is_some()),
            ),
        ] {
            assert!(
                present,
                "invalid scene chunk manifest entry {}: missing {kind} resource",
                entry.order_index(),
            );
        }
    }

    // An empty manifest is a complete clear-only frame. Replay preserves the text-blob index.
    let mut scene = Scene::default();
    for entry in manifest.entries() {
        entry
            .chunk()
            .replay_translated_into(&mut scene, entry.scene_origin());
    }
    // Closure metadata alone cannot detect mask/effect crossings or non-finite operation data.
    if let Err(error) = scene.validate() {
        panic!("invalid scene chunk manifest: {error}");
    }
    // Validate only shared stack domains. Ordinary clips may outlive an effect independently;
    // path clips, content effects and composite groups also own nested draw targets.
    let mut targets = Vec::new();
    let mut scissors = Vec::new();
    let mut mask_scopes = Vec::new();
    let mut clip_paths = Vec::new();
    for (index, op) in scene.ops().iter().enumerate() {
        let valid = match *op {
            SceneOp::PushEffect { mode, .. } => {
                let content = mode == fret_core::EffectMode::FilterContent;
                mask_scopes.push((SceneChunkScopeKind::Effect, content));
                if content {
                    targets.push(SceneChunkScopeKind::Effect);
                }
                true
            }
            SceneOp::PopEffect => match mask_scopes.pop() {
                Some((SceneChunkScopeKind::Effect, content)) => {
                    !content || targets.pop() == Some(SceneChunkScopeKind::Effect)
                }
                _ => false,
            },
            SceneOp::PushCompositeGroup { desc } => {
                assert!(
                    desc.opacity.is_finite(),
                    "invalid scene chunk manifest: non-finite composite opacity at op {index}",
                );
                targets.push(SceneChunkScopeKind::Composite);
                scissors.push(SceneChunkScopeKind::Composite);
                mask_scopes.push((SceneChunkScopeKind::Composite, true));
                true
            }
            SceneOp::PopCompositeGroup => {
                targets.pop() == Some(SceneChunkScopeKind::Composite)
                    && scissors.pop() == Some(SceneChunkScopeKind::Composite)
                    && mask_scopes.pop() == Some((SceneChunkScopeKind::Composite, true))
            }
            SceneOp::PushClipRect { .. } | SceneOp::PushClipRRect { .. } => {
                scissors.push(SceneChunkScopeKind::Clip);
                clip_paths.push(false);
                true
            }
            SceneOp::PushClipPath { .. } => {
                targets.push(SceneChunkScopeKind::Clip);
                scissors.push(SceneChunkScopeKind::Clip);
                clip_paths.push(true);
                true
            }
            SceneOp::PopClip => {
                scissors.pop() == Some(SceneChunkScopeKind::Clip)
                    && match clip_paths.pop() {
                        Some(true) => targets.pop() == Some(SceneChunkScopeKind::Clip),
                        Some(false) => true,
                        None => false,
                    }
            }
            _ => true,
        };
        assert!(
            valid,
            "invalid scene chunk manifest: crossed composition scope at op {index}"
        );
    }
    scene
}

fn render_scene_source_ops_len(source: RenderSceneSourceSelection<'_>) -> usize {
    match source.source() {
        RenderSceneSource::FlatCompat { scene } => scene.ops_len(),
        RenderSceneSource::ChunkManifest { manifest, .. } => manifest.ops_len(),
    }
}

fn record_scene_chunk_input_perf(
    scene_chunks: Option<&fret_core::SceneChunkManifest>,
    frame_perf: &mut RenderPerfStats,
) {
    let Some(scene_chunks) = scene_chunks else {
        return;
    };
    frame_perf.scene_chunk_input_chunks = scene_chunks.len() as u64;
    frame_perf.scene_chunk_input_ops = scene_chunks.ops_len() as u64;
    frame_perf.scene_chunk_input_fingerprint = scene_chunks.fingerprint();
}

fn record_render_scene_source_perf(
    source_selection: RenderSceneSourceSelection<'_>,
    frame_perf: &mut RenderPerfStats,
) {
    match source_selection.source() {
        RenderSceneSource::FlatCompat { .. } => {
            frame_perf.render_scene_source_flat_compat_frames = 1;
        }
        RenderSceneSource::ChunkManifest { .. } => {
            frame_perf.render_scene_source_chunk_manifest_frames = 1;
        }
    }

    let ChunkLaunchSupport::Unsupported { reason, .. } = source_selection.chunk_support() else {
        return;
    };

    // Payload admission reasons do not turn an authoritative compact frame into FlatCompat.
    if !matches!(reason, ChunkLaunchUnsupportedReason::NoManifest)
        && matches!(
            source_selection.source(),
            RenderSceneSource::FlatCompat { .. }
        )
    {
        frame_perf.render_scene_source_flat_compat_unsupported_frames = 1;
    }

    match reason {
        ChunkLaunchUnsupportedReason::NoManifest => {}
        ChunkLaunchUnsupportedReason::EmptyManifest => {
            frame_perf.render_scene_source_unsupported_empty_manifest = 1;
        }
        ChunkLaunchUnsupportedReason::MixedStreams => {
            frame_perf.render_scene_source_unsupported_mixed_streams = 1;
        }
        ChunkLaunchUnsupportedReason::ManifestUnsupported(reason) => match reason {
            fret_core::SceneChunkManifestUnsupportedReason::EmptyManifest => {
                frame_perf.render_scene_source_unsupported_empty_manifest = 1;
            }
            fret_core::SceneChunkManifestUnsupportedReason::EntryScopeUnsupported { .. } => {
                frame_perf.render_scene_source_unsupported_scope = 1;
            }
            fret_core::SceneChunkManifestUnsupportedReason::EntrySideTableRequired { .. } => {
                frame_perf.render_scene_source_unsupported_side_tables = 1;
            }
        },
    }
}

// FrameTargets moved to `renderer/frame_targets.rs`.
