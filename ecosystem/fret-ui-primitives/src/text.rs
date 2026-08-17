use std::sync::Arc;

use fret_core::{Color, SemanticsRole, TextAlign, TextOverflow, TextStyle, TextWrap};
use fret_ui::IntoElement;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput};
use fret_ui::element::{ElementKind, LayoutStyle, SemanticsDecoration, TextProps};

/// Neutral passive text with optional layout, typography, and semantics refinements.
pub struct Text {
    props: TextProps,
    semantics: Option<SemanticsDecoration>,
}

/// Create passive text.
pub fn text(value: impl Into<Arc<str>>) -> Text {
    Text::new(value)
}

impl Text {
    pub fn new(value: impl Into<Arc<str>>) -> Self {
        Self {
            props: TextProps::new(value),
            semantics: None,
        }
    }

    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }

    pub fn style(mut self, style: TextStyle) -> Self {
        self.props.style = Some(style);
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.props.color = Some(color);
        self
    }

    pub fn wrap(mut self, wrap: TextWrap) -> Self {
        self.props.wrap = wrap;
        self
    }

    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.props.overflow = overflow;
        self
    }

    pub fn align(mut self, align: TextAlign) -> Self {
        self.props.align = align;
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

    pub fn test_id(self, test_id: impl Into<Arc<str>>) -> Self {
        self.semantics(SemanticsDecoration::default().test_id(test_id))
    }
}

impl IntoElement for Text {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Text {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let element = cx.element(ElementKind::Text(self.props), Vec::new());
        output.emit(match self.semantics {
            Some(semantics) => element.attach_semantics(semantics),
            None => element,
        });
    }
}
