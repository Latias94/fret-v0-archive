use super::*;
use fret_runtime::{CommandId, Effect};

impl ControlledTextInput {
    pub(super) fn clipboard_event(&mut self, cx: &mut EventCx<'_>, event: &Event) -> bool {
        let text = match event {
            Event::ClipboardReadText { token, text }
                if self.input.pending_clipboard_token == Some(*token) =>
            {
                self.input.pending_clipboard_token = None;
                Some(text.as_str())
            }
            Event::PrimarySelectionText { token, text }
                if self.input.pending_primary_selection_token == Some(*token) =>
            {
                self.input.pending_primary_selection_token = None;
                Some(text.as_str())
            }
            Event::ClipboardReadFailed { token, .. }
                if self.input.pending_clipboard_token == Some(*token) =>
            {
                self.input.pending_clipboard_token = None;
                None
            }
            Event::PrimarySelectionTextUnavailable { token }
                if self.input.pending_primary_selection_token == Some(*token) =>
            {
                self.input.pending_primary_selection_token = None;
                None
            }
            _ => return false,
        };
        // A terminal delivery consumes its routing token exactly once, even if author code refuses
        // the proposed text. That receipt does not install editing data or emit edit effects.
        if !self.input.enabled || self.input.read_only || cx.focus != Some(cx.node) {
            return true;
        }
        let (Some(text), Some(window)) = (text, cx.window) else {
            return true;
        };
        let Some(proposal) = self
            .input
            .editing
            .propose_insert(text, self.input.insert_filter)
        else {
            return true;
        };
        if let Err(error) = self.accept(cx.app, cx.phase.reborrow(), window, &proposal) {
            cx.phase.reject_dispatch(error);
            cx.stop_propagation();
            return true;
        }
        let (layout, paint, _) = self.install(proposal);
        if layout || paint {
            self.input.reset_caret_blink(cx);
            cx.invalidate_self(if layout {
                Invalidation::Layout
            } else {
                Invalidation::Paint
            });
            cx.request_redraw();
        }
        true
    }

    pub(super) fn clipboard_command(
        &mut self,
        cx: &mut CommandCx<'_>,
        command: &CommandId,
    ) -> Option<bool> {
        match command.as_str() {
            // These operations only read the live buffer or request a later, separately admitted
            // completion. The concrete TextInput implementation does not commit base text here.
            "edit.copy" | "edit.paste" => Some(self.input.command(cx, command)),
            "edit.cut" => {
                if self.input.read_only
                    || !cx.input_ctx.caps.clipboard.text.write
                    || !self.input.has_selection()
                    || self.input.is_ime_composing()
                {
                    return Some(true);
                }
                let (start, end) = self.input.selection_range();
                let text = self.input.editing.text.get(start..end)?.to_string();
                let window = cx.window?;
                let proposal = self
                    .input
                    .editing
                    .propose_command("text.delete_backward", cx.input_ctx.text_boundary_mode)?;
                if let Err(error) = self.accept(cx.app, cx.phase.reborrow(), window, &proposal) {
                    cx.phase.reject_dispatch(error);
                    cx.stop_propagation();
                    return Some(true);
                }
                let (layout, paint, _) = self.install(proposal);
                let token = cx.app.next_clipboard_token();
                cx.app.push_effect(Effect::ClipboardWriteText {
                    window,
                    token,
                    text,
                });
                if layout || paint {
                    cx.invalidate_self(if layout {
                        Invalidation::Layout
                    } else {
                        Invalidation::Paint
                    });
                    cx.request_redraw();
                }
                Some(true)
            }
            _ => None,
        }
    }
}
