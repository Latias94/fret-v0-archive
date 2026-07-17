use crate::{UiAssets, UiAssetsBudgets};
use fret_runtime::Application;
use fret_runtime::resource::ResourceError;

/// Ensure the UI image/SVG caches exist and apply default budgets.
///
/// This does **not** wire the event pipeline. Apps/bootstrap code must still drive
/// `UiAssets::handle_event(...)` when image readiness events need to update UI state.
pub fn configure_caches(app: &mut Application) -> Result<(), ResourceError> {
    configure_caches_with_budgets(app, UiAssetsBudgets::default())
}

/// Ensure the UI image/SVG caches exist and apply explicit budgets.
pub fn configure_caches_with_budgets(
    app: &mut Application,
    budgets: UiAssetsBudgets,
) -> Result<(), ResourceError> {
    UiAssets::configure(app, budgets)
}
