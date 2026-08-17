use std::sync::Arc;

use fret_core::Px;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput, children};
use fret_ui::element::{
    CrossAlign, ElementKind, GridProps, GridTrackSizing, LayoutStyle, MainAlign,
    SemanticsDecoration, SpacingEdges, SpacingLength,
};
use fret_ui::{IntoElement, ParentElement};

use crate::node;

/// A neutral grid layout with optional explicit track sizing.
pub struct Grid<C = children::Empty> {
    props: GridProps,
    semantics: Option<SemanticsDecoration>,
    children: C,
}

/// Create a grid with an equal-width column count.
pub fn grid(columns: u16) -> Grid {
    Grid::new(columns)
}

impl Grid {
    pub fn new(columns: u16) -> Self {
        Self {
            props: GridProps {
                cols: columns.max(1),
                ..Default::default()
            },
            semantics: None,
            children: children::Empty,
        }
    }
}

impl<C> Grid<C> {
    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }

    pub fn fill(mut self) -> Self {
        self.props.layout = node::fill(self.props.layout);
        self
    }

    pub fn tracks(mut self, tracks: impl IntoIterator<Item = GridTrackSizing>) -> Self {
        let tracks: Vec<_> = tracks.into_iter().collect();
        if !tracks.is_empty() {
            self.props.cols = tracks.len().min(u16::MAX as usize) as u16;
            self.props.template_columns = Some(tracks);
        }
        self
    }

    pub fn rows(mut self, rows: u16) -> Self {
        self.props.rows = Some(rows.max(1));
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

    pub fn justify_items(mut self, align: CrossAlign) -> Self {
        self.props.justify_items = Some(align);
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

impl<C> ParentElement for Grid<C>
where
    C: children::Children,
{
    type Children = C;
    type WithChildren<N>
        = Grid<N>
    where
        N: children::Children;

    fn map_children<N>(self, map: impl FnOnce(C) -> N) -> Grid<N>
    where
        N: children::Children,
    {
        Grid {
            props: self.props,
            semantics: self.semantics,
            children: map(self.children),
        }
    }
}

impl<C> IntoElement for Grid<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Grid<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        node::emit(
            ElementKind::Grid(self.props),
            self.semantics,
            self.children,
            cx,
            output,
        );
    }
}
