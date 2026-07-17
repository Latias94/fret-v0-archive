use fret_ui::element::AnyElement;
use fret_ui::{ElementContext, ElementContextAccess};
use fret_ui_kit::{IntoUiElement, UiBuilder};

use crate::alert_dialog::AlertDialog;
use crate::dialog::Dialog;
use crate::drawer::Drawer;
use crate::popover::Popover;
use crate::sheet::Sheet;

pub trait PopoverUiBuilderExt {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;
}

impl PopoverUiBuilderExt for UiBuilder<Popover> {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element_with(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }
}

pub trait DialogUiBuilderExt {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;
}

impl DialogUiBuilderExt for UiBuilder<Dialog> {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element_in(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }
}

pub trait AlertDialogUiBuilderExt {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;
}

impl AlertDialogUiBuilderExt for UiBuilder<AlertDialog> {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element_in(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }
}

pub trait SheetUiBuilderExt {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;
}

impl SheetUiBuilderExt for UiBuilder<Sheet> {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element_in(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }
}

pub trait DrawerUiBuilderExt {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement;
}

impl DrawerUiBuilderExt for UiBuilder<Drawer> {
    fn into_element<TTrigger, TContent>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }

    fn into_element_in<'a, Cx, TTrigger, TContent>(
        self,
        cx: &mut Cx,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        content: impl FnOnce(&mut ElementContext<'_>) -> TContent,
    ) -> AnyElement
    where
        Cx: ElementContextAccess<'a>,
        TTrigger: IntoUiElement,
        TContent: IntoUiElement,
    {
        self.build().into_element_in(
            cx,
            |cx| trigger(cx).into_element(cx),
            |cx| content(cx).into_element(cx),
        )
    }
}
