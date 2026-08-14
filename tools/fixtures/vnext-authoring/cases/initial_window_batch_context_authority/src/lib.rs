use fret_runtime::lifecycle::{
    ApplicationLifecyclePort, LifecycleInitialWindowBatchPublishCx,
};

pub fn lifecycle_batch_context_does_not_expose_authority<P, R>(
    cx: &LifecycleInitialWindowBatchPublishCx<'_, P, R>,
) where
    P: ApplicationLifecyclePort,
{
    let _ = cx.authority();
}
