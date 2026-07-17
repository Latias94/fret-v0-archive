use fret_core::{AppWindowId, PublishedSemanticsSnapshot};
use fret_runtime::{Application, FrameId};
use winit::window::Window;

use super::WinitAppDriver;
use super::webview::RunnerWebViewState;

pub(super) struct WindowRedrawWebViewSyncInput<'a, D: WinitAppDriver> {
    pub(super) app: &'a mut Application,
    pub(super) driver: &'a mut D,
    pub(super) webviews: &'a mut RunnerWebViewState,
    pub(super) frame_id: FrameId,
    pub(super) app_window: AppWindowId,
    pub(super) user: &'a mut D::WindowState,
    pub(super) window: &'a dyn Window,
    pub(super) published_semantics_snapshot: &'a Option<PublishedSemanticsSnapshot>,
}

pub(super) fn sync_window_redraw_webviews<D: WinitAppDriver>(
    input: WindowRedrawWebViewSyncInput<'_, D>,
) {
    let webview_publication = window_redraw_webview_publication(
        input.app,
        input.driver,
        input.app_window,
        input.user,
        input.published_semantics_snapshot,
    );

    input.webviews.sync_window(
        input.app,
        input.frame_id,
        input.app_window,
        input.window,
        webview_publication
            .as_ref()
            .map(PublishedSemanticsSnapshot::snapshot),
    );
}

#[cfg(feature = "webview-wry")]
fn window_redraw_webview_publication<D: WinitAppDriver>(
    app: &mut Application,
    driver: &mut D,
    app_window: AppWindowId,
    user: &mut D::WindowState,
    published_semantics_snapshot: &Option<PublishedSemanticsSnapshot>,
) -> Option<PublishedSemanticsSnapshot> {
    if app.global::<fret_webview::WebViewHost>().is_some()
        && fret_webview::webview_has_surfaces_for_window(app, app_window)
    {
        published_semantics_snapshot
            .clone()
            .or_else(|| driver.published_semantics_snapshot(app, app_window, user))
    } else {
        None
    }
}

#[cfg(not(feature = "webview-wry"))]
fn window_redraw_webview_publication<D: WinitAppDriver>(
    _app: &mut Application,
    _driver: &mut D,
    _app_window: AppWindowId,
    _user: &mut D::WindowState,
    _published_semantics_snapshot: &Option<PublishedSemanticsSnapshot>,
) -> Option<PublishedSemanticsSnapshot> {
    None
}
