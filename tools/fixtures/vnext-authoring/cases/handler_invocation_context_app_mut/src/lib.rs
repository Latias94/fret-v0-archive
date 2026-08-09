use fret_runtime::ui_integration::HandlerInvocationContext;

pub fn raw_application_is_not_an_invocation_context_capability(
    cx: &mut HandlerInvocationContext<'_>,
) {
    let _ = cx.app_mut();
}
