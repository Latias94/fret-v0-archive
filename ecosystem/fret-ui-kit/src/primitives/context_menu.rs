//! Radix `ContextMenu` facades.
//!
//! Upstream: <https://github.com/radix-ui/primitives/tree/main/packages/react/context-menu>
//!
//! In Radix, `ContextMenu` is built on top of `Menu` with a different trigger/open policy.
//! In Fret we share the same underlying behavior via `crate::primitives::menu` and expose
//! Radix-named entry points here for reuse outside the shadcn layer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fret_core::{MouseButton, Point, PointerId, PointerType, Px, Rect};
use fret_runtime::{Application, Model, ModelId, TimerToken};
use fret_ui::action::{
    ActionCx, OnPointerCancel, OnPointerDown, OnPointerMove, OnPointerUp, PointerActionCx,
    PointerCancelCx, PointerDownCx, PointerMoveCx, PointerUpCx,
};

use crate::primitives::popper;

pub use crate::primitives::menu::*;

pub use crate::primitives::menu::root::dismissible_menu_request as context_menu_dismissible_request;
pub use crate::primitives::menu::root::dismissible_menu_request_with_dismiss_handler as context_menu_dismissible_request_with_dismiss_handler;
pub use crate::primitives::menu::root::menu_overlay_root_name as context_menu_root_name;
pub use crate::primitives::menu::root::with_root_name_sync_root_open_and_ensure_submenu as context_menu_sync_root_open_and_ensure_submenu;
pub use crate::primitives::menu::trigger::wire_open_on_shift_f10 as wire_context_menu_open_on_shift_f10;

/// Touch long-press delay aligned with Base UI `ContextMenu.Trigger`.
pub const CONTEXT_MENU_TOUCH_LONG_PRESS_DELAY: Duration = Duration::from_millis(500);

/// Touch move threshold (in logical px) before canceling a pending long-press open.
pub const CONTEXT_MENU_TOUCH_LONG_PRESS_MOVE_THRESHOLD_PX: f32 = 10.0;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ContextMenuTouchLongPressState {
    pub pointer_id: Option<PointerId>,
    pub origin: Option<Point>,
    pub timer: Option<TimerToken>,
}

pub type ContextMenuTouchLongPress = Arc<Mutex<ContextMenuTouchLongPressState>>;

pub fn context_menu_touch_long_press() -> ContextMenuTouchLongPress {
    Arc::new(Mutex::new(ContextMenuTouchLongPressState::default()))
}

#[derive(Default)]
struct ContextMenuTouchLongPressStore {
    by_open_model: HashMap<ModelId, ContextMenuTouchLongPress>,
}

/// Returns a shared touch long-press state keyed by the context menu's open model id.
///
/// The pending long-press interaction should survive render-root churn as long as the menu
/// instance itself is still represented by the same `open` model.
pub fn context_menu_touch_long_press_for_open_model(
    app: &mut Application,
    open: &Model<bool>,
) -> ContextMenuTouchLongPress {
    let open_model_id = open.id();
    app.with_global_mut_untracked(ContextMenuTouchLongPressStore::default, |st, _app| {
        st.by_open_model
            .entry(open_model_id)
            .or_insert_with(context_menu_touch_long_press)
            .clone()
    })
}

#[derive(Default)]
struct ContextMenuAnchorStore {
    by_open_model: Option<Model<HashMap<ModelId, Point>>>,
}

/// Returns a shared anchor store keyed by the context menu's open model id.
///
/// This is intended for context menus that need to anchor by cursor position even when the trigger
/// is not a `PointerRegion` (e.g. viewport tools opened via `Effect::ViewportInput`).
pub fn context_menu_anchor_store_model(app: &mut Application) -> Model<HashMap<ModelId, Point>> {
    app.with_global_mut_untracked(ContextMenuAnchorStore::default, |st, app| {
        if let Some(model) = st.by_open_model.clone() {
            return model;
        }
        let model = app.models_mut().insert(HashMap::<ModelId, Point>::new());
        st.by_open_model = Some(model.clone());
        model
    })
}

/// Updates the anchor point for the given open model.
pub fn set_context_menu_anchor_for_open_model(
    app: &mut Application,
    open: &Model<bool>,
    position: Point,
) {
    let open_model_id = open.id();
    let anchor_store_model = context_menu_anchor_store_model(app);
    let _ = app.models_mut().update(&anchor_store_model, |map| {
        map.insert(open_model_id, position);
    });
}

/// Returns whether a pointer-down event opens a context menu immediately.
///
/// The shared predicate keeps trigger-specific anchor handling aligned with the base open policy.
pub fn context_menu_opens_from_pointer_down(down: PointerDownCx) -> bool {
    down.button == MouseButton::Right
        || (cfg!(target_os = "macos") && down.button == MouseButton::Left && down.modifiers.ctrl)
}

/// A Radix-aligned pointer-down policy for opening a context menu.
///
/// Mirrors the common desktop behavior:
/// - Right click opens.
/// - (macOS) Ctrl + left click opens.
///
/// Usage (typical):
/// - wrap your trigger in a `PointerRegion`,
/// - install this policy with the open model's stable ID as the pointer-down handler.
///
/// Callers that also own a cursor anchor must publish it before invoking this policy so observers
/// of the open-model update cannot see stale placement state.
pub fn context_menu_pointer_down_policy(open: ModelId) -> OnPointerDown {
    Arc::new(move |host: &mut PointerActionCx<'_>, down: PointerDownCx| {
        if !context_menu_opens_from_pointer_down(down) {
            return false;
        }

        if host
            .model_context()
            .update_by_id(open, |v: &mut bool| *v = true)
            .is_err()
        {
            return false;
        }
        host.request_redraw();
        true
    })
}

fn touch_long_press_is_touch_left_down(down: PointerDownCx) -> bool {
    down.pointer_type == PointerType::Touch && down.button == MouseButton::Left
}

fn touch_long_press_exceeds_move_threshold(origin: Point, position: Point) -> bool {
    let dx = origin.x.0 - position.x.0;
    let dy = origin.y.0 - position.y.0;
    (dx * dx + dy * dy)
        > CONTEXT_MENU_TOUCH_LONG_PRESS_MOVE_THRESHOLD_PX
            * CONTEXT_MENU_TOUCH_LONG_PRESS_MOVE_THRESHOLD_PX
}

fn clear_touch_long_press_inner(
    host: &mut ActionCx<'_>,
    state: &mut ContextMenuTouchLongPressState,
) {
    if let Some(token) = state.timer.take() {
        host.cancel_timer(token);
    }
    state.pointer_id = None;
    state.origin = None;
}

pub fn context_menu_touch_long_press_clear(
    long_press: &ContextMenuTouchLongPress,
    host: &mut ActionCx<'_>,
) {
    let mut state = long_press.lock().unwrap_or_else(|e| e.into_inner());
    clear_touch_long_press_inner(host, &mut state);
}

pub fn context_menu_touch_long_press_on_pointer_down(
    long_press: &ContextMenuTouchLongPress,
    host: &mut PointerActionCx<'_>,
    down: PointerDownCx,
) -> bool {
    if !context_menu_touch_long_press_arm(long_press, host.as_action(), down) {
        return false;
    }

    host.capture_pointer();
    true
}

fn context_menu_touch_long_press_arm(
    long_press: &ContextMenuTouchLongPress,
    host: &mut ActionCx<'_>,
    down: PointerDownCx,
) -> bool {
    if !touch_long_press_is_touch_left_down(down) {
        return false;
    }

    {
        let mut state = long_press.lock().unwrap_or_else(|e| e.into_inner());
        clear_touch_long_press_inner(host, &mut state);
        let token = host.set_timer(CONTEXT_MENU_TOUCH_LONG_PRESS_DELAY, None);
        state.pointer_id = Some(down.pointer_id);
        state.origin = Some(down.position_window.unwrap_or(down.position));
        state.timer = Some(token);
    }

    true
}

pub fn context_menu_touch_long_press_on_pointer_move(
    long_press: &ContextMenuTouchLongPress,
    host: &mut PointerActionCx<'_>,
    mv: PointerMoveCx,
) -> bool {
    context_menu_touch_long_press_on_pointer_move_inner(long_press, host.as_action(), mv)
}

fn context_menu_touch_long_press_on_pointer_move_inner(
    long_press: &ContextMenuTouchLongPress,
    host: &mut ActionCx<'_>,
    mv: PointerMoveCx,
) -> bool {
    if mv.pointer_type != PointerType::Touch {
        return false;
    }

    let mut state = long_press.lock().unwrap_or_else(|e| e.into_inner());
    if state.pointer_id != Some(mv.pointer_id) {
        return false;
    }
    let position = mv.position_window.unwrap_or(mv.position);
    if let Some(origin) = state.origin
        && touch_long_press_exceeds_move_threshold(origin, position)
    {
        clear_touch_long_press_inner(host, &mut state);
    }
    false
}

pub fn context_menu_touch_long_press_on_pointer_up(
    long_press: &ContextMenuTouchLongPress,
    host: &mut PointerActionCx<'_>,
    up: PointerUpCx,
) -> bool {
    context_menu_touch_long_press_on_pointer_up_inner(long_press, host.as_action(), up)
}

fn context_menu_touch_long_press_on_pointer_up_inner(
    long_press: &ContextMenuTouchLongPress,
    host: &mut ActionCx<'_>,
    up: PointerUpCx,
) -> bool {
    let mut state = long_press.lock().unwrap_or_else(|e| e.into_inner());
    if state.pointer_id != Some(up.pointer_id) {
        return false;
    }
    clear_touch_long_press_inner(host, &mut state);
    false
}

pub fn context_menu_touch_long_press_on_pointer_cancel(
    long_press: &ContextMenuTouchLongPress,
    host: &mut PointerActionCx<'_>,
    cancel: PointerCancelCx,
) -> bool {
    context_menu_touch_long_press_on_pointer_cancel_inner(long_press, host.as_action(), cancel)
}

fn context_menu_touch_long_press_on_pointer_cancel_inner(
    long_press: &ContextMenuTouchLongPress,
    host: &mut ActionCx<'_>,
    cancel: PointerCancelCx,
) -> bool {
    let mut state = long_press.lock().unwrap_or_else(|e| e.into_inner());
    if state.pointer_id != Some(cancel.pointer_id) {
        return false;
    }
    clear_touch_long_press_inner(host, &mut state);
    false
}

pub fn context_menu_touch_long_press_take_anchor_on_timer(
    long_press: &ContextMenuTouchLongPress,
    token: TimerToken,
) -> Option<Point> {
    let mut state = long_press.lock().unwrap_or_else(|e| e.into_inner());
    if state.timer != Some(token) {
        return None;
    }

    state.timer = None;
    state.pointer_id = None;
    state.origin.take()
}

pub fn context_menu_touch_long_press_pointer_handlers(
    long_press: ContextMenuTouchLongPress,
) -> (OnPointerMove, OnPointerUp, OnPointerCancel) {
    let on_move: OnPointerMove = Arc::new({
        let long_press = long_press.clone();
        move |host, mv| context_menu_touch_long_press_on_pointer_move(&long_press, host, mv)
    });
    let on_up: OnPointerUp = Arc::new({
        let long_press = long_press.clone();
        move |host, up| context_menu_touch_long_press_on_pointer_up(&long_press, host, up)
    });
    let on_cancel: OnPointerCancel = Arc::new(move |host, cancel| {
        context_menu_touch_long_press_on_pointer_cancel(&long_press, host, cancel)
    });
    (on_move, on_up, on_cancel)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContextMenuPopperVars {
    pub available_width: Px,
    pub available_height: Px,
    pub trigger_width: Px,
    pub trigger_height: Px,
}

pub fn context_menu_popper_desired_width(outer: Rect, anchor: Rect, min_width: Px) -> Px {
    popper::popper_desired_width(outer, anchor, min_width)
}

/// Compute Radix-like "context menu popper vars" (`--radix-context-menu-*`) for recipes.
///
/// Upstream Radix re-namespaces these from `@radix-ui/react-popper`:
/// - `--radix-context-menu-content-available-width`
/// - `--radix-context-menu-content-available-height`
/// - `--radix-context-menu-trigger-width`
/// - `--radix-context-menu-trigger-height`
///
/// In Fret, we compute the same concepts as a structured return value so recipes can constrain
/// their content without relying on CSS variables.
pub fn context_menu_popper_vars(
    outer: Rect,
    anchor: Rect,
    min_width: Px,
    placement: popper::PopperContentPlacement,
) -> ContextMenuPopperVars {
    let metrics =
        popper::popper_available_metrics_for_placement(outer, anchor, min_width, placement);
    ContextMenuPopperVars {
        available_width: metrics.available_width,
        available_height: metrics.available_height,
        trigger_width: metrics.anchor_width,
        trigger_height: metrics.anchor_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use fret_core::{
        AppWindowId, Modifiers, MouseButtons, Point, PointerCancelReason, PointerId, PointerType,
        Size,
    };
    use fret_runtime::{Application, Effect};
    use fret_ui::{GlobalElementId, UiTree};

    #[test]
    fn context_menu_popper_vars_available_height_tracks_flipped_side_space() {
        let outer = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(100.0), Px(100.0)),
        );
        let anchor = Rect::new(Point::new(Px(10.0), Px(70.0)), Size::new(Px(1.0), Px(1.0)));

        let placement = popper::PopperContentPlacement::new(
            popper::LayoutDirection::Ltr,
            popper::Side::Bottom,
            popper::Align::Start,
            Px(0.0),
        );
        let vars = context_menu_popper_vars(outer, anchor, Px(0.0), placement);
        assert!(vars.available_height.0 > 60.0 && vars.available_height.0 < 90.0);
    }

    #[test]
    fn touch_long_press_arms_timer_and_returns_anchor_on_fire() {
        let window = AppWindowId::default();
        let target = GlobalElementId(1);
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);
        let long_press = context_menu_touch_long_press();

        let pointer_id = PointerId(7);
        let origin = Point::new(Px(120.0), Px(88.0));
        let tick_id = app.tick_id();
        let handled = ui.invoke_action(&mut app, window, target, |host| {
            context_menu_touch_long_press_arm(
                &long_press,
                host,
                PointerDownCx {
                    pointer_id,
                    position: origin,
                    position_local: origin,
                    position_window: Some(origin),
                    tick_id,
                    pixels_per_point: 1.0,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    pointer_type: PointerType::Touch,
                    hit_is_text_input: false,
                    hit_is_pressable: false,
                    hit_pressable_target: None,
                    hit_pressable_target_in_descendant_subtree: false,
                },
            )
        });
        assert!(handled);

        let effects = app.flush_effects();
        let token = effects.iter().find_map(|effect| match effect {
            Effect::SetTimer { token, after, .. }
                if *after == CONTEXT_MENU_TOUCH_LONG_PRESS_DELAY =>
            {
                Some(*token)
            }
            _ => None,
        });
        let Some(token) = token else {
            panic!("expected long-press timer effect; effects={effects:?}");
        };

        let anchor = context_menu_touch_long_press_take_anchor_on_timer(&long_press, token);
        assert_eq!(anchor, Some(origin));
    }

    #[test]
    fn touch_long_press_clears_when_pointer_moves_far() {
        let window = AppWindowId::default();
        let target = GlobalElementId(1);
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);
        let long_press = context_menu_touch_long_press();

        let pointer_id = PointerId(9);
        let origin = Point::new(Px(10.0), Px(10.0));
        let tick_id = app.tick_id();
        let _ = ui.invoke_action(&mut app, window, target, |host| {
            context_menu_touch_long_press_arm(
                &long_press,
                host,
                PointerDownCx {
                    pointer_id,
                    position: origin,
                    position_local: origin,
                    position_window: Some(origin),
                    tick_id,
                    pixels_per_point: 1.0,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    pointer_type: PointerType::Touch,
                    hit_is_text_input: false,
                    hit_is_pressable: false,
                    hit_pressable_target: None,
                    hit_pressable_target_in_descendant_subtree: false,
                },
            )
        });

        let effects = app.flush_effects();
        let token = effects.iter().find_map(|effect| match effect {
            Effect::SetTimer { token, after, .. }
                if *after == CONTEXT_MENU_TOUCH_LONG_PRESS_DELAY =>
            {
                Some(*token)
            }
            _ => None,
        });
        let Some(token) = token else {
            panic!("expected long-press timer effect; effects={effects:?}");
        };

        let _ = ui.invoke_action(&mut app, window, target, |host| {
            context_menu_touch_long_press_on_pointer_move_inner(
                &long_press,
                host,
                PointerMoveCx {
                    pointer_id,
                    position: Point::new(Px(40.0), Px(40.0)),
                    position_local: Point::new(Px(40.0), Px(40.0)),
                    position_window: Some(Point::new(Px(40.0), Px(40.0))),
                    tick_id,
                    pixels_per_point: 1.0,
                    velocity_window: None,
                    buttons: MouseButtons::default(),
                    modifiers: Modifiers::default(),
                    pointer_type: PointerType::Touch,
                },
            )
        });

        let anchor = context_menu_touch_long_press_take_anchor_on_timer(&long_press, token);
        assert!(anchor.is_none(), "moved too far; long-press should cancel");

        let cancel_effects = app.flush_effects();
        assert!(
            cancel_effects
                .iter()
                .any(|effect| matches!(effect, Effect::CancelTimer { token: t } if *t == token)),
            "expected timer cancellation effect after touch move; effects={cancel_effects:?}"
        );
    }

    #[test]
    fn touch_long_press_clears_on_pointer_cancel() {
        let window = AppWindowId::default();
        let target = GlobalElementId(1);
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);
        let long_press = context_menu_touch_long_press();

        let pointer_id = PointerId(5);
        let tick_id = app.tick_id();
        let _ = ui.invoke_action(&mut app, window, target, |host| {
            context_menu_touch_long_press_arm(
                &long_press,
                host,
                PointerDownCx {
                    pointer_id,
                    position: Point::new(Px(50.0), Px(60.0)),
                    position_local: Point::new(Px(50.0), Px(60.0)),
                    position_window: Some(Point::new(Px(50.0), Px(60.0))),
                    tick_id,
                    pixels_per_point: 1.0,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    pointer_type: PointerType::Touch,
                    hit_is_text_input: false,
                    hit_is_pressable: false,
                    hit_pressable_target: None,
                    hit_pressable_target_in_descendant_subtree: false,
                },
            )
        });

        let _ = app.flush_effects();

        let _ = ui.invoke_action(&mut app, window, target, |host| {
            context_menu_touch_long_press_on_pointer_cancel_inner(
                &long_press,
                host,
                PointerCancelCx {
                    pointer_id,
                    position: None,
                    position_local: None,
                    position_window: None,
                    tick_id,
                    pixels_per_point: 1.0,
                    buttons: MouseButtons::default(),
                    modifiers: Modifiers::default(),
                    pointer_type: PointerType::Touch,
                    reason: PointerCancelReason::LeftWindow,
                },
            )
        });

        let state = long_press.lock().unwrap_or_else(|e| e.into_inner());
        assert!(state.pointer_id.is_none());
        assert!(state.origin.is_none());
        assert!(state.timer.is_none());
    }
}
