mod contract;
mod declaration;
mod registry;

pub use contract::{
    WindowSubscriptionActivationOutcome, WindowSubscriptionKey, WindowSubscriptionReceiver,
    WindowSubscriptionSourceDescriptor, WindowSubscriptionSourceError,
    WindowSubscriptionSourceFingerprint, WindowSubscriptionSourceId,
    WindowSubscriptionSourceKindId, WindowSubscriptionSubmitError,
};
pub use declaration::PendingWindowSubscription;
pub(in crate::window_publication) use declaration::PendingWindowSubscriptionBinding;

pub(crate) use registry::WindowSubscriptionRegistry;
pub(in crate::window_publication) use registry::{
    PublishedWindowSubscription, WindowSubscriptionIdentity,
};
