use fret_ui::element::TextProps;
use fret_ui::{Fragment, IntoElement, ParentElement};

#[derive(Hash)]
pub struct HashOnlyKey(u64);

pub fn arbitrary_hash_is_not_an_element_key() -> impl IntoElement {
    Fragment::new().keyed_child(HashOnlyKey(1), TextProps::new("row"))
}
