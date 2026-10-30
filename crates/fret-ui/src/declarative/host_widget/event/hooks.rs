use super::ElementKernelState;
use crate::declarative::prelude::*;

pub(super) fn handle_timer_event(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    event: &Event,
) -> bool {
    let Event::Timer { token } = event else {
        return false;
    };

    let hook = cx
        .phase
        .try_with_element_state::<crate::action::TimerActionHooks, _>(
            &mut *cx.app,
            window,
            this.record.element(),
            |hooks| hooks.on_timer.clone(),
        )
        .flatten();

    if let Some(h) = hook {
        let mut action_cx = action::FocusActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            this.record.element(),
            None,
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
            &mut cx.requested_focus_target,
            Some(&mut cx.requested_focus),
        );
        let handled = h(&mut action_cx, *token);
        if handled {
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            cx.stop_propagation();
            return true;
        }
    }

    false
}

pub(super) fn try_key_hook(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    key: fret_core::KeyCode,
    modifiers: fret_core::Modifiers,
    repeat: bool,
) -> bool {
    let hook = cx
        .phase
        .try_with_element_state::<crate::action::KeyActionHooks, _>(
            &mut *cx.app,
            window,
            this.record.element(),
            |hooks| match cx.input_ctx.dispatch_phase {
                fret_runtime::InputDispatchPhase::Capture => hooks.on_key_down_capture.clone(),
                fret_runtime::InputDispatchPhase::Preview
                | fret_runtime::InputDispatchPhase::Bubble => {
                    if cx.focus == Some(cx.node) {
                        hooks
                            .on_key_down_focused
                            .clone()
                            .or_else(|| hooks.on_key_down.clone())
                    } else {
                        hooks.on_key_down.clone()
                    }
                }
            },
        )
        .flatten();

    if let Some(h) = hook {
        let ime_composing = cx
            .app
            .global::<fret_runtime::WindowTextInputSnapshotService>()
            .and_then(|service| service.snapshot(window))
            .map(|snapshot| snapshot.is_composing)
            .unwrap_or(false);
        let mut action_cx = action::FocusActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            this.record.element(),
            None,
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
            &mut cx.requested_focus_target,
            Some(&mut cx.requested_focus),
        );
        let handled = h(
            &mut action_cx,
            KeyDownCx {
                key,
                modifiers,
                repeat,
                ime_composing,
            },
        );
        if handled {
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
            cx.stop_propagation();
            return true;
        }
    }

    false
}
