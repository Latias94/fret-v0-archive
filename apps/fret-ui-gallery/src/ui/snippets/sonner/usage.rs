pub const DOCS_SOURCE: &str = include_str!("usage.docs.rs.txt");
#[allow(dead_code)]
pub const SOURCE: &str = include_str!("usage.rs");

// region: example
use super::{last_action_model, message_request, preview_frame};
use fret_ui::ElementContext;
use fret_ui_kit::IntoUiElement;
use fret_ui_shadcn::{facade as shadcn, prelude::*};
use std::sync::Arc;

pub fn render(cx: &mut ElementContext<'_>) -> impl IntoUiElement + use<> {
    let sonner = shadcn::Sonner::global(&mut *cx.app);
    let last_action = last_action_model(cx);

    let button = shadcn::Button::new("Show Toast")
        .variant(shadcn::ButtonVariant::Outline)
        .on_activate(Arc::new(move |host, _reason| {
            sonner.toast_action(
                host,
                message_request(
                    "Event has been created.",
                    shadcn::ToastVariant::Default,
                    shadcn::ToastMessageOptions::new(),
                ),
            );
            let _ = host.update_model(&last_action, |value| {
                *value = Arc::<str>::from("sonner.usage.show");
            });
            host.request_redraw();
        }))
        .test_id("ui-gallery-sonner-usage")
        .into_element(cx);

    preview_frame(button).into_element(cx)
}
// endregion: example
