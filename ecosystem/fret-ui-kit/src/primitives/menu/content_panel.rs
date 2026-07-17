//! Menu content panel helpers (Radix-aligned outcomes).
//!
//! This module provides a small, reusable skeleton for positioning menu content panels:
//! - `role=menu` semantics
//! - absolute-positioned panel container clipped to its rect (rounded clip lives on the container)
//!
//! Wrappers (DropdownMenu, ContextMenu, Menubar, etc) should provide styling and inner structure
//! (scroll, roving focus group, items) via closures.

use std::hash::Hash;

use fret_core::{Point, Px, Rect, SemanticsRole};
use fret_ui::ElementContext;
use fret_ui::element::{
    AnyElement, ContainerProps, InsetStyle, LayoutStyle, Length, Overflow, PositionStyle,
    SemanticsProps, SizeStyle,
};
use fret_ui::elements::GlobalElementId;

use crate::primitives::portal_inherited;
use crate::{IntoUiElement, collect_children};

const MENU_CONTENT_IDENTITY_KEY: &str = "fret-ui-kit.menu.content";

/// Render a menu content semantics wrapper (`role=menu`) and return its stable element id.
///
/// This is intended for `aria-controls`-style trigger relationships (`controls_element`).
pub fn menu_content_semantics_with_id<I, T>(
    cx: &mut ElementContext<'_>,
    layout: LayoutStyle,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> (GlobalElementId, AnyElement)
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    menu_content_semantics_with_id_props::<_, _>(
        cx,
        SemanticsProps {
            layout,
            role: SemanticsRole::Menu,
            ..Default::default()
        },
        f,
    )
}

/// Render a menu content semantics wrapper with explicit semantics props.
///
/// Callers may set relationship fields like `labelled_by_element` to mirror Radix `aria-*`
/// outcomes, while `role` is forced to `SemanticsRole::Menu`.
pub fn menu_content_semantics_with_id_props<I, T>(
    cx: &mut ElementContext<'_>,
    props: SemanticsProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> (GlobalElementId, AnyElement)
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    menu_content_semantics_with_id_props_for_key(cx, MENU_CONTENT_IDENTITY_KEY, props, f)
}

fn menu_content_semantics_with_id_props_for_key<K, I, T>(
    cx: &mut ElementContext<'_>,
    key: K,
    mut props: SemanticsProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> (GlobalElementId, AnyElement)
where
    K: Hash,
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    props.role = SemanticsRole::Menu;
    let element = cx.semantics_with_explicit_key(key, props, move |cx, _id| {
        let items = f(cx);
        collect_children(cx, items)
    });
    (element.id, element)
}

pub(super) fn menu_content_semantics_id_for_key<K: Hash + ?Sized>(
    cx: &ElementContext<'_>,
    key: &K,
) -> GlobalElementId {
    cx.explicit_keyed_element_id(key)
}

/// Returns a stable menu content element id for a given overlay root name.
///
/// This mirrors the `aria-controls`/`controls_element` outcome used by Radix triggers: the trigger
/// can reference the menu content element even while it is not mounted.
pub fn menu_content_semantics_id(
    cx: &mut ElementContext<'_>,
    overlay_root_name: &str,
) -> GlobalElementId {
    let inherited = portal_inherited::PortalInherited::capture(cx);
    portal_inherited::with_root_name_inheriting(cx, overlay_root_name, inherited, |cx| {
        cx.explicit_keyed_element_id(MENU_CONTENT_IDENTITY_KEY)
    })
}

/// Render the menu panel container at `placed`, without adding a semantics wrapper.
///
/// This is useful when a wrapper already provides a `SemanticsRole::Menu` element and only wants
/// to reuse the absolute-positioned container layout.
pub fn menu_panel_container_at<I, T>(
    cx: &mut ElementContext<'_>,
    placed: Rect,
    build_container: impl FnOnce(LayoutStyle) -> ContainerProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    let layout = LayoutStyle {
        position: PositionStyle::Absolute,
        inset: InsetStyle {
            left: Some(placed.origin.x).into(),
            top: Some(placed.origin.y).into(),
            ..Default::default()
        },
        size: SizeStyle {
            width: Length::Px(placed.size.width),
            height: Length::Px(placed.size.height),
            ..Default::default()
        },
        overflow: Overflow::Clip,
        ..Default::default()
    };
    cx.container(build_container(layout), move |cx| {
        let items = f(cx);
        collect_children(cx, items)
    })
}

/// Render a menu panel at `placed` with `role=menu` semantics.
pub fn menu_panel_at<I, T>(
    cx: &mut ElementContext<'_>,
    placed: Rect,
    build_container: impl FnOnce(LayoutStyle) -> ContainerProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    let layout = LayoutStyle {
        position: PositionStyle::Absolute,
        inset: InsetStyle {
            left: Some(placed.origin.x).into(),
            top: Some(placed.origin.y).into(),
            ..Default::default()
        },
        size: SizeStyle {
            width: Length::Px(placed.size.width),
            height: Length::Px(placed.size.height),
            ..Default::default()
        },
        // Do not clip at the semantics wrapper: clipping here is rectangular (no corner radii) and
        // will truncate rounded shadows on the inner container. The container applies the rounded
        // clip for its children via `Overflow::Clip`.
        overflow: Overflow::Visible,
        ..Default::default()
    };

    let local_placed = Rect::new(Point::new(Px(0.0), Px(0.0)), placed.size);
    menu_content_semantics_with_id::<_, _>(cx, layout, move |cx| {
        vec![menu_panel_container_at::<_, _>(
            cx,
            local_placed,
            build_container,
            f,
        )]
    })
    .1
}

/// Render a menu panel at `placed` with `role=menu` semantics and an optional `labelled_by`
/// relationship.
pub fn menu_panel_at_with_labelled_by_element<I, T>(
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
    menu_panel_at_with_labelled_by_element_for_key(
        cx,
        MENU_CONTENT_IDENTITY_KEY,
        placed,
        labelled_by_element,
        build_container,
        f,
    )
}

pub(super) fn menu_panel_at_with_labelled_by_element_for_key<K, I, T>(
    cx: &mut ElementContext<'_>,
    key: K,
    placed: Rect,
    labelled_by_element: Option<GlobalElementId>,
    build_container: impl FnOnce(LayoutStyle) -> ContainerProps,
    f: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> AnyElement
where
    K: Hash,
    I: IntoIterator<Item = T>,
    T: IntoUiElement,
{
    let layout = LayoutStyle {
        position: PositionStyle::Absolute,
        inset: InsetStyle {
            left: Some(placed.origin.x).into(),
            top: Some(placed.origin.y).into(),
            ..Default::default()
        },
        size: SizeStyle {
            width: Length::Px(placed.size.width),
            height: Length::Px(placed.size.height),
            ..Default::default()
        },
        // See `menu_panel_at`: keep the wrapper unclipped so the container can paint rounded
        // shadows outside its rect without being cut to a square.
        overflow: Overflow::Visible,
        ..Default::default()
    };

    let local_placed = Rect::new(Point::new(Px(0.0), Px(0.0)), placed.size);
    menu_content_semantics_with_id_props_for_key::<_, _, _>(
        cx,
        key,
        SemanticsProps {
            layout,
            labelled_by_element: labelled_by_element.map(|id| id.0),
            ..Default::default()
        },
        move |cx| {
            vec![menu_panel_container_at::<_, _>(
                cx,
                local_placed,
                build_container,
                f,
            )]
        },
    )
    .1
}

#[cfg(test)]
mod tests {
    use super::*;

    use fret_core::{AppWindowId, Size};
    use fret_runtime::Application;

    fn bounds() -> Rect {
        Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(10.0), Px(10.0)))
    }

    #[test]
    fn menu_content_semantics_id_matches_direct_portal_content_id() {
        let window = AppWindowId::default();
        let mut app = Application::new();

        fret_ui::elements::with_element_cx(&mut app, window, bounds(), "test", |cx| {
            let overlay_root_name = "menu-overlay";
            let expected = menu_content_semantics_id(cx, overlay_root_name);
            let inherited = portal_inherited::PortalInherited::capture(cx);
            let actual = portal_inherited::with_root_name_inheriting(
                cx,
                overlay_root_name,
                inherited,
                |cx| {
                    menu_content_semantics_with_id_props::<_, _>(
                        cx,
                        SemanticsProps::default(),
                        |_cx| Vec::<AnyElement>::new(),
                    )
                    .0
                },
            );

            assert_eq!(expected, actual);
        });
    }
}
