//! Backend-neutral resource/service port implementation for the wgpu backend.

use fret_core::{AlphaMode, ImageColorInfo, ImageEncoding, ImageId, ImageUpdateDropReason, RectPx};
use fret_render::{
    RenderFontAxisMetadata, RenderFontCatalogEntry, RenderFontService, RenderImageRegistration,
    RenderImageRegistrationError, RenderImageService, RenderImageUpdate, RenderImageUpdateOutcome,
    RenderRgba8ImageUpdate, RenderServicePort,
};

use crate::{ImageColorSpace, ImageDescriptor, UploadedRgba8Image, WgpuBackend};

pub(crate) struct ManagedImage {
    uploaded: UploadedRgba8Image,
    stream_generation: u64,
    alpha_mode: AlphaMode,
}

fn image_color_space(color_info: ImageColorInfo) -> ImageColorSpace {
    match color_info.encoding {
        ImageEncoding::Srgb => ImageColorSpace::Srgb,
        ImageEncoding::Linear => ImageColorSpace::Linear,
    }
}

fn valid_rect(width: u32, height: u32, requested: Option<RectPx>) -> Option<RectPx> {
    if width == 0 || height == 0 {
        return None;
    }
    let rect = requested.unwrap_or_else(|| RectPx::full(width, height));
    if rect.is_empty()
        || rect.x > width
        || rect.y > height
        || rect.x.saturating_add(rect.w) > width
        || rect.y.saturating_add(rect.h) > height
    {
        return None;
    }
    Some(rect)
}

fn valid_rgba_payload(rect: RectPx, bytes_per_row: u32, bytes: &[u8]) -> bool {
    bytes_per_row >= rect.w.saturating_mul(4)
        && bytes.len() == (bytes_per_row as usize).saturating_mul(rect.h as usize)
}

impl RenderImageService for WgpuBackend {
    fn register_image(
        &mut self,
        request: RenderImageRegistration<'_>,
    ) -> Result<ImageId, RenderImageRegistrationError> {
        if self.context.check_device_health().is_err() {
            return Err(RenderImageRegistrationError::Unavailable);
        }
        let RenderImageRegistration {
            width,
            height,
            bytes,
            color_info,
            alpha_mode,
        } = request;
        if width == 0
            || height == 0
            || bytes.len()
                != (width as usize)
                    .saturating_mul(height as usize)
                    .saturating_mul(4)
        {
            return Err(RenderImageRegistrationError::InvalidPayload);
        }

        let uploaded = crate::upload_rgba8_image(
            &self.context.device,
            &self.context.queue,
            (width, height),
            bytes,
            image_color_space(color_info),
        );
        let image = self.renderer.register_image(ImageDescriptor {
            view: uploaded.view.clone(),
            size: uploaded.size,
            format: uploaded.format,
            color_space: uploaded.color_space,
            alpha_mode,
        });
        self.images.insert(
            image,
            ManagedImage {
                uploaded,
                stream_generation: 0,
                alpha_mode,
            },
        );
        Ok(image)
    }

    fn update_image(&mut self, update: RenderImageUpdate<'_>) -> RenderImageUpdateOutcome {
        if self.context.check_device_health().is_err() {
            return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::RendererNotReady);
        }
        match update {
            RenderImageUpdate::Rgba8(update) => self.update_rgba8_image(update),
            RenderImageUpdate::Nv12(_) | RenderImageUpdate::I420(_) => {
                RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::Unsupported)
            }
        }
    }

    fn unregister_image(&mut self, image: ImageId) -> bool {
        let removed = self.images.remove(&image).is_some();
        self.renderer.unregister_image(image) && removed
    }
}

impl WgpuBackend {
    fn update_rgba8_image(
        &mut self,
        update: RenderRgba8ImageUpdate<'_>,
    ) -> RenderImageUpdateOutcome {
        let RenderRgba8ImageUpdate {
            image,
            stream_generation,
            width,
            height,
            update_rect_px,
            bytes_per_row,
            bytes,
            color_info,
            alpha_mode,
        } = update;
        let Some(entry) = self.images.get_mut(&image) else {
            return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::UnknownImage);
        };
        if stream_generation < entry.stream_generation {
            return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::Coalesced);
        }
        let Some(rect) = valid_rect(width, height, update_rect_px) else {
            return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::InvalidPayload);
        };
        if !valid_rgba_payload(rect, bytes_per_row, bytes) {
            return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::InvalidPayload);
        }

        let color_space = image_color_space(color_info);
        let needs_replace =
            entry.uploaded.size != (width, height) || entry.uploaded.color_space != color_space;
        if needs_replace {
            let full = rect == RectPx::full(width, height);
            if !full {
                return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::Unsupported);
            }
            let uploaded = crate::create_rgba8_image_storage(
                &self.context.device,
                (width, height),
                color_space,
            );
            uploaded.write_region(
                &self.context.queue,
                (0, 0),
                (width, height),
                bytes_per_row,
                bytes,
            );
            if !self.renderer.update_image(
                image,
                ImageDescriptor {
                    view: uploaded.view.clone(),
                    size: uploaded.size,
                    format: uploaded.format,
                    color_space: uploaded.color_space,
                    alpha_mode,
                },
            ) {
                self.images.remove(&image);
                return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::UnknownImage);
            }
            entry.uploaded = uploaded;
        } else {
            entry.uploaded.write_region(
                &self.context.queue,
                (rect.x, rect.y),
                (rect.w, rect.h),
                bytes_per_row,
                bytes,
            );
            if entry.alpha_mode != alpha_mode
                && !self.renderer.update_image(
                    image,
                    ImageDescriptor {
                        view: entry.uploaded.view.clone(),
                        size: entry.uploaded.size,
                        format: entry.uploaded.format,
                        color_space: entry.uploaded.color_space,
                        alpha_mode,
                    },
                )
            {
                self.images.remove(&image);
                return RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::UnknownImage);
            }
        }
        entry.stream_generation = stream_generation;
        entry.alpha_mode = alpha_mode;
        RenderImageUpdateOutcome::Applied {
            uploaded_bytes: u64::from(bytes_per_row).saturating_mul(u64::from(rect.h)),
        }
    }
}

impl RenderFontService for WgpuBackend {
    fn add_fonts(&mut self, fonts: Vec<Vec<u8>>) -> usize {
        self.renderer.add_fonts(fonts)
    }

    fn set_font_families(&mut self, config: &fret_core::TextFontFamilyConfig) -> bool {
        self.renderer.set_text_font_families(config)
    }

    fn set_locale(&mut self, locale_bcp47: Option<&str>) -> bool {
        self.renderer.set_text_locale(locale_bcp47)
    }

    fn rescan_system_fonts(&mut self) -> bool {
        self.renderer.rescan_system_fonts()
    }

    fn font_stack_key(&self) -> u64 {
        self.renderer.text_font_stack_key()
    }

    fn catalog(&mut self) -> Vec<RenderFontCatalogEntry> {
        self.renderer
            .all_font_catalog_entries()
            .into_iter()
            .map(|entry| {
                let (family, has_variable_axes, known_variable_axes, axes, is_monospace_candidate) =
                    entry.into_parts();
                RenderFontCatalogEntry {
                    family,
                    has_variable_axes,
                    known_variable_axes,
                    variable_axes: axes
                        .into_iter()
                        .map(|axis| {
                            let (tag, min, max, default) = axis.into_parts();
                            RenderFontAxisMetadata {
                                tag,
                                min: f32::from_bits(min),
                                max: f32::from_bits(max),
                                default: f32::from_bits(default),
                            }
                        })
                        .collect(),
                    is_monospace_candidate,
                }
            })
            .collect()
    }
}

impl RenderServicePort for WgpuBackend {
    fn ui(&mut self) -> &mut dyn fret_core::UiServices {
        &mut self.renderer
    }

    fn custom_effects(&mut self) -> &mut dyn fret_core::CustomEffectService {
        &mut self.renderer
    }

    fn images(&mut self) -> &mut dyn RenderImageService {
        self
    }

    fn fonts(&mut self) -> &mut dyn RenderFontService {
        self
    }
}
