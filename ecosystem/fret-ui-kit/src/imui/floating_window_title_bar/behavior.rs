use std::sync::Arc;

use fret_core::KeyCode;
use fret_runtime::Model;
use fret_ui::element::{AnyElement, PressableProps};
use fret_ui::{ElementContext, GlobalElementId};

pub(super) fn title_bar_double_click_toggle_handler(
    area_id: GlobalElementId,
    can_collapse: bool,
) -> Option<super::super::OnFloatingAreaLeftDoubleClick> {
    can_collapse.then(|| {
        let handler: super::super::OnFloatingAreaLeftDoubleClick =
            Arc::new(move |host: &mut fret_ui::action::PointerActionCx<'_>| {
                host.record_transient_event_for(
                    area_id,
                    super::super::KEY_FLOAT_WINDOW_TOGGLE_COLLAPSED,
                );
                host.notify();
            });
        handler
    })
}

pub(super) fn install_title_bar_key_behavior(
    cx: &mut ElementContext<'_>,
    region_id: GlobalElementId,
    can_close: bool,
    open_model: Option<Model<bool>>,
) {
    cx.key_clear_on_key_down_for(region_id);
    if can_close && let Some(open) = open_model {
        cx.key_on_key_down_for(
            region_id,
            Arc::new(move |host, down| {
                if down.key != KeyCode::Escape || down.repeat {
                    return false;
                }
                let _ = host.update_model(&open, |v: &mut bool| {
                    *v = false;
                });
                host.notify();
                true
            }),
        );
    }
}

pub(super) fn title_bar_close_button(
    cx: &mut ElementContext<'_>,
    props: PressableProps,
    open: Model<bool>,
) -> AnyElement {
    cx.pressable(props, move |cx, _state| {
        cx.pressable_on_activate(Arc::new(move |host, _reason| {
            let _ = host.update_model(&open, |v: &mut bool| {
                *v = false;
            });
            host.notify();
        }));
        vec![super::floating_window_close_glyph_text(cx)]
    })
}
