use fret_core::{AppWindowId, NodeId, Rect, UiServices};
use fret_runtime::Application;
use fret_ui::{ElementContext, UiTree};

use crate::{IntoUiElement, collect_children};

pub use crate::primitives::dismissable_layer::DismissReason;

/// Render a full-window dismissible root that provides Escape + outside-press dismissal hooks.
///
/// This is a small wrapper over `fret-ui`'s `render_layer_interaction_root_with_hooks(...)` so
/// component crates can depend on `fret-ui-kit` as the stable policy surface (ADR 0067).
pub fn render_dismissible_root_with_hooks<I, T>(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut dyn UiServices,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    render: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> NodeId
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    fret_ui::declarative::render_layer_interaction_root_with_hooks(
        ui,
        app,
        services,
        window,
        bounds,
        root_name,
        move |cx| {
            let items = render(cx);
            collect_children(cx, items)
        },
    )
}
