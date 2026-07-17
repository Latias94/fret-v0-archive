use crate::Application;
use crate::resource::{Resource, ResourceError};
use crate::ui_resources::{ASSET_RELOAD_EPOCH, ASSET_RELOAD_STATUS, ASSET_RELOAD_SUPPORT};

/// Global epoch observed by asset-consuming code when logical assets should be reloaded.
///
/// This is intentionally generic: UI code, diagnostics, and future non-UI integrations should all
/// observe the same invalidation token instead of inventing asset-class-specific reload globals.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssetReloadEpoch(pub u64);

impl AssetReloadEpoch {
    pub fn bump(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }
}

/// Host-level support flags for development asset reload automation.
///
/// `file_watch` means the current host/startup stack will automatically detect native file-backed
/// asset changes and publish new [`AssetReloadEpoch`] values without requiring an app-local manual
/// bump.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssetReloadSupport {
    pub file_watch: bool,
}

/// Configured or active backend for automatic development asset reload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetReloadBackendKind {
    PollMetadata,
    NativeWatcher,
}

/// Reason why the active automatic reload backend differs from the configured one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetReloadFallbackReason {
    WatcherInstallFailed,
}

/// Best-effort host-published status for the current automatic asset reload lane.
///
/// This is intentionally separate from [`AssetReloadSupport`]:
/// - `AssetReloadSupport` answers whether the host can automatically publish reload invalidations,
/// - `AssetReloadStatus` answers which backend is currently active and whether a fallback occurred.
///
/// Hosts may leave this unset until the effective backend is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetReloadStatus {
    pub configured_backend: AssetReloadBackendKind,
    pub active_backend: AssetReloadBackendKind,
    pub fallback_reason: Option<AssetReloadFallbackReason>,
    pub fallback_message: Option<String>,
}

fn set_app_resource<T: 'static>(
    app: &mut Application,
    resource: Resource<T>,
    value: T,
) -> Result<(), ResourceError> {
    let scope = app.app_scope();
    if app
        .read_optional_resource(scope, resource, |_| ())?
        .is_some()
    {
        app.update_resource(scope, resource, |current, _cx| *current = value)
    } else {
        app.provide_resource(scope, resource, value)
            .map(|_slot| ())
            .map_err(|rejected| rejected.into_parts().0)
    }
}

pub fn asset_reload_epoch(app: &Application) -> Result<Option<AssetReloadEpoch>, ResourceError> {
    app.read_optional_resource(app.app_scope(), ASSET_RELOAD_EPOCH, |epoch| *epoch)
}

pub fn bump_asset_reload_epoch(app: &mut Application) -> Result<AssetReloadEpoch, ResourceError> {
    let scope = app.app_scope();
    if app
        .read_optional_resource(scope, ASSET_RELOAD_EPOCH, |_| ())?
        .is_some()
    {
        app.update_resource(scope, ASSET_RELOAD_EPOCH, |epoch, _cx| {
            epoch.bump();
            *epoch
        })
    } else {
        let mut epoch = AssetReloadEpoch::default();
        epoch.bump();
        app.provide_resource(scope, ASSET_RELOAD_EPOCH, epoch)
            .map(|_slot| epoch)
            .map_err(|rejected| rejected.into_parts().0)
    }
}

pub fn asset_reload_support(
    app: &Application,
) -> Result<Option<AssetReloadSupport>, ResourceError> {
    app.read_optional_resource(app.app_scope(), ASSET_RELOAD_SUPPORT, |support| *support)
}

pub fn set_asset_reload_support(
    app: &mut Application,
    support: AssetReloadSupport,
) -> Result<(), ResourceError> {
    set_app_resource(app, ASSET_RELOAD_SUPPORT, support)
}

pub fn asset_reload_status(app: &Application) -> Result<Option<AssetReloadStatus>, ResourceError> {
    app.read_optional_resource(app.app_scope(), ASSET_RELOAD_STATUS, Clone::clone)
}

pub fn set_asset_reload_status(
    app: &mut Application,
    status: AssetReloadStatus,
) -> Result<(), ResourceError> {
    set_app_resource(app, ASSET_RELOAD_STATUS, status)
}

#[cfg(test)]
mod tests {
    use super::{
        AssetReloadBackendKind, AssetReloadEpoch, AssetReloadFallbackReason, AssetReloadStatus,
        AssetReloadSupport, asset_reload_epoch, asset_reload_status, asset_reload_support,
        bump_asset_reload_epoch, set_asset_reload_status, set_asset_reload_support,
    };
    use crate::Application;

    #[test]
    fn bump_asset_reload_epoch_initializes_and_increments_resource() {
        let mut app = Application::new();
        assert_eq!(asset_reload_epoch(&app), Ok(None));

        assert_eq!(bump_asset_reload_epoch(&mut app), Ok(AssetReloadEpoch(1)));
        assert_eq!(asset_reload_epoch(&app), Ok(Some(AssetReloadEpoch(1))));

        assert_eq!(bump_asset_reload_epoch(&mut app), Ok(AssetReloadEpoch(2)));
        assert_eq!(asset_reload_epoch(&app), Ok(Some(AssetReloadEpoch(2))));
    }

    #[test]
    fn set_asset_reload_support_publishes_host_support_flags() {
        let mut app = Application::new();
        assert_eq!(asset_reload_support(&app), Ok(None));

        set_asset_reload_support(&mut app, AssetReloadSupport { file_watch: true })
            .expect("support Resource should install");
        assert_eq!(
            asset_reload_support(&app),
            Ok(Some(AssetReloadSupport { file_watch: true }))
        );
    }

    #[test]
    fn set_asset_reload_status_publishes_active_backend_and_fallback() {
        let mut app = Application::new();
        assert_eq!(asset_reload_status(&app), Ok(None));

        set_asset_reload_status(
            &mut app,
            AssetReloadStatus {
                configured_backend: AssetReloadBackendKind::NativeWatcher,
                active_backend: AssetReloadBackendKind::PollMetadata,
                fallback_reason: Some(AssetReloadFallbackReason::WatcherInstallFailed),
                fallback_message: Some("watch root missing".to_string()),
            },
        )
        .expect("status Resource should install");

        assert_eq!(
            asset_reload_status(&app),
            Ok(Some(AssetReloadStatus {
                configured_backend: AssetReloadBackendKind::NativeWatcher,
                active_backend: AssetReloadBackendKind::PollMetadata,
                fallback_reason: Some(AssetReloadFallbackReason::WatcherInstallFailed),
                fallback_message: Some("watch root missing".to_string()),
            }))
        );
    }
}
