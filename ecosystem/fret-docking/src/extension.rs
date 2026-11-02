//! Code-free panel declarations shared by hosts and independently authored Extensions.
//!
//! The host declares [`PANELS`] once through its ordinary Extension builder. Providers contribute
//! descriptors using provider-local keys. Their identity is the runtime's exact provider/key pair;
//! titles are display data and may repeat. U21 owns panel content, placement and docking runtime.

use fret_runtime::{ExtensionPoint, ExtensionPointCardinality, ExtensionPointId, ResourceScopes};
use serde::{Deserialize, Serialize};

/// Schema-one display metadata for one attributed panel contribution.
///
/// The descriptor contains no View, callback, factory or provider lease. Observe [`PANELS`] through
/// the normal placement-scoped ExtensionPoint operation and lower it synchronously into elements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelDescriptor {
    pub title: String,
}

/// App-scoped panel declarations, inherited by ordinary Window observations.
///
/// Entries use the existing dependency/priority/provider/local-key ordering. Install, replacement
/// and uninstall use the same Extension transaction and observation lifecycle as other points.
pub const PANELS: ExtensionPoint<PanelDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x6672_6574_2e64_6f63_6b69_6e67_0000_0001),
    "fret.docking.panels",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);
