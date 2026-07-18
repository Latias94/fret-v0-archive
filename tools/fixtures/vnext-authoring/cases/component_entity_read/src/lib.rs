use fret_runtime::Entity;
use fret_ui::ComponentCx;

pub fn forbidden(cx: &mut ComponentCx<'_>, entity: &Entity<u32>) {
    let _ = cx.read_entity(entity, |value| *value);
}
