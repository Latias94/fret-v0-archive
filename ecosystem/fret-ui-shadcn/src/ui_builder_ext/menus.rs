use fret_ui::ElementContext;
use fret_ui::element::AnyElement;
use fret_ui_kit::{IntoUiElement, UiBuilder};

use crate::context_menu::{ContextMenu, ContextMenuEntry};
use crate::dropdown_menu::{DropdownMenu, DropdownMenuEntry};

pub trait DropdownMenuUiBuilderExt {
    fn into_element<I, TTrigger>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        entries: impl FnOnce(&mut ElementContext<'_>) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = DropdownMenuEntry>,
        TTrigger: IntoUiElement;
}

impl DropdownMenuUiBuilderExt for UiBuilder<DropdownMenu> {
    fn into_element<I, TTrigger>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        entries: impl FnOnce(&mut ElementContext<'_>) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = DropdownMenuEntry>,
        TTrigger: IntoUiElement,
    {
        self.build()
            .into_element(cx, |cx| trigger(cx).into_element(cx), entries)
    }
}

pub trait ContextMenuUiBuilderExt {
    fn into_element<I, TTrigger>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        entries: impl FnOnce(&mut ElementContext<'_>) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = ContextMenuEntry>,
        TTrigger: IntoUiElement;
}

impl ContextMenuUiBuilderExt for UiBuilder<ContextMenu> {
    fn into_element<I, TTrigger>(
        self,
        cx: &mut ElementContext<'_>,
        trigger: impl FnOnce(&mut ElementContext<'_>) -> TTrigger,
        entries: impl FnOnce(&mut ElementContext<'_>) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = ContextMenuEntry>,
        TTrigger: IntoUiElement,
    {
        self.build()
            .into_element(cx, |cx| trigger(cx).into_element(cx), entries)
    }
}
