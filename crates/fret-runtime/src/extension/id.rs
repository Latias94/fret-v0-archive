use crate::stable_id::define_stable_id;

define_stable_id!(
    /// Stable identity for an Extension across installs, replacements, and code epochs.
    pub struct ExtensionId,
    "Extension ID"
);

define_stable_id!(
    /// Stable identity for a typed ExtensionPoint declaration.
    pub struct ExtensionPointId,
    "ExtensionPoint ID"
);

define_stable_id!(
    /// Stable provider-local key for one Extension-owned contribution.
    pub struct LocalContributionKey,
    "local contribution key"
);

/// Exact graph identity for one contribution owned by one Extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct ExtensionContributionIdentity {
    extension: ExtensionId,
    local_key: LocalContributionKey,
}

impl ExtensionContributionIdentity {
    pub(crate) const fn new(extension: ExtensionId, local_key: LocalContributionKey) -> Self {
        Self {
            extension,
            local_key,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_ids_share_the_canonical_stable_id_wire_form() {
        let id = ExtensionId::from_u128(0x12ab);
        assert_eq!(
            serde_json::to_string(&id).unwrap(),
            "\"000000000000000000000000000012ab\""
        );
        assert_eq!(
            serde_json::from_str::<ExtensionId>("\"000000000000000000000000000012ab\"").unwrap(),
            id
        );
        assert!(serde_json::from_str::<ExtensionPointId>("\"12ab\"").is_err());
    }

    #[test]
    fn local_contribution_keys_use_the_canonical_stable_id_wire_form() {
        let key = LocalContributionKey::from_u128(0x12ab);
        assert_eq!(
            serde_json::to_string(&key).unwrap(),
            "\"000000000000000000000000000012ab\""
        );
        assert_eq!(
            serde_json::from_str::<LocalContributionKey>("\"000000000000000000000000000012ab\"")
                .unwrap(),
            key
        );
    }
}
