use fret_ui::element::TextProps;
use fret_ui::{Fragment, IntoElement, ParentElement};

pub fn mapped_unkeyed_children() -> impl IntoElement {
    Fragment::new().children(["first", "second"].into_iter().map(TextProps::new))
}
