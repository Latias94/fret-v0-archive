use fret_ui::ElementContext;
use fret_ui::element::AnyElement;

use super::layout::{PopupMenuPanelPalette, popup_menu_panel_column_props, popup_menu_panel_props};
use crate::imui::menu_family_controls::ImUiMenubarPolicyState;
use crate::imui::popup_overlay::{ImUiFacade, ImUiPopupMenuPolicyState};

pub(super) fn popup_menu_panel_children<H>(
    cx: &mut ElementContext<'_>,
    palette: PopupMenuPanelPalette,
    popup_policy: ImUiPopupMenuPolicyState,
    menubar_policy: Option<ImUiMenubarPolicyState>,
    build: &mut Option<impl for<'cx2, 'a2> FnOnce(&mut ImUiFacade<'cx2, 'a2, H>)>,
) -> Vec<AnyElement> {
    vec![cx.container(popup_menu_panel_props(palette), move |cx| {
        vec![cx.column(popup_menu_panel_column_props(), move |cx| {
            let render_children = move |cx: &mut ElementContext<'_>| {
                let mut out: Vec<AnyElement> = Vec::new();
                let mut ui = ImUiFacade::<H>::new(cx, &mut out, None);
                if let Some(build) = build.take() {
                    build(&mut ui);
                }
                out
            };
            if let Some(menubar_policy) = menubar_policy.clone() {
                cx.provide(menubar_policy, move |cx| {
                    cx.provide(popup_policy.clone(), render_children)
                })
            } else {
                cx.provide(popup_policy.clone(), render_children)
            }
        })]
    })]
}
