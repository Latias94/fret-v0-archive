use fret_render_wgpu::{
    GeometryUploadPerfSnapshot, RenderPerfSnapshot, SceneEncodingCacheMissHistogramSnapshot,
};
use serde::Serialize;

/// Preserves the backend snapshot's collection scope and profiling gates.
/// Detailed encoding timings require `FRET_DIAG_RENDERER_ENCODE_FAMILY_PROFILE`;
/// their zero values alone do not establish that no work occurred.
#[derive(Debug, Serialize)]
pub(crate) struct RendererWork {
    pub(crate) frames: u64,

    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_direct_frames: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_full_encode_calls: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_context_builds: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_key_builds: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_fragment_maintenance_calls: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_payload_alignment_calls: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_encoding_reusable_stores: u64,

    // Key hits and payload hits retain their distinct backend meanings.
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_chunk_encoding_key_cache_hits: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_chunk_encoding_key_cache_misses: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_chunk_encoding_payload_cache_hits: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_chunk_encoding_payload_cache_misses: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_chunk_encoding_payload_chunks_encoded: u64,
    #[cfg(feature = "scene-encoding-reference")]
    pub(crate) scene_chunk_encoding_payload_entries_live: u64,

    pub(crate) encode_scene_us: u64,
    pub(crate) ensure_pipelines_us: u64,
    pub(crate) plan_compile_us: u64,
    pub(crate) upload_us: u64,
    pub(crate) record_passes_us: u64,
    pub(crate) encoder_finish_us: u64,
    pub(crate) prepare_svg_us: u64,
    pub(crate) prepare_text_us: u64,
    pub(crate) prepare_text_collect_pin_keys_us: u64,
    pub(crate) prepare_text_bucket_delta_us: u64,
    pub(crate) prepare_text_prewarm_us: u64,
    pub(crate) prepare_text_pin_bucket_update_us: u64,
    pub(crate) prepare_text_flush_uploads_us: u64,
    pub(crate) encode_scene_stack_us: u64,
    pub(crate) encode_scene_clip_us: u64,
    pub(crate) encode_scene_mask_us: u64,
    pub(crate) encode_scene_effect_us: u64,
    pub(crate) encode_scene_quad_us: u64,
    pub(crate) encode_scene_image_us: u64,
    pub(crate) encode_scene_text_us: u64,
    pub(crate) encode_scene_path_us: u64,
    pub(crate) encode_scene_viewport_us: u64,
    pub(crate) encode_scene_flush_us: u64,
    pub(crate) encode_scene_text_shadow_us: u64,
    pub(crate) encode_scene_text_setup_us: u64,
    pub(crate) encode_scene_text_glyphs_us: u64,
    pub(crate) encode_scene_text_glyph_transform_us: u64,
    pub(crate) encode_scene_text_glyph_emit_us: u64,
    pub(crate) encode_scene_text_group_flush_us: u64,

    pub(crate) draw_calls: u64,
    pub(crate) text_draw_calls: u64,
    pub(crate) quad_draw_calls: u64,
    pub(crate) viewport_draw_calls: u64,
    pub(crate) image_draw_calls: u64,
    pub(crate) path_draw_calls: u64,
    pub(crate) mask_draw_calls: u64,
    pub(crate) fullscreen_draw_calls: u64,
    pub(crate) clip_mask_draw_calls: u64,
    pub(crate) pipeline_switches: u64,
    pub(crate) bind_group_switches: u64,
    pub(crate) uniform_bind_group_switches: u64,
    pub(crate) texture_bind_group_switches: u64,
    pub(crate) scissor_sets: u64,

    pub(crate) geometry_upload: GeometryUploadWork,

    // Texture payload bytes include source-side row padding. Image/SVG counters are
    // drained from process-global atomics; attribution to this frame is best-effort.
    // Text atlas counters also retain the backend's best-effort diagnostic semantics.
    // Backend fallback/material texture initialization is outside these counters.
    pub(crate) svg_uploads: u64,
    pub(crate) svg_upload_bytes: u64,
    pub(crate) image_uploads: u64,
    pub(crate) image_upload_bytes: u64,
    pub(crate) text_atlas_uploads: u64,
    pub(crate) text_atlas_upload_bytes: u64,

    // Current GPU registry generations sampled from the backend resource owner.
    pub(crate) gpu_image_registry_generation: u64,
    pub(crate) gpu_render_target_registry_generation: u64,

    pub(crate) encode_scene_stack_ops: u64,
    pub(crate) encode_scene_clip_ops: u64,
    pub(crate) encode_scene_mask_ops: u64,
    pub(crate) encode_scene_effect_ops: u64,
    pub(crate) encode_scene_quad_ops: u64,
    pub(crate) encode_scene_image_ops: u64,
    pub(crate) encode_scene_text_ops: u64,
    pub(crate) encode_scene_path_ops: u64,
    pub(crate) encode_scene_viewport_ops: u64,
    pub(crate) encode_scene_flushes: u64,
    pub(crate) encode_scene_text_vertex_grow_events: u64,
    pub(crate) encode_scene_text_transform_fast_path_glyphs: u64,
    pub(crate) encode_scene_text_transform_generic_glyphs: u64,

    pub(crate) prepare_text_scene_text_blobs: u64,
    pub(crate) prepare_text_fast_scene_bucket_reuses: u64,
    pub(crate) prepare_text_pinned_glyph_keys: u64,
    pub(crate) prepare_text_prewarm_glyph_keys: u64,
    pub(crate) prepare_text_retained_glyph_keys: u64,
    pub(crate) prepare_text_added_glyph_keys: u64,
    pub(crate) prepare_text_removed_glyph_keys: u64,
    pub(crate) text_atlas_revision: u64,
    pub(crate) text_scene_resource_blobs: u64,
    pub(crate) text_scene_resource_glyphs: u64,
    pub(crate) text_scene_resource_missing_glyph_resources: u64,
    pub(crate) text_scene_resource_reset_generation: u64,
    pub(crate) text_scene_resource_fingerprint_changed: u64,
    pub(crate) text_atlas_revision_changed_scene_text_resources_stable: u64,
    pub(crate) text_atlas_evicted_glyphs: u64,
    pub(crate) text_atlas_evicted_pages: u64,
    pub(crate) text_atlas_evicted_page_glyphs: u64,
    pub(crate) text_atlas_resets: u64,

    pub(crate) scene_encoding_cache_hits: u64,
    pub(crate) scene_encoding_cache_misses: u64,
    pub(crate) scene_encoding_cache_last_miss_reasons: u64,
    pub(crate) scene_encoding_cache_miss_histogram: SceneEncodingCacheMisses,
    pub(crate) svg_raster_cache_hits: u64,
    pub(crate) svg_raster_cache_misses: u64,
    pub(crate) svg_raster_budget_evictions: u64,
    pub(crate) svg_mask_atlas_page_evictions: u64,
    pub(crate) svg_mask_atlas_entries_evicted: u64,
    pub(crate) clip_path_mask_cache_hits: u64,
    pub(crate) clip_path_mask_cache_misses: u64,
    pub(crate) custom_effect_v3_pyramid_cache_hits: u64,
    pub(crate) custom_effect_v3_pyramid_cache_misses: u64,
}

impl From<RenderPerfSnapshot> for RendererWork {
    fn from(perf: RenderPerfSnapshot) -> Self {
        Self {
            frames: perf.frames,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_direct_frames: perf.scene_encoding_direct_frames,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_full_encode_calls: perf.scene_encoding_full_encode_calls,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_context_builds: perf.scene_encoding_context_builds,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_key_builds: perf.scene_encoding_key_builds,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_fragment_maintenance_calls: perf
                .scene_encoding_fragment_maintenance_calls,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_payload_alignment_calls: perf.scene_encoding_payload_alignment_calls,
            #[cfg(feature = "scene-encoding-reference")]
            scene_encoding_reusable_stores: perf.scene_encoding_reusable_stores,
            #[cfg(feature = "scene-encoding-reference")]
            scene_chunk_encoding_key_cache_hits: perf.scene_chunk_encoding_key_cache_hits,
            #[cfg(feature = "scene-encoding-reference")]
            scene_chunk_encoding_key_cache_misses: perf.scene_chunk_encoding_key_cache_misses,
            #[cfg(feature = "scene-encoding-reference")]
            scene_chunk_encoding_payload_cache_hits: perf.scene_chunk_encoding_payload_cache_hits,
            #[cfg(feature = "scene-encoding-reference")]
            scene_chunk_encoding_payload_cache_misses: perf
                .scene_chunk_encoding_payload_cache_misses,
            #[cfg(feature = "scene-encoding-reference")]
            scene_chunk_encoding_payload_chunks_encoded: perf
                .scene_chunk_encoding_payload_chunks_encoded,
            #[cfg(feature = "scene-encoding-reference")]
            scene_chunk_encoding_payload_entries_live: perf
                .scene_chunk_encoding_payload_entries_live,
            encode_scene_us: perf.encode_scene_us,
            ensure_pipelines_us: perf.ensure_pipelines_us,
            plan_compile_us: perf.plan_compile_us,
            upload_us: perf.upload_us,
            record_passes_us: perf.record_passes_us,
            encoder_finish_us: perf.encoder_finish_us,
            prepare_svg_us: perf.prepare_svg_us,
            prepare_text_us: perf.prepare_text_us,
            prepare_text_collect_pin_keys_us: perf.prepare_text_collect_pin_keys_us,
            prepare_text_bucket_delta_us: perf.prepare_text_bucket_delta_us,
            prepare_text_prewarm_us: perf.prepare_text_prewarm_us,
            prepare_text_pin_bucket_update_us: perf.prepare_text_pin_bucket_update_us,
            prepare_text_flush_uploads_us: perf.prepare_text_flush_uploads_us,
            encode_scene_stack_us: perf.encode_scene_stack_us,
            encode_scene_clip_us: perf.encode_scene_clip_us,
            encode_scene_mask_us: perf.encode_scene_mask_us,
            encode_scene_effect_us: perf.encode_scene_effect_us,
            encode_scene_quad_us: perf.encode_scene_quad_us,
            encode_scene_image_us: perf.encode_scene_image_us,
            encode_scene_text_us: perf.encode_scene_text_us,
            encode_scene_path_us: perf.encode_scene_path_us,
            encode_scene_viewport_us: perf.encode_scene_viewport_us,
            encode_scene_flush_us: perf.encode_scene_flush_us,
            encode_scene_text_shadow_us: perf.encode_scene_text_shadow_us,
            encode_scene_text_setup_us: perf.encode_scene_text_setup_us,
            encode_scene_text_glyphs_us: perf.encode_scene_text_glyphs_us,
            encode_scene_text_glyph_transform_us: perf.encode_scene_text_glyph_transform_us,
            encode_scene_text_glyph_emit_us: perf.encode_scene_text_glyph_emit_us,
            encode_scene_text_group_flush_us: perf.encode_scene_text_group_flush_us,
            draw_calls: perf.draw_calls,
            text_draw_calls: perf.text_draw_calls,
            quad_draw_calls: perf.quad_draw_calls,
            viewport_draw_calls: perf.viewport_draw_calls,
            image_draw_calls: perf.image_draw_calls,
            path_draw_calls: perf.path_draw_calls,
            mask_draw_calls: perf.mask_draw_calls,
            fullscreen_draw_calls: perf.fullscreen_draw_calls,
            clip_mask_draw_calls: perf.clip_mask_draw_calls,
            pipeline_switches: perf.pipeline_switches,
            bind_group_switches: perf.bind_group_switches,
            uniform_bind_group_switches: perf.uniform_bind_group_switches,
            texture_bind_group_switches: perf.texture_bind_group_switches,
            scissor_sets: perf.scissor_sets,
            geometry_upload: perf.geometry_upload.into(),
            svg_uploads: perf.svg_uploads,
            svg_upload_bytes: perf.svg_upload_bytes,
            image_uploads: perf.image_uploads,
            image_upload_bytes: perf.image_upload_bytes,
            text_atlas_uploads: perf.text_atlas_uploads,
            text_atlas_upload_bytes: perf.text_atlas_upload_bytes,
            gpu_image_registry_generation: perf.gpu_image_registry_generation,
            gpu_render_target_registry_generation: perf.gpu_render_target_registry_generation,
            encode_scene_stack_ops: perf.encode_scene_stack_ops,
            encode_scene_clip_ops: perf.encode_scene_clip_ops,
            encode_scene_mask_ops: perf.encode_scene_mask_ops,
            encode_scene_effect_ops: perf.encode_scene_effect_ops,
            encode_scene_quad_ops: perf.encode_scene_quad_ops,
            encode_scene_image_ops: perf.encode_scene_image_ops,
            encode_scene_text_ops: perf.encode_scene_text_ops,
            encode_scene_path_ops: perf.encode_scene_path_ops,
            encode_scene_viewport_ops: perf.encode_scene_viewport_ops,
            encode_scene_flushes: perf.encode_scene_flushes,
            encode_scene_text_vertex_grow_events: perf.encode_scene_text_vertex_grow_events,
            encode_scene_text_transform_fast_path_glyphs: perf
                .encode_scene_text_transform_fast_path_glyphs,
            encode_scene_text_transform_generic_glyphs: perf
                .encode_scene_text_transform_generic_glyphs,
            prepare_text_scene_text_blobs: perf.prepare_text_scene_text_blobs,
            prepare_text_fast_scene_bucket_reuses: perf.prepare_text_fast_scene_bucket_reuses,
            prepare_text_pinned_glyph_keys: perf.prepare_text_pinned_glyph_keys,
            prepare_text_prewarm_glyph_keys: perf.prepare_text_prewarm_glyph_keys,
            prepare_text_retained_glyph_keys: perf.prepare_text_retained_glyph_keys,
            prepare_text_added_glyph_keys: perf.prepare_text_added_glyph_keys,
            prepare_text_removed_glyph_keys: perf.prepare_text_removed_glyph_keys,
            text_atlas_revision: perf.text_atlas_revision,
            text_scene_resource_blobs: perf.text_scene_resource_blobs,
            text_scene_resource_glyphs: perf.text_scene_resource_glyphs,
            text_scene_resource_missing_glyph_resources: perf
                .text_scene_resource_missing_glyph_resources,
            text_scene_resource_reset_generation: perf.text_scene_resource_reset_generation,
            text_scene_resource_fingerprint_changed: perf.text_scene_resource_fingerprint_changed,
            text_atlas_revision_changed_scene_text_resources_stable: perf
                .text_atlas_revision_changed_scene_text_resources_stable,
            text_atlas_evicted_glyphs: perf.text_atlas_evicted_glyphs,
            text_atlas_evicted_pages: perf.text_atlas_evicted_pages,
            text_atlas_evicted_page_glyphs: perf.text_atlas_evicted_page_glyphs,
            text_atlas_resets: perf.text_atlas_resets,
            scene_encoding_cache_hits: perf.scene_encoding_cache_hits,
            scene_encoding_cache_misses: perf.scene_encoding_cache_misses,
            scene_encoding_cache_last_miss_reasons: perf.scene_encoding_cache_last_miss_reasons,
            scene_encoding_cache_miss_histogram: perf.scene_encoding_cache_miss_histogram.into(),
            svg_raster_cache_hits: perf.svg_raster_cache_hits,
            svg_raster_cache_misses: perf.svg_raster_cache_misses,
            svg_raster_budget_evictions: perf.svg_raster_budget_evictions,
            svg_mask_atlas_page_evictions: perf.svg_mask_atlas_page_evictions,
            svg_mask_atlas_entries_evicted: perf.svg_mask_atlas_entries_evicted,
            clip_path_mask_cache_hits: perf.clip_path_mask_cache_hits,
            clip_path_mask_cache_misses: perf.clip_path_mask_cache_misses,
            custom_effect_v3_pyramid_cache_hits: perf.custom_effect_v3_pyramid_cache_hits,
            custom_effect_v3_pyramid_cache_misses: perf.custom_effect_v3_pyramid_cache_misses,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct GeometryUploadWork {
    /// Only the eight instrumented streams below, including paint buffers and plan quads.
    /// Excludes uniforms, textures, estimates, and allocation capacity.
    /// Saturates at `u64::MAX`, like the backend's individual byte counters.
    pub(crate) total_recorded_stream_bytes: u64,
    pub(crate) quad_instance_bytes: u64,
    pub(crate) quad_instance_write_count: u64,
    pub(crate) path_paint_bytes: u64,
    pub(crate) path_paint_write_count: u64,
    pub(crate) text_paint_bytes: u64,
    pub(crate) text_paint_write_count: u64,
    pub(crate) viewport_vertex_bytes: u64,
    pub(crate) viewport_vertex_write_count: u64,
    pub(crate) plan_quad_vertex_bytes: u64,
    pub(crate) plan_quad_vertex_write_count: u64,
    pub(crate) text_glyph_instance_bytes: u64,
    pub(crate) text_glyph_instance_write_count: u64,
    pub(crate) text_vertex_bytes: u64,
    pub(crate) text_vertex_write_count: u64,
    pub(crate) path_vertex_bytes: u64,
    pub(crate) path_vertex_write_count: u64,
    pub(crate) resident_stream_hits: u64,
    pub(crate) resident_stream_misses: u64,
    pub(crate) resident_stream_content_mismatches: u64,
    pub(crate) resident_stream_coverage_gaps: u64,
    pub(crate) resident_full_upload_fallbacks: u64,
}

impl From<GeometryUploadPerfSnapshot> for GeometryUploadWork {
    fn from(upload: GeometryUploadPerfSnapshot) -> Self {
        let total_recorded_stream_bytes = upload
            .quad_instance_bytes
            .saturating_add(upload.path_paint_bytes)
            .saturating_add(upload.text_paint_bytes)
            .saturating_add(upload.viewport_vertex_bytes)
            .saturating_add(upload.plan_quad_vertex_bytes)
            .saturating_add(upload.text_glyph_instance_bytes)
            .saturating_add(upload.text_vertex_bytes)
            .saturating_add(upload.path_vertex_bytes);

        Self {
            total_recorded_stream_bytes,
            quad_instance_bytes: upload.quad_instance_bytes,
            quad_instance_write_count: upload.quad_instance_write_count,
            path_paint_bytes: upload.path_paint_bytes,
            path_paint_write_count: upload.path_paint_write_count,
            text_paint_bytes: upload.text_paint_bytes,
            text_paint_write_count: upload.text_paint_write_count,
            viewport_vertex_bytes: upload.viewport_vertex_bytes,
            viewport_vertex_write_count: upload.viewport_vertex_write_count,
            plan_quad_vertex_bytes: upload.plan_quad_vertex_bytes,
            plan_quad_vertex_write_count: upload.plan_quad_vertex_write_count,
            text_glyph_instance_bytes: upload.text_glyph_instance_bytes,
            text_glyph_instance_write_count: upload.text_glyph_instance_write_count,
            text_vertex_bytes: upload.text_vertex_bytes,
            text_vertex_write_count: upload.text_vertex_write_count,
            path_vertex_bytes: upload.path_vertex_bytes,
            path_vertex_write_count: upload.path_vertex_write_count,
            resident_stream_hits: upload.resident_stream_hits,
            resident_stream_misses: upload.resident_stream_misses,
            resident_stream_content_mismatches: upload.resident_stream_content_mismatches,
            resident_stream_coverage_gaps: upload.resident_stream_coverage_gaps,
            resident_full_upload_fallbacks: upload.resident_full_upload_fallbacks,
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct SceneEncodingCacheMisses {
    cold_start: u64,
    format_changed: u64,
    viewport_size_changed: u64,
    scale_factor_changed: u64,
    scene_fingerprint_changed: u64,
    scene_ops_len_changed: u64,
    render_targets_generation_changed: u64,
    images_generation_changed: u64,
    text_atlas_revision_changed: u64,
    text_scene_resource_key_changed: u64,
    text_quality_key_changed: u64,
    materials_generation_changed: u64,
    material_paint_budget_changed: u64,
    material_distinct_budget_changed: u64,
    custom_effects_generation_changed: u64,
}

impl From<SceneEncodingCacheMissHistogramSnapshot> for SceneEncodingCacheMisses {
    fn from(misses: SceneEncodingCacheMissHistogramSnapshot) -> Self {
        Self {
            cold_start: misses.cold_start,
            format_changed: misses.format_changed,
            viewport_size_changed: misses.viewport_size_changed,
            scale_factor_changed: misses.scale_factor_changed,
            scene_fingerprint_changed: misses.scene_fingerprint_changed,
            scene_ops_len_changed: misses.scene_ops_len_changed,
            render_targets_generation_changed: misses.render_targets_generation_changed,
            images_generation_changed: misses.images_generation_changed,
            text_atlas_revision_changed: misses.text_atlas_revision_changed,
            text_scene_resource_key_changed: misses.text_scene_resource_key_changed,
            text_quality_key_changed: misses.text_quality_key_changed,
            materials_generation_changed: misses.materials_generation_changed,
            material_paint_budget_changed: misses.material_paint_budget_changed,
            material_distinct_budget_changed: misses.material_distinct_budget_changed,
            custom_effects_generation_changed: misses.custom_effects_generation_changed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_upload_totals_and_streams_ignore_estimates_and_other_byte_counters() {
        let streams = GeometryUploadPerfSnapshot {
            quad_instance_bytes: 64,
            quad_instance_write_count: 1,
            path_paint_bytes: 128,
            path_paint_write_count: 2,
            text_paint_bytes: 256,
            text_paint_write_count: 3,
            viewport_vertex_bytes: 512,
            viewport_vertex_write_count: 4,
            text_glyph_instance_bytes: 1024,
            text_glyph_instance_write_count: 5,
            text_vertex_bytes: 2048,
            text_vertex_write_count: 6,
            path_vertex_bytes: 4096,
            path_vertex_write_count: 7,
            plan_quad_vertex_bytes: 8192,
            plan_quad_vertex_write_count: 8,
            ..Default::default()
        };
        let snapshot = RenderPerfSnapshot {
            geometry_upload: streams,
            svg_upload_bytes: 16_384,
            image_upload_bytes: 32_768,
            text_atlas_upload_bytes: 8192,
            ..Default::default()
        };
        let with_estimates = RenderPerfSnapshot {
            geometry_upload: GeometryUploadPerfSnapshot {
                resident_dirty_range_bytes_estimate: u64::MAX,
                resident_partial_write_dry_run_bytes_estimate: u64::MAX,
                resident_partial_write_dry_run_write_count_estimate: u64::MAX,
                resident_partial_write_budget_max_bytes: u64::MAX,
                resident_partial_write_budget_max_write_count: u64::MAX,
                ..streams
            },
            render_plan_scene_chunk_candidate_upload_bytes_estimate: u64::MAX,
            scene_chunk_encoding_payload_bytes_estimate: u64::MAX,
            gpu_images_bytes_estimate: u64::MAX,
            svg_mask_atlas_bytes_live: u64::MAX,
            svg_mask_atlas_capacity_px: u64::MAX,
            intermediate_budget_bytes: u64::MAX,
            instance_bytes: u64::MAX,
            vertex_bytes: u64::MAX,
            uniform_bytes: u64::MAX,
            ..snapshot
        };

        let expected = RendererWork::from(snapshot);
        let work = RendererWork::from(with_estimates);
        let geometry = &work.geometry_upload;
        assert_eq!(geometry.total_recorded_stream_bytes, 16320);
        assert_eq!(
            [
                geometry.quad_instance_bytes,
                geometry.path_paint_bytes,
                geometry.text_paint_bytes,
                geometry.viewport_vertex_bytes,
                geometry.text_glyph_instance_bytes,
                geometry.text_vertex_bytes,
                geometry.path_vertex_bytes,
            ],
            [64, 128, 256, 512, 1024, 2048, 4096]
        );
        assert_eq!(
            serde_json::to_value(geometry).unwrap(),
            serde_json::to_value(&expected.geometry_upload).unwrap()
        );
    }
}
