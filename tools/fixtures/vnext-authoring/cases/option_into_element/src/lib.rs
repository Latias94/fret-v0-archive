use fret_ui::IntoElement;
use fret_ui::element::TextProps;

pub fn option_is_not_an_implicit_zero_or_one_root(value: Option<TextProps>) -> impl IntoElement {
    value
}
