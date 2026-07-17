pub const DOCS_SOURCE: &str = include_str!("demo.docs.rs.txt");
#[allow(dead_code)]
pub const SOURCE: &str = include_str!("demo.rs");

// region: example
use super::{last_action_model, message_request, preview_controls_row, preview_frame};
use fret::app::AppRenderActionsExt as _;
use fret::{AppComponentCx, UiChild};
use fret_ui::element::{AnyElement, SemanticsDecoration};
use fret_ui_kit::IntoUiElement;
use fret_ui_shadcn::{facade as shadcn, prelude::*};
use std::sync::Arc;

fn wrap_controls_row(gap: Space, children: Vec<AnyElement>) -> impl IntoUiElement + use<> {
    preview_controls_row(gap, children)
}

pub fn render(cx: &mut AppComponentCx<'_>) -> impl UiChild + use<> {
    const CMD_TOAST_ACTION: &str = "ui_gallery.toast.action";

    let sonner = shadcn::Sonner::global(&mut *cx.app);
    let last_action = last_action_model(cx);

    let show = shadcn::Button::new("Show Toast")
        .variant(shadcn::ButtonVariant::Outline)
        .on_activate(cx.actions().listen(move |host| {
            sonner.toast_action(
                host,
                message_request(
                    "Event has been created",
                    shadcn::ToastVariant::Default,
                    shadcn::ToastMessageOptions::new()
                        .description("Sunday, December 03, 2023 at 9:00 AM")
                        .action_id("Undo", CMD_TOAST_ACTION),
                ),
            );
            let _ = host.update_model(&last_action, |value| {
                *value = Arc::<str>::from("sonner.demo.show");
            });
            host.request_redraw();
        }))
        .test_id("ui-gallery-sonner-demo-show")
        .into_element(cx);

    preview_frame(wrap_controls_row(Space::N2, vec![show]))
        .into_element(cx)
        .attach_semantics(
            SemanticsDecoration::default()
                .role(fret_core::SemanticsRole::Group)
                .test_id("ui-gallery-sonner-demo"),
        )
        .test_id("ui-gallery-sonner-demo-root")
}
// endregion: example
