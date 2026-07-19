mod attempt;
mod authority;
mod contract;
mod handler_binding;
mod integration;
mod store;
mod subscription_binding;
mod transaction;

pub use attempt::{SealedViewRenderAttempt, ViewRenderAttempt};
pub use authority::WindowUiAuthority;
pub use contract::{
    InvalidatedViewPlacement, PreparedWindowHandlerBinding, RenderAttemptId, ViewPlacementId,
    WindowHandlerBinding, WindowHandlerKindId, WindowHandlerSiteId, WindowPublicationError,
    WindowPublicationId,
};
#[doc(hidden)]
pub use handler_binding::{PendingEntityHandler, PendingWindowHandler};
#[doc(hidden)]
pub use subscription_binding::{
    PendingWindowSubscription, WindowSubscriptionActivationOutcome, WindowSubscriptionDriverKind,
    WindowSubscriptionDriverPermit, WindowSubscriptionKey, WindowSubscriptionReceiver,
    WindowSubscriptionSourceDescriptor, WindowSubscriptionSourceError,
    WindowSubscriptionSourceFingerprint, WindowSubscriptionSourceId,
    WindowSubscriptionSourceKindId, WindowSubscriptionSubmitError,
};
pub use transaction::{PreparedWindowPublication, WindowPublicationDraft, WindowPublicationSwap};

pub(crate) use store::WindowPublicationStore;
pub(crate) use subscription_binding::WindowSubscriptionRegistry;

#[cfg(test)]
mod tests;
