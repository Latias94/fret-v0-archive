use fret::app::{AppActivateExt as _, AppActivateSurface, AppRenderActionsExt as _};
use fret::shadcn::Button;
use fret_runtime::Application;
use fret_ui::action::OnActivate;
use fret_ui::{ElementContext, UiTree};

pub fn accepts_concrete_ui_runtime(
    application: &mut Application,
    tree: &mut UiTree,
    elements: &mut ElementContext<'_>,
) {
    tree.publish_window_runtime_snapshots(application);
    let _button = Button::new("Concrete boundary").on_activate(elements.actions().listen(|cx| {
        cx.request_redraw();
        cx.notify();
    }));
}

pub struct ThirdPartyButton(Button);

impl ThirdPartyButton {
    pub fn new(label: impl Into<std::sync::Arc<str>>) -> Self {
        Self(Button::new(label))
    }
}

impl AppActivateSurface for ThirdPartyButton {
    fn on_activate(self, on_activate: OnActivate) -> Self {
        Self(self.0.on_activate(on_activate))
    }
}

pub fn third_party_activation_surface() -> ThirdPartyButton {
    ThirdPartyButton::new("Compile boundary").listen(|cx| cx.request_redraw())
}
