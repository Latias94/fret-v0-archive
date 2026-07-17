use fret_ui::ElementContext;
use fret_ui::element::AnyElement;
use fret_ui_kit::{IntoUiElement, UiBuilder};

use crate::command::CommandDialog;

pub trait CommandDialogUiBuilderExt {
    fn into_element<TTrigger>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement;
}

impl CommandDialogUiBuilderExt for UiBuilder<CommandDialog> {
    fn into_element<TTrigger>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
    {
        self.build()
            .into_element(cx, |cx| trigger(cx).into_element(cx))
    }
}
