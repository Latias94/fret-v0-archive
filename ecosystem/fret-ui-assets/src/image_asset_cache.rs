use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use fret_core::{AppWindowId, Event, ImageColorSpace, ImageId, ImageUploadToken};
use fret_runtime::resource::{Resource, ResourceError, ResourceId, ResourceScopes};
use fret_runtime::{Application, Effect};

use crate::image_upload::{ImageMeta, with_image_upload_service};
use crate::resources::{AppResourceCell, app_resource_cell};

const IMAGE_ASSET_CACHE: Resource<AppResourceCell<ImageAssetCache>> = Resource::transient(
    ResourceId::from_u128(0x753e_3a9a_e7cd_48c6_8f1f_e0d9_6a23_8b71),
    "fret.ui-assets.image-cache",
    ResourceScopes::APP,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageAssetKey(u64);

impl ImageAssetKey {
    pub fn as_u64(self) -> u64 {
        self.0
    }

    pub fn from_rgba8(width: u32, height: u32, color_space: ImageColorSpace, rgba: &[u8]) -> Self {
        rgba8_key(width, height, color_space, rgba)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageAssetStats {
    pub ready_count: usize,
    pub pending_count: usize,
    pub failed_count: usize,
    pub bytes_ready: u64,
    pub bytes_budget: u64,
}

#[derive(Debug)]
enum ImageAssetState {
    Pending {
        waiters: Vec<AppWindowId>,
        token: ImageUploadToken,
        meta: ImageMeta,
    },
    Ready {
        image: ImageId,
        meta: ImageMeta,
        bytes: u64,
        last_used_frame: u64,
    },
    Failed {
        waiters: Vec<AppWindowId>,
        message: String,
        last_attempt_frame: u64,
    },
}

#[derive(Debug)]
struct ImageAssetEntry {
    state: ImageAssetState,
}

#[derive(Debug)]
pub struct ImageAssetCache {
    entries: HashMap<ImageAssetKey, ImageAssetEntry>,
    token_to_key: HashMap<ImageUploadToken, ImageAssetKey>,
    bytes_budget: u64,
    bytes_ready: u64,
    max_ready_entries: usize,
    retry_cooldown_frames: u64,
}

impl Default for ImageAssetCache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            token_to_key: HashMap::new(),
            bytes_budget: 64 * 1024 * 1024,
            bytes_ready: 0,
            max_ready_entries: 4096,
            retry_cooldown_frames: 60,
        }
    }
}

impl ImageAssetCache {
    pub fn set_budget_bytes(&mut self, bytes_budget: u64) {
        self.bytes_budget = bytes_budget;
    }

    pub fn set_max_ready_entries(&mut self, max_ready_entries: usize) {
        self.max_ready_entries = max_ready_entries;
    }

    pub fn key_for_token(&self, token: ImageUploadToken) -> Option<ImageAssetKey> {
        self.token_to_key.get(&token).copied()
    }

    pub fn stats(&self) -> ImageAssetStats {
        let mut ready_count = 0usize;
        let mut pending_count = 0usize;
        let mut failed_count = 0usize;
        for e in self.entries.values() {
            match e.state {
                ImageAssetState::Ready { .. } => ready_count += 1,
                ImageAssetState::Pending { .. } => pending_count += 1,
                ImageAssetState::Failed { .. } => failed_count += 1,
            }
        }
        ImageAssetStats {
            ready_count,
            pending_count,
            failed_count,
            bytes_ready: self.bytes_ready,
            bytes_budget: self.bytes_budget,
        }
    }

    /// GPUI-style "use_asset": calling this repeatedly is cheap; it schedules work only on miss.
    ///
    /// Returns `(key, image)` where `image` is `Some` only when ready.
    pub fn use_rgba8(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        width: u32,
        height: u32,
        rgba: &[u8],
        color_space: ImageColorSpace,
    ) -> Result<(ImageAssetKey, Option<ImageId>), ResourceError> {
        let key = ImageAssetKey::from_rgba8(width, height, color_space, rgba);
        let image = self.use_rgba8_keyed(app, window, key, width, height, rgba, color_space)?;
        Ok((key, image))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn use_rgba8_keyed(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        key: ImageAssetKey,
        width: u32,
        height: u32,
        rgba: &[u8],
        color_space: ImageColorSpace,
    ) -> Result<Option<ImageId>, ResourceError> {
        let frame = app.frame_id().0;
        self.use_rgba8_keyed_inner(app, window, key, frame, width, height, rgba, color_space)?;
        Ok(self.image(key))
    }

    pub fn image(&self, key: ImageAssetKey) -> Option<ImageId> {
        match self.entries.get(&key)?.state {
            ImageAssetState::Ready { image, .. } => Some(image),
            ImageAssetState::Pending { .. } | ImageAssetState::Failed { .. } => None,
        }
    }

    pub fn image_meta(&self, key: ImageAssetKey) -> Option<ImageMeta> {
        match self.entries.get(&key)?.state {
            ImageAssetState::Ready { meta, .. } => Some(meta),
            ImageAssetState::Pending { meta, .. } => Some(meta),
            ImageAssetState::Failed { .. } => None,
        }
    }

    pub fn error(&self, key: ImageAssetKey) -> Option<&str> {
        match &self.entries.get(&key)?.state {
            ImageAssetState::Failed { message, .. } => Some(message.as_str()),
            ImageAssetState::Pending { .. } | ImageAssetState::Ready { .. } => None,
        }
    }

    /// Drive the cache state machine using runner-delivered events.
    ///
    /// Returns `true` when an image transitions to ready/failed and a repaint is recommended.
    pub fn handle_event(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        event: &Event,
    ) -> Result<bool, ResourceError> {
        // Keep the underlying primitive service up to date (it is also used directly elsewhere).
        with_image_upload_service(app, |svc, _app| {
            svc.handle_event(event);
        })?;

        match event {
            Event::ImageRegistered {
                token,
                image,
                width,
                height,
            } => {
                let Some(key) = self.token_to_key.remove(token) else {
                    tracing::warn!(token = ?token, "image_asset_cache: ImageRegistered missing token mapping");
                    return Ok(false);
                };
                tracing::debug!(
                    token = ?token,
                    key = ?key,
                    image = ?image,
                    width = *width,
                    height = *height,
                    "image_asset_cache: image registered"
                );
                let bytes = rgba8_bytes_len(*width, *height).unwrap_or(0);
                let frame = app.frame_id().0;
                let meta = ImageMeta {
                    width: *width,
                    height: *height,
                };

                if let Some(entry) = self.entries.get_mut(&key) {
                    let prev_bytes = match &entry.state {
                        ImageAssetState::Ready { bytes, .. } => *bytes,
                        _ => 0,
                    };
                    self.bytes_ready = self
                        .bytes_ready
                        .saturating_sub(prev_bytes)
                        .saturating_add(bytes);

                    let waiters = match &mut entry.state {
                        ImageAssetState::Pending { waiters, .. } => std::mem::take(waiters),
                        ImageAssetState::Failed { waiters, .. } => std::mem::take(waiters),
                        ImageAssetState::Ready { .. } => Vec::new(),
                    };
                    entry.state = ImageAssetState::Ready {
                        image: *image,
                        meta,
                        bytes,
                        last_used_frame: frame,
                    };
                    self.prune(app);
                    for w in waiters {
                        app.request_redraw(w);
                    }
                    app.request_redraw(window);
                    return Ok(true);
                }
                Ok(false)
            }
            Event::ImageRegisterFailed { token, message } => {
                let Some(key) = self.token_to_key.remove(token) else {
                    tracing::warn!(
                        token = ?token,
                        message = %message,
                        "image_asset_cache: ImageRegisterFailed missing token mapping"
                    );
                    return Ok(false);
                };
                let frame = app.frame_id().0;
                if let Some(entry) = self.entries.get_mut(&key) {
                    if let ImageAssetState::Ready { bytes, .. } = &entry.state {
                        self.bytes_ready = self.bytes_ready.saturating_sub(*bytes);
                    }

                    let waiters = match &mut entry.state {
                        ImageAssetState::Pending { waiters, .. } => std::mem::take(waiters),
                        ImageAssetState::Failed { waiters, .. } => std::mem::take(waiters),
                        ImageAssetState::Ready { .. } => Vec::new(),
                    };
                    entry.state = ImageAssetState::Failed {
                        waiters,
                        message: message.clone(),
                        last_attempt_frame: frame,
                    };
                    let ImageAssetState::Failed { waiters, .. } = &entry.state else {
                        unreachable!("failed state must be set above");
                    };
                    for w in waiters {
                        app.request_redraw(*w);
                    }
                    app.request_redraw(window);
                    return Ok(true);
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    pub fn evict(&mut self, app: &mut Application, key: ImageAssetKey) -> bool {
        let Some(entry) = self.entries.remove(&key) else {
            return false;
        };

        match entry.state {
            ImageAssetState::Ready { image, bytes, .. } => {
                self.bytes_ready = self.bytes_ready.saturating_sub(bytes);
                app.push_effect(Effect::ImageUnregister { image });
                true
            }
            ImageAssetState::Pending { token, .. } => {
                self.token_to_key.remove(&token);
                true
            }
            ImageAssetState::Failed { .. } => true,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn use_rgba8_keyed_inner(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        key: ImageAssetKey,
        frame: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
        color_space: ImageColorSpace,
    ) -> Result<(), ResourceError> {
        let expected_len = rgba8_bytes_len(width, height);
        if expected_len.is_none() {
            self.entries.insert(
                key,
                ImageAssetEntry {
                    state: ImageAssetState::Failed {
                        waiters: vec![window],
                        message: "invalid rgba8 dimensions (overflow)".to_string(),
                        last_attempt_frame: frame,
                    },
                },
            );
            return Ok(());
        }
        let expected_len = expected_len.unwrap();
        if rgba.len() != expected_len as usize {
            self.entries.insert(
                key,
                ImageAssetEntry {
                    state: ImageAssetState::Failed {
                        waiters: vec![window],
                        message: format!(
                            "invalid rgba8 byte length: expected {expected_len} for {width}x{height}, got {}",
                            rgba.len()
                        ),
                        last_attempt_frame: frame,
                    },
                },
            );
            return Ok(());
        }

        let Some(entry) = self.entries.get_mut(&key) else {
            self.schedule_upload(app, window, key, width, height, rgba, color_space)?;
            return Ok(());
        };

        match &mut entry.state {
            ImageAssetState::Ready {
                last_used_frame, ..
            } => {
                *last_used_frame = frame;
            }
            ImageAssetState::Pending { waiters, .. } => {
                push_waiter(waiters, window);
            }
            ImageAssetState::Failed {
                waiters,
                last_attempt_frame,
                ..
            } => {
                push_waiter(waiters, window);
                if frame.saturating_sub(*last_attempt_frame) >= self.retry_cooldown_frames {
                    self.schedule_upload(app, window, key, width, height, rgba, color_space)?;
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn schedule_upload(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        key: ImageAssetKey,
        width: u32,
        height: u32,
        rgba: &[u8],
        color_space: ImageColorSpace,
    ) -> Result<(), ResourceError> {
        let bytes = rgba.to_vec();
        let meta = ImageMeta { width, height };

        let token = with_image_upload_service(app, |svc, app| {
            svc.request_rgba8(app, window, width, height, bytes, color_space)
        })?;

        tracing::debug!(
            window = ?window,
            key = ?key,
            token = ?token,
            width,
            height,
            "image_asset_cache: scheduled upload"
        );

        if let Some(existing) = self.entries.get(&key)
            && let ImageAssetState::Pending { token, .. } = &existing.state
        {
            self.token_to_key.remove(token);
        }

        self.entries.insert(
            key,
            ImageAssetEntry {
                state: ImageAssetState::Pending {
                    waiters: vec![window],
                    token,
                    meta,
                },
            },
        );
        self.token_to_key.insert(token, key);
        Ok(())
    }

    fn prune(&mut self, app: &mut Application) {
        loop {
            let ready_count = self
                .entries
                .values()
                .filter(|e| matches!(e.state, ImageAssetState::Ready { .. }))
                .count();

            let over_budget = self.bytes_ready > self.bytes_budget;
            let over_entries = ready_count > self.max_ready_entries;
            if !over_budget && !over_entries {
                break;
            }

            let mut victim: Option<(ImageAssetKey, u64)> = None;
            for (key, entry) in &self.entries {
                let ImageAssetState::Ready {
                    last_used_frame, ..
                } = entry.state
                else {
                    continue;
                };
                let replace = match victim {
                    None => true,
                    Some((_, cur)) => last_used_frame < cur,
                };
                if replace {
                    victim = Some((*key, last_used_frame));
                }
            }

            let Some((key, _)) = victim else {
                break;
            };
            let _ = self.evict(app, key);
        }
    }
}

pub(crate) fn with_image_asset_cache<R>(
    app: &mut Application,
    f: impl FnOnce(&mut ImageAssetCache, &mut Application) -> R,
) -> Result<R, ResourceError> {
    let cell = app_resource_cell(app, IMAGE_ASSET_CACHE)?;
    let mut cache = cell.borrow_mut();
    Ok(f(&mut cache, app))
}

fn rgba8_bytes_len(width: u32, height: u32) -> Option<u64> {
    let pixels = (width as u64).checked_mul(height as u64)?;
    pixels.checked_mul(4)
}

fn rgba8_key(width: u32, height: u32, color_space: ImageColorSpace, rgba: &[u8]) -> ImageAssetKey {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    width.hash(&mut h);
    height.hash(&mut h);
    color_space.hash(&mut h);
    rgba.hash(&mut h);
    ImageAssetKey(h.finish())
}

fn push_waiter(waiters: &mut Vec<AppWindowId>, window: AppWindowId) {
    if !waiters.contains(&window) {
        waiters.push(window);
    }
}

#[cfg(test)]
mod tests {
    use fret_core::FrameId;
    use fret_runtime::Effect;
    use slotmap::KeyData;

    use super::*;

    fn window(id: u64) -> AppWindowId {
        AppWindowId::from(KeyData::from_ffi(id))
    }

    fn image(id: u64) -> ImageId {
        ImageId::from(KeyData::from_ffi(id))
    }

    fn solid_rgba8(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
        for px in out.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        out
    }

    fn last_image_register_token(effects: &[Effect]) -> ImageUploadToken {
        effects
            .iter()
            .rev()
            .find_map(|e| match e {
                Effect::ImageRegisterRgba8 { token, .. } => Some(*token),
                _ => None,
            })
            .expect("expected an ImageRegisterRgba8 effect")
    }

    #[test]
    fn keyed_use_does_not_duplicate_register_effects() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let win = window(1);

        let mut cache = ImageAssetCache::default();
        let bytes = solid_rgba8(4, 4, [1, 2, 3, 255]);
        let key = ImageAssetKey::from_rgba8(4, 4, ImageColorSpace::Srgb, &bytes);

        assert!(
            cache
                .use_rgba8_keyed(&mut app, win, key, 4, 4, &bytes, ImageColorSpace::Srgb)
                .expect("image upload Resource access should succeed")
                .is_none()
        );
        let effects = app.flush_effects();
        assert_eq!(
            effects
                .iter()
                .filter(|e| matches!(e, Effect::ImageRegisterRgba8 { .. }))
                .count(),
            1
        );

        // Same key again should not schedule another upload.
        assert!(
            cache
                .use_rgba8_keyed(&mut app, win, key, 4, 4, &bytes, ImageColorSpace::Srgb)
                .expect("image upload Resource access should succeed")
                .is_none()
        );
        assert_eq!(
            app.flush_effects()
                .iter()
                .filter(|e| matches!(e, Effect::ImageRegisterRgba8 { .. }))
                .count(),
            0
        );
    }

    #[test]
    fn waiters_redraw_all_windows_on_ready() {
        let mut app = Application::new();
        app.set_frame_id(FrameId(1));
        let w1 = window(1);
        let w2 = window(2);

        let mut cache = ImageAssetCache::default();
        let bytes = solid_rgba8(4, 4, [8, 9, 10, 255]);
        let key = ImageAssetKey::from_rgba8(4, 4, ImageColorSpace::Srgb, &bytes);

        cache
            .use_rgba8_keyed(&mut app, w1, key, 4, 4, &bytes, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        cache
            .use_rgba8_keyed(&mut app, w2, key, 4, 4, &bytes, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");

        let effects = app.flush_effects();
        assert_eq!(
            effects
                .iter()
                .filter(|e| matches!(e, Effect::ImageRegisterRgba8 { .. }))
                .count(),
            1
        );

        let token = last_image_register_token(&effects);
        let event = Event::ImageRegistered {
            token,
            image: image(101),
            width: 4,
            height: 4,
        };

        assert!(
            cache
                .handle_event(&mut app, w1, &event)
                .expect("image upload Resource access should succeed")
        );
        let redraws = app
            .flush_effects()
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Redraw(window) => Some(window),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(redraws.contains(&w1));
        assert!(redraws.contains(&w2));
    }

    #[test]
    fn failed_cooldown_retries_after_threshold() {
        let mut app = Application::new();
        let win = window(1);

        let mut cache = ImageAssetCache::default();
        let bytes = solid_rgba8(4, 4, [4, 5, 6, 255]);
        let key = ImageAssetKey::from_rgba8(4, 4, ImageColorSpace::Srgb, &bytes);

        app.set_frame_id(FrameId(1));
        cache
            .use_rgba8_keyed(&mut app, win, key, 4, 4, &bytes, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        let token1 = last_image_register_token(&app.flush_effects());
        let fail = Event::ImageRegisterFailed {
            token: token1,
            message: "boom".to_string(),
        };
        assert!(
            cache
                .handle_event(&mut app, win, &fail)
                .expect("image upload Resource access should succeed")
        );
        drop(app.flush_effects());

        // Before cooldown: should not schedule a retry.
        app.set_frame_id(FrameId(10));
        cache
            .use_rgba8_keyed(&mut app, win, key, 4, 4, &bytes, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        assert_eq!(
            app.flush_effects()
                .iter()
                .filter(|e| matches!(e, Effect::ImageRegisterRgba8 { .. }))
                .count(),
            0
        );

        // After cooldown: should schedule a retry.
        app.set_frame_id(FrameId(61));
        cache
            .use_rgba8_keyed(&mut app, win, key, 4, 4, &bytes, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        assert_eq!(
            app.flush_effects()
                .iter()
                .filter(|e| matches!(e, Effect::ImageRegisterRgba8 { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn over_budget_prune_evicts_lru_and_emits_unregister() {
        let mut app = Application::new();
        let win = window(1);

        let mut cache = ImageAssetCache::default();
        // Each 4x4 rgba8 is 64 bytes. Budget forces one eviction after the second image becomes ready.
        cache.set_budget_bytes(80);

        let bytes1 = solid_rgba8(4, 4, [1, 0, 0, 255]);
        let bytes2 = solid_rgba8(4, 4, [0, 1, 0, 255]);
        let key1 = ImageAssetKey::from_rgba8(4, 4, ImageColorSpace::Srgb, &bytes1);
        let key2 = ImageAssetKey::from_rgba8(4, 4, ImageColorSpace::Srgb, &bytes2);

        app.set_frame_id(FrameId(1));
        cache
            .use_rgba8_keyed(&mut app, win, key1, 4, 4, &bytes1, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        let token1 = last_image_register_token(&app.flush_effects());
        let img1 = image(201);
        let ready1 = Event::ImageRegistered {
            token: token1,
            image: img1,
            width: 4,
            height: 4,
        };
        assert!(
            cache
                .handle_event(&mut app, win, &ready1)
                .expect("image upload Resource access should succeed")
        );
        drop(app.flush_effects());

        app.set_frame_id(FrameId(2));
        cache
            .use_rgba8_keyed(&mut app, win, key2, 4, 4, &bytes2, ImageColorSpace::Srgb)
            .expect("image upload Resource access should succeed");
        let token2 = last_image_register_token(&app.flush_effects());
        let img2 = image(202);
        let ready2 = Event::ImageRegistered {
            token: token2,
            image: img2,
            width: 4,
            height: 4,
        };
        assert!(
            cache
                .handle_event(&mut app, win, &ready2)
                .expect("image upload Resource access should succeed")
        );

        assert!(
            app.flush_effects()
                .iter()
                .any(|e| matches!(e, Effect::ImageUnregister { image } if *image == img1)),
            "expected LRU eviction to unregister first image"
        );
        assert_eq!(cache.image(key1), None);
        assert_eq!(cache.image(key2), Some(img2));
    }
}
