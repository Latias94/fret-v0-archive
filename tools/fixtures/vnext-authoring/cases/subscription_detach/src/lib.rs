use fret_runtime::Subscription;

pub fn detach_is_not_an_authoring_escape(subscription: Subscription) {
    subscription.detach();
}
