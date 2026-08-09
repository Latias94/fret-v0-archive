use fret_ui::{ActivateOutcome, ComponentCx, StatelessActionCx};

pub fn invocation_borrow_cannot_escape(cx: &mut ComponentCx<'_>) {
    let mut escaped: Option<&'static mut StatelessActionCx<'static>> = None;
    let _ = cx.listener(move |(), action_cx| {
        escaped = Some(action_cx);
        Ok(ActivateOutcome::none())
    });
}
