//! Stable Resource declarations for application-wide UI services.
//!
//! These declarations define identity, scope, and retention only. The runtime does not install
//! values; composition layers decide which defaults to provide.

use crate::fret_i18n::I18nService;
use crate::resource::{Resource, ResourceId, ResourceScopes};
use crate::{
    AssetReloadEpoch, AssetReloadStatus, AssetReloadSupport, AssetResolverService,
    DockingInteractionSettings, KeymapService,
};

/// The application asset resolver composition.
pub const ASSET_RESOLVER: Resource<AssetResolverService> = Resource::transient(
    ResourceId::from_u128(0x0735_2a7f_0e6f_481a_8b93_2f8b_4295_be56),
    "fret.ui.asset-resolver",
    ResourceScopes::APP,
);

/// The application-wide invalidation epoch for reloadable logical assets.
pub const ASSET_RELOAD_EPOCH: Resource<AssetReloadEpoch> = Resource::transient(
    ResourceId::from_u128(0x2060_f68f_4b5a_4342_87e6_6900_1305_1d64),
    "fret.ui.asset-reload-epoch",
    ResourceScopes::APP,
);

/// Host support advertised for automatic development asset reload.
pub const ASSET_RELOAD_SUPPORT: Resource<AssetReloadSupport> = Resource::transient(
    ResourceId::from_u128(0xf987_0a2d_703d_4d1f_ab49_fbcf_c8fb_8524),
    "fret.ui.asset-reload-support",
    ResourceScopes::APP,
);

/// Best-effort status for the active automatic asset reload backend.
pub const ASSET_RELOAD_STATUS: Resource<AssetReloadStatus> = Resource::transient(
    ResourceId::from_u128(0x99a3_890b_05e1_409b_a715_f6fe_fa0a_a72b),
    "fret.ui.asset-reload-status",
    ResourceScopes::APP,
);

/// The application keymap used by shortcut routing and native menu accelerators.
pub const KEYMAP: Resource<KeymapService> = Resource::transient(
    ResourceId::from_u128(0xca7d_a9a6_4dd2_465e_ab3c_cc71_ebec_30a8),
    "fret.ui.keymap",
    ResourceScopes::APP,
);

/// Temporary application-wide docking policy bridge consumed by docking surfaces and target hosts.
///
/// U21 moves this declaration and its provider into the `fret-docking` Extension. Target hosts
/// must then consume host-neutral outcomes rather than resolve docking policy directly.
pub const DOCKING_INTERACTION_SETTINGS: Resource<DockingInteractionSettings> = Resource::transient(
    ResourceId::from_u128(0x35df_80e8_bac2_41a0_a47a_b0f2_3fe7_87b2),
    "fret.ui.docking-interaction-settings",
    ResourceScopes::APP,
);

/// The application localization service used by framework and recipe copy.
pub const I18N: Resource<I18nService> = Resource::transient(
    ResourceId::from_u128(0x3533_5fb5_f1b2_4206_a883_11f1_e31e_d858),
    "fret.ui.i18n",
    ResourceScopes::APP,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_ui_resources_are_stable_app_only_declarations() {
        for (id, name, scopes) in [
            (
                ASSET_RESOLVER.id(),
                ASSET_RESOLVER.diagnostic_name(),
                ASSET_RESOLVER.scopes(),
            ),
            (
                ASSET_RELOAD_EPOCH.id(),
                ASSET_RELOAD_EPOCH.diagnostic_name(),
                ASSET_RELOAD_EPOCH.scopes(),
            ),
            (
                ASSET_RELOAD_SUPPORT.id(),
                ASSET_RELOAD_SUPPORT.diagnostic_name(),
                ASSET_RELOAD_SUPPORT.scopes(),
            ),
            (
                ASSET_RELOAD_STATUS.id(),
                ASSET_RELOAD_STATUS.diagnostic_name(),
                ASSET_RELOAD_STATUS.scopes(),
            ),
            (KEYMAP.id(), KEYMAP.diagnostic_name(), KEYMAP.scopes()),
            (
                DOCKING_INTERACTION_SETTINGS.id(),
                DOCKING_INTERACTION_SETTINGS.diagnostic_name(),
                DOCKING_INTERACTION_SETTINGS.scopes(),
            ),
            (I18N.id(), I18N.diagnostic_name(), I18N.scopes()),
        ] {
            assert!(!id.is_nil());
            assert!(name.starts_with("fret.ui."));
            assert_eq!(scopes, ResourceScopes::APP);
        }
    }
}
