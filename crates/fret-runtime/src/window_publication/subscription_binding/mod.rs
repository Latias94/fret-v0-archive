mod contract;
mod declaration;
mod registry;

pub use contract::{
    WindowSubscriptionActivationOutcome, WindowSubscriptionDriverKind, WindowSubscriptionKey,
    WindowSubscriptionReceiver, WindowSubscriptionSourceDescriptor, WindowSubscriptionSourceError,
    WindowSubscriptionSourceFingerprint, WindowSubscriptionSourceId,
    WindowSubscriptionSourceKindId, WindowSubscriptionSubmitError,
};
pub(in crate::window_publication) use declaration::PendingWindowSubscriptionBinding;
pub use declaration::{PendingWindowSubscription, WindowSubscriptionDriverPermit};

pub(crate) use registry::WindowSubscriptionRegistry;
pub(in crate::window_publication) use registry::{
    PublishedWindowSubscription, WindowSubscriptionIdentity,
};
