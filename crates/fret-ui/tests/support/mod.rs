use fret_core::{
    AppWindowId, Event, MaterialDescriptor, MaterialId, MaterialRegistrationError, MouseButton,
    PathCommand, PathConstraints, PathId, PathMetrics, PathStyle, Point, PointerEvent, PointerId,
    PointerType, Px, Rect, Size, SvgId, TextBlobId, TextConstraints, TextInput, TextMetrics,
};
use fret_runtime::Application;
use fret_ui::publication::WindowUiRuntime;

pub(crate) struct FakeUiServices;

impl fret_core::TextService for FakeUiServices {
    fn prepare(
        &mut self,
        _input: &TextInput,
        _constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        (
            TextBlobId::default(),
            TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: TextBlobId) {}
}

impl fret_core::PathService for FakeUiServices {
    fn prepare(
        &mut self,
        _commands: &[PathCommand],
        _style: PathStyle,
        _constraints: PathConstraints,
    ) -> (PathId, PathMetrics) {
        (PathId::default(), PathMetrics::default())
    }

    fn release(&mut self, _path: PathId) {}
}

impl fret_core::SvgService for FakeUiServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
        SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for FakeUiServices {
    fn register_material(
        &mut self,
        _desc: MaterialDescriptor,
    ) -> Result<MaterialId, MaterialRegistrationError> {
        Err(MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: MaterialId) -> bool {
        false
    }
}

#[allow(dead_code)]
pub(crate) fn click_window(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    bounds: Rect,
    services: &mut FakeUiServices,
) {
    windows
        .layout_window(app, window, services, bounds, 1.0)
        .unwrap();
    let position = Point::new(Px(24.0), Px(24.0));
    windows
        .dispatch_window_event(
            app,
            window,
            services,
            &Event::Pointer(PointerEvent::Down {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap();
    windows
        .dispatch_window_event(
            app,
            window,
            services,
            &Event::Pointer(PointerEvent::Up {
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_id: PointerId(1),
                pointer_type: PointerType::Mouse,
            }),
        )
        .unwrap();
}
