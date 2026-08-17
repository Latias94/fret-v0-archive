use fret::extension::{ExtensionId, StartupWindowOwner};

fn main() {
    let _owner = StartupWindowOwner {
        extension: ExtensionId::from_u128(1),
    };
}
