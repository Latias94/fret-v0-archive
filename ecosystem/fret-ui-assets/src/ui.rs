//! UI sugar for `fret-ui-assets`.
//!
//! This module is intentionally optional (feature-flagged) to keep `fret-ui-assets` usable in
//! non-`fret-ui` contexts while still providing ViewCache-safe ergonomics for UI authors.

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use fret_assets::{AssetExternalReference, AssetLoadError};
use fret_assets::{AssetLocator, AssetRequest};
use fret_core::{ImageColorSpace, ImageId};
use fret_runtime::AssetReloadEpoch;
use fret_runtime::ResolveAssetError;
use fret_runtime::resource::ResourceError;
#[cfg(not(target_arch = "wasm32"))]
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes};
use fret_ui::{ElementContext, ElementContextAccess, Invalidation};

use crate::image_asset_cache::{ImageAssetKey, ImageAssetStats};
use crate::image_source::{
    ImageSource, ImageSourceOptions, ImageSourceState, register_asset_key_for_source,
    with_image_source_loader,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::resources::{AppResourceCell, app_resource_cell};
use crate::svg_asset_cache::SvgAssetStats;

fn image_source_error(message: impl Into<Arc<str>>) -> ImageSourceState {
    ImageSourceState {
        image: None,
        status: crate::image_asset_state::ImageLoadingStatus::Error,
        intrinsic_size_px: None,
        error: Some(message.into()),
    }
}

/// Capability-first wrapper around [`crate::image_asset_state::use_rgba8_image_state`].
///
/// This keeps helper-local asset-loading seams on an explicit context-access lane instead of
/// forcing callers to spell `cx.app` + `cx.window` only to enter the image-cache helper.
pub fn use_rgba8_image_state_in<'a, Cx>(
    cx: &mut Cx,
    width: u32,
    height: u32,
    rgba: &[u8],
    color_space: ImageColorSpace,
) -> Result<
    (
        ImageAssetKey,
        Option<ImageId>,
        crate::image_asset_state::ImageLoadingStatus,
    ),
    ResourceError,
>
where
    Cx: ElementContextAccess<'a>,
{
    let cx = cx.elements();
    crate::image_asset_state::use_rgba8_image_state(
        cx.app,
        cx.window,
        width,
        height,
        rgba,
        color_space,
    )
}

/// Capability-first wrapper around [`crate::UiAssets::image_stats`].
pub fn image_stats_in<'a, Cx>(cx: &mut Cx) -> Result<ImageAssetStats, ResourceError>
where
    Cx: ElementContextAccess<'a>,
{
    let cx = cx.elements();
    crate::UiAssets::image_stats(cx.app)
}

/// Capability-first wrapper around [`crate::UiAssets::svg_stats`].
pub fn svg_stats_in<'a, Cx>(cx: &mut Cx) -> Result<SvgAssetStats, ResourceError>
where
    Cx: ElementContextAccess<'a>,
{
    let cx = cx.elements();
    crate::UiAssets::svg_stats(cx.app)
}

pub fn use_image_source_state_in<'a, Cx>(cx: &mut Cx, source: &ImageSource) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements().use_image_source_state(source)
}

pub fn use_image_source_state_with_options_in<'a, Cx>(
    cx: &mut Cx,
    source: &ImageSource,
    options: ImageSourceOptions,
) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements()
        .use_image_source_state_with_options(source, options)
}

pub fn use_image_source_state_with_options_and_invalidation_in<'a, Cx>(
    cx: &mut Cx,
    source: &ImageSource,
    options: ImageSourceOptions,
    invalidation: Invalidation,
) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements()
        .use_image_source_state_with_options_and_invalidation(source, options, invalidation)
}

pub fn use_image_source_state_from_asset_request_in<'a, Cx>(
    cx: &mut Cx,
    request: &AssetRequest,
) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements()
        .use_image_source_state_from_asset_request(request)
}

pub fn use_image_source_state_from_asset_request_with_options_in<'a, Cx>(
    cx: &mut Cx,
    request: &AssetRequest,
    options: ImageSourceOptions,
) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements()
        .use_image_source_state_from_asset_request_with_options(request, options)
}

pub fn use_image_source_state_from_asset_request_with_options_and_invalidation_in<'a, Cx>(
    cx: &mut Cx,
    request: &AssetRequest,
    options: ImageSourceOptions,
    invalidation: Invalidation,
) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements()
        .use_image_source_state_from_asset_request_with_options_and_invalidation(
            request,
            options,
            invalidation,
        )
}

pub fn use_image_source_state_from_asset_locator_in<'a, Cx>(
    cx: &mut Cx,
    locator: AssetLocator,
) -> ImageSourceState
where
    Cx: ElementContextAccess<'a>,
{
    use_image_source_state_from_asset_request_in(cx, &AssetRequest::new(locator))
}

pub trait ImageSourceElementContextExt {
    fn use_image_source_state(&mut self, source: &ImageSource) -> ImageSourceState;

    fn use_image_source_state_with_options(
        &mut self,
        source: &ImageSource,
        options: ImageSourceOptions,
    ) -> ImageSourceState;

    /// Like [`Self::use_image_source_state_with_options`], but allows callers to choose the
    /// invalidation kind used for the underlying async decode/GPU-ready signal.
    ///
    /// Use `Invalidation::Layout` when the returned [`ImageSourceState`] influences layout (for
    /// example, when you explicitly size to `intrinsic_size_px`).
    fn use_image_source_state_with_options_and_invalidation(
        &mut self,
        source: &ImageSource,
        options: ImageSourceOptions,
        invalidation: Invalidation,
    ) -> ImageSourceState;

    fn use_image_source_state_from_asset_request(
        &mut self,
        request: &AssetRequest,
    ) -> ImageSourceState;

    fn use_image_source_state_from_asset_request_with_options(
        &mut self,
        request: &AssetRequest,
        options: ImageSourceOptions,
    ) -> ImageSourceState;

    fn use_image_source_state_from_asset_request_with_options_and_invalidation(
        &mut self,
        request: &AssetRequest,
        options: ImageSourceOptions,
        invalidation: Invalidation,
    ) -> ImageSourceState;

    fn use_image_source_state_from_asset_locator(
        &mut self,
        locator: AssetLocator,
    ) -> ImageSourceState {
        self.use_image_source_state_from_asset_request(&AssetRequest::new(locator))
    }
}

impl ImageSourceElementContextExt for ElementContext<'_> {
    fn use_image_source_state(&mut self, source: &ImageSource) -> ImageSourceState {
        self.use_image_source_state_with_options(source, ImageSourceOptions::default())
    }

    fn use_image_source_state_with_options(
        &mut self,
        source: &ImageSource,
        options: ImageSourceOptions,
    ) -> ImageSourceState {
        self.use_image_source_state_with_options_and_invalidation(
            source,
            options,
            Invalidation::Paint,
        )
    }

    fn use_image_source_state_with_options_and_invalidation(
        &mut self,
        source: &ImageSource,
        options: ImageSourceOptions,
        invalidation: Invalidation,
    ) -> ImageSourceState {
        // ViewCache correctness for dev reloads: observe a global epoch that can be bumped when
        // path-based assets should be reloaded (without restarting the app).
        self.observe_global::<AssetReloadEpoch>(invalidation);

        // ViewCache correctness:
        //
        // - observe a per-request model that is updated when async decode completes (inbox drainer),
        // - bump the same model on GPU-ready events (via `UiAssets::handle_event` integration).
        //
        // Without these observations, a view-cached subtree may never re-render even though the
        // app requests redraws.
        match with_image_source_loader(self.app, |loader, app| {
            loader.use_signal_model(app, source, options)
        }) {
            Ok(Some(Ok(model))) => self.observe_model(&model, invalidation),
            Ok(Some(Err(error))) | Err(error) => {
                return image_source_error(error.to_string());
            }
            Ok(None) => {}
        }

        // Fast path: RGBA8 sources skip async decode, so we register the key→signal mapping here.
        if let Some((width, height, rgba, color_space)) = source.rgba8_meta() {
            let key = ImageAssetKey::from_rgba8(width, height, color_space, rgba.as_ref());
            if let Err(error) = register_asset_key_for_source(self.app, source, options, key) {
                return image_source_error(error.to_string());
            }
        }

        crate::use_image_source_state_with_options(self.app, self.window, source, options)
            .unwrap_or_else(|error| image_source_error(error.to_string()))
    }

    fn use_image_source_state_from_asset_request(
        &mut self,
        request: &AssetRequest,
    ) -> ImageSourceState {
        self.use_image_source_state_from_asset_request_with_options(
            request,
            ImageSourceOptions::default(),
        )
    }

    fn use_image_source_state_from_asset_request_with_options(
        &mut self,
        request: &AssetRequest,
        options: ImageSourceOptions,
    ) -> ImageSourceState {
        self.use_image_source_state_from_asset_request_with_options_and_invalidation(
            request,
            options,
            Invalidation::Paint,
        )
    }

    fn use_image_source_state_from_asset_request_with_options_and_invalidation(
        &mut self,
        request: &AssetRequest,
        options: ImageSourceOptions,
        invalidation: Invalidation,
    ) -> ImageSourceState {
        match crate::resolve_image_source_from_host(self.app, request) {
            Ok(source) => self.use_image_source_state_with_options_and_invalidation(
                &source,
                options,
                invalidation,
            ),
            Err(err) => {
                self.observe_global::<AssetReloadEpoch>(invalidation);
                image_source_error(err.to_string())
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SvgAssetSourceState {
    pub source: Option<fret_ui::SvgSource>,
    pub error: Option<Arc<str>>,
}

impl SvgAssetSourceState {
    fn ready(source: fret_ui::SvgSource) -> Self {
        Self {
            source: Some(source),
            error: None,
        }
    }

    fn error(message: impl Into<Arc<str>>) -> Self {
        Self {
            source: None,
            error: Some(message.into()),
        }
    }
}

pub fn svg_source_state_from_asset_request_in<'a, Cx>(
    cx: &mut Cx,
    request: &AssetRequest,
) -> SvgAssetSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements().svg_source_state_from_asset_request(request)
}

pub fn svg_source_state_from_asset_request_with_invalidation_in<'a, Cx>(
    cx: &mut Cx,
    request: &AssetRequest,
    invalidation: Invalidation,
) -> SvgAssetSourceState
where
    Cx: ElementContextAccess<'a>,
{
    cx.elements()
        .svg_source_state_from_asset_request_with_invalidation(request, invalidation)
}

pub fn svg_source_state_from_asset_locator_in<'a, Cx>(
    cx: &mut Cx,
    locator: AssetLocator,
) -> SvgAssetSourceState
where
    Cx: ElementContextAccess<'a>,
{
    svg_source_state_from_asset_request_in(cx, &AssetRequest::new(locator))
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Default)]
struct SvgReferenceFileCache {
    entries: std::collections::HashMap<PathBuf, SvgReferenceFileCacheEntry>,
}

#[cfg(not(target_arch = "wasm32"))]
const SVG_REFERENCE_FILE_CACHE: Resource<AppResourceCell<SvgReferenceFileCache>> =
    Resource::transient(
        ResourceId::from_u128(0x8ad1_0d92_90c5_4d5f_a699_44e6_a526_62e3),
        "fret.ui-assets.svg-reference-file-cache",
        ResourceScopes::APP,
    );

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
struct SvgReferenceFileCacheEntry {
    epoch: u64,
    bytes: Option<Arc<[u8]>>,
    error: Option<Arc<str>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for SvgReferenceFileCacheEntry {
    fn default() -> Self {
        Self {
            epoch: u64::MAX,
            bytes: None,
            error: None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn svg_asset_source_state_from_native_file_cached(
    app: &mut fret_runtime::Application,
    path: &Path,
) -> Result<SvgAssetSourceState, ResourceError> {
    let epoch = fret_runtime::asset_reload_epoch(app)?.unwrap_or_default().0;
    let path = path.to_path_buf();

    let cell = app_resource_cell(app, SVG_REFERENCE_FILE_CACHE)?;
    let mut cache = cell.borrow_mut();
    let entry = cache
        .entries
        .entry(path.clone())
        .or_insert_with(SvgReferenceFileCacheEntry::default);
    if entry.epoch != epoch {
        match std::fs::read(&path) {
            Ok(bytes) => {
                entry.epoch = epoch;
                entry.bytes = Some(Arc::<[u8]>::from(bytes));
                entry.error = None;
            }
            Err(err) => {
                entry.epoch = epoch;
                entry.bytes = None;
                entry.error = Some(Arc::<str>::from(err.to_string()));
            }
        }
    }

    if let Some(error) = entry.error.clone() {
        Ok(SvgAssetSourceState::error(error))
    } else if let Some(bytes) = entry.bytes.clone() {
        Ok(SvgAssetSourceState::ready(fret_ui::SvgSource::Bytes(bytes)))
    } else {
        Ok(SvgAssetSourceState::error("missing svg bytes"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_svg_asset_source_state(
    app: &mut fret_runtime::Application,
    request: &AssetRequest,
) -> Result<SvgAssetSourceState, ResourceError> {
    match fret_runtime::resolve_asset_reference(app, request) {
        Ok(resolved) => match resolved.reference {
            AssetExternalReference::FilePath(path) => {
                svg_asset_source_state_from_native_file_cached(app, &path)
            }
            AssetExternalReference::Url(_) => Ok(SvgAssetSourceState::error(
                AssetLoadError::ExternalReferenceUnavailable {
                    kind: request.locator.kind(),
                }
                .to_string(),
            )),
        },
        Err(ResolveAssetError::Load(AssetLoadError::ExternalReferenceUnavailable { .. })) => {
            match crate::resolve_svg_source_from_host(app, request) {
                Ok(source) => Ok(SvgAssetSourceState::ready(source)),
                Err(ResolveAssetError::Resource(error)) => Err(error),
                Err(ResolveAssetError::Load(error)) => {
                    Ok(SvgAssetSourceState::error(error.to_string()))
                }
                Err(error) => Ok(SvgAssetSourceState::error(error.to_string())),
            }
        }
        Err(ResolveAssetError::Resource(error)) => Err(error),
        Err(ResolveAssetError::Load(error)) => Ok(SvgAssetSourceState::error(error.to_string())),
        Err(error) => Ok(SvgAssetSourceState::error(error.to_string())),
    }
}

#[cfg(target_arch = "wasm32")]
fn resolve_svg_asset_source_state(
    app: &mut fret_runtime::Application,
    request: &AssetRequest,
) -> Result<SvgAssetSourceState, ResourceError> {
    match crate::resolve_svg_source_from_host(app, request) {
        Ok(source) => Ok(SvgAssetSourceState::ready(source)),
        Err(ResolveAssetError::Resource(error)) => Err(error),
        Err(ResolveAssetError::Load(error)) => Ok(SvgAssetSourceState::error(error.to_string())),
        Err(error) => Ok(SvgAssetSourceState::error(error.to_string())),
    }
}

pub trait SvgAssetElementContextExt {
    fn svg_source_state_from_asset_request(
        &mut self,
        request: &AssetRequest,
    ) -> SvgAssetSourceState;

    fn svg_source_state_from_asset_request_with_invalidation(
        &mut self,
        request: &AssetRequest,
        invalidation: Invalidation,
    ) -> SvgAssetSourceState;

    fn svg_source_state_from_asset_locator(
        &mut self,
        locator: AssetLocator,
    ) -> SvgAssetSourceState {
        self.svg_source_state_from_asset_request(&AssetRequest::new(locator))
    }
}

impl SvgAssetElementContextExt for ElementContext<'_> {
    fn svg_source_state_from_asset_request(
        &mut self,
        request: &AssetRequest,
    ) -> SvgAssetSourceState {
        self.svg_source_state_from_asset_request_with_invalidation(request, Invalidation::Paint)
    }

    fn svg_source_state_from_asset_request_with_invalidation(
        &mut self,
        request: &AssetRequest,
        invalidation: Invalidation,
    ) -> SvgAssetSourceState {
        self.observe_global::<AssetReloadEpoch>(invalidation);
        resolve_svg_asset_source_state(self.app, request)
            .unwrap_or_else(|error| SvgAssetSourceState::error(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(target_arch = "wasm32"))]
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use fret_assets::{AssetLocator, AssetRevision, StaticAssetEntry};
    use fret_runtime::Application;

    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    struct TempAssetDir {
        path: PathBuf,
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl TempAssetDir {
        fn new(test_name: &str, entries: &[(&str, &[u8])]) -> Self {
            let unique = format!(
                "fret_ui_assets_ui_{test_name}_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            );
            let path = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&path).expect("temp asset root should be created");
            for (entry, bytes) in entries {
                let entry_path = path.join(entry);
                if let Some(parent) = entry_path.parent() {
                    std::fs::create_dir_all(parent)
                        .expect("temp asset parent dirs should be created");
                }
                std::fs::write(&entry_path, bytes).expect("temp asset file should be written");
            }
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl Drop for TempAssetDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn svg_asset_source_state_bridges_file_backed_bundle_locator() {
        let root = TempAssetDir::new(
            "svg_bridge",
            &[("icons/search.svg", br#"<svg viewBox="0 0 1 1"></svg>"#)],
        );
        let resolver = fret_assets::FileAssetManifestResolver::from_bundle_dir("app", root.path())
            .expect("bundle dir should scan");

        let mut app = Application::new();
        fret_runtime::set_asset_resolver(&mut app, Arc::new(resolver))
            .expect("asset resolver Resource should install");

        let state = resolve_svg_asset_source_state(
            &mut app,
            &AssetRequest::new(AssetLocator::bundle("app", "icons/search.svg")),
        )
        .expect("SVG cache Resource access should succeed");

        assert!(state.error.is_none());
        match state.source {
            Some(fret_ui::SvgSource::Bytes(bytes)) => {
                assert_eq!(bytes.as_ref(), br#"<svg viewBox="0 0 1 1"></svg>"#);
            }
            other => panic!("expected bytes-backed svg source, got {other:?}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn svg_asset_source_state_keeps_cached_file_bytes_until_reload_epoch_bumps() {
        let root = TempAssetDir::new(
            "svg_epoch_cache",
            &[("icons/search.svg", br#"<svg viewBox="0 0 1 1"></svg>"#)],
        );
        let resolver = fret_assets::FileAssetManifestResolver::from_bundle_dir("app", root.path())
            .expect("bundle dir should scan");

        let mut app = Application::new();
        fret_runtime::set_asset_resolver(&mut app, Arc::new(resolver))
            .expect("asset resolver Resource should install");

        let request = AssetRequest::new(AssetLocator::bundle("app", "icons/search.svg"));

        let first = resolve_svg_asset_source_state(&mut app, &request)
            .expect("SVG cache Resource access should succeed");
        let first_bytes = match first.source {
            Some(fret_ui::SvgSource::Bytes(bytes)) => bytes,
            other => panic!("expected bytes-backed svg source, got {other:?}"),
        };
        assert_eq!(first_bytes.as_ref(), br#"<svg viewBox="0 0 1 1"></svg>"#);

        std::fs::write(
            root.path().join("icons/search.svg"),
            br#"<svg viewBox="0 0 2 2"></svg>"#,
        )
        .expect("svg file should rewrite");

        let same_epoch = resolve_svg_asset_source_state(&mut app, &request)
            .expect("SVG cache Resource access should succeed");
        let same_epoch_bytes = match same_epoch.source {
            Some(fret_ui::SvgSource::Bytes(bytes)) => bytes,
            other => panic!("expected bytes-backed svg source, got {other:?}"),
        };
        assert_eq!(same_epoch_bytes.as_ref(), first_bytes.as_ref());

        fret_runtime::bump_asset_reload_epoch(&mut app)
            .expect("asset reload epoch Resource should update");
        let bumped = resolve_svg_asset_source_state(&mut app, &request)
            .expect("SVG cache Resource access should succeed");
        let bumped_bytes = match bumped.source {
            Some(fret_ui::SvgSource::Bytes(bytes)) => bytes,
            other => panic!("expected bytes-backed svg source, got {other:?}"),
        };
        assert_eq!(bumped_bytes.as_ref(), br#"<svg viewBox="0 0 2 2"></svg>"#);
    }

    #[test]
    fn svg_asset_source_state_falls_back_to_bytes_when_reference_handoff_is_unavailable() {
        let mut app = Application::new();
        fret_runtime::register_bundle_asset_entries(
            &mut app,
            "app",
            [StaticAssetEntry::new(
                "icons/search.svg",
                AssetRevision(3),
                br#"<svg viewBox="0 0 1 1"></svg>"#,
            )],
        )
        .expect("bundle asset Resource should install");

        let state = resolve_svg_asset_source_state(
            &mut app,
            &AssetRequest::new(AssetLocator::bundle("app", "icons/search.svg")),
        )
        .expect("SVG cache Resource access should succeed");

        assert!(state.error.is_none());
        match state.source {
            Some(fret_ui::SvgSource::Bytes(bytes)) => {
                assert_eq!(bytes.as_ref(), br#"<svg viewBox="0 0 1 1"></svg>"#);
            }
            other => panic!("expected bytes-backed svg source, got {other:?}"),
        }
    }
}
