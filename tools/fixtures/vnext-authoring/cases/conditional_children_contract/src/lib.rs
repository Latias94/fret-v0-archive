use fret_ui::authoring::EitherElement;
use fret_ui::element::{ScrollProps, TextProps};
use fret_ui::{Fragment, IntoElement, ParentElement};

pub fn explicit_conditionals(optional: Option<TextProps>, show_text: bool) -> impl IntoElement {
    let branch: EitherElement<TextProps, ScrollProps> = if show_text {
        EitherElement::left(TextProps::new("content"))
    } else {
        EitherElement::right(ScrollProps::default())
    };
    Fragment::new().optional_child(optional).child(branch)
}
