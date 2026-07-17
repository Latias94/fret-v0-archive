use std::collections::HashMap;

use fret_core::{AlphaMode, AppWindowId, Event, ImageColorSpace, ImageId, ImageUploadToken};
use fret_runtime::resource::{Resource, ResourceError, ResourceId, ResourceScopes};
use fret_runtime::{Application, Effect};

use crate::resources::{AppResourceCell, app_resource_cell};

const IMAGE_UPLOAD_SERVICE: Resource<AppResourceCell<ImageUploadService>> = Resource::transient(
    ResourceId::from_u128(0x3a0e_f5d4_b44e_4f4c_a173_bf40_7a36_9d81),
    "fret.ui-assets.image-upload-service",
    ResourceScopes::APP,
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageMeta {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Default)]
pub struct ImageUploadService {
    pending: HashMap<ImageUploadToken, ImageMeta>,
    ready: HashMap<ImageUploadToken, (ImageId, ImageMeta)>,
    failed: HashMap<ImageUploadToken, String>,
    by_image: HashMap<ImageId, (ImageUploadToken, ImageMeta)>,
}

impl ImageUploadService {
    pub fn request_rgba8(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        width: u32,
        height: u32,
        bytes: Vec<u8>,
        color_space: ImageColorSpace,
    ) -> ImageUploadToken {
        let token = app.next_image_upload_token();
        let meta = ImageMeta { width, height };

        match expected_rgba8_len(width, height) {
            Some(expected) if expected == bytes.len() => {
                self.pending.insert(token, meta);
                self.failed.remove(&token);

                app.push_effect(Effect::ImageRegisterRgba8 {
                    window,
                    token,
                    width,
                    height,
                    bytes,
                    color_info: color_space.to_color_info(),
                    alpha_mode: AlphaMode::Straight,
                });
                app.request_redraw(window);
            }
            Some(expected) => {
                self.failed.insert(
                    token,
                    format!(
                        "invalid rgba8 byte length: expected {expected} for {width}x{height}, got {}",
                        bytes.len()
                    ),
                );
            }
            None => {
                self.failed
                    .insert(token, "invalid rgba8 dimensions (overflow)".to_string());
            }
        }

        token
    }

    pub fn handle_event(&mut self, event: &Event) -> bool {
        match event {
            Event::ImageRegistered {
                token,
                image,
                width,
                height,
            } => {
                let meta = ImageMeta {
                    width: *width,
                    height: *height,
                };
                self.pending.remove(token);
                self.failed.remove(token);
                self.ready.insert(*token, (*image, meta));
                self.by_image.insert(*image, (*token, meta));
                true
            }
            Event::ImageRegisterFailed { token, message } => {
                self.pending.remove(token);
                self.failed.insert(*token, message.clone());
                true
            }
            _ => false,
        }
    }

    pub fn image(&self, token: ImageUploadToken) -> Option<ImageId> {
        self.ready.get(&token).map(|(id, _)| *id)
    }

    pub fn image_meta(&self, token: ImageUploadToken) -> Option<ImageMeta> {
        self.ready.get(&token).map(|(_, meta)| *meta)
    }

    pub fn error(&self, token: ImageUploadToken) -> Option<&str> {
        self.failed.get(&token).map(String::as_str)
    }

    pub fn is_pending(&self, token: ImageUploadToken) -> bool {
        self.pending.contains_key(&token)
    }

    pub fn release_image(&mut self, app: &mut Application, image: ImageId) -> bool {
        let Some((token, _meta)) = self.by_image.remove(&image) else {
            return false;
        };
        self.ready.remove(&token);
        app.push_effect(Effect::ImageUnregister { image });
        true
    }

    pub fn release_token(&mut self, app: &mut Application, token: ImageUploadToken) -> bool {
        if self.pending.remove(&token).is_some() || self.failed.remove(&token).is_some() {
            return true;
        }
        let Some((image, _meta)) = self.ready.remove(&token) else {
            return false;
        };
        self.by_image.remove(&image);
        app.push_effect(Effect::ImageUnregister { image });
        true
    }
}

pub(crate) fn with_image_upload_service<R>(
    app: &mut Application,
    f: impl FnOnce(&mut ImageUploadService, &mut Application) -> R,
) -> Result<R, ResourceError> {
    let cell = app_resource_cell(app, IMAGE_UPLOAD_SERVICE)?;
    let mut service = cell.borrow_mut();
    Ok(f(&mut service, app))
}

fn expected_rgba8_len(width: u32, height: u32) -> Option<usize> {
    let pixels = (width as u64).checked_mul(height as u64)?;
    let bytes = pixels.checked_mul(4)?;
    usize::try_from(bytes).ok()
}
