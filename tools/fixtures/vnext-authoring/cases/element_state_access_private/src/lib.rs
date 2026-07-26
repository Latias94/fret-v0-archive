use fret_ui::elements::with_element_state;

pub fn forbidden() {
    let _ = with_element_state::<u32, ()>;
}
