use super::ElementKernelState;
use crate::declarative::prelude::*;

pub(super) fn handle_text_input_region(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: crate::element::TextInputRegionProps,
    event: &Event,
) {
    if !props.enabled {
        return;
    }

    let source_test_id =
        super::super::action_source_test_id_for_node_in_phase(&cx.phase, cx.app, window, cx.node);

    match event {
        Event::Pointer(fret_core::PointerEvent::Down { button, .. }) => {
            // Default focus policy: clicking anywhere inside an enabled text input region should
            // focus it so subsequent `TextInput` / `Ime` events route correctly.
            //
            // Custom surfaces (e.g. code editors) may still attach richer pointer handlers to
            // descendants to compute caret/selection, but focus should not depend on those handlers
            // being hit-test reachable.
            if *button == fret_core::MouseButton::Left {
                cx.request_focus(cx.node);
            }
        }
        Event::TextInput(text) => {
            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::TextInputRegionActionHooks::default,
                |hooks| hooks.on_text_input.clone(),
            );
            let Some(hook) = hook else {
                return;
            };
            let handled = {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    source_test_id.clone(),
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                hook(&mut action_cx, text.as_str())
            };
            if handled {
                cx.stop_propagation();
            }
        }
        Event::Ime(ime) => {
            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::TextInputRegionActionHooks::default,
                |hooks| hooks.on_ime.clone(),
            );
            let Some(hook) = hook else {
                return;
            };
            let handled = {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    source_test_id.clone(),
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                hook(&mut action_cx, ime)
            };
            if handled {
                cx.stop_propagation();
            }
        }
        Event::ClipboardReadText { token, text } => {
            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::TextInputRegionActionHooks::default,
                |hooks| hooks.on_clipboard_read_text.clone(),
            );
            let Some(hook) = hook else {
                return;
            };
            let handled = {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    source_test_id.clone(),
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                hook(&mut action_cx, *token, text.as_str())
            };
            if handled {
                cx.stop_propagation();
            }
        }
        Event::ClipboardReadFailed { token, error } => {
            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::TextInputRegionActionHooks::default,
                |hooks| hooks.on_clipboard_read_failed.clone(),
            );
            let Some(hook) = hook else {
                return;
            };
            let handled = {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    source_test_id.clone(),
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                hook(&mut action_cx, *token, error)
            };
            if handled {
                cx.stop_propagation();
            }
        }
        Event::SetTextSelection { anchor, focus } => {
            let hook = cx.phase.with_element_state(
                &mut *cx.app,
                window,
                this.record.element(),
                crate::action::TextInputRegionActionHooks::default,
                |hooks| hooks.on_set_selection.clone(),
            );
            let Some(hook) = hook else {
                return;
            };
            let handled = {
                let mut action_cx = action::ActionCx::new_in_phase(
                    &mut *cx.app,
                    cx.phase.reborrow(),
                    window,
                    this.record.element(),
                    source_test_id,
                    Some(&mut cx.notify_requested),
                    Some(&mut cx.notify_requested_location),
                );
                hook(&mut action_cx, *anchor, *focus)
            };
            if handled {
                cx.stop_propagation();
            }
        }
        _ => {}
    }
}
