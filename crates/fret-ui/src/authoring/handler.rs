use fret_runtime::handler::{HandlerCategory, HandlerProtocolId};
use fret_runtime::window_publication::{
    PendingEntityHandler, PendingWindowHandler, RenderAttemptId, WindowHandlerKindId,
    WindowHandlerSiteId,
};

use crate::GlobalElementId;
use crate::action::ActivateReason;
pub(crate) const ACTIVATE_HANDLER_KIND: WindowHandlerKindId =
    WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0001);
const ACTIVATE_HANDLER_PROTOCOL: HandlerProtocolId =
    HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_0002);

/// A frame-local, owner-bound listener awaiting a concrete receiving control.
///
/// A listener is intentionally move-only. Creating it does not register a callable handler; the
/// receiving control binds its event protocol while the enclosing Window candidate is lowered.
#[doc(hidden)]
#[must_use = "a View listener has no effect until it is bound to a receiving element"]
pub struct Listener<P: 'static, R: 'static> {
    pending: PendingEntityHandler<P, R>,
}

impl<P: 'static, R: 'static> Listener<P, R> {
    pub(crate) fn new(pending: PendingEntityHandler<P, R>) -> Self {
        Self { pending }
    }

    pub(crate) fn attempt_id(&self) -> RenderAttemptId {
        self.pending.attempt_id()
    }

    pub(crate) fn site_id(&self) -> WindowHandlerSiteId {
        self.pending.site_id()
    }
}

impl Listener<ActivateReason, ()> {
    pub(crate) fn bind_activate(self) -> PendingWindowHandler {
        self.pending.bind(
            ACTIVATE_HANDLER_KIND,
            HandlerCategory::Event,
            ACTIVATE_HANDLER_PROTOCOL,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum UiHandlerKind {
    Activate,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct UiHandlerAdvertisement {
    pub(crate) element: GlobalElementId,
    pub(crate) kind: UiHandlerKind,
    pub(crate) site: WindowHandlerSiteId,
}
