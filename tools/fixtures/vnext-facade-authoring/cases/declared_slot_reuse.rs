use fret::Extension;
use fret::extension::{ExtensionId, LocalContributionKey, Version, subscription};
use fret::sources::byte_channel;

fn main() {
    let mut builder = Extension::builder(
        ExtensionId::from_u128(3),
        "reuse-rejection",
        Version::new(1, 0, 0),
    )
    .unwrap();
    let slot = builder
        .subscription(LocalContributionKey::from_u128(4))
        .unwrap();
    let (_first_sender, first_source) = byte_channel();
    slot.bind(subscription::listen(
        "first",
        first_source,
        |_, _cx| Ok(()),
    ))
    .unwrap();

    let (_second_sender, second_source) = byte_channel();
    let _ = slot.bind(subscription::listen(
        "second",
        second_source,
        |_, _cx| Ok(()),
    ));
}
