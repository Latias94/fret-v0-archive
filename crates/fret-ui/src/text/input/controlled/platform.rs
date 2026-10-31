use super::*;
use crate::widget::PlatformTextInputCx;
use fret_runtime::Utf16Range;

impl ControlledTextInput {
    fn install_platform_proposal(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        proposal: Option<EditProposal>,
    ) -> bool {
        if !self.input.enabled || self.input.read_only {
            return false;
        }
        let (Some(window), Some(proposal)) = (cx.window, proposal) else {
            return false;
        };
        if let Err(error) = self.accept(cx.app, cx.phase.reborrow(), window, &proposal) {
            cx.phase.reject_dispatch(error);
            return false;
        }
        let (layout, paint, _) = self.install(proposal);
        layout || paint
    }

    pub(crate) fn platform_replace(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: Utf16Range,
        text: &str,
    ) -> bool {
        let proposal = self.input.editing.propose_platform_replace(
            cx.app.tick_id(),
            range,
            text,
            self.input.insert_filter,
        );
        self.install_platform_proposal(cx, proposal)
    }

    pub(crate) fn platform_mark(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: Utf16Range,
        text: &str,
        marked: Option<Utf16Range>,
        selected: Option<Utf16Range>,
    ) -> bool {
        let proposal = self.input.editing.propose_platform_mark(
            cx.app.tick_id(),
            range,
            text,
            marked,
            selected,
            self.input.insert_filter,
        );
        self.install_platform_proposal(cx, proposal)
    }
}
