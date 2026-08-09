use fret_ui::authoring::ElementKey;
use fret_ui::element::TextProps;
use fret_ui::{Fragment, IntoElement, ParentElement};

pub fn canonical_dynamic_children() -> impl IntoElement {
    let rows = vec![
        (("workspace", 1_u64), TextProps::new("first")),
        (("workspace", 2_u64), TextProps::new("second")),
    ];
    Fragment::new().keyed_children(rows).keyed_child(
        ElementKey::from_stable_bytes("fixture.row", 3_u64.to_le_bytes()),
        TextProps::new("third"),
    )
}
