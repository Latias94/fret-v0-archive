use fret_core::{Event, SemanticsAction, SemanticsActionRejectReason, SemanticsActionValue};

use super::ControlledTextInput;
use crate::Invalidation;
use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionCx, AccessibilityActionQueryCx,
};

impl ControlledTextInput {
    pub(crate) fn accessibility_action_capabilities(
        &self,
        cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        let mut capabilities = self.input.accessibility_action_capabilities(cx);
        if self.handler.is_none() {
            capabilities.set_value = None;
        }
        capabilities.replace_selected_text = false;
        capabilities
    }

    pub(crate) fn validate_accessibility_action(
        &self,
        action: &SemanticsAction,
    ) -> Result<(), SemanticsActionRejectReason> {
        self.input.validate_accessibility_action(action)?;
        match action {
            SemanticsAction::Focus | SemanticsAction::SetTextSelection(_) => Ok(()),
            SemanticsAction::SetValue(SemanticsActionValue::Text(_)) => {
                if self.handler.is_some() {
                    Ok(())
                } else {
                    Err(SemanticsActionRejectReason::StaleHandler)
                }
            }
            SemanticsAction::SetValue(_) => Err(SemanticsActionRejectReason::InvalidPayload),
            _ => Err(SemanticsActionRejectReason::UnsupportedAction),
        }
    }

    pub(crate) fn accessibility_action(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &SemanticsAction,
    ) {
        if self.validate_accessibility_action(action).is_err() {
            return;
        }
        let proposal = match action {
            SemanticsAction::SetValue(SemanticsActionValue::Text(value)) => self
                .input
                .editing
                .propose_set_value(value, self.input.insert_filter),
            SemanticsAction::SetTextSelection(selection) => {
                // Semantics selections use directed UTF-8 byte offsets. The pure selection
                // proposal clamps graphemes and does not consult the word boundary mode.
                self.input.editing.propose_event(
                    &Event::SetTextSelection {
                        anchor: selection.anchor(),
                        focus: selection.focus(),
                    },
                    cx.app.tick_id(),
                    fret_runtime::TextBoundaryMode::default(),
                    self.input.insert_filter,
                )
            }
            _ => return,
        };
        let Some(proposal) = proposal else {
            return;
        };
        if let Err(error) = self.accept(cx.app, cx.phase.reborrow(), cx.window, &proposal) {
            cx.phase.reject_dispatch(error);
            cx.mark_handled();
            return;
        }
        let (layout, paint, _) = self.install(proposal);
        if layout {
            cx.invalidate_self(Invalidation::Layout);
        }
        if layout || paint {
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
        }
        cx.mark_handled();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{AppWindowId, NodeId, Rect, SemanticsTextSelection};
    use fret_runtime::{Application, TickId};
    use std::sync::Arc;

    #[test]
    fn receiverless_queries_preserve_read_only_selection_and_edit_history() {
        let mut input = ControlledTextInput::new(Arc::from("A🦀中Z"));
        input.input.set_read_only(true);
        input.input.editing.selection_anchor = "A🦀".len();
        input.input.editing.caret = 1;
        let tick = TickId(7);
        input
            .input
            .editing
            .ime_deduper
            .record_text_input(tick, "中");
        let revision = input.revision();
        let mut app = Application::new();
        let window = AppWindowId::default();
        let mut cx = AccessibilityActionQueryCx {
            app: &mut app,
            node: NodeId::default(),
            phase: crate::window_phase::WindowUiPhase::legacy(Some(window)),
            window,
            element: None,
            bounds: Rect::default(),
            activation_handler: None,
        };

        for read_only in [true, false] {
            input.input.set_read_only(read_only);
            let capabilities = input.accessibility_action_capabilities(&mut cx);
            assert!(capabilities.focus);
            assert!(capabilities.set_text_selection);
            assert_eq!(capabilities.set_value, None);
            assert!(!capabilities.replace_selected_text);
        }
        input.input.set_enabled(false);
        assert_eq!(
            input.accessibility_action_capabilities(&mut cx),
            AccessibilityActionCapabilities::default()
        );
        assert_eq!(input.base_text(), "A🦀中Z");
        assert_eq!(input.revision(), revision);
        assert_eq!(input.input.editing.selection_anchor, "A🦀".len());
        assert_eq!(input.input.editing.caret, 1);
        let duplicate = input
            .input
            .editing
            .propose_event(
                &Event::Ime(fret_core::ImeEvent::Commit("中".to_string())),
                tick,
                fret_runtime::TextBoundaryMode::default(),
                input.input.insert_filter,
            )
            .expect("matching IME commit proposal");
        assert!(!duplicate.base_changed);
    }

    #[test]
    fn validation_preserves_legacy_rejection_precedence_without_a_receiver() {
        let mut input = ControlledTextInput::new(Arc::from("12"));
        let value = SemanticsAction::SetValue(SemanticsActionValue::Text("34".to_string()));
        let selection = SemanticsAction::SetTextSelection(SemanticsTextSelection::new(2, 0));
        let replacement = SemanticsAction::ReplaceSelectedText("3".to_string());

        assert_eq!(
            input.validate_accessibility_action(&value),
            Err(SemanticsActionRejectReason::StaleHandler)
        );
        assert_eq!(input.validate_accessibility_action(&selection), Ok(()));
        assert_eq!(
            input.validate_accessibility_action(&replacement),
            Err(SemanticsActionRejectReason::UnsupportedAction)
        );
        input.input.editing.preedit = "候補".to_string();
        input.input.editing.preedit_cursor = Some((0, 0));
        assert_eq!(
            input.validate_accessibility_action(&value),
            Err(SemanticsActionRejectReason::ActiveComposition)
        );
        assert_eq!(
            input.validate_accessibility_action(&selection),
            Err(SemanticsActionRejectReason::ActiveComposition)
        );
        input.input.set_read_only(true);
        assert_eq!(
            input.validate_accessibility_action(&value),
            Err(SemanticsActionRejectReason::ReadOnly)
        );
        input.input.set_enabled(false);
        assert_eq!(
            input.validate_accessibility_action(&selection),
            Err(SemanticsActionRejectReason::Disabled)
        );
        assert_eq!(input.base_text(), "12");
        assert_eq!(input.input.editing.preedit, "候補");
        assert_eq!(input.input.editing.preedit_cursor, Some((0, 0)));
    }

    #[test]
    fn read_only_selection_keeps_direction_in_the_utf16_snapshot() {
        let mut input = ControlledTextInput::new(Arc::from("A🦀中Z"));
        input.input.set_read_only(true);
        let revision = input.revision();
        let mut app = Application::new();
        let mut cx = AccessibilityActionCx::new(
            &mut app,
            NodeId::default(),
            AppWindowId::default(),
            None,
            Rect::default(),
        );

        input.accessibility_action(
            &mut cx,
            &SemanticsAction::SetTextSelection(SemanticsTextSelection::new("A🦀".len() as u32, 1)),
        );

        assert_eq!(input.base_text(), "A🦀中Z");
        assert_eq!(input.revision(), revision);
        assert_eq!(input.input.editing.selection_anchor, "A🦀".len());
        assert_eq!(input.input.editing.caret, 1);
        assert_eq!(
            input
                .input
                .platform_text_input_snapshot()
                .expect("text input snapshot")
                .selection_utf16,
            Some((3, 1))
        );
        assert_eq!(
            input.input.platform_text_input_selected_range_utf16(),
            Some(fret_runtime::Utf16Range::new(1, 3))
        );
        let effects = cx.finish();
        assert!(effects.handled);
        assert!(effects.redraw_requested);
        assert_eq!(
            effects.invalidations,
            [(NodeId::default(), Invalidation::Paint)]
        );
    }
}
