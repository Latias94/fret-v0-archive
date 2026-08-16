use fret::Extension;
use fret::extension::{ExtensionId, LocalContributionKey, Version, scoped_task};

fn main() {
    let mut builder = Extension::builder(
        ExtensionId::from_u128(11),
        "scoped-task-slot-mismatch",
        Version::new(1, 0, 0),
    )
    .unwrap();
    let root_slot = builder.task(LocalContributionKey::from_u128(12)).unwrap();
    let _ = root_slot.bind(scoped_task::run("wrong recipe family", || {
        Ok(|_cancellation| async move {})
    }));
}
