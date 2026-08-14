use fret_runtime::lifecycle::LifecycleInitialWindowBatchPublishAuthorization;

pub fn raw_runtime_parts_require_an_explicit_unsafe_owner_boundary(
    authorization: LifecycleInitialWindowBatchPublishAuthorization<'_>,
) {
    let _ = authorization.into_application_authority_and_receipt();
}
