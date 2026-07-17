use fret_core::{AppWindowId, ImageColorSpace, ImageId};
use fret_runtime::Application;
use fret_runtime::resource::ResourceError;

use crate::image_asset_cache::{ImageAssetCache, ImageAssetKey, with_image_asset_cache};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageLoadingStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error,
}

/// Maps an `ImageAssetCache` entry to a generic image loading status.
///
/// Mapping rules:
/// - `Ready` => `Loaded` with `Some(ImageId)`
/// - `Failed` => `Error` with `None`
/// - `Pending` => `Loading` with `None`
/// - unknown key => `Idle` with `None`
pub fn image_state_from_asset_cache(
    cache: &ImageAssetCache,
    key: ImageAssetKey,
) -> (Option<ImageId>, ImageLoadingStatus) {
    if let Some(image) = cache.image(key) {
        return (Some(image), ImageLoadingStatus::Loaded);
    }
    if cache.error(key).is_some() {
        return (None, ImageLoadingStatus::Error);
    }
    if cache.image_meta(key).is_some() {
        return (None, ImageLoadingStatus::Loading);
    }
    (None, ImageLoadingStatus::Idle)
}

/// Convenience wrapper around `ImageAssetCache::use_rgba8` that also reports a generic
/// `ImageLoadingStatus`.
pub fn use_rgba8_image_state(
    app: &mut Application,
    window: AppWindowId,
    width: u32,
    height: u32,
    rgba: &[u8],
    color_space: ImageColorSpace,
) -> Result<(ImageAssetKey, Option<ImageId>, ImageLoadingStatus), ResourceError> {
    with_image_asset_cache(app, |cache, app| {
        let (key, image) = cache.use_rgba8(app, window, width, height, rgba, color_space)?;
        let (_, status) = image_state_from_asset_cache(cache, key);
        Ok((key, image, status))
    })?
}

#[cfg(test)]
mod tests {
    use fret_core::{Event, FrameId, ImageUploadToken};
    use fret_runtime::Effect;

    use super::*;

    fn extract_upload_token(effects: &[Effect]) -> ImageUploadToken {
        effects
            .iter()
            .find_map(|e| match e {
                Effect::ImageRegisterRgba8 { token, .. } => Some(*token),
                _ => None,
            })
            .expect("expected ImageRegisterRgba8 effect")
    }

    #[test]
    fn image_state_maps_pending_ready_failed_and_missing() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let window = AppWindowId::default();
        let mut cache = ImageAssetCache::default();

        let unknown = ImageAssetKey::from_rgba8(1, 1, ImageColorSpace::Srgb, &[0, 0, 0, 0]);
        assert_eq!(
            image_state_from_asset_cache(&cache, unknown),
            (None, ImageLoadingStatus::Idle)
        );

        let rgba = [0u8; 4];
        let (key, _image) = cache
            .use_rgba8(&mut app, window, 1, 1, &rgba, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        assert_eq!(
            image_state_from_asset_cache(&cache, key),
            (None, ImageLoadingStatus::Loading)
        );

        let token = extract_upload_token(&app.flush_effects());
        let image = ImageId::default();
        let event = Event::ImageRegistered {
            token,
            image,
            width: 1,
            height: 1,
        };
        assert!(
            cache
                .handle_event(&mut app, window, &event)
                .expect("image upload Resource access should succeed")
        );
        assert_eq!(
            image_state_from_asset_cache(&cache, key),
            (Some(image), ImageLoadingStatus::Loaded)
        );

        let bad_rgba = [0u8; 3];
        let (bad_key, _bad_image) = cache
            .use_rgba8(&mut app, window, 1, 1, &bad_rgba, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        assert_eq!(
            image_state_from_asset_cache(&cache, bad_key),
            (None, ImageLoadingStatus::Error)
        );
    }

    #[test]
    fn use_rgba8_image_state_reports_loading_status() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let window = AppWindowId::default();

        let rgba = [0u8; 4];
        let (_key, image, status) =
            use_rgba8_image_state(&mut app, window, 1, 1, &rgba, ImageColorSpace::Srgb)
                .expect("image cache Resource access should succeed");
        assert_eq!(image, None);
        assert_eq!(status, ImageLoadingStatus::Loading);
    }
}
