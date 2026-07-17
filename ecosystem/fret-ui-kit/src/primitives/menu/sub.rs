//! Menu Sub (submenu) policy helpers (Radix-aligned outcomes).
//!
//! In Radix, `DropdownMenu`, `ContextMenu`, and `Menubar` are wrappers around the lower-level
//! `Menu` primitive (`@radix-ui/react-menu`):
//! <https://github.com/radix-ui/primitives/tree/main/packages/react/menu>
//!
//! A key behavior baked into Radix Menu is submenu ergonomics:
//! - pointer grace intent while moving towards submenu content
//! - delayed close timers
//! - keyboard focus transfer into the submenu (and restore to the trigger on close)
//!
//! This module provides those outcomes as reusable policy helpers for Fret wrappers.

use std::sync::Arc;
use std::time::Duration;

use fret_core::{Point, Px, Rect, Size};
use fret_runtime::{Effect, Model, TimerToken};
use fret_ui::action::{ActionCx, FocusActionCx, PointerMoveCx};
use fret_ui::overlay_placement::{
    Align, AnchoredPanelOptions, Offset, ShiftOptions, Side, StickyMode, anchored_panel_layout,
};
use fret_ui::{ElementContext, GlobalElementId};

use crate::overlay;
use crate::primitives::direction::LayoutDirection;
use crate::primitives::menu::pointer_grace_intent;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuSubmenuGeometry {
    pub reference: Rect,
    pub floating: Rect,
}

/// Radix Menu clears `pointerGraceIntentRef` after 300ms.
pub const DEFAULT_POINTER_GRACE_TIMEOUT: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MenuSubmenuConfig {
    pub safe_hover_buffer: Px,
    /// Delay before opening a submenu on pointer hover.
    ///
    /// Radix Menu uses a small delay (~100ms) to avoid accidental opens while sweeping across items.
    pub open_delay: Duration,
    pub close_delay: Duration,
    pub focus_delay: Duration,
    /// How long a submenu "pointer grace" corridor stays armed after the pointer exits the trigger.
    pub pointer_grace_timeout: Duration,
}

impl MenuSubmenuConfig {
    pub fn new(
        safe_hover_buffer: Px,
        open_delay: Duration,
        close_delay: Duration,
        focus_delay: Duration,
    ) -> Self {
        Self {
            safe_hover_buffer,
            open_delay,
            close_delay,
            focus_delay,
            pointer_grace_timeout: DEFAULT_POINTER_GRACE_TIMEOUT,
        }
    }

    pub fn pointer_grace_timeout(mut self, timeout: Duration) -> Self {
        self.pointer_grace_timeout = timeout;
        self
    }
}

impl Default for MenuSubmenuConfig {
    fn default() -> Self {
        Self {
            safe_hover_buffer: Px(6.0),
            open_delay: Duration::from_millis(100),
            close_delay: Duration::from_millis(120),
            focus_delay: Duration::from_millis(0),
            pointer_grace_timeout: DEFAULT_POINTER_GRACE_TIMEOUT,
        }
    }
}

/// Return the default submenu floating bounds (Radix Menu-like: side=Right, align=Start, offset=2px).
pub fn default_submenu_bounds(
    outer: Rect,
    trigger_anchor: Rect,
    desired: Size,
    dir: LayoutDirection,
) -> Rect {
    // Radix `MenuSubContent` hard-codes `align="start"` and relies on Popper's collision logic to
    // flip the alignment when the submenu would overflow the viewport on the cross axis.
    //
    // We approximate that behavior here by flipping to `Align::End` when the desired height does
    // not fit below the trigger (side=Right in LTR, side=Left in RTL).
    let desired_h = desired.height.0.max(0.0);
    let outer_bottom = outer.origin.y.0 + outer.size.height.0.max(0.0);
    let trigger_top = trigger_anchor.origin.y.0;
    let align = if trigger_top + desired_h > outer_bottom {
        Align::End
    } else {
        Align::Start
    };

    let direction = match dir {
        LayoutDirection::Ltr => fret_ui::overlay_placement::LayoutDirection::Ltr,
        LayoutDirection::Rtl => fret_ui::overlay_placement::LayoutDirection::Rtl,
    };
    let side = match dir {
        LayoutDirection::Ltr => Side::Right,
        LayoutDirection::Rtl => Side::Left,
    };

    // Submenus should not be shifted along the main (side) axis: Radix keeps the submenu aligned to
    // its trigger for pointer-grace ergonomics, flipping to the opposite side when it overflows.
    // However, it still shifts/clamps along the cross axis to remain vertically usable.
    let options = AnchoredPanelOptions {
        direction,
        offset: Offset::default(),
        shift: ShiftOptions {
            main_axis: false,
            cross_axis: true,
        },
        arrow: None,
        collision: Default::default(),
        sticky: StickyMode::Partial,
    };

    anchored_panel_layout(
        outer,
        trigger_anchor,
        desired,
        Px(2.0),
        side,
        align,
        options,
    )
    .rect
}

/// Estimate a scrollable menu panel viewport height for `row_count` rows.
///
/// This is primarily used by submenu wrappers to approximate the `desired` size passed into the
/// placement solver: Radix Menu uses the content's measured height but clamps it by the available
/// space (and any theme cap) so flip decisions remain stable while the internal list scrolls.
pub fn estimated_panel_height_for_row_count(
    row_height: Px,
    row_count: usize,
    max_height: Px,
) -> Px {
    let rows = row_count.max(1) as f32;
    let min_h = row_height.0.max(0.0);
    let max_h = max_height.0.max(min_h);
    Px((row_height.0 * rows).clamp(min_h, max_h))
}

/// Return an estimated desired size for a scrollable menu/submenu list.
pub fn estimated_desired_size_for_row_count(
    desired_width: Px,
    row_height: Px,
    row_count: usize,
    max_height: Px,
) -> Size {
    Size::new(
        Px(desired_width.0.max(0.0)),
        estimated_panel_height_for_row_count(row_height, row_count, max_height),
    )
}

pub fn clear_focus_target_in_models(cx: &mut ElementContext<'_>, models: &MenuSubmenuModels) {
    clear_focus_target(cx, &models.focus_target);
}

/// Synchronize submenu geometry from the currently-registered trigger element anchor.
///
/// When a submenu is already open, its trigger can continue to move due to layout/scroll. Updating
/// geometry ahead of rendering keeps pointer-grace intent and safe-corridor heuristics stable.
pub fn sync_open_geometry_from_trigger_if_present(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    outer: Rect,
    desired: Size,
) {
    let trigger = cx
        .app
        .models_mut()
        .read(&models.trigger, |v| *v)
        .ok()
        .flatten();
    if let Some(trigger) = trigger {
        set_geometry_from_element_anchor_if_present(cx, trigger, models, outer, desired);
    }
}

pub fn with_open_submenu<R>(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    outer: Rect,
    desired: Size,
    f: impl FnOnce(&mut ElementContext<'_>, Arc<str>, MenuSubmenuGeometry) -> R,
) -> Option<R> {
    let open_value = cx
        .app
        .models_mut()
        .read(&models.open_value, |v| v.clone())
        .ok()
        .flatten()?;

    clear_focus_target_in_models(cx, models);

    let geometry = resolve_open_geometry(cx, models, outer, desired)?;
    Some(f(cx, open_value, geometry))
}

/// Like [`with_open_submenu`], but eagerly syncs submenu geometry from the current trigger anchor
/// before resolving the geometry model.
pub fn with_open_submenu_synced<R>(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    outer: Rect,
    desired: Size,
    f: impl FnOnce(&mut ElementContext<'_>, Arc<str>, MenuSubmenuGeometry) -> R,
) -> Option<R> {
    let open_value = cx
        .app
        .models_mut()
        .read(&models.open_value, |v| v.clone())
        .ok()
        .flatten()?;

    clear_focus_target_in_models(cx, models);
    sync_open_geometry_from_trigger_if_present(cx, models, outer, desired);

    let geometry = resolve_open_geometry(cx, models, outer, desired)?;
    Some(f(cx, open_value, geometry))
}

pub fn resolve_open_geometry(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    outer: Rect,
    desired: Size,
) -> Option<MenuSubmenuGeometry> {
    let geometry = cx
        .app
        .models_mut()
        .read(&models.geometry, |v| *v)
        .ok()
        .flatten();
    if let Some(geometry) = geometry {
        return Some(geometry);
    }

    let trigger = cx
        .app
        .models_mut()
        .read(&models.trigger, |v| *v)
        .ok()
        .flatten()?;
    let trigger_anchor = overlay::anchor_bounds_for_element(cx, trigger)?;
    let dir = crate::primitives::direction::use_direction_in_scope(cx, None);
    let placed = default_submenu_bounds(outer, trigger_anchor, desired, dir);
    let geometry = MenuSubmenuGeometry {
        reference: trigger_anchor,
        floating: placed,
    };
    set_geometry_if_changed(cx, geometry, &models.geometry);
    Some(geometry)
}

/// Update submenu geometry from a specific trigger element's current anchor bounds.
///
/// This is typically called from within a `MenuSubTrigger` pressable closure when the submenu is
/// already open, so pointer-grace intent has up-to-date geometry even before the submenu panel is
/// rendered/measured.
pub fn set_geometry_from_element_anchor_if_present(
    cx: &mut ElementContext<'_>,
    element: GlobalElementId,
    models: &MenuSubmenuModels,
    outer: Rect,
    desired: Size,
) {
    let Some(anchor) = overlay::anchor_bounds_for_element(cx, element) else {
        return;
    };

    let dir = crate::primitives::direction::use_direction_in_scope(cx, None);
    let floating = default_submenu_bounds(outer, anchor, desired, dir);
    let geometry = MenuSubmenuGeometry {
        reference: anchor,
        floating,
    };
    set_geometry_if_changed(cx, geometry, &models.geometry);
}

#[derive(Debug, Clone)]
pub struct MenuSubmenuModels {
    pub open_value: Model<Option<Arc<str>>>,
    pub trigger: Model<Option<GlobalElementId>>,
    pub last_pointer: Model<Option<Point>>,
    pub geometry: Model<Option<MenuSubmenuGeometry>>,
    pub close_timer: Model<Option<TimerToken>>,
    pub pointer_dir: Model<Option<pointer_grace_intent::GraceSide>>,
    pub pointer_grace_intent: Model<Option<pointer_grace_intent::GraceIntent>>,
    pub pointer_grace_timer: Model<Option<TimerToken>>,
    pub focus_target: Model<Option<GlobalElementId>>,
    pub focus_timer: Model<Option<TimerToken>>,
    pub focus_retry_attempts: Model<u32>,
    pub pending_open_value: Model<Option<Arc<str>>>,
    pub pending_open_trigger: Model<Option<GlobalElementId>>,
    pub open_timer: Model<Option<TimerToken>>,
}

#[derive(Default)]
struct MenuSubmenuState {
    open_value: Option<Model<Option<Arc<str>>>>,
    trigger: Option<Model<Option<GlobalElementId>>>,
    last_pointer: Option<Model<Option<Point>>>,
    geometry: Option<Model<Option<MenuSubmenuGeometry>>>,
    close_timer: Option<Model<Option<TimerToken>>>,
    pointer_dir: Option<Model<Option<pointer_grace_intent::GraceSide>>>,
    pointer_grace_intent: Option<Model<Option<pointer_grace_intent::GraceIntent>>>,
    pointer_grace_timer: Option<Model<Option<TimerToken>>>,
    focus_target: Option<Model<Option<GlobalElementId>>>,
    focus_timer: Option<Model<Option<TimerToken>>>,
    focus_retry_attempts: Option<Model<u32>>,
    pending_open_value: Option<Model<Option<Arc<str>>>>,
    pending_open_trigger: Option<Model<Option<GlobalElementId>>>,
    open_timer: Option<Model<Option<TimerToken>>>,
    was_open: bool,
}

fn cancel_timer(host: &mut ActionCx<'_>, timer: &Model<Option<TimerToken>>) {
    let token = host.read_model(timer, |v| *v).flatten();
    if let Some(token) = token {
        host.cancel_timer(token);
    }
    host.update_model(timer, |v| *v = None);
}

fn cancel_timer_in_element_context(cx: &mut ElementContext<'_>, timer: &Model<Option<TimerToken>>) {
    let token = cx.app.models_mut().read(timer, |v| *v).ok().flatten();
    if let Some(token) = token {
        cx.app.push_effect(Effect::CancelTimer { token });
    }
    let _ = cx.app.models_mut().update(timer, |v| *v = None);
}

fn cancel_timer_if_matches(
    host: &mut ActionCx<'_>,
    timer: &Model<Option<TimerToken>>,
    token: TimerToken,
) {
    let armed = host.read_model(timer, |v| *v).flatten();
    if armed != Some(token) {
        return;
    }
    host.update_model(timer, |v| *v = None);
}

pub fn cancel_close_timer(host: &mut ActionCx<'_>, close_timer: &Model<Option<TimerToken>>) {
    cancel_timer(host, close_timer);
}

pub fn cancel_focus_timer(host: &mut ActionCx<'_>, focus_timer: &Model<Option<TimerToken>>) {
    cancel_timer(host, focus_timer);
}

pub fn sync_root_open_for(
    cx: &mut ElementContext<'_>,
    timer_handler_element: GlobalElementId,
    is_open: bool,
) {
    let was_open = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.was_open
    });
    if is_open && !was_open {
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.open_value.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.trigger.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.last_pointer.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.geometry.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.close_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.open_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_dir.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_intent.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_value.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_trigger.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_target.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.was_open = true
        });
    } else if !is_open && was_open {
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.close_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.open_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_dir.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_intent.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_timer.clone()
        }) {
            let token = cx.app.models_mut().read(&model, |v| *v).ok().flatten();
            if let Some(token) = token {
                cx.app.push_effect(Effect::CancelTimer { token });
            }
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_value.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        if let Some(model) = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_trigger.clone()
        }) {
            let _ = cx.app.models_mut().update(&model, |v| *v = None);
        }
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.was_open = false
        });
    }
}

pub fn sync_root_open(cx: &mut ElementContext<'_>, is_open: bool) {
    sync_root_open_for(cx, cx.root_id(), is_open);
}

pub fn ensure_models_for(
    cx: &mut ElementContext<'_>,
    timer_handler_element: GlobalElementId,
) -> MenuSubmenuModels {
    let open_value = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.open_value.clone()
    });
    let open_value = if let Some(open_value) = open_value {
        open_value
    } else {
        let open_value = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.open_value = Some(open_value.clone());
        });
        open_value
    };

    let trigger = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.trigger.clone()
    });
    let trigger = if let Some(trigger) = trigger {
        trigger
    } else {
        let trigger = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.trigger = Some(trigger.clone());
        });
        trigger
    };

    let last_pointer = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.last_pointer.clone()
    });
    let last_pointer = if let Some(last_pointer) = last_pointer {
        last_pointer
    } else {
        let last_pointer = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.last_pointer = Some(last_pointer.clone());
        });
        last_pointer
    };

    let geometry = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.geometry.clone()
    });
    let geometry = if let Some(geometry) = geometry {
        geometry
    } else {
        let geometry = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.geometry = Some(geometry.clone());
        });
        geometry
    };

    let close_timer = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.close_timer.clone()
    });
    let close_timer = if let Some(close_timer) = close_timer {
        close_timer
    } else {
        let close_timer = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.close_timer = Some(close_timer.clone());
        });
        close_timer
    };

    let pointer_dir = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.pointer_dir.clone()
    });
    let pointer_dir = if let Some(pointer_dir) = pointer_dir {
        pointer_dir
    } else {
        let pointer_dir = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_dir = Some(pointer_dir.clone());
        });
        pointer_dir
    };

    let pointer_grace_intent =
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_intent.clone()
        });
    let pointer_grace_intent = if let Some(pointer_grace_intent) = pointer_grace_intent {
        pointer_grace_intent
    } else {
        let pointer_grace_intent = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_intent = Some(pointer_grace_intent.clone());
        });
        pointer_grace_intent
    };

    let pointer_grace_timer =
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_timer.clone()
        });
    let pointer_grace_timer = if let Some(pointer_grace_timer) = pointer_grace_timer {
        pointer_grace_timer
    } else {
        let pointer_grace_timer = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pointer_grace_timer = Some(pointer_grace_timer.clone());
        });
        pointer_grace_timer
    };

    let focus_target = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.focus_target.clone()
    });
    let focus_target = if let Some(focus_target) = focus_target {
        focus_target
    } else {
        let focus_target = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_target = Some(focus_target.clone());
        });
        focus_target
    };

    let focus_timer = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.focus_timer.clone()
    });
    let focus_timer = if let Some(focus_timer) = focus_timer {
        focus_timer
    } else {
        let focus_timer = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_timer = Some(focus_timer.clone());
        });
        focus_timer
    };

    let focus_retry_attempts =
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_retry_attempts.clone()
        });
    let focus_retry_attempts = if let Some(focus_retry_attempts) = focus_retry_attempts {
        focus_retry_attempts
    } else {
        let focus_retry_attempts = cx.app.models_mut().insert(0);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.focus_retry_attempts = Some(focus_retry_attempts.clone());
        });
        focus_retry_attempts
    };

    let pending_open_value = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.pending_open_value.clone()
    });
    let pending_open_value = if let Some(pending_open_value) = pending_open_value {
        pending_open_value
    } else {
        let pending_open_value = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_value = Some(pending_open_value.clone());
        });
        pending_open_value
    };

    let pending_open_trigger =
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_trigger.clone()
        });
    let pending_open_trigger = if let Some(pending_open_trigger) = pending_open_trigger {
        pending_open_trigger
    } else {
        let pending_open_trigger = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.pending_open_trigger = Some(pending_open_trigger.clone());
        });
        pending_open_trigger
    };

    let open_timer = cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
        st.open_timer.clone()
    });
    let open_timer = if let Some(open_timer) = open_timer {
        open_timer
    } else {
        let open_timer = cx.app.models_mut().insert(None);
        cx.state_for(timer_handler_element, MenuSubmenuState::default, |st| {
            st.open_timer = Some(open_timer.clone());
        });
        open_timer
    };

    MenuSubmenuModels {
        open_value,
        trigger,
        last_pointer,
        geometry,
        close_timer,
        pointer_dir,
        pointer_grace_intent,
        pointer_grace_timer,
        focus_target,
        focus_timer,
        focus_retry_attempts,
        pending_open_value,
        pending_open_trigger,
        open_timer,
    }
}

pub fn ensure_models(cx: &mut ElementContext<'_>) -> MenuSubmenuModels {
    ensure_models_for(cx, cx.root_id())
}

pub fn on_timer_handler(
    models: MenuSubmenuModels,
    cfg: MenuSubmenuConfig,
) -> fret_ui::action::OnTimer {
    #[allow(clippy::arc_with_non_send_sync)]
    Arc::new(move |host, token| {
        let close_armed = host.read_model(&models.close_timer, |v| *v).flatten();
        let focus_armed = host.read_model(&models.focus_timer, |v| *v).flatten();
        let open_armed = host.read_model(&models.open_timer, |v| *v).flatten();
        let pointer_grace_armed = host
            .read_model(&models.pointer_grace_timer, |v| *v)
            .flatten();

        if close_armed == Some(token) {
            let action_cx = host.as_action();
            cancel_timer(action_cx, &models.open_timer);
            cancel_timer(action_cx, &models.focus_timer);
            cancel_timer(action_cx, &models.pointer_grace_timer);
            action_cx.update_model(&models.open_value, |v| *v = None);
            action_cx.update_model(&models.trigger, |v| *v = None);
            action_cx.update_model(&models.last_pointer, |v| *v = None);
            action_cx.update_model(&models.pointer_dir, |v| *v = None);
            action_cx.update_model(&models.pointer_grace_intent, |v| *v = None);
            action_cx.update_model(&models.geometry, |v| *v = None);
            action_cx.update_model(&models.pending_open_value, |v| *v = None);
            action_cx.update_model(&models.pending_open_trigger, |v| *v = None);
            cancel_timer_if_matches(action_cx, &models.close_timer, token);
            action_cx.request_redraw();
            return true;
        }

        if pointer_grace_armed == Some(token) {
            let action_cx = host.as_action();
            cancel_timer_if_matches(action_cx, &models.pointer_grace_timer, token);
            action_cx.update_model(&models.pointer_grace_intent, |v| *v = None);
            action_cx.request_redraw();
            return true;
        }

        if open_armed == Some(token) {
            let pending_value = host
                .read_model(&models.pending_open_value, |v| v.clone())
                .flatten();
            let pending_trigger = host
                .read_model(&models.pending_open_trigger, |v| *v)
                .flatten();

            cancel_timer_if_matches(host.as_action(), &models.open_timer, token);

            let Some(pending_value) = pending_value else {
                return false;
            };

            let open_value = host.read_model(&models.open_value, |v| v.clone()).flatten();
            let pointer = host.read_model(&models.last_pointer, |v| *v).flatten();
            let pointer_dir = host.read_model(&models.pointer_dir, |v| *v).flatten();
            let grace_intent = host
                .read_model(&models.pointer_grace_intent, |v| *v)
                .flatten();

            let switching_away = open_value
                .as_ref()
                .is_some_and(|cur| cur.as_ref() != pending_value.as_ref());

            let moving_towards = grace_intent
                .as_ref()
                .is_some_and(|intent| pointer_dir == Some(intent.side));
            let in_grace_area = match (pointer, grace_intent) {
                (Some(pointer), Some(intent)) => {
                    pointer_grace_intent::is_pointer_in_grace_area(pointer, intent)
                }
                _ => false,
            };
            if switching_away && moving_towards && in_grace_area {
                let token = host.set_timer(cfg.open_delay, None);
                host.update_model(&models.open_timer, |v| *v = Some(token));
                host.request_redraw();
                return true;
            }

            host.update_model(&models.pending_open_value, |v| *v = None);
            host.update_model(&models.pending_open_trigger, |v| *v = None);
            cancel_timer(host.as_action(), &models.pointer_grace_timer);
            host.update_model(&models.pointer_grace_intent, |v| *v = None);

            host.update_model(&models.open_value, |v| *v = Some(pending_value));
            host.update_model(&models.trigger, |v| *v = pending_trigger);
            host.update_model(&models.geometry, |v| *v = None);
            host.request_redraw();
            return true;
        }

        if focus_armed == Some(token) {
            const MAX_FOCUS_RETRY_ATTEMPTS: u32 = 4;

            let target = host.read_model(&models.focus_target, |v| *v).flatten();
            if let Some(target) = target {
                host.request_focus(target);
                cancel_timer_if_matches(host.as_action(), &models.focus_timer, token);
                host.update_model(&models.focus_retry_attempts, |v| *v = 0);
                host.request_redraw();
                return true;
            }

            let attempts = host
                .read_model(&models.focus_retry_attempts, |v| *v)
                .unwrap_or(0);
            if attempts >= MAX_FOCUS_RETRY_ATTEMPTS {
                cancel_timer_if_matches(host.as_action(), &models.focus_timer, token);
                host.update_model(&models.focus_retry_attempts, |v| *v = 0);
                host.request_redraw();
                return true;
            }

            let retry_after = if attempts == 0 {
                Duration::from_millis(0)
            } else {
                Duration::from_millis(16)
            };
            let retry_token = host.set_timer(retry_after, None);
            host.update_model(&models.focus_timer, |v| {
                if *v == Some(token) {
                    *v = Some(retry_token);
                }
            });
            host.update_model(&models.focus_retry_attempts, |v| {
                *v = attempts.saturating_add(1);
            });
            host.request_redraw();
            return true;
        }

        false
    })
}

pub fn install_timer_handler(
    cx: &mut ElementContext<'_>,
    element: GlobalElementId,
    models: MenuSubmenuModels,
    cfg: MenuSubmenuConfig,
) {
    // Submenu timers are often wired onto trigger/root elements that may also host other helper
    // timer hooks. Compose instead of overwrite so submenu routing stays compatible with layered
    // policy hooks on the same element.
    cx.timer_add_on_timer_for(element, on_timer_handler(models, cfg));
}

pub fn handle_dismissible_pointer_move(
    host: &mut ActionCx<'_>,
    mv: PointerMoveCx,
    models: &MenuSubmenuModels,
    cfg: MenuSubmenuConfig,
) -> bool {
    let prev_pointer = host.read_model(&models.last_pointer, |v| *v).flatten();
    let prev_dir = host.read_model(&models.pointer_dir, |v| *v).flatten();

    let geometry = host.read_model(&models.geometry, |v| *v).flatten();
    let grace = geometry.map(|g| pointer_grace_intent::PointerGraceIntentGeometry {
        reference: g.reference,
        floating: g.floating,
    });

    // If a submenu is open but we have no geometry yet, we still want to begin closing it when the
    // pointer wanders away. Without geometry we can't compute a safe-hover corridor, so fall back
    // to arming the close-delay timer once.
    let submenu_open = host
        .read_model(&models.open_value, |v| v.is_some())
        .unwrap_or(false);
    if !submenu_open {
        let next_dir = match prev_pointer {
            None => prev_dir,
            Some(prev) => match pointer_grace_intent::pointer_dir(prev, mv.position) {
                Some(dir) => Some(dir),
                None => prev_dir,
            },
        };
        host.update_model(&models.pointer_dir, |v| *v = next_dir);
        host.update_model(&models.last_pointer, |v| *v = Some(mv.position));
        return false;
    }

    if grace.is_none() {
        let next_dir = match prev_pointer {
            None => prev_dir,
            Some(prev) => match pointer_grace_intent::pointer_dir(prev, mv.position) {
                Some(dir) => Some(dir),
                None => prev_dir,
            },
        };
        host.update_model(&models.pointer_dir, |v| *v = next_dir);
        host.update_model(&models.last_pointer, |v| *v = Some(mv.position));

        let pending = host.read_model(&models.close_timer, |v| *v).flatten();
        if pending.is_some() {
            return false;
        }

        let token = host.set_timer(cfg.close_delay, None);
        host.update_model(&models.close_timer, |v| *v = Some(token));
        host.request_redraw();
        return true;
    }

    let changed = pointer_grace_intent::drive_close_timer_on_pointer_move(
        host,
        mv,
        grace,
        pointer_grace_intent::PointerGraceIntentConfig::new(cfg.safe_hover_buffer, cfg.close_delay),
        &models.last_pointer,
        &models.close_timer,
    );

    let next_dir = match prev_pointer {
        None => prev_dir,
        Some(prev) => match pointer_grace_intent::pointer_dir(prev, mv.position) {
            Some(dir) => Some(dir),
            None => prev_dir,
        },
    };
    host.update_model(&models.pointer_dir, |v| *v = next_dir);

    let mut did_update_grace_intent = false;
    if let Some(grace) = grace {
        // Hit-testing and layout rounding can produce 1px overlaps between adjacent menu items,
        // especially when borders are present. Radix's DOM-driven hover logic effectively treats
        // the "exit" boundary as half-open; bias our exit detection by trimming the bottom/right
        // edge by 1px so moving onto the next item reliably arms the pointer-grace corridor.
        let exit_reference = Rect {
            origin: grace.reference.origin,
            size: Size::new(
                Px((grace.reference.size.width.0 - 1.0).max(0.0)),
                Px((grace.reference.size.height.0 - 1.0).max(0.0)),
            ),
        };
        if grace.floating.contains(mv.position) {
            cancel_timer(host, &models.pointer_grace_timer);
            host.update_model(&models.pointer_grace_intent, |v| *v = None);
            did_update_grace_intent = true;
        } else if prev_pointer.is_some_and(|prev| exit_reference.contains(prev))
            && !exit_reference.contains(mv.position)
        {
            let submenu_open = host
                .read_model(&models.open_value, |v| v.is_some())
                .unwrap_or(false);
            if submenu_open
                && let Some(intent) =
                    pointer_grace_intent::grace_intent_from_exit_point(mv.position, grace, Px(5.0))
            {
                host.update_model(&models.pointer_grace_intent, |v| *v = Some(intent));
                cancel_timer(host, &models.pointer_grace_timer);
                let token = host.set_timer(cfg.pointer_grace_timeout, None);
                host.update_model(&models.pointer_grace_timer, |v| *v = Some(token));
                did_update_grace_intent = true;
            }
        }
    }

    if did_update_grace_intent {
        host.request_redraw();
    }

    changed || did_update_grace_intent
}

pub fn set_geometry_if_changed(
    cx: &mut ElementContext<'_>,
    geometry: MenuSubmenuGeometry,
    geometry_model: &Model<Option<MenuSubmenuGeometry>>,
) {
    let _ = cx.app.models_mut().update(geometry_model, |v| {
        if v.as_ref() == Some(&geometry) {
            return;
        }
        *v = Some(geometry);
    });
}

pub fn set_trigger_if_none(
    cx: &mut ElementContext<'_>,
    trigger_id: GlobalElementId,
    trigger_model: &Model<Option<GlobalElementId>>,
) {
    let _ = cx.app.models_mut().update(trigger_model, |v| {
        if v.is_none() {
            *v = Some(trigger_id);
        }
    });
}

pub fn clear_focus_target(
    cx: &mut ElementContext<'_>,
    focus_target: &Model<Option<GlobalElementId>>,
) {
    let _ = cx.app.models_mut().update(focus_target, |v| *v = None);
}

pub fn set_focus_target_if_none(
    cx: &mut ElementContext<'_>,
    focus_target: &Model<Option<GlobalElementId>>,
    target: GlobalElementId,
) -> bool {
    let mut did_set = false;
    let _ = cx.app.models_mut().update(focus_target, |v| {
        if v.is_none() {
            *v = Some(target);
            did_set = true;
        }
    });
    did_set
}

pub fn sync_while_trigger_hovered(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    _cfg: MenuSubmenuConfig,
    has_submenu: bool,
    value: Arc<str>,
    item_id: GlobalElementId,
) {
    cancel_timer_in_element_context(cx, &models.close_timer);

    if has_submenu {
        let open_value = cx
            .app
            .models_mut()
            .read(&models.open_value, |v| v.clone())
            .ok()
            .flatten();
        let already_open = open_value
            .as_ref()
            .is_some_and(|cur| cur.as_ref() == value.as_ref());

        if already_open {
            set_trigger_if_none(cx, item_id, &models.trigger);
        }
    } else {
        let _ = cx
            .app
            .models_mut()
            .update(&models.open_value, |v| *v = None);
        let _ = cx.app.models_mut().update(&models.trigger, |v| *v = None);
        let _ = cx.app.models_mut().update(&models.geometry, |v| *v = None);
        let _ = cx
            .app
            .models_mut()
            .update(&models.pending_open_value, |v| *v = None);
        let _ = cx
            .app
            .models_mut()
            .update(&models.pending_open_trigger, |v| *v = None);
        cancel_timer_in_element_context(cx, &models.open_timer);
        cancel_timer_in_element_context(cx, &models.focus_timer);
    }
}

pub fn close_if_focus_moved_without_pointer(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    focused_value: &Arc<str>,
    focused_item_id: GlobalElementId,
) {
    let no_pointer = cx
        .app
        .models_mut()
        .read(&models.last_pointer, |v| v.is_none())
        .ok()
        .unwrap_or(true);
    if !no_pointer {
        return;
    }

    let open_value = cx
        .app
        .models_mut()
        .read(&models.open_value, |v| v.clone())
        .ok()
        .flatten();
    let open_trigger = cx
        .app
        .models_mut()
        .read(&models.trigger, |v| *v)
        .ok()
        .flatten();
    let is_open_here = open_value
        .as_ref()
        .is_some_and(|cur| cur.as_ref() == focused_value.as_ref())
        && open_trigger == Some(focused_item_id);

    if is_open_here {
        return;
    }

    let _ = cx
        .app
        .models_mut()
        .update(&models.open_value, |v| *v = None);
    let _ = cx.app.models_mut().update(&models.trigger, |v| *v = None);
    let _ = cx.app.models_mut().update(&models.geometry, |v| *v = None);
    let _ = cx
        .app
        .models_mut()
        .update(&models.pending_open_value, |v| *v = None);
    let _ = cx
        .app
        .models_mut()
        .update(&models.pending_open_trigger, |v| *v = None);
    cancel_timer_in_element_context(cx, &models.open_timer);
    cancel_timer_in_element_context(cx, &models.close_timer);
    cancel_timer_in_element_context(cx, &models.focus_timer);
}

/// Handle submenu trigger hover changes, applying a small open delay to avoid accidental opens.
pub fn handle_sub_trigger_hover_change(
    host: &mut ActionCx<'_>,
    models: &MenuSubmenuModels,
    cfg: MenuSubmenuConfig,
    trigger_id: GlobalElementId,
    is_hovered: bool,
    value: Arc<str>,
) {
    if !is_hovered {
        cancel_timer(host, &models.open_timer);
        host.update_model(&models.pending_open_value, |v| *v = None);
        host.update_model(&models.pending_open_trigger, |v| *v = None);
        return;
    }

    cancel_timer(host, &models.close_timer);
    cancel_timer(host, &models.focus_timer);

    let current_open = host.read_model(&models.open_value, |v| v.clone()).flatten();
    let already_open = current_open
        .as_ref()
        .is_some_and(|cur| cur.as_ref() == value.as_ref());
    if already_open {
        cancel_timer(host, &models.open_timer);
        host.update_model(&models.pending_open_value, |v| *v = None);
        host.update_model(&models.pending_open_trigger, |v| *v = None);
        return;
    }

    if let Some(current_open) = current_open {
        // Radix prevents switching submenus while the pointer is moving toward the already-open
        // submenu panel (pointer grace intent). We mirror that by ignoring hover-enter on other
        // submenu triggers while the pointer remains inside the grace polygon.
        //
        // This keeps us closer to Radix's `onItemEnter(event).preventDefault()` semantics and avoids
        // repeatedly arming "switch submenu" open-delay timers while the pointer is in transit.
        let pointer = host.read_model(&models.last_pointer, |v| *v).flatten();
        let pointer_dir = host.read_model(&models.pointer_dir, |v| *v).flatten();
        let grace_intent = host
            .read_model(&models.pointer_grace_intent, |v| *v)
            .flatten();

        let switching_away = current_open.as_ref() != value.as_ref();
        let moving_towards = grace_intent
            .as_ref()
            .is_some_and(|intent| pointer_dir == Some(intent.side));
        let in_grace_area = match (pointer, grace_intent) {
            (Some(pointer), Some(intent)) => {
                pointer_grace_intent::is_pointer_in_grace_area(pointer, intent)
            }
            _ => false,
        };

        if switching_away && moving_towards && in_grace_area {
            cancel_timer(host, &models.open_timer);
            host.update_model(&models.pending_open_value, |v| *v = None);
            host.update_model(&models.pending_open_trigger, |v| *v = None);
            host.request_redraw();
            return;
        }

        // While another submenu is open, avoid closing it immediately when hovering a different
        // submenu trigger. We only switch once the hover open-delay timer fires.
    }

    host.update_model(&models.pending_open_value, |v| *v = Some(value));
    host.update_model(&models.pending_open_trigger, |v| *v = Some(trigger_id));

    if cfg.open_delay == Duration::from_millis(0) {
        let pending_value = host
            .read_model(&models.pending_open_value, |v| v.clone())
            .flatten();
        let pending_trigger = host
            .read_model(&models.pending_open_trigger, |v| *v)
            .flatten();
        host.update_model(&models.pending_open_value, |v| *v = None);
        host.update_model(&models.pending_open_trigger, |v| *v = None);
        host.update_model(&models.open_timer, |v| *v = None);

        host.update_model(&models.open_value, |v| *v = pending_value);
        host.update_model(&models.trigger, |v| *v = pending_trigger);
        host.request_redraw();
        return;
    }

    cancel_timer(host, &models.open_timer);
    let token = host.set_timer(cfg.open_delay, None);
    host.update_model(&models.open_timer, |v| *v = Some(token));
    host.request_redraw();
}

pub fn open_on_activate(host: &mut ActionCx<'_>, models: &MenuSubmenuModels, value: Arc<str>) {
    cancel_timer(host, &models.close_timer);
    cancel_timer(host, &models.open_timer);
    cancel_timer(host, &models.pointer_grace_timer);
    host.update_model(&models.pointer_grace_intent, |v| *v = None);
    host.update_model(&models.pending_open_value, |v| *v = None);
    host.update_model(&models.pending_open_trigger, |v| *v = None);
    host.update_model(&models.focus_target, |v| *v = None);
    host.update_model(&models.focus_retry_attempts, |v| *v = 0);
    host.update_model(&models.open_value, |v| *v = Some(value));
    let target = host.target();
    host.update_model(&models.trigger, |v| *v = Some(target));
    host.request_redraw();
}

pub fn open_on_arrow_right(
    host: &mut ActionCx<'_>,
    models: &MenuSubmenuModels,
    trigger_id: GlobalElementId,
    value: Arc<str>,
    focus_delay: Duration,
) {
    cancel_timer(host, &models.focus_timer);
    cancel_timer(host, &models.close_timer);
    cancel_timer(host, &models.open_timer);
    cancel_timer(host, &models.pointer_grace_timer);
    host.update_model(&models.pointer_grace_intent, |v| *v = None);
    host.update_model(&models.pending_open_value, |v| *v = None);
    host.update_model(&models.pending_open_trigger, |v| *v = None);
    host.update_model(&models.focus_target, |v| *v = None);
    host.update_model(&models.focus_retry_attempts, |v| *v = 0);

    host.update_model(&models.open_value, |v| *v = Some(value));
    host.update_model(&models.trigger, |v| *v = Some(trigger_id));

    let token = host.set_timer(focus_delay, None);
    host.update_model(&models.focus_timer, |v| *v = Some(token));
    host.request_redraw();
}

pub fn close_on_arrow_left(host: &mut ActionCx<'_>, models: &MenuSubmenuModels) {
    host.update_model(&models.open_value, |v| *v = None);
    host.update_model(&models.trigger, |v| *v = None);
    host.update_model(&models.geometry, |v| *v = None);
    host.update_model(&models.pointer_grace_intent, |v| *v = None);
    host.update_model(&models.pending_open_value, |v| *v = None);
    host.update_model(&models.pending_open_trigger, |v| *v = None);
    cancel_timer(host, &models.open_timer);
    cancel_timer(host, &models.close_timer);
    cancel_timer(host, &models.pointer_grace_timer);
    cancel_timer(host, &models.focus_timer);
    host.request_redraw();
}

pub fn close_and_restore_trigger(host: &mut FocusActionCx<'_>, models: &MenuSubmenuModels) {
    let trigger = host.read_model(&models.trigger, |v| *v).flatten();
    close_on_arrow_left(host.as_action(), models);
    if let Some(trigger) = trigger {
        host.request_focus(trigger);
    }
}

pub fn submenu_item_close_key_handler(
    models: MenuSubmenuModels,
    dir: LayoutDirection,
) -> fret_ui::action::OnKeyDown {
    #[allow(clippy::arc_with_non_send_sync)]
    Arc::new(move |host, down| {
        if down.repeat {
            return false;
        }
        if down.key == fret_core::KeyCode::Escape {
            close_and_restore_trigger(host, &models);
            return true;
        }
        let is_close_key = matches!(
            (down.key, dir),
            (fret_core::KeyCode::ArrowLeft, LayoutDirection::Ltr)
                | (fret_core::KeyCode::ArrowRight, LayoutDirection::Rtl)
        );
        if !is_close_key {
            return false;
        }
        close_and_restore_trigger(host, &models);
        true
    })
}

pub fn focus_first_available_on_open(
    cx: &mut ElementContext<'_>,
    models: &MenuSubmenuModels,
    item_id: GlobalElementId,
    disabled: bool,
) {
    if disabled {
        return;
    }
    let _ = set_focus_target_if_none(cx, &models.focus_target, item_id);
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use fret_core::{
        AppWindowId, MaterialDescriptor, MaterialId, MaterialRegistrationError, PathCommand,
        PathConstraints, PathId, PathMetrics, PathService, PathStyle, Point, Px, Rect, Size, SvgId,
        SvgService, TextBlobId, TextConstraints, TextInput, TextMetrics, TextService,
    };
    use fret_runtime::Application;
    use fret_ui::action::{ActionCx, FocusActionCx};
    use fret_ui::element::PressableProps;
    use fret_ui::{GlobalElementId, UiTree};

    #[derive(Default)]
    struct FakeServices;

    impl TextService for FakeServices {
        fn prepare(
            &mut self,
            _input: &TextInput,
            _constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            (
                TextBlobId::default(),
                TextMetrics {
                    size: Size::new(Px(0.0), Px(0.0)),
                    baseline: Px(0.0),
                },
            )
        }

        fn release(&mut self, _blob: TextBlobId) {}
    }

    impl PathService for FakeServices {
        fn prepare(
            &mut self,
            _commands: &[PathCommand],
            _style: PathStyle,
            _constraints: PathConstraints,
        ) -> (PathId, PathMetrics) {
            (PathId::default(), PathMetrics::default())
        }

        fn release(&mut self, _path: PathId) {}
    }

    impl SvgService for FakeServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
            SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: SvgId) -> bool {
            true
        }
    }

    impl fret_core::MaterialService for FakeServices {
        fn register_material(
            &mut self,
            _desc: MaterialDescriptor,
        ) -> Result<MaterialId, MaterialRegistrationError> {
            Err(MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: MaterialId) -> bool {
            true
        }
    }

    fn invoke_action<R>(
        ui: &mut UiTree,
        app: &mut Application,
        window: AppWindowId,
        target: GlobalElementId,
        invoke: impl FnOnce(&mut ActionCx<'_>) -> R,
    ) -> R {
        ui.invoke_action(app, window, target, invoke)
    }

    fn invoke_focus_action<R>(
        ui: &mut UiTree,
        app: &mut Application,
        window: AppWindowId,
        target: GlobalElementId,
        invoke: impl FnOnce(&mut FocusActionCx<'_>) -> R,
    ) -> R {
        ui.invoke_focus_action(app, window, target, invoke)
    }

    fn mount_focus_target(
        ui: &mut UiTree,
        app: &mut Application,
        window: AppWindowId,
    ) -> (GlobalElementId, fret_core::NodeId) {
        let mut services = FakeServices;
        let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(100.0), Px(40.0)));
        let mut target = None;
        let root = fret_ui::declarative::render_root(
            ui,
            app,
            &mut services,
            window,
            bounds,
            "menu-sub-focus-target",
            |cx| {
                vec![cx.pressable_with_id(
                    PressableProps {
                        focusable: true,
                        ..Default::default()
                    },
                    |_cx, _state, id| {
                        target = Some(id);
                        Vec::new()
                    },
                )]
            },
        );
        ui.set_root(root);

        let target = target.expect("focus target element id");
        let node = ui
            .live_attached_node_for_element(app, target)
            .expect("focus target node");
        (target, node)
    }

    #[test]
    fn default_pointer_grace_timeout_matches_radix() {
        assert_eq!(
            MenuSubmenuConfig::default().pointer_grace_timeout,
            DEFAULT_POINTER_GRACE_TIMEOUT
        );
    }

    #[test]
    fn new_uses_default_pointer_grace_timeout() {
        let cfg = MenuSubmenuConfig::new(
            Px(1.0),
            Duration::from_millis(1),
            Duration::from_millis(2),
            Duration::from_millis(3),
        );
        assert_eq!(cfg.pointer_grace_timeout, DEFAULT_POINTER_GRACE_TIMEOUT);
    }

    #[test]
    fn default_submenu_bounds_respects_direction() {
        let outer = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(400.0), Px(300.0)),
        );
        let trigger = Rect::new(
            Point::new(Px(200.0), Px(120.0)),
            Size::new(Px(20.0), Px(28.0)),
        );
        let desired = Size::new(Px(140.0), Px(180.0));

        let ltr = default_submenu_bounds(outer, trigger, desired, LayoutDirection::Ltr);
        let rtl = default_submenu_bounds(outer, trigger, desired, LayoutDirection::Rtl);

        let trigger_left = trigger.origin.x.0;
        let trigger_right = trigger.origin.x.0 + trigger.size.width.0;

        assert!(
            ltr.origin.x.0 >= trigger_right,
            "LTR submenu should be placed to the right of the trigger (got {ltr:?})"
        );
        assert!(
            rtl.origin.x.0 + rtl.size.width.0 <= trigger_left,
            "RTL submenu should be placed to the left of the trigger (got {rtl:?})"
        );
    }

    fn new_models(app: &mut Application) -> MenuSubmenuModels {
        MenuSubmenuModels {
            open_value: app.models_mut().insert(None),
            trigger: app.models_mut().insert(None),
            last_pointer: app.models_mut().insert(None),
            geometry: app.models_mut().insert(None),
            close_timer: app.models_mut().insert(None),
            pointer_dir: app.models_mut().insert(None),
            pointer_grace_intent: app.models_mut().insert(None),
            pointer_grace_timer: app.models_mut().insert(None),
            focus_target: app.models_mut().insert(None),
            focus_timer: app.models_mut().insert(None),
            focus_retry_attempts: app.models_mut().insert(0),
            pending_open_value: app.models_mut().insert(None),
            pending_open_trigger: app.models_mut().insert(None),
            open_timer: app.models_mut().insert(None),
        }
    }

    fn right_side_grace_intent() -> pointer_grace_intent::GraceIntent {
        let reference = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(10.0), Px(10.0)));
        let floating = Rect::new(Point::new(Px(20.0), Px(0.0)), Size::new(Px(10.0), Px(10.0)));
        pointer_grace_intent::grace_intent_from_exit_point(
            Point::new(Px(12.0), Px(5.0)),
            pointer_grace_intent::PointerGraceIntentGeometry {
                reference,
                floating,
            },
            Px(5.0),
        )
        .expect("expected grace intent")
    }

    #[test]
    fn submenu_trigger_hover_does_not_switch_while_pointer_in_grace_polygon() {
        let window = AppWindowId::default();
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);

        let models = new_models(&mut app);
        let cfg = MenuSubmenuConfig::default();

        let _ = app
            .models_mut()
            .update(&models.open_value, |v| *v = Some(Arc::from("a")));
        let _ = app.models_mut().update(&models.last_pointer, |v| {
            *v = Some(Point::new(Px(12.0), Px(5.0)))
        });
        let _ = app.models_mut().update(&models.pointer_dir, |v| {
            *v = Some(pointer_grace_intent::GraceSide::Right)
        });
        let _ = app.models_mut().update(&models.pointer_grace_intent, |v| {
            *v = Some(right_side_grace_intent())
        });

        invoke_action(&mut ui, &mut app, window, GlobalElementId(1), |cx| {
            handle_sub_trigger_hover_change(
                cx,
                &models,
                cfg,
                GlobalElementId(2),
                true,
                Arc::from("b"),
            )
        });

        let open_value = app
            .models()
            .read(&models.open_value, |v| v.clone())
            .ok()
            .flatten();
        let pending_open = app
            .models()
            .read(&models.pending_open_value, |v| v.clone())
            .ok()
            .flatten();
        let open_timer = app.models().read(&models.open_timer, |v| *v).ok().flatten();

        assert_eq!(open_value.as_deref(), Some("a"));
        assert!(pending_open.is_none());
        assert!(open_timer.is_none());
    }

    #[test]
    fn submenu_open_timer_defers_switch_while_pointer_in_grace_polygon() {
        let window = AppWindowId::default();
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);

        let models = new_models(&mut app);
        let cfg = MenuSubmenuConfig::default();

        let _ = app
            .models_mut()
            .update(&models.open_value, |v| *v = Some(Arc::from("a")));
        let _ = app
            .models_mut()
            .update(&models.pending_open_value, |v| *v = Some(Arc::from("b")));
        let _ = app.models_mut().update(&models.last_pointer, |v| {
            *v = Some(Point::new(Px(12.0), Px(5.0)))
        });
        let _ = app.models_mut().update(&models.pointer_dir, |v| {
            *v = Some(pointer_grace_intent::GraceSide::Right)
        });
        let _ = app.models_mut().update(&models.pointer_grace_intent, |v| {
            *v = Some(right_side_grace_intent())
        });

        let token = app.next_timer_token();
        let _ = app
            .models_mut()
            .update(&models.open_timer, |v| *v = Some(token));

        let on_timer = on_timer_handler(models.clone(), cfg);
        assert!(invoke_focus_action(
            &mut ui,
            &mut app,
            window,
            GlobalElementId(1),
            |cx| on_timer(cx, token),
        ));

        let open_value = app
            .models()
            .read(&models.open_value, |v| v.clone())
            .ok()
            .flatten();
        let open_timer = app.models().read(&models.open_timer, |v| *v).ok().flatten();

        assert_eq!(open_value.as_deref(), Some("a"));
        assert!(open_timer.is_some_and(|t| t != token));
    }

    #[test]
    fn submenu_trigger_hover_switches_to_sibling_when_outside_grace_polygon() {
        let window = AppWindowId::default();
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);

        let models = new_models(&mut app);
        let cfg = MenuSubmenuConfig::default();
        let old_trigger = GlobalElementId(10);
        let new_trigger = GlobalElementId(11);

        let _ = app
            .models_mut()
            .update(&models.open_value, |v| *v = Some(Arc::from("a")));
        let _ = app
            .models_mut()
            .update(&models.trigger, |v| *v = Some(old_trigger));
        let _ = app.models_mut().update(&models.last_pointer, |v| {
            *v = Some(Point::new(Px(200.0), Px(40.0)))
        });
        let _ = app.models_mut().update(&models.pointer_dir, |v| {
            *v = Some(pointer_grace_intent::GraceSide::Left)
        });

        invoke_action(&mut ui, &mut app, window, old_trigger, |cx| {
            handle_sub_trigger_hover_change(cx, &models, cfg, new_trigger, true, Arc::from("b"))
        });

        let armed = app
            .models()
            .read(&models.open_timer, |v| *v)
            .ok()
            .flatten()
            .expect("expected sibling hover to arm an open timer");

        let on_timer = on_timer_handler(models.clone(), cfg);
        assert!(invoke_focus_action(
            &mut ui,
            &mut app,
            window,
            new_trigger,
            |cx| on_timer(cx, armed),
        ));

        let open_value = app
            .models()
            .read(&models.open_value, |v| v.clone())
            .ok()
            .flatten();
        let trigger = app.models().read(&models.trigger, |v| *v).ok().flatten();
        let pending_open = app
            .models()
            .read(&models.pending_open_value, |v| v.clone())
            .ok()
            .flatten();

        assert_eq!(open_value.as_deref(), Some("b"));
        assert_eq!(trigger, Some(new_trigger));
        assert!(pending_open.is_none());
    }

    #[test]
    fn focus_timer_retries_until_submenu_focus_target_is_ready() {
        let window = AppWindowId::default();
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);

        let models = new_models(&mut app);
        let cfg = MenuSubmenuConfig::default();

        let token = app.next_timer_token();
        let _ = app
            .models_mut()
            .update(&models.focus_timer, |v| *v = Some(token));

        let on_timer = on_timer_handler(models.clone(), cfg);
        assert!(invoke_focus_action(
            &mut ui,
            &mut app,
            window,
            GlobalElementId(1),
            |cx| on_timer(cx, token),
        ));

        let retry_token = app
            .models()
            .read(&models.focus_timer, |v| *v)
            .ok()
            .flatten()
            .expect("retry timer should be armed");
        assert_ne!(retry_token, token);
        assert_eq!(
            app.models().read(&models.focus_retry_attempts, |v| *v).ok(),
            Some(1)
        );
        assert_eq!(ui.focus(), None);

        let (target, target_node) = mount_focus_target(&mut ui, &mut app, window);
        let _ = app
            .models_mut()
            .update(&models.focus_target, |v| *v = Some(target));
        assert!(invoke_focus_action(
            &mut ui,
            &mut app,
            window,
            GlobalElementId(1),
            |cx| on_timer(cx, retry_token),
        ));

        assert_eq!(ui.focus(), Some(target_node));
        assert!(
            app.models()
                .read(&models.focus_timer, |v| *v)
                .ok()
                .flatten()
                .is_none(),
            "focus timer should clear after successful focus"
        );
        assert_eq!(
            app.models().read(&models.focus_retry_attempts, |v| *v).ok(),
            Some(0)
        );
    }

    #[test]
    fn pointer_grace_timer_clears_grace_intent() {
        let window = AppWindowId::default();
        let mut app = Application::new();
        let mut ui = UiTree::new();
        ui.set_window(window);

        let models = new_models(&mut app);
        let cfg = MenuSubmenuConfig::default();

        let token = app.next_timer_token();
        let _ = app
            .models_mut()
            .update(&models.pointer_grace_timer, |v| *v = Some(token));
        let _ = app.models_mut().update(&models.pointer_grace_intent, |v| {
            *v = Some(right_side_grace_intent())
        });

        let on_timer = on_timer_handler(models.clone(), cfg);
        assert!(invoke_focus_action(
            &mut ui,
            &mut app,
            window,
            GlobalElementId(1),
            |cx| on_timer(cx, token),
        ));

        let intent = app
            .models()
            .read(&models.pointer_grace_intent, |v| *v)
            .ok()
            .flatten();
        let armed = app
            .models()
            .read(&models.pointer_grace_timer, |v| *v)
            .ok()
            .flatten();

        assert!(intent.is_none());
        assert!(armed.is_none());
    }
}
