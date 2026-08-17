use std::sync::Arc;

use fret_core::{Color, Corners, Edges, Px, SemanticsRole};
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput, children};
use fret_ui::element::{
    ContainerProps, ElementKind, LayoutStyle, RingStyle, SemanticsDecoration, ShadowStyle,
    SpacingEdges,
};
use fret_ui::{IntoElement, ParentElement};

use crate::node;

/// A design-system-neutral layout and chrome boundary.
///
/// `Container` owns no component policy or theme tokens. Recipe crates can add concrete color,
/// border, radius, and shadow values while application code can use it as a plain layout box.
pub struct Container<C = children::Empty> {
    props: ContainerProps,
    semantics: Option<SemanticsDecoration>,
    children: C,
}

/// Create an empty neutral container.
pub fn container() -> Container {
    Container::new()
}

impl Container {
    pub fn new() -> Self {
        Self {
            props: ContainerProps::default(),
            semantics: None,
            children: children::Empty,
        }
    }
}

impl Default for Container {
    fn default() -> Self {
        Self::new()
    }
}

impl<C> Container<C> {
    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }

    pub fn fill(mut self) -> Self {
        self.props.layout = node::fill(self.props.layout);
        self
    }

    pub fn padding(mut self, padding: impl Into<SpacingEdges>) -> Self {
        self.props.padding = padding.into();
        self
    }

    pub fn background(mut self, color: Color) -> Self {
        self.props.background = Some(color);
        self
    }

    pub fn border(mut self, width: Edges, color: Color) -> Self {
        self.props.border = width;
        self.props.border_color = Some(color);
        self
    }

    pub fn corner_radii(mut self, radii: Corners) -> Self {
        self.props.corner_radii = radii;
        self
    }

    pub fn rounded(mut self, radius: Px) -> Self {
        self.props.corner_radii = Corners::all(radius);
        self
    }

    pub fn shadow(mut self, shadow: ShadowStyle) -> Self {
        self.props.shadow = Some(shadow);
        self
    }

    pub fn focus_ring(mut self, ring: RingStyle) -> Self {
        self.props.focus_ring = Some(ring);
        self
    }

    pub fn semantics(mut self, semantics: SemanticsDecoration) -> Self {
        self.semantics = Some(match self.semantics.take() {
            Some(current) => current.merge(semantics),
            None => semantics,
        });
        self
    }

    pub fn role(self, role: SemanticsRole) -> Self {
        self.semantics(SemanticsDecoration::default().role(role))
    }

    pub fn label(self, label: impl Into<Arc<str>>) -> Self {
        self.semantics(SemanticsDecoration::default().label(label))
    }

    pub fn test_id(self, test_id: impl Into<Arc<str>>) -> Self {
        self.semantics(SemanticsDecoration::default().test_id(test_id))
    }
}

impl<C> ParentElement for Container<C>
where
    C: children::Children,
{
    type Children = C;
    type WithChildren<N>
        = Container<N>
    where
        N: children::Children;

    fn map_children<N>(self, map: impl FnOnce(C) -> N) -> Container<N>
    where
        N: children::Children,
    {
        Container {
            props: self.props,
            semantics: self.semantics,
            children: map(self.children),
        }
    }
}

impl<C> IntoElement for Container<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Container<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        node::emit(
            ElementKind::Container(self.props),
            self.semantics,
            self.children,
            cx,
            output,
        );
    }
}
