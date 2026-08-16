use fret::Extension;
use fret::extension::{ExtensionId, LocalContributionKey, Version, scoped_subscription};
use fret::sources::byte_channel;

fn main() {
    let mut builder = Extension::builder(
        ExtensionId::from_u128(13),
        "scoped-subscription-slot-mismatch",
        Version::new(1, 0, 0),
    )
    .unwrap();
    let root_slot = builder
        .subscription(LocalContributionKey::from_u128(14))
        .unwrap();
    let _ = root_slot.bind(scoped_subscription::listen("wrong recipe family", || {
        let (_sender, source) = byte_channel();
        Ok((source, |_event| Ok(())))
    }));
}
