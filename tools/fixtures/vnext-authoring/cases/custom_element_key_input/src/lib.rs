use fret_ui::authoring::{ElementKey, IntoElementKey};

pub struct CustomElementKey;

impl IntoElementKey for CustomElementKey {
    fn into_element_key(self) -> ElementKey {
        ElementKey::from_stable_bytes("fixture.custom", [0])
    }
}
