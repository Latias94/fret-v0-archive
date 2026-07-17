use fret_core::AppWindowId;
use fret_runtime::Application;
use fret_runtime::FrameId;

use super::EngineFrameKeepalive;
use super::diag_bundle_screenshots::DiagBundleScreenshotCapture;
#[cfg(feature = "diag-screenshots")]
use super::diag_screenshots::{DiagScreenshotCapture, InFlightCapture};
use super::window_redraw_diag_screenshots::WindowRedrawBundleScreenshotReadback;
use super::window_redraw_present_submit::PresentSubmitOutcome;

pub(super) struct WindowRedrawPresentFinishInput<'a> {
    pub(super) app: &'a mut Application,
    pub(super) frame_id: &'a mut FrameId,
    pub(super) app_window: AppWindowId,
    pub(super) present_outcome: PresentSubmitOutcome,
    pub(super) committed_frame_probe:
        &'a mut Option<super::committed_frame_probe::PendingCommittedFrameProbe>,
    pub(super) keepalive: Vec<EngineFrameKeepalive>,
    #[cfg(feature = "diag-screenshots")]
    pub(super) diag_screenshots: Option<&'a mut DiagScreenshotCapture>,
    pub(super) bundle_screenshots: &'a DiagBundleScreenshotCapture,
    pub(super) device: &'a wgpu::Device,
    #[cfg(feature = "diag-screenshots")]
    pub(super) screenshot_inflight: Option<InFlightCapture>,
    pub(super) bundle_screenshot_readback: Option<WindowRedrawBundleScreenshotReadback>,
    pub(super) surface_format: wgpu::TextureFormat,
}

pub(super) fn finish_window_redraw_present_frame(input: WindowRedrawPresentFinishInput<'_>) {
    let committed = super::scheduling_diagnostics::commit_present_outcome_for_window(
        input.app,
        input.frame_id,
        input.app_window,
        input.present_outcome,
    );
    if let Some(committed) = committed {
        if input.committed_frame_probe.is_some() {
            // This wall-clock value correlates the receipt; the parent monotonic clock measures latency.
            super::committed_frame_probe::acknowledge_first_committed_frame(
                input.committed_frame_probe,
                super::committed_frame_probe::CommittedFrameProbeInput {
                    present_returned_at_unix_ns: unix_time_ns_now(),
                    committed_frame_id: committed,
                    window: input.app_window,
                },
            );
        }
    } else if input.committed_frame_probe.is_some() {
        eprintln!(
            "error: committed-frame probe observed an offscreen fallback for window={:?}",
            input.app_window
        );
    }
    drop(input.keepalive);

    #[cfg(feature = "diag-screenshots")]
    super::window_redraw_diag_screenshots::finish_window_redraw_diag_screenshot_capture(
        input.diag_screenshots,
        input.device,
        input.app_window,
        input.screenshot_inflight,
    );

    super::window_redraw_diag_screenshots::finish_window_redraw_bundle_screenshot_readback(
        input.bundle_screenshots,
        input.device,
        input.bundle_screenshot_readback,
        input.surface_format,
    );
}

fn unix_time_ns_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}
