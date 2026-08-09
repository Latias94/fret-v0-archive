use crate::action::ActivateReason;
use crate::element::{ElementKind, PressableProps};

use super::activation::{ActionFailure, ActivateOutcome};
use super::handler::Listener;
use super::{Element, ElementLoweringCx, ElementOutput, IntoElement, ParentElement, children};

/// Typed advanced Pressable that binds View listeners during frame lowering.
pub struct Pressable<C = children::Empty> {
    props: PressableProps,
    on_activate: Option<Listener<ActivateReason, Result<ActivateOutcome, ActionFailure>>>,
    children: C,
}

/// Create a typed Pressable without retaining an author callback in element state.
pub fn pressable(props: PressableProps) -> Pressable {
    Pressable {
        props,
        on_activate: None,
        children: children::Empty,
    }
}

impl<C> Pressable<C> {
    /// Bind activation to a listener from the enclosing View or stateless component.
    pub fn on_activate(
        mut self,
        listener: Listener<ActivateReason, Result<ActivateOutcome, ActionFailure>>,
    ) -> Self {
        self.on_activate = Some(listener);
        self
    }
}

impl<C> ParentElement for Pressable<C>
where
    C: children::Children,
{
    type Children = C;

    type WithChildren<N>
        = Pressable<N>
    where
        N: children::Children;

    fn map_children<N>(self, map: impl FnOnce(C) -> N) -> Pressable<N>
    where
        N: children::Children,
    {
        Pressable {
            props: self.props,
            on_activate: self.on_activate,
            children: map(self.children),
        }
    }
}

impl<C> IntoElement for Pressable<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Pressable<C>
where
    C: children::Children,
{
    fn lower(mut self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        if let Some(listener) = self.on_activate.take()
            && !cx.bind_activate_listener(listener)
        {
            return;
        }
        let mut children = Vec::new();
        self.children.lower(cx, &mut children);
        output.emit(cx.element(ElementKind::Pressable(self.props), children));
    }
}
