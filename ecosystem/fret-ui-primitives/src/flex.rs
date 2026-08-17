use std::sync::Arc;

use fret_core::{Axis, Px};
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput, children};
use fret_ui::element::{
    CrossAlign, ElementKind, FlexProps, LayoutStyle, MainAlign, SemanticsDecoration, SpacingEdges,
    SpacingLength,
};
use fret_ui::{IntoElement, ParentElement};

use crate::node;

/// A neutral row or column layout.
pub struct Flex<C = children::Empty> {
    props: FlexProps,
    semantics: Option<SemanticsDecoration>,
    children: C,
}

/// Create a horizontal flex layout.
pub fn row() -> Flex {
    Flex::row()
}

/// Create a vertical flex layout.
pub fn column() -> Flex {
    Flex::column()
}

impl Flex {
    pub fn row() -> Self {
        Self::new(Axis::Horizontal)
    }

    pub fn column() -> Self {
        Self::new(Axis::Vertical)
    }

    fn new(direction: Axis) -> Self {
        Self {
            props: FlexProps {
                direction,
                ..Default::default()
            },
            semantics: None,
            children: children::Empty,
        }
    }
}

impl<C> Flex<C> {
    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }

    pub fn fill(mut self) -> Self {
        self.props.layout = node::fill(self.props.layout);
        self
    }

    pub fn gap(mut self, gap: Px) -> Self {
        self.props.gap = SpacingLength::Px(gap);
        self
    }

    pub fn padding(mut self, padding: impl Into<SpacingEdges>) -> Self {
        self.props.padding = padding.into();
        self
    }

    pub fn justify(mut self, justify: MainAlign) -> Self {
        self.props.justify = justify;
        self
    }

    pub fn align(mut self, align: CrossAlign) -> Self {
        self.props.align = align;
        self
    }

    pub fn wrap(mut self, wrap: bool) -> Self {
        self.props.wrap = wrap;
        self
    }

    pub fn test_id(mut self, test_id: impl Into<Arc<str>>) -> Self {
        let decoration = SemanticsDecoration::default().test_id(test_id);
        self.semantics = Some(match self.semantics.take() {
            Some(current) => current.merge(decoration),
            None => decoration,
        });
        self
    }
}

impl<C> ParentElement for Flex<C>
where
    C: children::Children,
{
    type Children = C;
    type WithChildren<N>
        = Flex<N>
    where
        N: children::Children;

    fn map_children<N>(self, map: impl FnOnce(C) -> N) -> Flex<N>
    where
        N: children::Children,
    {
        Flex {
            props: self.props,
            semantics: self.semantics,
            children: map(self.children),
        }
    }
}

impl<C> IntoElement for Flex<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Flex<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        node::emit(
            ElementKind::Flex(self.props),
            self.semantics,
            self.children,
            cx,
            output,
        );
    }
}
