use crate::Invalidation;
use crate::accessibility::AccessibilityActionCx;
use crate::widget::{CommandCx, EventCx};

pub(super) trait TextInputUiCx {
    fn invalidate_self(&mut self, kind: Invalidation);
    fn request_redraw(&mut self);
}

impl TextInputUiCx for EventCx<'_> {
    fn invalidate_self(&mut self, kind: Invalidation) {
        EventCx::invalidate_self(self, kind);
    }

    fn request_redraw(&mut self) {
        EventCx::request_redraw(self);
    }
}

impl TextInputUiCx for CommandCx<'_> {
    fn invalidate_self(&mut self, kind: Invalidation) {
        CommandCx::invalidate_self(self, kind);
    }

    fn request_redraw(&mut self) {
        CommandCx::request_redraw(self);
    }
}

impl TextInputUiCx for AccessibilityActionCx<'_> {
    fn invalidate_self(&mut self, kind: Invalidation) {
        AccessibilityActionCx::invalidate_self(self, kind);
    }

    fn request_redraw(&mut self) {
        AccessibilityActionCx::request_redraw(self);
    }
}
