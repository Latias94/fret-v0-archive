use std::sync::Arc;

use fret_ui::element::AnyElement;
use fret_ui::{ElementContext, GlobalElementId};

use crate::imui::ImUiFacade;

pub(super) fn prepare_drag_surface_region<Setup>(
    cx: &mut ElementContext<'_>,
    region_id: GlobalElementId,
    setup: &mut Option<Setup>,
) where
    Setup: FnOnce(&mut ElementContext<'_>, GlobalElementId),
{
    cx.key_clear_on_key_down_for(region_id);
    if let Some(setup) = setup.take() {
        setup(cx, region_id);
    }
    cx.key_add_on_key_down_for(region_id, Arc::new(|_action_cx, _down| false));
}

pub(super) fn mount_drag_surface_content<H, Build>(
    cx: &mut ElementContext<'_>,
    build: &mut Option<Build>,
) -> Vec<AnyElement>
where
    Build: for<'cx2, 'a2> FnOnce(&mut ImUiFacade<'cx2, 'a2, H>),
{
    let mut out = Vec::new();
    if let Some(build) = build.take() {
        let mut ui = ImUiFacade::<H>::new(cx, &mut out, None);
        build(&mut ui);
    }
    out
}
