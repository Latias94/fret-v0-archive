use std::sync::Arc;

use fret_core::SemanticsRole;
use fret_ui::element::{AnyElement, SemanticsDecoration};

use crate::IntoUiElement;

pub trait AnyElementSemanticsExt {
    fn a11y(self, decoration: SemanticsDecoration) -> AnyElement;
    fn a11y_role(self, role: SemanticsRole) -> AnyElement;
    fn role(self, role: SemanticsRole) -> AnyElement;
    fn a11y_label(self, label: impl Into<Arc<str>>) -> AnyElement;
    fn test_id(self, id: impl Into<Arc<str>>) -> AnyElement;
    fn a11y_value(self, value: impl Into<Arc<str>>) -> AnyElement;
    fn a11y_disabled(self, disabled: bool) -> AnyElement;
    fn a11y_selected(self, selected: bool) -> AnyElement;
    fn a11y_expanded(self, expanded: bool) -> AnyElement;
    fn a11y_checked(self, checked: Option<bool>) -> AnyElement;
}

impl AnyElementSemanticsExt for AnyElement {
    fn a11y(self, decoration: SemanticsDecoration) -> AnyElement {
        self.a11y(decoration)
    }

    fn a11y_role(self, role: SemanticsRole) -> AnyElement {
        self.a11y_role(role)
    }

    fn role(self, role: SemanticsRole) -> AnyElement {
        self.a11y_role(role)
    }

    fn a11y_label(self, label: impl Into<Arc<str>>) -> AnyElement {
        self.a11y_label(label)
    }

    fn test_id(self, id: impl Into<Arc<str>>) -> AnyElement {
        self.test_id(id)
    }

    fn a11y_value(self, value: impl Into<Arc<str>>) -> AnyElement {
        self.a11y_value(value)
    }

    fn a11y_disabled(self, disabled: bool) -> AnyElement {
        self.a11y_disabled(disabled)
    }

    fn a11y_selected(self, selected: bool) -> AnyElement {
        self.a11y_selected(selected)
    }

    fn a11y_expanded(self, expanded: bool) -> AnyElement {
        self.a11y_expanded(expanded)
    }

    fn a11y_checked(self, checked: Option<bool>) -> AnyElement {
        self.a11y_checked(checked)
    }
}

#[derive(Debug, Clone)]
pub struct UiElementWithTestId<T> {
    inner: T,
    test_id: Arc<str>,
}

impl<T> UiElementWithTestId<T> {
    pub fn new(inner: T, test_id: impl Into<Arc<str>>) -> Self {
        Self {
            inner,
            test_id: test_id.into(),
        }
    }
}

impl<T> IntoUiElement for UiElementWithTestId<T>
where
    T: IntoUiElement,
{
    #[track_caller]
    fn into_element(self, cx: &mut fret_ui::ElementContext<'_>) -> fret_ui::element::AnyElement {
        self.inner.into_element(cx).test_id(self.test_id)
    }
}

pub trait UiElementTestIdExt: Sized {
    fn test_id(self, id: impl Into<Arc<str>>) -> UiElementWithTestId<Self> {
        UiElementWithTestId::new(self, id)
    }
}

impl<T> UiElementTestIdExt for T {}

#[derive(Debug, Clone)]
pub struct UiElementWithA11y<T> {
    inner: T,
    decoration: SemanticsDecoration,
}

impl<T> UiElementWithA11y<T> {
    pub fn new(inner: T, decoration: SemanticsDecoration) -> Self {
        Self { inner, decoration }
    }
}

impl<T> IntoUiElement for UiElementWithA11y<T>
where
    T: IntoUiElement,
{
    #[track_caller]
    fn into_element(self, cx: &mut fret_ui::ElementContext<'_>) -> fret_ui::element::AnyElement {
        self.inner.into_element(cx).a11y(self.decoration)
    }
}

pub trait UiElementA11yExt: Sized {
    fn a11y(self, decoration: SemanticsDecoration) -> UiElementWithA11y<Self> {
        UiElementWithA11y::new(self, decoration)
    }

    fn a11y_role(self, role: SemanticsRole) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().role(role))
    }

    fn a11y_label(self, label: impl Into<Arc<str>>) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().label(label))
    }

    fn a11y_value(self, value: impl Into<Arc<str>>) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().value(value))
    }

    fn a11y_disabled(self, disabled: bool) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().disabled(disabled))
    }

    fn a11y_selected(self, selected: bool) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().selected(selected))
    }

    fn a11y_expanded(self, expanded: bool) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().expanded(expanded))
    }

    fn a11y_checked(self, checked: Option<bool>) -> UiElementWithA11y<Self> {
        self.a11y(SemanticsDecoration::default().checked(checked))
    }
}

impl<T> UiElementA11yExt for T {}

#[derive(Debug, Clone)]
pub struct UiElementWithKeyContext<T> {
    inner: T,
    key_context: Arc<str>,
}

impl<T> UiElementWithKeyContext<T> {
    pub fn new(inner: T, key_context: impl Into<Arc<str>>) -> Self {
        Self {
            inner,
            key_context: key_context.into(),
        }
    }
}

impl<T> IntoUiElement for UiElementWithKeyContext<T>
where
    T: IntoUiElement,
{
    #[track_caller]
    fn into_element(self, cx: &mut fret_ui::ElementContext<'_>) -> fret_ui::element::AnyElement {
        self.inner.into_element(cx).key_context(self.key_context)
    }
}

pub trait UiElementKeyContextExt: Sized {
    fn key_context(self, key_context: impl Into<Arc<str>>) -> UiElementWithKeyContext<Self> {
        UiElementWithKeyContext::new(self, key_context)
    }
}

impl<T> UiElementKeyContextExt for T {}

#[cfg(test)]
mod tests {
    use fret_core::{AppWindowId, Point, Px, Rect, Size};
    use fret_runtime::Application;

    use super::*;

    #[test]
    fn semantics_exts_allow_semantics_and_key_context_without_early_into_element() {
        struct Dummy;
        impl IntoUiElement for Dummy {
            #[track_caller]
            fn into_element(
                self,
                cx: &mut fret_ui::ElementContext<'_>,
            ) -> fret_ui::element::AnyElement {
                cx.text("dummy")
            }
        }

        let mut app = Application::new();
        let mut runtime = fret_ui::ElementRuntime::new();
        let window = AppWindowId::default();
        let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(10.0), Px(10.0)));
        let mut cx = fret_ui::ElementContext::new_for_root_name(
            &mut app,
            &mut runtime,
            window,
            bounds,
            "root",
        );

        let el = IntoUiElement::into_element(
            Dummy
                .a11y_role(SemanticsRole::Button)
                .test_id("dummy.btn")
                .key_context("dummy.ctx"),
            &mut cx,
        );

        assert_eq!(el.key_context.as_deref(), Some("dummy.ctx"));
        let deco = el
            .semantics_decoration
            .expect("expected semantics decoration");
        assert_eq!(deco.role, Some(SemanticsRole::Button));
        assert_eq!(deco.test_id.as_deref(), Some("dummy.btn"));
    }
}
