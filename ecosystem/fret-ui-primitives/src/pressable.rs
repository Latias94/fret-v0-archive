use std::sync::Arc;

use fret_core::SemanticsRole;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput, Listener, children};
use fret_ui::element::{LayoutStyle, PressableProps, RingStyle};
use fret_ui::{ActionFailure, ActivateOutcome, IntoElement, ParentElement};

/// A design-system-neutral activation target.
///
/// The primitive retains only the frame-local listener token produced by `ViewCx` or
/// `ComponentCx`; callable code remains owned by the Window publication.
pub struct Pressable<C = children::Empty> {
    props: PressableProps,
    on_activate:
        Option<Listener<fret_ui::action::ActivateReason, Result<ActivateOutcome, ActionFailure>>>,
    children: C,
}

/// Create an enabled, keyboard-focusable activation target.
pub fn pressable() -> Pressable {
    Pressable::new()
}

impl Pressable {
    pub fn new() -> Self {
        Self {
            props: PressableProps::default(),
            on_activate: None,
            children: children::Empty,
        }
    }
}

impl Default for Pressable {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> Pressable<C> {
    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.props.enabled = enabled;
        self
    }

    pub fn focusable(mut self, focusable: bool) -> Self {
        self.props.focusable = focusable;
        self
    }

    pub fn focus_ring(mut self, ring: RingStyle) -> Self {
        self.props.focus_ring = Some(ring);
        self
    }

    pub fn role(mut self, role: SemanticsRole) -> Self {
        self.props.a11y.role = Some(role);
        self
    }

    pub fn label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.props.a11y.label = Some(label.into());
        self
    }

    pub fn test_id(mut self, test_id: impl Into<Arc<str>>) -> Self {
        self.props.a11y.test_id = Some(test_id.into());
        self
    }

    pub fn on_activate(
        mut self,
        listener: Listener<fret_ui::action::ActivateReason, Result<ActivateOutcome, ActionFailure>>,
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
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let mut primitive = fret_ui::authoring::pressable(self.props);
        if let Some(listener) = self.on_activate {
            primitive = primitive.on_activate(listener);
        }
        let primitive = primitive.map_children(|_| self.children);
        primitive.lower(cx, output);
    }
}
