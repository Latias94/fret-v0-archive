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
    /// Stable identity for one Extension-owned contribution.
    pub struct ContributionId,
    "Extension contribution ID"
);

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
}
