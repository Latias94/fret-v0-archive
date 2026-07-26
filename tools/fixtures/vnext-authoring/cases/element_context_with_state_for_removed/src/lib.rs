use fret_ui::{ElementContext, GlobalElementId};

pub fn forbidden(cx: &mut ElementContext<'_>, element: GlobalElementId) {
    cx.with_state_for(element, || 0_u32, |_| {});
}
