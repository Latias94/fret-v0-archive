#![allow(clippy::collapsible_if)]
#![allow(clippy::field_reassign_with_default)]
#![allow(clippy::redundant_closure)]

use std::sync::Arc;

use fret_core::{
    AppWindowId, CaretAffinity, Event, HitTestResult, Point, Px, Rect, Size, TextConstraints,
    TextInput, TextMetrics, TextWrap, UiServices,
};
use fret_runtime::{Application, PlatformCapabilities};
use fret_ui::UiTree;
use fret_ui_shadcn::facade::themes::{ShadcnBaseColor, ShadcnColorScheme, apply_shadcn_new_york};
#[derive(Debug, Clone)]
struct PrepareCall {
    text: Arc<str>,
    wrap: TextWrap,
    attributed: bool,
}

#[derive(Default)]
struct RecordingUiServices {
    prepare_calls: Vec<PrepareCall>,
    selection_rect_calls: usize,
}

impl fret_core::TextService for RecordingUiServices {
    fn prepare(
        &mut self,
        input: &TextInput,
        constraints: TextConstraints,
    ) -> (fret_core::TextBlobId, TextMetrics) {
        let (text, attributed) = match input {
            TextInput::Plain { text, .. } => (text.clone(), false),
            TextInput::Attributed { text, .. } => (text.clone(), true),
            _ => (Arc::<str>::from(input.text()), false),
        };

        self.prepare_calls.push(PrepareCall {
            text,
            wrap: constraints.wrap,
            attributed,
        });

        (
            fret_core::TextBlobId::default(),
            fret_core::TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn selection_rects_clipped(
        &mut self,
        _blob: fret_core::TextBlobId,
        range: (usize, usize),
        clip: Rect,
        out: &mut Vec<Rect>,
    ) {
        self.selection_rect_calls += 1;

        let (start, end) = range;
        if start >= end {
            return;
        }

        let width = Px((end.saturating_sub(start)) as f32);
        let rect = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(width, Px(10.0)));

        let ix0 = rect.origin.x.0.max(clip.origin.x.0);
        let iy0 = rect.origin.y.0.max(clip.origin.y.0);
        let ix1 = (rect.origin.x.0 + rect.size.width.0).min(clip.origin.x.0 + clip.size.width.0);
        let iy1 = (rect.origin.y.0 + rect.size.height.0).min(clip.origin.y.0 + clip.size.height.0);

        if ix1 <= ix0 || iy1 <= iy0 {
            return;
        }

        out.push(Rect::new(
            Point::new(Px(ix0), Px(iy0)),
            Size::new(Px(ix1 - ix0), Px(iy1 - iy0)),
        ));
    }

    fn hit_test_point(&mut self, _blob: fret_core::TextBlobId, point: Point) -> HitTestResult {
        let idx = point.x.0.max(0.0).floor() as usize;
        HitTestResult {
            index: idx,
            affinity: CaretAffinity::Downstream,
        }
    }

    fn release(&mut self, _blob: fret_core::TextBlobId) {}
}

impl fret_core::PathService for RecordingUiServices {
    fn prepare(
        &mut self,
        _commands: &[fret_core::PathCommand],
        _style: fret_core::PathStyle,
        _constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        (
            fret_core::PathId::default(),
            fret_core::PathMetrics::default(),
        )
    }

    fn release(&mut self, _path: fret_core::PathId) {}
}

impl fret_core::SvgService for RecordingUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
        fret_core::SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for RecordingUiServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        Err(fret_core::MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        true
    }
}

#[test]
fn code_block_wrap_grapheme_and_selection_smoke() {
    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());

    apply_shadcn_new_york(&mut app, ShadcnBaseColor::Neutral, ShadcnColorScheme::Light);

    let window = AppWindowId::default();
    let mut services = RecordingUiServices::default();

    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );

    let mut ui: UiTree = UiTree::new();
    ui.set_window(window);
    ui.set_debug_enabled(true);

    let code = "let long_identifier_without_spaces = 12345;\n// العربية 😀 東京\n";

    let render = |ui: &mut UiTree, app: &mut Application, services: &mut dyn UiServices| {
        fret_ui::declarative::render_root(ui, app, services, window, bounds, "root", |cx| {
            let mut options = fret_code_view::CodeBlockUiOptions::default();
            options.wrap = fret_code_view::CodeBlockWrap::Grapheme;
            vec![fret_code_view::code_block_with(
                cx,
                code,
                Some("rust"),
                false,
                options,
            )]
        })
    };

    let root = render(&mut ui, &mut app, &mut services);
    ui.set_root(root);
    ui.layout_all(&mut app, &mut services, bounds, 1.0);

    ui.paint_all(
        &mut app,
        &mut services,
        bounds,
        &mut fret_core::Scene::default(),
        1.0,
    );

    let shaped_call = services
        .prepare_calls
        .iter()
        .find(|c| c.text.as_ref().contains("long_identifier_without_spaces") && c.attributed);
    assert!(
        shaped_call.is_some(),
        "expected an attributed text prepare call for the code block"
    );
    assert_eq!(
        shaped_call.unwrap().wrap,
        TextWrap::Grapheme,
        "expected grapheme wrap to be plumbed into text constraints"
    );

    fn collect_nodes(ui: &UiTree, root: fret_core::NodeId) -> Vec<fret_core::NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            out.push(node);
            for child in ui.children(node) {
                stack.push(child);
            }
        }
        out
    }

    let all_nodes = collect_nodes(&ui, root);
    assert!(!all_nodes.is_empty(), "expected the UI tree to have nodes");

    let mut found = false;
    for node in all_nodes {
        ui.set_focus(Some(node));
        ui.dispatch_event(
            &mut app,
            &mut services,
            &Event::SetTextSelection {
                anchor: 0,
                focus: 12,
            },
        );

        let before = services.selection_rect_calls;
        ui.paint_all(
            &mut app,
            &mut services,
            bounds,
            &mut fret_core::Scene::default(),
            1.0,
        );
        let after = services.selection_rect_calls;
        if after > before {
            found = true;
            break;
        }
    }

    assert!(
        found,
        "expected selection rect queries after setting a selection for some focused node"
    );
}

#[test]
fn code_block_max_height_shrinks_when_content_is_short() {
    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    apply_shadcn_new_york(&mut app, ShadcnBaseColor::Neutral, ShadcnColorScheme::Light);

    let window = AppWindowId::default();
    let mut services = RecordingUiServices::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(240.0)),
    );

    let mut ui: UiTree = UiTree::new();
    ui.set_window(window);
    ui.set_debug_enabled(true);

    let max_height = Px(157.0);
    let code = "let x = 1;\nlet y = 2;\nlet z = x + y;\n";

    let root = fret_ui::declarative::render_root(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "root",
        |cx| {
            let mut options = fret_code_view::CodeBlockUiOptions::default();
            options.wrap = fret_code_view::CodeBlockWrap::ScrollX;
            options.max_height = Some(max_height);
            vec![fret_code_view::code_block_with(
                cx,
                code,
                Some("rust"),
                false,
                options,
            )]
        },
    );

    ui.set_root(root);
    ui.layout_all(&mut app, &mut services, bounds, 1.0);

    fn any_node_with_height(ui: &UiTree, root: fret_core::NodeId, target: Px) -> bool {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if let Some(bounds) = ui.debug_node_bounds(node) {
                if (bounds.size.height.0 - target.0).abs() < 0.5 {
                    return true;
                }
            }
            for child in ui.children(node) {
                stack.push(child);
            }
        }
        false
    }

    assert!(
        !any_node_with_height(&ui, root, max_height),
        "expected short content to avoid forcing a fixed Y viewport height"
    );
}

#[test]
fn code_block_max_height_clamps_when_content_is_tall() {
    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());
    apply_shadcn_new_york(&mut app, ShadcnBaseColor::Neutral, ShadcnColorScheme::Light);

    let window = AppWindowId::default();
    let mut services = RecordingUiServices::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(240.0)),
    );

    let mut ui: UiTree = UiTree::new();
    ui.set_window(window);
    ui.set_debug_enabled(true);

    let max_height = Px(157.0);
    let mut code = String::new();
    for i in 0..80 {
        code.push_str(&format!("let line_{i} = {i};\n"));
    }

    let root = fret_ui::declarative::render_root(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "root",
        |cx| {
            let mut options = fret_code_view::CodeBlockUiOptions::default();
            options.wrap = fret_code_view::CodeBlockWrap::ScrollX;
            options.max_height = Some(max_height);
            vec![fret_code_view::code_block_with(
                cx,
                code.as_str(),
                Some("rust"),
                false,
                options,
            )]
        },
    );

    ui.set_root(root);
    ui.layout_all(&mut app, &mut services, bounds, 1.0);

    fn any_node_with_height(ui: &UiTree, root: fret_core::NodeId, target: Px) -> bool {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if let Some(bounds) = ui.debug_node_bounds(node) {
                if (bounds.size.height.0 - target.0).abs() < 0.5 {
                    return true;
                }
            }
            for child in ui.children(node) {
                stack.push(child);
            }
        }
        false
    }

    assert!(
        any_node_with_height(&ui, root, max_height),
        "expected tall content to clamp to max_height and enable Y scrolling"
    );
}
