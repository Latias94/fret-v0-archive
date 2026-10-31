use crate::element::{ElementKind, TextInputProps};

use super::{
    ActionFailure, Element, ElementLoweringCx, ElementOutput, IntoElement, Listener, TextEdit,
};

/// A frame-local controlled single-line editor receiving a View-owned edit listener.
pub struct TextInput {
    props: TextInputProps,
    on_edit: Option<Listener<TextEdit, Result<(), ActionFailure>>>,
}

/// Create the advanced controlled field; neutral composition belongs to fret-ui-primitives.
pub fn text_input(props: TextInputProps) -> TextInput {
    TextInput {
        props,
        on_edit: None,
    }
}

impl TextInput {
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
        if self.props.controlled_value().is_none() {
            cx.fail(super::AuthoringError::TextInputRequiresControlledSource {
                element: cx.current_id(),
            });
            return;
        }
        if let Some(listener) = self.on_edit
            && !cx.bind_text_edit_listener(listener)
        {
            return;
        }
        output.emit(cx.element(ElementKind::TextInput(self.props), Vec::new()));
    }
}
