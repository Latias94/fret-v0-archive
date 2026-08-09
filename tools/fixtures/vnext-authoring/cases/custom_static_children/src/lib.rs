use std::panic::Location;

use fret_ui::authoring::ElementLoweringCx;
use fret_ui::authoring::children::StaticChildren;
use fret_ui::element::AnyElement;

pub struct CustomStaticChildren;

impl StaticChildren for CustomStaticChildren {
    fn lower_static(
        self,
        _callsite: &'static Location<'static>,
        _cx: &mut ElementLoweringCx<'_, '_, '_>,
        _out: &mut Vec<AnyElement>,
    ) {
    }
}
