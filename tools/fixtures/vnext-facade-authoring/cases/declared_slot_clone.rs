use fret::Extension;
use fret::extension::{ExtensionId, LocalContributionKey, Version};

fn main() {
    let mut builder = Extension::builder(
        ExtensionId::from_u128(1),
        "clone-rejection",
        Version::new(1, 0, 0),
    )
    .unwrap();
    let slot = builder
        .subscription(LocalContributionKey::from_u128(2))
        .unwrap();
    let _duplicate = slot.clone();
}
