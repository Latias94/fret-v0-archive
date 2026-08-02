mod attempt;
mod authority;
mod contract;
mod handler_binding;
mod integration;
mod store;
mod subscription_binding;
mod transaction;

#[doc(hidden)]
pub use attempt::{SealedViewRenderAttempt, ViewRenderAttempt};
#[doc(hidden)]
pub use authority::{WindowUiAuthority, WindowUiRetention, WindowUiRetentionFinish};
pub use contract::{
    InvalidatedViewPlacement, PreparedWindowHandlerBinding, PreparedWindowHandlerInvocation,
    RenderAttemptId, ViewPlacementId, WindowHandlerBinding, WindowHandlerKindId,
    WindowHandlerSiteId, WindowPublicationError, WindowPublicationId,
};
#[doc(hidden)]
pub use handler_binding::{PendingEntityHandler, PendingWindowHandler, PendingWindowRootHandler};
#[doc(hidden)]
pub use subscription_binding::{
    PendingWindowSubscription, WindowSubscriptionActivationOutcome, WindowSubscriptionKey,
    WindowSubscriptionSourceId,
};
#[doc(hidden)]
pub use transaction::{
    PreparedWindowPublication, PreparedWindowPublicationWithUiRetention, WindowPublicationDraft,
    WindowPublicationSwap,
};

pub(crate) use store::WindowPublicationStore;
pub(crate) use subscription_binding::WindowSubscriptionRegistry;

#[cfg(test)]
mod tests;
