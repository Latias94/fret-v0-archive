/// Best-effort: builds a `WindowCommandGatingSnapshot` from the currently published services.
use std::sync::Arc;

use fret_core::AppWindowId;

use crate::Application;
use crate::CommandMeta;
use crate::WindowCommandActionAvailabilityService;
use crate::WindowCommandAvailabilityService;
use crate::WindowCommandEnabledService;
use crate::WindowInputContextService;
use crate::WindowKeyContextStackService;
use crate::{CommandId, CommandScope, InputContext};

use super::{WindowCommandGatingService, WindowCommandGatingSnapshot};

pub fn snapshot_for_window(app: &Application, window: AppWindowId) -> WindowCommandGatingSnapshot {
    snapshot_for_window_with_input_ctx_fallback(app, window, InputContext::default())
}

/// Best-effort: returns a `WindowCommandGatingSnapshot` from a previously published override if
/// present (`WindowCommandGatingService`), otherwise falls back to `snapshot_for_window`.
pub fn best_effort_snapshot_for_window(
    app: &Application,
    window: AppWindowId,
) -> WindowCommandGatingSnapshot {
    best_effort_snapshot_for_window_with_input_ctx_fallback(app, window, InputContext::default())
}

/// Best-effort: returns a `WindowCommandGatingSnapshot` from a previously published override if
/// present (`WindowCommandGatingService`), otherwise falls back to
/// `snapshot_for_window_with_input_ctx_fallback`.
pub fn best_effort_snapshot_for_window_with_input_ctx_fallback(
    app: &Application,
    window: AppWindowId,
    fallback_input_ctx: InputContext,
) -> WindowCommandGatingSnapshot {
    app.global::<WindowCommandGatingService>()
        .and_then(|svc| svc.snapshot(window))
        .cloned()
        .unwrap_or_else(|| {
            snapshot_for_window_with_input_ctx_fallback(app, window, fallback_input_ctx)
        })
}

pub fn snapshot_for_window_with_input_ctx_fallback(
    app: &Application,
    window: AppWindowId,
    fallback_input_ctx: InputContext,
) -> WindowCommandGatingSnapshot {
    snapshot_from_services(
        window,
        fallback_input_ctx,
        app.global::<WindowInputContextService>(),
        app.global::<WindowCommandAvailabilityService>(),
        app.global::<WindowCommandEnabledService>(),
        app.global::<WindowCommandActionAvailabilityService>(),
        app.global::<WindowKeyContextStackService>(),
    )
}

/// Returns whether `command` is enabled according to the best-effort window gating snapshot.
///
/// This is intended for cross-surface checks (OS menus, in-window menus, command palettes,
/// shortcuts, effect filtering) that need consistent results without depending on UI internals.
pub fn command_is_enabled_for_window_with_input_ctx_fallback(
    app: &Application,
    window: AppWindowId,
    command: &CommandId,
    fallback_input_ctx: InputContext,
) -> bool {
    let gating =
        best_effort_snapshot_for_window_with_input_ctx_fallback(app, window, fallback_input_ctx);
    command_is_enabled(&gating, command, app.commands().get(command.clone()))
}

impl Application {
    /// Returns whether a command is enabled for a window using Application-owned UI services.
    pub fn command_is_enabled_for_window_with_input_ctx_fallback(
        &self,
        window: AppWindowId,
        command: &CommandId,
        fallback_input_ctx: InputContext,
    ) -> bool {
        crate::window_command_gating::command_is_enabled_for_window_with_input_ctx_fallback(
            self,
            window,
            command,
            fallback_input_ctx,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn snapshot_from_services(
    window: AppWindowId,
    fallback_input_ctx: InputContext,
    input_contexts: Option<&WindowInputContextService>,
    command_availability: Option<&WindowCommandAvailabilityService>,
    enabled: Option<&WindowCommandEnabledService>,
    action_availability: Option<&WindowCommandActionAvailabilityService>,
    key_contexts: Option<&WindowKeyContextStackService>,
) -> WindowCommandGatingSnapshot {
    let mut input_ctx = input_contexts
        .and_then(|service| service.snapshot(window))
        .cloned()
        .unwrap_or(fallback_input_ctx);
    if let Some(availability) = command_availability.and_then(|service| service.snapshot(window)) {
        input_ctx.edit_can_undo = availability.edit_can_undo;
        input_ctx.edit_can_redo = availability.edit_can_redo;
        input_ctx.router_can_back = availability.router_can_back;
        input_ctx.router_can_forward = availability.router_can_forward;
    }

    let enabled_overrides = enabled
        .and_then(|service| service.snapshot(window))
        .cloned()
        .unwrap_or_default();
    let action_availability = action_availability.and_then(|service| service.snapshot_arc(window));
    let key_contexts = key_contexts
        .and_then(|service| service.snapshot(window))
        .map(<[Arc<str>]>::to_vec)
        .unwrap_or_default();

    WindowCommandGatingSnapshot::new(input_ctx, enabled_overrides)
        .with_action_availability(action_availability)
        .with_key_contexts(key_contexts)
}

fn command_is_enabled(
    gating: &WindowCommandGatingSnapshot,
    command: &CommandId,
    meta: Option<&CommandMeta>,
) -> bool {
    meta.map_or_else(
        || gating.is_enabled_for_meta(command, CommandScope::App, None),
        |meta| gating.is_enabled_for_command(command, meta),
    )
}
