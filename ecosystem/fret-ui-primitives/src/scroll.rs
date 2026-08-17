use std::sync::Arc;

use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput, children};
use fret_ui::element::{ElementKind, LayoutStyle, ScrollAxis, ScrollProps, SemanticsDecoration};
use fret_ui::{IntoElement, ParentElement, ScrollHandle};

use crate::node;

/// A neutral scroll viewport.
pub struct Scroll<C = children::Empty> {
    props: ScrollProps,
    semantics: Option<SemanticsDecoration>,
    children: C,
}

/// Create a scroll viewport on the requested axis.
pub fn scroll(axis: ScrollAxis) -> Scroll {
    Scroll::new(axis)
}

impl Scroll {
    pub fn new(axis: ScrollAxis) -> Self {
        Self {
            props: ScrollProps {
                axis,
                ..Default::default()
            },
            semantics: None,
            children: children::Empty,
        }
    }

    pub fn vertical() -> Self {
        Self::new(ScrollAxis::Y)
    }

    pub fn horizontal() -> Self {
        Self::new(ScrollAxis::X)
    }
}

impl<C> Scroll<C> {
    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }

    pub fn fill(mut self) -> Self {
        self.props.layout = node::fill(self.props.layout);
        self
    }

    pub fn handle(mut self, handle: ScrollHandle) -> Self {
        self.props.scroll_handle = Some(handle);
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

impl<C> ParentElement for Scroll<C>
where
    C: children::Children,
{
    type Children = C;
    type WithChildren<N>
        = Scroll<N>
    where
        N: children::Children;

    fn map_children<N>(self, map: impl FnOnce(C) -> N) -> Scroll<N>
    where
        N: children::Children,
    {
        Scroll {
            props: self.props,
            semantics: self.semantics,
            children: map(self.children),
        }
    }
}

impl<C> IntoElement for Scroll<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Scroll<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        node::emit(
            ElementKind::Scroll(self.props),
            self.semantics,
            self.children,
            cx,
            output,
        );
    }
}
