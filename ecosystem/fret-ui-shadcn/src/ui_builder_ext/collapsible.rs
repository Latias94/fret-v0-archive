use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::element::AnyElement;
use fret_ui_kit::{IntoUiElement, UiBuilder};

use crate::collapsible::Collapsible;

pub trait CollapsibleUiBuilderExt {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>, bool) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;

    fn into_element_with_open_model<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>, Model<bool>, bool) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;
}

impl CollapsibleUiBuilderExt for UiBuilder<Collapsible> {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>, bool) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element(
            cx,
            |cx, open| trigger(cx, open).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }

    fn into_element_with_open_model<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>, Model<bool>, bool) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element_with_open_model(
            cx,
            |cx, open_model, open| trigger(cx, open_model, open).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }
}
