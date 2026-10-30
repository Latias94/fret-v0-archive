use super::super::visible_text::visible_text_residency_for_scene;
use crate::renderer::{
    DebugPostprocess, EffectMarkerKind, OrderedDraw, PlanTarget, RenderPerfStats, RenderPlan,
    RenderPlanPass, Renderer, SceneEncoding, ScissorRect, TextDraw, TextDrawKind,
};
use crate::{TextFontFamilyConfig, WgpuContext};
use fret_core::geometry::{Point, Px, Rect, Size, Transform2D};
use fret_core::scene::{Color, DrawOrder, Paint, Scene, SceneOp, TextOutlineV1};
use fret_core::{
    FillRule, FillStyle, PathCommand, PathConstraints, PathService, PathStyle, TextBlobId,
    TextConstraints, TextInput, TextPaintStyle, TextService, TextSpan, TextStyle,
};

const VIEWPORT: (u32, u32) = (320, 96);

fn renderer_with_inter(context: &WgpuContext) -> Renderer {
    let mut renderer = Renderer::new(&context.adapter, &context.device);
    let added = renderer.add_fonts(fret_fonts::test_support::face_blobs(
        fret_fonts::default_profile().faces.iter(),
    ));
    assert!(added > 0, "expected bundled fonts to add at least one face");
    renderer.set_text_font_families(&TextFontFamilyConfig {
        ui_sans: vec!["Inter".to_string()],
        ..Default::default()
    });
    renderer
}

fn text_style() -> TextStyle {
    TextStyle {
        size: Px(24.0),
        ..Default::default()
    }
}

fn text_op(text: TextBlobId, index: u32, fill: Color, outlined: bool) -> SceneOp {
    SceneOp::Text {
        order: DrawOrder(index),
        origin: Point::new(Px(8.0 + index as f32 * 80.0), Px(48.0)),
        text,
        paint: Paint::Solid(fill).into(),
        outline: outlined.then_some(TextOutlineV1 {
            width_px: Px(1.0),
            paint: Paint::Solid(Color::from_srgb_hex_rgb(0x7733aa)).into(),
        }),
        shadow: None,
    }
}

fn encode(renderer: &mut Renderer, scene: &Scene) -> SceneEncoding {
    let residency = visible_text_residency_for_scene(scene, &renderer.text_system, 1.0, VIEWPORT);
    let _ = renderer
        .text_system
        .prepare_for_text_residency_with_perf(&residency, 0, false);
    let mut encoding = SceneEncoding::default();
    renderer.encode_scene_ops_into(
        scene,
        1.0,
        VIEWPORT,
        true,
        &mut encoding,
        false,
        false,
        &mut RenderPerfStats::default(),
    );
    encoding
}

fn text_draws(encoding: &SceneEncoding) -> Vec<&TextDraw> {
    encoding
        .ordered_draws
        .iter()
        .map(|draw| match draw {
            OrderedDraw::Text(draw) => draw,
            _ => panic!("the fixture must emit only text ordered draws"),
        })
        .collect()
}

fn assert_paint_coverage(encoding: &SceneEncoding) {
    for draw in text_draws(encoding) {
        assert!(draw.paint_range.start < draw.paint_range.end);
        assert!(draw.paint_range.end as usize <= encoding.text_paints.len());
        let first = draw.first_instance as usize;
        let end = first + draw.instance_count as usize;
        assert!(first < end);
        for glyph in &encoding.text_glyph_instances[first..end] {
            assert!(draw.paint_range.contains(&glyph.paint_index));
            if matches!(
                draw.kind,
                TextDrawKind::MaskOutline | TextDrawKind::SubpixelOutline
            ) {
                assert_ne!(
                    glyph.outline_params & 3,
                    0,
                    "the fixture must exercise outlines"
                );
                assert!(draw.paint_range.contains(&(glyph.outline_params >> 2)));
            }
        }
    }
}

fn compile_plan(encoding: &SceneEncoding) -> RenderPlan {
    RenderPlan::compile_for_scene(
        encoding,
        1.0,
        VIEWPORT,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::Color::TRANSPARENT,
        1,
        DebugPostprocess::None,
        u64::MAX,
    )
}

#[test]
fn text_batches_cover_varied_fills_cached_white_and_outline_without_reordering_glyphs() {
    let context = pollster::block_on(WgpuContext::new()).expect("a real wgpu adapter is required");
    let mut renderer = renderer_with_inter(&context);
    let (plain, _) = TextService::prepare(
        &mut renderer,
        &TextInput::plain("A", text_style()),
        TextConstraints::default(),
    );
    let (palette, _) = TextService::prepare(
        &mut renderer,
        &TextInput::Attributed {
            text: "BC".into(),
            base: text_style(),
            spans: vec![
                TextSpan {
                    len: 1,
                    shaping: Default::default(),
                    paint: TextPaintStyle {
                        fg: Some(Color::from_srgb_hex_rgb(0x22aa55)),
                        ..Default::default()
                    },
                },
                TextSpan {
                    len: 1,
                    shaping: Default::default(),
                    paint: TextPaintStyle {
                        fg: Some(Color::from_srgb_hex_rgb(0xdd8833)),
                        ..Default::default()
                    },
                },
            ]
            .into(),
        },
        TextConstraints::default(),
    );

    let mut scene = Scene::default();
    let mut reference_scene = Scene::default();
    for (index, (blob, color)) in [
        (plain, 0xcc5533),
        (plain, 0x2244aa),
        (palette, 0x8899cc),
        (plain, 0x22aa66),
    ]
    .into_iter()
    .enumerate()
    {
        let op = text_op(blob, index as u32, Color::from_srgb_hex_rgb(color), true);
        scene.push(op);
        // Preserve the paint allocations and instances while preventing cross-label merging.
        reference_scene.push(SceneOp::PushTransform {
            transform: Transform2D::IDENTITY,
        });
        reference_scene.push(op);
        reference_scene.push(SceneOp::PopTransform);
    }

    let encoding = encode(&mut renderer, &scene);
    let reference = encode(&mut renderer, &reference_scene);
    let draws = text_draws(&encoding);
    let reference_draws = text_draws(&reference);
    assert_eq!(draws.len(), 1, "compatible labels must really merge");
    assert_eq!(reference_draws.len(), 4);
    assert_eq!(encoding.text_glyph_instances.len(), 5);
    assert_eq!(draws[0].first_instance, 0);
    assert_eq!(draws[0].instance_count, 5);
    assert!(matches!(
        draws[0].kind,
        TextDrawKind::MaskOutline | TextDrawKind::SubpixelOutline
    ));
    for pair in reference_draws.windows(2) {
        assert!(pair[0].scissor.x + pair[0].scissor.w <= pair[1].scissor.x);
        assert_eq!(pair[0].kind, pair[1].kind);
        assert_eq!(pair[0].atlas_page, pair[1].atlas_page);
        assert_ne!(pair[0].uniform_index, pair[1].uniform_index);
    }
    assert_eq!(
        draws[0].clip_scissor,
        ScissorRect::full(VIEWPORT.0, VIEWPORT.1)
    );
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&encoding.text_glyph_instances),
        bytemuck::cast_slice::<_, u8>(&reference.text_glyph_instances),
        "merging must preserve every glyph, paint, outline and source position in order",
    );
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&encoding.text_paints),
        bytemuck::cast_slice::<_, u8>(&reference.text_paints),
    );

    let first_fill =
        reference.text_glyph_instances[reference_draws[0].first_instance as usize].paint_index;
    let second_fill =
        reference.text_glyph_instances[reference_draws[1].first_instance as usize].paint_index;
    assert_ne!(first_fill, second_fill);
    assert_ne!(
        reference.text_paints[first_fill as usize].params0,
        reference.text_paints[second_fill as usize].params0,
    );
    let palette_draw = reference_draws[2];
    assert_eq!(palette_draw.instance_count, 2);
    let palette_first = palette_draw.first_instance as usize;
    let white = reference.text_glyph_instances[palette_first].paint_index;
    let palette_outline = reference.text_glyph_instances[palette_first].outline_params >> 2;
    assert!(
        white < second_fill,
        "palette must reuse white allocated before the second label"
    );
    assert!(
        second_fill < palette_outline,
        "palette outline must be allocated later"
    );
    assert_eq!(reference.text_paints[white as usize].params0, [1.0; 4]);
    assert_eq!(
        reference.text_glyph_instances[palette_first + 1].paint_index,
        white
    );
    assert_ne!(
        reference.text_glyph_instances[palette_first].color,
        reference.text_glyph_instances[palette_first + 1].color,
        "both attributed palette entries must reach the actual glyph instances",
    );
    // Check the unmerged palette draw too: a merged span starting at the first fill could hide
    // an incorrect per-group range that omitted the earlier cached white paint.
    assert_paint_coverage(&reference);
    assert_paint_coverage(&encoding);

    let plan = compile_plan(&encoding);
    assert!(plan.degradations.is_empty());
    let segment = plan
        .segments
        .iter()
        .find(|segment| segment.draw_range == (0..1))
        .expect("the merged text segment");
    assert_eq!(
        segment.stream_ranges.text_paints.start,
        draws[0].paint_range.start
    );
    assert_eq!(
        segment.stream_ranges.text_paints.end,
        draws[0].paint_range.end
    );
    TextService::release(&mut renderer, plain);
    TextService::release(&mut renderer, palette);
}

#[test]
fn path_clip_markers_separate_text_with_identical_uniform_page_and_effective_clip() {
    let context = pollster::block_on(WgpuContext::new()).expect("a real wgpu adapter is required");
    let mut renderer = renderer_with_inter(&context);
    let blobs = ["A", "B", "C"].map(|text| {
        TextService::prepare(
            &mut renderer,
            &TextInput::plain(text, text_style()),
            TextConstraints::default(),
        )
        .0
    });
    let triangle = [
        PathCommand::MoveTo(Point::default()),
        PathCommand::LineTo(Point::new(Px(VIEWPORT.0 as f32), Px(0.0))),
        PathCommand::LineTo(Point::new(Px(0.0), Px(VIEWPORT.1 as f32))),
        PathCommand::Close,
    ];
    let (path, _) = PathService::prepare(
        &mut renderer,
        &triangle,
        PathStyle::Fill(FillStyle {
            rule: FillRule::NonZero,
        }),
        PathConstraints { scale_factor: 1.0 },
    );
    let mut scene = Scene::default();
    scene.push(text_op(
        blobs[0],
        0,
        Color::from_srgb_hex_rgb(0xcc5533),
        false,
    ));
    scene.push(SceneOp::PushClipPath {
        bounds: Rect::new(
            Point::default(),
            Size::new(Px(VIEWPORT.0 as f32), Px(VIEWPORT.1 as f32)),
        ),
        origin: Point::default(),
        path,
    });
    scene.push(text_op(
        blobs[1],
        1,
        Color::from_srgb_hex_rgb(0x2244aa),
        false,
    ));
    scene.push(SceneOp::PopClip);
    scene.push(text_op(
        blobs[2],
        2,
        Color::from_srgb_hex_rgb(0x22aa66),
        false,
    ));

    let encoding = encode(&mut renderer, &scene);
    let draws = text_draws(&encoding);
    assert_eq!(
        draws.len(),
        3,
        "text must stay on each side of both path markers"
    );
    assert_eq!(encoding.text_glyph_instances.len(), 3);
    for (index, draw) in draws.iter().enumerate() {
        assert_eq!(draw.first_instance as usize, index);
        assert_eq!(draw.instance_count, 1);
        assert_eq!(draw.uniform_index, draws[0].uniform_index);
        assert_eq!(draw.kind, draws[0].kind);
        assert_eq!(draw.atlas_page, draws[0].atlas_page);
        assert_eq!(draw.clip_scissor, ScissorRect::full(VIEWPORT.0, VIEWPORT.1));
    }
    assert_eq!(encoding.effect_markers.len(), 2);
    assert_eq!(encoding.effect_markers[0].draw_ix, 1);
    assert!(matches!(
        encoding.effect_markers[0].kind,
        EffectMarkerKind::ClipPathPush { .. }
    ));
    assert_eq!(encoding.effect_markers[1].draw_ix, 2);
    assert!(matches!(
        encoding.effect_markers[1].kind,
        EffectMarkerKind::ClipPathPop
    ));
    assert_eq!(encoding.clip_path_masks.len(), 1);
    assert!(
        encoding.clip_path_masks[0].vertex_count > 0,
        "the nonrectangular path must really encode"
    );
    assert_paint_coverage(&encoding);

    let plan = compile_plan(&encoding);
    assert!(
        plan.degradations.is_empty(),
        "path clipping must not silently degrade"
    );
    let scene_passes = plan
        .passes
        .iter()
        .filter_map(|pass| match pass {
            RenderPlanPass::SceneDrawRange(pass) if !pass.draw_range.is_empty() => Some(pass),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(scene_passes.len(), 3);
    assert_eq!(scene_passes[0].draw_range, 0..1);
    assert_eq!(scene_passes[1].draw_range, 1..2);
    assert_eq!(scene_passes[2].draw_range, 2..3);
    assert_eq!(scene_passes[0].target, PlanTarget::Output);
    assert_ne!(scene_passes[1].target, PlanTarget::Output);
    assert_eq!(scene_passes[2].target, PlanTarget::Output);
    let composite = plan
        .passes
        .iter()
        .find_map(|pass| match pass {
            RenderPlanPass::CompositePremul(pass) if pass.mask.is_some() => Some(pass),
            _ => None,
        })
        .expect("the path scope must composite its own masked content target");
    assert_eq!(composite.src, scene_passes[1].target);
    assert_eq!(composite.dst, PlanTarget::Output);
    let mask = composite.mask.expect("the path composite mask");
    assert!(plan.passes.iter().any(|pass| {
        matches!(pass, RenderPlanPass::PathClipMask(pass) if pass.dst == mask.target)
    }));

    for blob in blobs {
        TextService::release(&mut renderer, blob);
    }
    PathService::release(&mut renderer, path);
}
