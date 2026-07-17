#![allow(clippy::default_constructed_unit_structs)]
#![allow(clippy::field_reassign_with_default)]
#![allow(clippy::redundant_closure)]

use fret_core::{
    AppWindowId, Event, Modifiers, MouseButtons, Point, PointerEvent, PointerId, PointerType, Px,
    Rect, Size, UiServices,
};
use fret_runtime::{Application, PlatformCapabilities};
use fret_ui::UiTree;
use fret_ui_shadcn::facade::themes::{ShadcnBaseColor, ShadcnColorScheme, apply_shadcn_new_york};
#[derive(Default)]
struct FakeUiServices;

impl fret_core::TextService for FakeUiServices {
    fn prepare(
        &mut self,
        _input: &fret_core::TextInput,
        _constraints: fret_core::TextConstraints,
    ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
        (
            fret_core::TextBlobId::default(),
            fret_core::TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: fret_core::TextBlobId) {}
}

impl fret_core::PathService for FakeUiServices {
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

impl fret_core::SvgService for FakeUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
        fret_core::SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for FakeUiServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        Err(fret_core::MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        false
    }
}

fn pointer_move(pointer_id: PointerId, position: Point) -> Event {
    Event::Pointer(PointerEvent::Move {
        pointer_id,
        position,
        buttons: MouseButtons::default(),
        modifiers: Modifiers::default(),
        pointer_type: PointerType::Mouse,
    })
}

#[test]
fn code_block_hover_does_not_trigger_declarative_layout_invalidations() {
    let mut app = Application::new();
    app.set_global(PlatformCapabilities::default());

    apply_shadcn_new_york(&mut app, ShadcnBaseColor::Neutral, ShadcnColorScheme::Light);

    let window = AppWindowId::default();
    let mut services = FakeUiServices::default();

    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(500.0), Px(300.0)),
    );

    let mut ui: UiTree = UiTree::new();
    ui.set_window(window);
    ui.set_debug_enabled(true);

    let code = "fn main() {\n    println!(\"hello\");\n}\n";

    let render = |ui: &mut UiTree, app: &mut Application, services: &mut dyn UiServices| {
        fret_ui::declarative::render_root(ui, app, services, window, bounds, "root", |cx| {
            let mut options = fret_code_view::CodeBlockUiOptions::default();
            options.show_header = true;
            options.header_divider = true;
            options.header_background = fret_code_view::CodeBlockHeaderBackground::Muted80;
            options.show_copy_button = true;
            options.copy_button_on_hover = true;
            options.copy_button_placement = fret_code_view::CodeBlockCopyButtonPlacement::Header;
            options.show_scrollbar_x = true;
            options.scrollbar_x_on_hover = true;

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

    let pointer_id = PointerId(1);
    ui.dispatch_event(
        &mut app,
        &mut services,
        &pointer_move(pointer_id, Point::new(Px(9999.0), Px(9999.0))),
    );

    ui.dispatch_event(
        &mut app,
        &mut services,
        &pointer_move(pointer_id, Point::new(Px(50.0), Px(50.0))),
    );

    let _root = render(&mut ui, &mut app, &mut services);

    let stats = ui.debug_stats();
    assert_eq!(stats.hover_declarative_layout_invalidations, 0);
    assert_eq!(stats.hover_declarative_hit_test_invalidations, 0);
    assert!(stats.hover_declarative_paint_invalidations > 0);
}
