//! Render-only disposition mapping without a GPU or native surface.

use super::{RenderErrorDisposition, WgpuBackendError, render_error_disposition};
use crate::{RenderError, SurfaceAcquireError};
use fret_render::BackendFailure;

#[test]
fn only_exact_transient_occluded_acquire_defers_render() {
    for source in [
        SurfaceAcquireError::Timeout,
        SurfaceAcquireError::Occluded,
        SurfaceAcquireError::Validation,
        SurfaceAcquireError::Outdated,
        SurfaceAcquireError::Lost,
        SurfaceAcquireError::OutOfMemory,
        SurfaceAcquireError::Other,
    ] {
        let failure = match source {
            SurfaceAcquireError::Lost | SurfaceAcquireError::Outdated => {
                BackendFailure::RebindRequired
            }
            SurfaceAcquireError::OutOfMemory => BackendFailure::Fatal,
            _ => BackendFailure::Transient,
        };
        let error = WgpuBackendError::Render(RenderError::SurfaceAcquireFailed { source });
        let expected = if source == SurfaceAcquireError::Occluded {
            RenderErrorDisposition::Occluded
        } else {
            RenderErrorDisposition::Failure(failure)
        };
        assert_eq!(
            render_error_disposition(failure, &error),
            expected,
            "{source:?}"
        );
    }
}

#[test]
fn prior_fatal_or_rebind_classification_outranks_occlusion() {
    let error = WgpuBackendError::Render(RenderError::SurfaceAcquireFailed {
        source: SurfaceAcquireError::Occluded,
    });
    for failure in [BackendFailure::Fatal, BackendFailure::RebindRequired] {
        assert_eq!(
            render_error_disposition(failure, &error),
            RenderErrorDisposition::Failure(failure)
        );
    }
}

#[test]
fn transient_errors_outside_exact_acquire_variant_remain_failures() {
    for error in [
        WgpuBackendError::Target(fret_render::SurfaceTargetError::HandleUnavailable),
        WgpuBackendError::Render(RenderError::SurfaceConfigureFailed {
            message: "occluded".to_owned(),
        }),
    ] {
        assert_eq!(
            render_error_disposition(BackendFailure::Transient, &error),
            RenderErrorDisposition::Failure(BackendFailure::Transient)
        );
    }
}
