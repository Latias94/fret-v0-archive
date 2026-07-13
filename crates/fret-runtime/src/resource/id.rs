use crate::stable_id::define_stable_id;

define_stable_id!(
    /// Stable identity for one Resource declaration across scopes and code epochs.
    pub struct ResourceId,
    "resource ID"
);

define_stable_id!(
    /// Stable code-free key for one Resource scope across a structural rebuild.
    pub struct ScopeKey,
    "scope key"
);

impl ScopeKey {
    /// Reserved stable key for the sole application scope.
    pub const APP: Self = Self::from_u128(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_ids_have_canonical_debug_and_serde_forms() {
        let resource = ResourceId::from_u128(0x12ab);

        assert!(!resource.is_nil());
        assert!(ResourceId::from_u128(0).is_nil());
        assert_eq!(
            format!("{resource:?}"),
            "ResourceId(000000000000000000000000000012ab)"
        );
        let encoded = serde_json::to_string(&resource).unwrap();
        assert_eq!(encoded, "\"000000000000000000000000000012ab\"");
        assert_eq!(
            serde_json::from_str::<ResourceId>(&encoded).unwrap(),
            resource
        );
    }

    #[test]
    fn malformed_fixed_ids_fail_closed() {
        assert!(serde_json::from_str::<ScopeKey>("\"1234\"").is_err());
        assert!(serde_json::from_str::<ScopeKey>("\"0000000000000000000000000000000z\"").is_err());
    }
}
