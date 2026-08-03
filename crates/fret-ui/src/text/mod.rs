//! Text subsystem modules for the UI runtime.
//!
//! These are retained/widget-like editing engines (IME/caret/selection) that need hard-to-change
//! behavior contracts and platform-facing hooks. UI policy should remain in ecosystem crates.

#[allow(dead_code)]
pub(crate) mod area;
pub(crate) mod coords;
pub(crate) mod edit;
#[allow(dead_code)]
pub(crate) mod input;
pub(crate) mod input_style;
pub(crate) mod props;
pub(crate) mod surface;

pub use area::TextAreaStyle;
pub use input_style::TextInputStyle;

fn clear_model_binding_timer_target(
    phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
    app: &mut fret_runtime::Application,
    window: fret_core::AppWindowId,
    token: fret_runtime::TimerToken,
) {
    if let Some(phase) = phase {
        crate::elements::clear_timer_target_in_phase(phase, app, window, token);
    } else {
        crate::elements::clear_timer_target(app, window, token);
    }
}
