use fret_core::Color;
use fret_ui::{ElementContext, Invalidation};

/// Returns the best-effort system accent color for the current window (ADR 0246).
#[track_caller]
pub fn accent_color(cx: &mut ElementContext<'_>, invalidation: Invalidation) -> Option<Color> {
    cx.environment_accent_color(invalidation)
}
