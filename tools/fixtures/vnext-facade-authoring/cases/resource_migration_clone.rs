use fret::resource::{Migration, ResourceSchema};

fn main() {
    let migration = Migration::new(
        [ResourceSchema::new("move-only-resource", 1)],
        |value: &u64| Ok(value.to_le_bytes().to_vec()),
        |_, payload| {
            let bytes: [u8; 8] = payload.try_into().expect("fixture bytes are exact");
            Ok(u64::from_le_bytes(bytes))
        },
    );
    let _duplicate = migration.clone();
}
