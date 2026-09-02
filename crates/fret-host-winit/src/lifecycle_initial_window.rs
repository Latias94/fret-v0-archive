//! One-shot initial Window values owned by the native lifecycle composition.

use std::sync::Arc;

use fret_runtime::lifecycle::{LifecycleInitialWindowRequest, LifecycleWindowRequest};
use fret_ui::View;
use winit::window::WindowAttributes;

use crate::event_loop::NativeWindowOpenRequest;

/// One typed initial root and its lifecycle Window metadata.
///
/// The value is consumed exactly once when the authenticated native target is ready. Until then
/// this object is only an author-owned startup value; it contains no runtime or host handle.
#[doc(hidden)]
pub struct NativeLifecycleInitialWindow<R: View + 'static> {
    request: LifecycleWindowRequest,
    root_name: Arc<str>,
    root: Option<R>,
    window_attributes: Option<WindowAttributes>,
}

impl<R: View + 'static> NativeLifecycleInitialWindow<R> {
    pub fn new(request: LifecycleWindowRequest, root: R) -> Self {
        let root_name = Arc::<str>::from(request.name());
        let window_attributes = WindowAttributes::default().with_title(root_name.as_ref());
        Self {
            request,
            root_name,
            root: Some(root),
            window_attributes: Some(window_attributes),
        }
    }

    pub fn request(&self) -> &LifecycleWindowRequest {
        &self.request
    }

    /// Replace the one-shot native attributes consumed by the event-loop owner.
    ///
    /// This is a host-composition seam, not the public application Window-options contract.
    #[doc(hidden)]
    pub fn with_window_attributes(mut self, attributes: WindowAttributes) -> Self {
        self.window_attributes = Some(attributes);
        self
    }

    pub(crate) fn platform_window(&self) -> fret_core::AppWindowId {
        self.request.platform_window()
    }

    pub(crate) fn take_open_request(&mut self) -> Option<NativeWindowOpenRequest> {
        self.window_attributes
            .take()
            .map(|attributes| NativeWindowOpenRequest::new(self.platform_window(), attributes))
    }

    pub(crate) fn into_lifecycle_request(
        mut self,
    ) -> Option<(LifecycleInitialWindowRequest<R>, Arc<str>)> {
        let root = self.root.take()?;
        Some((
            LifecycleInitialWindowRequest::new(self.request, root),
            self.root_name,
        ))
    }
}
