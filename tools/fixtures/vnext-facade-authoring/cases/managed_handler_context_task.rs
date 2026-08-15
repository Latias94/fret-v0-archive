use fret::extension::{ExtensionId, LocalContributionKey, Version, handler};
use fret::Extension;

fn main() {
    let mut builder = Extension::builder(
        ExtensionId::from_u128(1),
        "managed-handler-context-task",
        Version::new(1, 0, 0),
    )
    .unwrap();
    builder
        .handler(LocalContributionKey::from_u128(2), handler::event())
        .unwrap()
        .bind(handler::handle(|cx| {
            let _task = cx.task("forbidden", async {});
            Ok(())
        }))
        .unwrap();
}
