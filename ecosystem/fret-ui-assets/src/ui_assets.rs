use fret_core::{AppWindowId, Event};
use fret_runtime::Application;
use fret_runtime::resource::ResourceError;

use crate::image_asset_cache::{ImageAssetStats, with_image_asset_cache};
use crate::svg_asset_cache::{SvgAssetStats, with_svg_asset_cache};

#[derive(Debug, Clone, Copy)]
pub struct UiAssetsBudgets {
    pub image_budget_bytes: u64,
    pub image_max_ready_entries: usize,
    pub svg_budget_bytes: u64,
    pub svg_max_ready_entries: usize,
}

impl Default for UiAssetsBudgets {
    fn default() -> Self {
        Self {
            image_budget_bytes: 64 * 1024 * 1024,
            image_max_ready_entries: 4096,
            svg_budget_bytes: 16 * 1024 * 1024,
            svg_max_ready_entries: 4096,
        }
    }
}

/// A tiny facade over the UI render-asset caches (images + SVGs).
///
/// This stays aligned with ADR 0004: assets are registered via effects at flush points and
/// referenced by stable IDs. This type only provides ergonomic wiring helpers.
pub struct UiAssets;

impl UiAssets {
    /// Ensure the global caches exist and apply budgets.
    pub fn configure(app: &mut Application, budgets: UiAssetsBudgets) -> Result<(), ResourceError> {
        with_image_asset_cache(app, |cache, _app| {
            cache.set_budget_bytes(budgets.image_budget_bytes);
            cache.set_max_ready_entries(budgets.image_max_ready_entries);
        })?;

        with_svg_asset_cache(app, |cache, _app| {
            cache.set_budget_bytes(budgets.svg_budget_bytes);
            cache.set_max_ready_entries(budgets.svg_max_ready_entries);
        })?;
        Ok(())
    }

    /// Drive the image cache state machine using the event pipeline.
    ///
    /// Notes:
    /// - SVG assets are registered directly through `UiServices::svg()` (no event driving needed).
    /// - This call is cheap for unrelated events.
    pub fn handle_event(
        app: &mut Application,
        window: AppWindowId,
        event: &Event,
    ) -> Result<bool, ResourceError> {
        with_image_asset_cache(app, |cache, app| {
            #[cfg(feature = "ui")]
            let key = match event {
                Event::ImageRegistered { token, .. } | Event::ImageRegisterFailed { token, .. } => {
                    cache.key_for_token(*token)
                }
                _ => None,
            };

            let changed = cache.handle_event(app, window, event)?;

            #[cfg(feature = "ui")]
            if let Some(key) = key {
                crate::image_source::notify_image_asset_key(app, key)?;
            }

            Ok(changed)
        })?
    }

    pub fn image_stats(app: &mut Application) -> Result<ImageAssetStats, ResourceError> {
        with_image_asset_cache(app, |cache, _app| cache.stats())
    }

    pub fn svg_stats(app: &mut Application) -> Result<SvgAssetStats, ResourceError> {
        with_svg_asset_cache(app, |cache, _app| cache.stats())
    }
}
