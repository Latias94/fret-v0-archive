/// Component-facing UI asset helpers for reusable `ElementContext` snippets.
///
/// Use this lane when code is reusable component/snippet authoring rather than default app
/// render code. The default app lane remains `fret::app::ui_assets`.
#[cfg(feature = "ui-assets")]
pub mod ui_assets {
    pub use fret_core::{ImageColorSpace, ImageId};
    pub use fret_ui_assets::image_asset_cache::{ImageAssetKey, ImageAssetStats};
    pub use fret_ui_assets::image_asset_state::ImageLoadingStatus;
    pub use fret_ui_assets::image_source::{ImageSource, ImageSourceOptions, ImageSourceState};
    pub use fret_ui_assets::svg_asset_cache::SvgAssetStats;
    pub use fret_ui_assets::ui::SvgAssetSourceState;

    pub fn rgba8_image_state(
        cx: &mut fret_ui::ElementContext<'_>,
        width: u32,
        height: u32,
        rgba: &[u8],
        color_space: fret_core::ImageColorSpace,
    ) -> std::result::Result<
        (
            ImageAssetKey,
            Option<fret_core::ImageId>,
            ImageLoadingStatus,
        ),
        fret_runtime::resource::ResourceError,
    > {
        fret_ui_assets::ui::use_rgba8_image_state_in(cx, width, height, rgba, color_space)
    }

    pub fn image_source_state(
        cx: &mut fret_ui::ElementContext<'_>,
        source: &ImageSource,
    ) -> ImageSourceState {
        fret_ui_assets::ui::use_image_source_state_in(cx, source)
    }

    pub fn image_source_state_from_asset_request(
        cx: &mut fret_ui::ElementContext<'_>,
        request: &crate::assets::AssetRequest,
    ) -> ImageSourceState {
        fret_ui_assets::ui::use_image_source_state_from_asset_request_in(cx, request)
    }

    pub fn image_source_state_from_asset_locator(
        cx: &mut fret_ui::ElementContext<'_>,
        locator: crate::assets::AssetLocator,
    ) -> ImageSourceState {
        fret_ui_assets::ui::use_image_source_state_from_asset_locator_in(cx, locator)
    }

    pub fn svg_source_state_from_asset_request(
        cx: &mut fret_ui::ElementContext<'_>,
        request: &crate::assets::AssetRequest,
    ) -> SvgAssetSourceState {
        fret_ui_assets::ui::svg_source_state_from_asset_request_in(cx, request)
    }

    pub fn svg_source_state_from_asset_locator(
        cx: &mut fret_ui::ElementContext<'_>,
        locator: crate::assets::AssetLocator,
    ) -> SvgAssetSourceState {
        fret_ui_assets::ui::svg_source_state_from_asset_locator_in(cx, locator)
    }

    pub fn image_stats(
        cx: &mut fret_ui::ElementContext<'_>,
    ) -> std::result::Result<ImageAssetStats, fret_runtime::resource::ResourceError> {
        fret_ui_assets::ui::image_stats_in(cx)
    }

    pub fn svg_stats(
        cx: &mut fret_ui::ElementContext<'_>,
    ) -> std::result::Result<SvgAssetStats, fret_runtime::resource::ResourceError> {
        fret_ui_assets::ui::svg_stats_in(cx)
    }
}

/// Common imports for reusable component crates built on Fret.
pub mod prelude;
