use fret_ui::element::TextProps;
use fret_ui::{Fragment, IntoElement, ParentElement};

pub fn fixed_arrays_and_tuples_are_structural_children() -> impl IntoElement {
    Fragment::new()
        .children((TextProps::new("single tuple"),))
        .children([TextProps::new("array one"), TextProps::new("array two")])
        .children((
            TextProps::new("tuple one"),
            TextProps::new("tuple two"),
            TextProps::new("tuple three"),
        ))
}
