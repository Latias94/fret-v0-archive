use fret_core::{SvgId, UiServices};
use fret_runtime::Application;
use fret_runtime::resource::ResourceError;

use crate::svg_asset_cache::{SvgAssetCache, SvgAssetKey, SvgAssetStats, with_svg_asset_cache};

/// Convenience wrapper around `SvgAssetCache::use_svg_bytes`.
pub fn use_svg_bytes_cached(
    app: &mut Application,
    services: &mut dyn UiServices,
    bytes: &[u8],
) -> Result<(SvgAssetKey, SvgId), ResourceError> {
    with_svg_asset_cache(app, |cache, app| cache.use_svg_bytes(app, services, bytes))
}

/// Convenience wrapper around `SvgAssetCache::use_svg_bytes` that also reports `SvgAssetStats`.
pub fn use_svg_bytes_cached_with_stats(
    app: &mut Application,
    services: &mut dyn UiServices,
    bytes: &[u8],
) -> Result<(SvgAssetKey, SvgId, SvgAssetStats), ResourceError> {
    with_svg_asset_cache(app, |cache, app| {
        let (key, svg) = cache.use_svg_bytes(app, services, bytes);
        let stats = cache.stats();
        (key, svg, stats)
    })
}

/// Convenience wrapper around `SvgAssetCache::use_svg_bytes_keyed` that also reports `SvgAssetStats`.
pub fn use_svg_bytes_keyed_cached_with_stats(
    app: &mut Application,
    services: &mut dyn UiServices,
    key: SvgAssetKey,
    bytes: &[u8],
) -> Result<(SvgId, SvgAssetStats), ResourceError> {
    with_svg_asset_cache(app, |cache, app| {
        let svg = cache.use_svg_bytes_keyed(app, services, key, bytes);
        let stats = cache.stats();
        (svg, stats)
    })
}

/// Returns the currently cached svg id for the provided key, if present.
pub fn svg_from_asset_cache(cache: &SvgAssetCache, key: SvgAssetKey) -> Option<SvgId> {
    cache.svg(key)
}

/// Returns stats for the global `SvgAssetCache`.
pub fn svg_asset_cache_stats(app: &mut Application) -> Result<SvgAssetStats, ResourceError> {
    with_svg_asset_cache(app, |cache, _app| cache.stats())
}

#[cfg(test)]
mod tests {
    use fret_core::{
        FrameId, PathCommand, PathConstraints, PathId, PathMetrics, PathService, PathStyle, Px,
        Size, TextBlobId, TextConstraints, TextMetrics, TextService,
    };
    use slotmap::KeyData;

    use super::*;

    #[derive(Default)]
    struct FakeUiServices {
        svg_next: u64,
    }

    impl fret_core::SvgService for FakeUiServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
            let id = SvgId::from(KeyData::from_ffi(self.svg_next));
            self.svg_next += 1;
            id
        }

        fn unregister_svg(&mut self, _svg: SvgId) -> bool {
            true
        }
    }

    impl TextService for FakeUiServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            (
                TextBlobId::default(),
                TextMetrics {
                    size: Size::new(Px(0.0), Px(0.0)),
                    baseline: Px(0.0),
                },
            )
        }

        fn release(&mut self, _blob: TextBlobId) {}
    }

    impl PathService for FakeUiServices {
        fn prepare(
            &mut self,
            _commands: &[PathCommand],
            _style: PathStyle,
            _constraints: PathConstraints,
        ) -> (PathId, PathMetrics) {
            (PathId::default(), PathMetrics::default())
        }

        fn release(&mut self, _path: PathId) {}
    }

    impl fret_core::MaterialService for FakeUiServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            Err(fret_core::MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            false
        }
    }

    #[test]
    fn use_svg_bytes_cached_is_stable_for_same_bytes() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let mut services = FakeUiServices::default();

        let bytes = br#"<svg viewBox="0 0 1 1"></svg>"#;
        let (k1, id1) = use_svg_bytes_cached(&mut app, &mut services, bytes)
            .expect("SVG cache Resource access should succeed");
        let (k2, id2) = use_svg_bytes_cached(&mut app, &mut services, bytes)
            .expect("SVG cache Resource access should succeed");
        assert_eq!(k1.as_u64(), k2.as_u64());
        assert_eq!(id1, id2);

        let stats =
            svg_asset_cache_stats(&mut app).expect("SVG cache Resource access should succeed");
        assert_eq!(stats.ready_count, 1);
    }

    #[test]
    fn use_svg_bytes_cached_with_stats_reports_stats() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let mut services = FakeUiServices::default();

        let bytes = br#"<svg viewBox="0 0 1 1"></svg>"#;
        let (_k, _id, stats) = use_svg_bytes_cached_with_stats(&mut app, &mut services, bytes)
            .expect("SVG cache Resource access should succeed");
        assert_eq!(stats.ready_count, 1);
    }

    #[test]
    fn use_svg_bytes_keyed_cached_with_stats_reuses_cache_entry() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let mut services = FakeUiServices::default();

        let bytes = br#"<svg viewBox="0 0 1 1"></svg>"#;
        let (key, id1) = use_svg_bytes_cached(&mut app, &mut services, bytes)
            .expect("SVG cache Resource access should succeed");
        let (id2, stats) =
            use_svg_bytes_keyed_cached_with_stats(&mut app, &mut services, key, bytes)
                .expect("SVG cache Resource access should succeed");
        assert_eq!(id1, id2);
        assert_eq!(stats.ready_count, 1);
    }
}
