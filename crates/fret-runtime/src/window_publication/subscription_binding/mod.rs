mod contract;
mod declaration;
mod delivery;
mod registry;

pub use contract::{
    WindowSubscriptionActivationOutcome, WindowSubscriptionKey, WindowSubscriptionSourceId,
};
pub use declaration::PendingWindowSubscription;
pub(in crate::window_publication) use declaration::{
    PendingWindowSubscriptionBinding, PendingWindowSubscriptionParts,
};

pub(crate) use registry::{
    ExactReconstructionWindowSubscriptionRegistration,
    RegisteredReconstructionWindowSubscriptionSource, WindowSubscriptionRegistry,
};
pub(in crate::window_publication) use registry::{
    InstalledWindowSubscriptionBatch, PreparedWindowSubscriptionActivationBatch,
    PublishedWindowSubscription, WindowSubscriptionIdentity,
};
