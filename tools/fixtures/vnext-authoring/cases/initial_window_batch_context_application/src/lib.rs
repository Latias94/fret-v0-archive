use fret_runtime::lifecycle::{
    ApplicationLifecyclePort, LifecycleInitialWindowBatchPublishCx,
};

pub fn lifecycle_batch_context_does_not_expose_application<P, R>(
    cx: &mut LifecycleInitialWindowBatchPublishCx<'_, P, R>,
) where
    P: ApplicationLifecyclePort,
{
    let _ = cx.application();
}
