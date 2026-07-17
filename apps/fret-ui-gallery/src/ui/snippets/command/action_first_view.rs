pub const SOURCE: &str = include_str!("action_first_view.rs");

// region: example
use fret::AppComponentCx;
use fret::app::prelude::*;
use fret::style::Space;
use fret_runtime::Application;
use fret_ui::CommandAvailability;
use fret_ui_kit::declarative::text as decl_text;
use fret_ui_shadcn::facade as shadcn;

mod act {
    fret::actions!([Ping = "ui-gallery.command.action_first.ping.v1"]);
}

#[derive(Debug, Clone)]
struct ActionFirstDemoState {
    count: u32,
    last_action: &'static str,
}

impl Default for ActionFirstDemoState {
    fn default() -> Self {
        Self {
            count: 0,
            last_action: "<none>",
        }
    }
}

#[derive(Default)]
struct ActionFirstViewRuntimeDemo;

impl View for ActionFirstViewRuntimeDemo {
    fn init(_app: &mut Application, _window: WindowId) -> Self {
        Self
    }

    fn render(&mut self, cx: &mut AppUi<'_, '_>) -> Ui {
        let demo_state = cx.state().local::<ActionFirstDemoState>();
        let snapshot = demo_state.watch(cx).layout().value_or_default();

        cx.actions()
            .local(&demo_state)
            .update::<act::Ping>(|state| {
                state.count = state.count.saturating_add(1);
                state.last_action = "Ping (view runtime)";
            });

        cx.actions()
            .availability::<act::Ping>(|_host| CommandAvailability::Available);

        let content = ui::v_flex(|cx| {
            [
                shadcn::Label::new("Action-first (view runtime)").into_element(cx),
                decl_text::text_control_readout(cx, format!("Count: {}", snapshot.count)),
                decl_text::text_control_readout(
                    cx,
                    format!("Last action: {}", snapshot.last_action),
                ),
                shadcn::Button::new("Ping")
                    .action(act::Ping)
                    .into_element(cx)
                    .test_id("ui-gallery-command-action-first-view-runtime.button-ping"),
                shadcn::Badge::new("Ping via activate sugar")
                    .action(act::Ping)
                    .test_id("ui-gallery-command-action-first-view-runtime.ping")
                    .into_element(cx),
            ]
        })
        .gap(Space::N2);

        content
            .into_element(cx.elements())
            .test_id("ui-gallery-command-action-first-view-runtime")
            .into()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn render(cx: &mut AppComponentCx<'_>) -> impl UiChild + use<> {
    fret::app::view_child::<ActionFirstViewRuntimeDemo>(
        cx,
        "ui-gallery.command.action_first.view_runtime",
    )
}

#[cfg(target_arch = "wasm32")]
pub fn render(cx: &mut AppComponentCx<'_>) -> impl UiChild + use<> {
    cx.named("ui-gallery.command.action_first.view_runtime", |cx| {
        ui::v_flex(|cx| {
            [
                shadcn::Label::new("Action-first (view runtime)").into_element(cx),
                decl_text::text_paragraph(cx, "This demo is desktop-only in v1."),
            ]
        })
        .gap(Space::N2)
        .into_element(cx)
        .test_id("ui-gallery-command-action-first-view-runtime")
    })
}
// endregion: example
