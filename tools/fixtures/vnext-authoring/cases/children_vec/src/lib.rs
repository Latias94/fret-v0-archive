use fret_ui::element::TextProps;
use fret_ui::{Fragment, IntoElement, ParentElement};

pub fn runtime_sized_unkeyed_children() -> impl IntoElement {
    Fragment::new().children(vec![TextProps::new("first"), TextProps::new("second")])
}
