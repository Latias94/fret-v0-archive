use std::sync::Arc;

use fret_runtime::subscription::source::{
    SourceDescriptor, SourceDriverKind, SourceKindId,
};

pub fn forbidden() -> SourceDescriptor {
    SourceDescriptor::new(
        SourceKindId::from_u128(1),
        1,
        SourceDriverKind::Send,
        Arc::from([]),
    )
}
