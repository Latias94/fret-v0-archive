//! Independent literal renderer references: no editor, UI layout, or Workbench observation.

use super::*;
use fret_core::{
    Corners, DrawOrder, Edges, SceneChunkManifest, SceneChunkManifestEntry, SceneRecording,
    TextBlobId, TextConstraints, TextMetrics, TextService, TextStyle, TextWrap,
};

fn rectangle(scene: &mut SceneRecording, rect: Rect, color: Color, radius: f32) {
    scene.push(SceneOp::Quad {
        order: DrawOrder(0),
        rect,
        background: color.into(),
        border: Edges::all(Px(0.0)),
        border_paint: Color::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(radius)),
    });
}

fn run(
    renderer: &mut fret_render_wgpu::Renderer,
    owned: &mut Vec<TextBlobId>,
    text: &str,
    caret_byte: usize,
) -> (TextBlobId, TextMetrics, f32, fret_core::TextLineMetrics) {
    let (blob, metrics) = renderer.prepare(
        &fret_core::TextInput::plain(text, TextStyle::default()),
        TextConstraints {
            wrap: TextWrap::None,
            ..Default::default()
        },
    );
    let caret = renderer.caret_x(blob, caret_byte).0;
    let line = renderer
        .first_line_metrics(blob)
        .expect("literal font line metrics");
    owned.push(blob);
    (blob, metrics, caret, line)
}

fn text(scene: &mut SceneRecording, blob: TextBlobId, x: f32, baseline: f32, color: Color) {
    scene.push(SceneOp::Text {
        order: DrawOrder(0),
        origin: Point::new(Px(x), Px(baseline)),
        text: blob,
        paint: color.into(),
        outline: None,
        shadow: None,
    });
}

pub(super) fn frames(context: &WgpuContext, size: (u32, u32)) -> Vec<Vec<u8>> {
    let mut renderer = fret_render_wgpu::Renderer::new(&context.adapter, &context.device);
    crate::font_environment::configure(&mut renderer).expect("fixed literal-reference fonts");
    renderer.set_perf_enabled(true);
    let background = Color {
        r: 0.12,
        g: 0.12,
        b: 0.16,
        a: 1.0,
    };
    let foreground = Color {
        r: 0.92,
        g: 0.92,
        b: 0.92,
        a: 1.0,
    };
    let selected = Color {
        r: 0.24,
        g: 0.34,
        b: 0.52,
        a: 1.0,
    };
    let preedit_background = Color {
        a: 0.22,
        ..selected
    };
    let marked = Color {
        r: 0.85,
        g: 0.65,
        b: 0.95,
        a: 1.0,
    };
    let caret_color = Color {
        r: 0.90,
        g: 0.90,
        b: 0.92,
        a: 1.0,
    };
    // Literal states match the predeclared eight inputs, independently of the script oracle.
    let states = [
        ("a😀z", 6, None, false, 0.0, 0.0),
        ("a😀z", 5, None, true, 0.0, 0.0),
        ("a😀z", 5, Some("文"), false, 0.0, 0.0),
        ("a😀文", 8, None, false, 0.0, 0.0),
        ("a😀文", 8, Some("候"), false, 0.0, 0.0),
        ("a😀文", 8, None, false, 0.0, 0.0),
        ("a😀文!", 9, None, false, 0.0, 0.0),
        ("", 0, None, false, 0.0, 0.0),
        // Reference-only errors isolate the marked glyph, caret position and selection width.
        ("a😀z", 5, Some("候"), false, 0.0, 0.0),
        ("a😀z", 6, None, false, 1.0, 0.0),
        ("a😀z", 5, None, true, 0.0, 3.0),
    ];
    states.into_iter().enumerate().map(|(index, (base, caret_byte, preedit, selection, caret_shift, selection_extra))| {
        let mut owned = Vec::new();
        let (base_blob, metrics, prefix_width, line) = run(&mut renderer, &mut owned, base, caret_byte);
        let height = if metrics.size.height.0 > 0.01 { metrics.size.height.0 } else { 16.0 };
        let baseline = if metrics.size.height.0 > 0.01 { metrics.baseline.0 } else { 12.8 };
        let vertical = ((28.0_f32.max(height) - height) * 0.5).max(0.0);
        let text_baseline = 86.0 + vertical + baseline;
        let line_top = 86.0 + vertical + (baseline - line.ascent.0).max(0.0);
        let line_height = line.line_height.0.max(1.0);
        let mut scene = SceneRecording::default();
        scene.push(SceneOp::PushClipRect {
            rect: Rect::new(Point::new(Px(8.0), Px(86.0)), Size::new(Px(304.0), Px(28.0))),
        });
        rectangle(&mut scene, Rect::new(Point::new(Px(0.0), Px(80.0)), Size::new(Px(320.0), Px(40.0))), background, 0.0);
        if selection {
            let (_, _, end_width, _) = run(&mut renderer, &mut owned, base, 6);
            rectangle(&mut scene, Rect::new(
                Point::new(Px(8.0 + prefix_width), Px(line_top)),
                Size::new(Px(end_width - prefix_width + selection_extra), Px(line_height.min(28.0))),
            ), selected, 0.0);
        }
        let mut caret_x = 8.0 + prefix_width;
        if let Some(preedit) = preedit {
            let (pre_blob, pre_metrics, pre_width, _) = run(&mut renderer, &mut owned, preedit, preedit.len());
            rectangle(&mut scene, Rect::new(
                Point::new(Px(8.0 + prefix_width), Px(line_top)),
                Size::new(Px(pre_width), Px(line_height.min(28.0))),
            ), preedit_background, 0.0);
            let (prefix_blob, _, _, _) = run(&mut renderer, &mut owned, &base[..caret_byte], caret_byte);
            text(&mut scene, prefix_blob, 8.0, text_baseline, foreground);
            text(&mut scene, pre_blob, 8.0 + prefix_width, text_baseline, marked);
            if caret_byte < base.len() {
                let (suffix_blob, _, _, _) = run(&mut renderer, &mut owned, &base[caret_byte..], 0);
                text(&mut scene, suffix_blob, 8.0 + prefix_width + pre_width, text_baseline, foreground);
            }
            rectangle(&mut scene, Rect::new(
                Point::new(Px(8.0 + prefix_width), Px(line_top + line_height - 1.0)),
                Size::new(Px(pre_width), Px(1.0)),
            ), marked, 6.0);
            assert_eq!(pre_width, pre_metrics.size.width.0);
            caret_x += pre_width;
        } else if !base.is_empty() {
            text(&mut scene, base_blob, 8.0, text_baseline, foreground);
        }
        caret_x += caret_shift;
        rectangle(&mut scene, Rect::new(
            Point::new(Px(caret_x), Px(line_top)), Size::new(Px(1.0), Px(line_height)),
        ), caret_color, 1.0);
        scene.push(SceneOp::PopClip);
        eprintln!("literal field {index}: base={base:?}, preedit={preedit:?}, metrics={metrics:?}, line={line:?}, caret=({caret_x},{line_top},1,{line_height}), selection={selection}");
        let bounds = Rect::new(Point::default(), Size::new(Px(size.0 as f32), Px(size.1 as f32)));
        let mut manifest = SceneChunkManifest::default();
        manifest.push(SceneChunkManifestEntry::new(scene.into(), bounds, Point::default()));
        let surface = texture(&context.device, SurfaceMetrics::initial(size.0, size.1));
        let view = surface.create_view(&Default::default());
        let validation = context.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let commands = renderer.render_scene(&context.device, &context.queue, RenderSceneParams {
            format: FORMAT,
            target_view: &view,
            source: RenderSceneSourceSelection::chunk_manifest(&manifest, None),
            clear: fret_render_wgpu::ClearColor(wgpu::Color::BLACK),
            scale_factor: 1.0,
            viewport_size: size,
        });
        assert_eq!(renderer.text_diagnostics_snapshot(FrameId(1)).frame_missing_glyphs, 0);
        let rgba = submit_readback(context, &surface, commands, validation);
        drop(manifest);
        for blob in owned { renderer.release(blob); }
        assert_eq!(renderer.text_diagnostics_snapshot(FrameId(1)).blobs_live, 0);
        rgba
    }).collect()
}
