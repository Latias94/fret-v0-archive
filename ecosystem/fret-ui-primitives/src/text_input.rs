use std::sync::Arc;

use fret_core::TextStyle;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput, Listener, TextEdit};
use fret_ui::element::{LayoutStyle, TextInputProps};
use fret_ui::{ActionFailure, IntoElement, TextInputStyle};

/// A neutral controlled single-line field with committed state owned by its enclosing View.
pub struct TextInput {
    props: TextInputProps,
    on_edit: Option<Listener<TextEdit, Result<(), ActionFailure>>>,
}

pub fn text_input(value: impl Into<Arc<str>>) -> TextInput {
    TextInput::new(value)
}

impl TextInput {
    pub fn new(value: impl Into<Arc<str>>) -> Self {
        Self {
            props: TextInputProps::controlled(value),
            on_edit: None,
        }
    }

    pub fn layout(mut self, layout: LayoutStyle) -> Self {
        self.props.layout = layout;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.props.enabled = enabled;
        self
    }
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.props.read_only = read_only;
        self
    }
    pub fn style(mut self, style: TextStyle) -> Self {
        self.props.text_style = style;
        self
    }
    pub fn chrome(mut self, chrome: TextInputStyle) -> Self {
        self.props.chrome = chrome;
        self
    }
    pub fn placeholder(mut self, text: impl Into<Arc<str>>) -> Self {
        self.props.placeholder = Some(text.into());
        self
    }
    pub fn label(mut self, text: impl Into<Arc<str>>) -> Self {
        self.props.a11y_label = Some(text.into());
        self
    }
    pub fn test_id(mut self, text: impl Into<Arc<str>>) -> Self {
        self.props.test_id = Some(text.into());
        self
    }
    pub fn on_edit(mut self, listener: Listener<TextEdit, Result<(), ActionFailure>>) -> Self {
        self.on_edit = Some(listener);
        self
    }
}

impl IntoElement for TextInput {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextInput {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let mut input = fret_ui::authoring::text_input(self.props);
        if let Some(listener) = self.on_edit {
            input = input.on_edit(listener);
        }
        input.lower(cx, output);
    }
}
