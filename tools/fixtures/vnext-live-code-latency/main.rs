use fret_core::{AppWindowId, Corners, Edges, Px, Rect, SceneOp, Size};
use fret_launch::{WinitEventContext, WinitRenderContext, WinitRunnerConfig};
use fret_runtime::{Application, Effect};

struct Driver {
    extension_registration_revision: u32,
}

struct WindowState {
    frames_drawn: u32,
    handler_revision: u32,
    view_revision: u32,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            frames_drawn: 0,
            handler_revision: 0,
            view_revision: 0,
        }
    }
}

struct RenderOnceProbe;

impl RenderOnceProbe {
    fn render_once(self) -> u32 {
        0x1f_26_38
    }
}

fn register_extension_probe() -> u32 {
    0x25_52_61
}

fn create_window_state(
    _driver: &mut Driver,
    _app: &mut Application,
    _window: AppWindowId,
) -> WindowState {
    WindowState::default()
}

fn handle_event(
    _driver: &mut Driver,
    context: WinitEventContext<'_, WindowState>,
    _event: &fret_core::Event,
) {
    context.state.handler_revision = 0x23_42_51;
}

fn render(driver: &mut Driver, context: WinitRenderContext<'_, WindowState>) {
    let WinitRenderContext {
        app,
        window,
        state,
        bounds,
        scene,
        ..
    } = context;
    state.view_revision = 0x21_32_43;
    let corpus_mix = RenderOnceProbe.render_once()
        ^ state.view_revision
        ^ state.handler_revision
        ^ driver.extension_registration_revision;
    scene.clear();
    scene.push(SceneOp::Quad {
        order: fret_core::DrawOrder(0),
        rect: Rect::new(
            bounds.origin,
            Size::new(
                Px(bounds.size.width.0.max(1.0)),
                Px(bounds.size.height.0.max(1.0)),
            ),
        ),
        background: fret_core::Paint::Solid(fret_core::Color {
            a: 1.0,
            ..fret_core::Color::from_srgb_hex_rgb(corpus_mix)
        })
        .into(),
        border: Edges::all(Px(0.0)),
        border_paint: fret_core::Paint::TRANSPARENT.into(),
        corner_radii: Corners::all(Px(0.0)),
    });

    state.frames_drawn = state.frames_drawn.saturating_add(1);
    if std::env::var_os("FRET_FIRST_FRAME_SMOKE_LOG").is_some() {
        eprintln!(
            "fret_live_code_latency_fixture: render window={window:?} frame={}",
            state.frames_drawn
        );
    }
    if state.frames_drawn < 3 {
        app.push_effect(Effect::RequestAnimationFrame(window));
    }
}

fn main() -> fret::Result<()> {
    let config = WinitRunnerConfig {
        main_window_title: "fret_live_code_latency_fixture".to_string(),
        main_window_size: fret_launch::WindowLogicalSize::new(520.0, 200.0),
        main_window_style: fret_runtime::WindowStyleRequest {
            activation: Some(fret_runtime::ActivationPolicy::Activates),
            z_level: Some(fret_runtime::WindowZLevel::AlwaysOnTop),
            ..Default::default()
        },
        ..Default::default()
    };
    fret::advanced::run_native_with_fn_driver(
        config,
        Application::new(),
        Driver {
            extension_registration_revision: register_extension_probe(),
        },
        create_window_state,
        handle_event,
        render,
    )
}
