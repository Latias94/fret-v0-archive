//! MenuSubContent helpers (Radix-aligned outcomes).
//!
//! Radix submenu content coordinates focus transfer:
//! - when a submenu opens via keyboard, focus moves into the submenu
//! - ArrowLeft closes the submenu and restores focus to its trigger
//!
//! These helpers keep wrappers from duplicating the per-item wiring.

use fret_core::Rect;
use fret_ui::ElementContext;
use fret_ui::element::{
    AnyElement, ContainerProps, LayoutStyle, Length, Overflow, ScrollAxis, ScrollProps, SizeStyle,
};
use fret_ui::elements::GlobalElementId;

use std::sync::Arc;

use crate::primitives::direction::{self as direction_prim, LayoutDirection};
use crate::primitives::menu::content_panel;
use crate::primitives::menu::sub;
use crate::primitives::menu::{content, content::RovingFlexProps, content::TypeaheadPolicy};
use crate::primitives::portal_inherited;
use crate::{IntoUiElement, collect_children};

const SUBMENU_CONTENT_IDENTITY_NAMESPACE: &str = "fret-ui-kit.menu.submenu-content";

fn submenu_content_semantics_id_in_scope(
    cx: &ElementContext<'_>,
    open_value: &Arc<str>,
) -> GlobalElementId {
    let key = (SUBMENU_CONTENT_IDENTITY_NAMESPACE, open_value.as_ref());
    content_panel::menu_content_semantics_id_for_key(cx, &key)
}

/// Returns the stable semantics element id for a submenu content panel keyed by its trigger value.
///
/// This mirrors Radix `MenuSubTrigger` / `MenuSubContent` behavior where the trigger advertises a
/// `controls` relationship (`aria-controls`) to the submenu content.
///
/// The identity is derived from an explicit integration key, so prediction does not construct a
/// dummy element or depend on the source call path used by the portal mount.
#[track_caller]
pub fn submenu_content_semantics_id(
    cx: &mut ElementContext<'_>,
    overlay_root_name: &str,
    open_value: &Arc<str>,
) -> GlobalElementId {
    let inherited = portal_inherited::PortalInherited::capture(cx);
    portal_inherited::with_root_name_inheriting(cx, overlay_root_name, inherited, |cx| {
        submenu_content_semantics_id_in_scope(cx, open_value)
    })
}

/// Render a submenu content panel anchored at the submenu geometry's floating rect.
///
/// This keeps wrappers from duplicating the "role=menu + absolute positioned panel container"
/// skeleton while still allowing each wrapper (DropdownMenu, Menubar, etc) to provide its own
/// styling and inner content structure.
pub fn submenu_panel_at<I, T>(
    cx: &mut ElementContext<'_>,
    placed: Rect,
    labelled_by_element: Option<GlobalElementId>,
    build_container: impl FnOnce(LayoutStyle) -> ContainerProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    content_panel::menu_panel_at_with_labelled_by_element::<_, _>(
        cx,
        placed,
        labelled_by_element,
        build_container,
        f,
    )
}

/// Render a submenu panel with an explicit identity keyed by the submenu trigger value.
///
/// This ensures the submenu content element id is stable and can be referenced by the trigger via
/// `submenu_content_semantics_id`.
pub fn submenu_panel_for_value_at<I, T>(
    cx: &mut ElementContext<'_>,
    open_value: Arc<str>,
    placed: Rect,
    labelled_by_element: Option<GlobalElementId>,
    build_container: impl FnOnce(LayoutStyle) -> ContainerProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    let key = (SUBMENU_CONTENT_IDENTITY_NAMESPACE, open_value);
    content_panel::menu_panel_at_with_labelled_by_element_for_key::<_, _, _>(
        cx,
        key,
        placed,
        labelled_by_element,
        build_container,
        f,
    )
}

fn submenu_scroll_y_fill<I, T>(
    cx: &mut ElementContext<'_>,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    let scroll_layout = LayoutStyle {
        size: SizeStyle {
            width: Length::Fill,
            height: Length::Fill,
            ..Default::default()
        },
        overflow: Overflow::Clip,
        ..Default::default()
    };
    cx.scroll(
        ScrollProps {
            layout: scroll_layout,
            axis: ScrollAxis::Y,
            ..Default::default()
        },
        move |cx| {
            let items = f(cx);
            collect_children(cx, items)
        },
    )
}

/// Render a submenu panel that wraps its content in a scroll container (Y axis).
///
/// This matches the Radix Menu pattern of sizing the panel viewport to the available height and
/// scrolling the internal list when content exceeds that viewport.
pub fn submenu_panel_scroll_y_for_value_at<I, T>(
    cx: &mut ElementContext<'_>,
    open_value: Arc<str>,
    placed: Rect,
    labelled_by_element: Option<GlobalElementId>,
    build_container: impl FnOnce(LayoutStyle) -> ContainerProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    submenu_panel_for_value_at::<_, _>(
        cx,
        open_value,
        placed,
        labelled_by_element,
        build_container,
        move |cx| vec![submenu_scroll_y_fill::<_, _>(cx, f)],
    )
}

/// Render a submenu roving group with APG-aligned keyboard navigation and prefix typeahead.
pub fn submenu_roving_group_apg_prefix_typeahead<I, T>(
    cx: &mut ElementContext<'_>,
    props: RovingFlexProps,
    labels: Arc<[Arc<str>]>,
    timeout_ticks: u64,
    models: sub::MenuSubmenuModels,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    let dir = direction_prim::use_direction_in_scope(cx, None);
    content::menu_roving_group_apg(
        cx,
        props,
        TypeaheadPolicy::PrefixAlwaysWrap {
            labels,
            timeout_ticks,
        },
        move |cx| {
            let models = models.clone();
            cx.roving_add_on_key_down(Arc::new(move |host, down| {
                use fret_core::KeyCode;

                if down.repeat {
                    return false;
                }
                let is_close_key = matches!(
                    (down.key, dir),
                    (KeyCode::ArrowLeft, LayoutDirection::Ltr)
                        | (KeyCode::ArrowRight, LayoutDirection::Rtl)
                );
                if !is_close_key {
                    return false;
                }
                sub::close_and_restore_trigger(host, &models);
                true
            }));
            f(cx)
        },
    )
}

/// Wire submenu-content behavior for a single submenu item.
///
/// Intended to be called inside the submenu panel pressable closure.
pub fn wire_item(
    cx: &mut ElementContext<'_>,
    item_id: GlobalElementId,
    disabled: bool,
    models: &sub::MenuSubmenuModels,
) {
    sub::focus_first_available_on_open(cx, models, item_id, disabled);
    cx.key_prepend_on_key_down_for(
        item_id,
        sub::submenu_item_close_key_handler(
            models.clone(),
            direction_prim::use_direction_in_scope(cx, None),
        ),
    );
}
