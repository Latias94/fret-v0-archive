//! Backend-neutral renderer resource and UI service ports.
//!
//! Hosts drive effects and frame construction through this module. They never need access to a
//! concrete renderer, device, queue, texture, font database, or backend-specific resource handle.

use fret_core::{
    AlphaMode, CustomEffectDescriptorV1, CustomEffectDescriptorV2, CustomEffectDescriptorV3,
    CustomEffectRegistrationError, CustomEffectService, EffectId, ImageColorInfo, ImageId,
    ImageUpdateDropReason, MaterialDescriptor, MaterialId, MaterialRegistrationError,
    MaterialService, PathCommand, PathConstraints, PathId, PathMetrics, PathService, PathStyle,
    RectPx, SvgId, SvgService, TextBlobId, TextConstraints, TextFontFamilyConfig, TextInput,
    TextMetrics, TextService, UiServices,
};
use thiserror::Error;

/// Portable RGBA8 image registration request.
#[derive(Debug, Clone, Copy)]
pub struct RenderImageRegistration<'a> {
    pub width: u32,
    pub height: u32,
    pub bytes: &'a [u8],
    pub color_info: ImageColorInfo,
    pub alpha_mode: AlphaMode,
}

/// Portable RGBA8 streaming update.
#[derive(Debug, Clone, Copy)]
pub struct RenderRgba8ImageUpdate<'a> {
    pub image: ImageId,
    pub stream_generation: u64,
    pub width: u32,
    pub height: u32,
    pub update_rect_px: Option<RectPx>,
    pub bytes_per_row: u32,
    pub bytes: &'a [u8],
    pub color_info: ImageColorInfo,
    pub alpha_mode: AlphaMode,
}

/// Portable NV12 streaming update.
#[derive(Debug, Clone, Copy)]
pub struct RenderNv12ImageUpdate<'a> {
    pub image: ImageId,
    pub stream_generation: u64,
    pub width: u32,
    pub height: u32,
    pub update_rect_px: Option<RectPx>,
    pub y_bytes_per_row: u32,
    pub y_plane: &'a [u8],
    pub uv_bytes_per_row: u32,
    pub uv_plane: &'a [u8],
    pub color_info: ImageColorInfo,
    pub alpha_mode: AlphaMode,
}

/// Portable I420 streaming update.
#[derive(Debug, Clone, Copy)]
pub struct RenderI420ImageUpdate<'a> {
    pub image: ImageId,
    pub stream_generation: u64,
    pub width: u32,
    pub height: u32,
    pub update_rect_px: Option<RectPx>,
    pub y_bytes_per_row: u32,
    pub y_plane: &'a [u8],
    pub u_bytes_per_row: u32,
    pub u_plane: &'a [u8],
    pub v_bytes_per_row: u32,
    pub v_plane: &'a [u8],
    pub color_info: ImageColorInfo,
    pub alpha_mode: AlphaMode,
}

/// One backend-neutral streaming image update.
#[derive(Debug, Clone, Copy)]
pub enum RenderImageUpdate<'a> {
    Rgba8(RenderRgba8ImageUpdate<'a>),
    Nv12(RenderNv12ImageUpdate<'a>),
    I420(RenderI420ImageUpdate<'a>),
}

#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum RenderImageRegistrationError {
    #[error("image registration payload is invalid")]
    InvalidPayload,
    #[error("image registration is unsupported by this backend")]
    Unsupported,
    #[error("renderer resources are unavailable")]
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderImageUpdateOutcome {
    Applied { uploaded_bytes: u64 },
    Dropped(ImageUpdateDropReason),
}

/// Renderer-owned image registry without concrete texture or queue access.
pub trait RenderImageService {
    fn register_image(
        &mut self,
        request: RenderImageRegistration<'_>,
    ) -> Result<ImageId, RenderImageRegistrationError>;

    fn update_image(&mut self, update: RenderImageUpdate<'_>) -> RenderImageUpdateOutcome;

    fn unregister_image(&mut self, image: ImageId) -> bool;
}

/// Portable variable-font axis metadata published by a renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFontAxisMetadata {
    pub tag: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

/// Portable renderer font-catalog entry.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFontCatalogEntry {
    pub family: String,
    pub has_variable_axes: bool,
    pub known_variable_axes: Vec<String>,
    pub variable_axes: Vec<RenderFontAxisMetadata>,
    pub is_monospace_candidate: bool,
}

/// Renderer-owned font environment without exposing its shaping database.
pub trait RenderFontService {
    fn add_fonts(&mut self, fonts: Vec<Vec<u8>>) -> usize;

    fn set_font_families(&mut self, config: &TextFontFamilyConfig) -> bool;

    fn set_locale(&mut self, locale_bcp47: Option<&str>) -> bool;

    fn rescan_system_fonts(&mut self) -> bool;

    fn font_stack_key(&self) -> u64;

    fn catalog(&mut self) -> Vec<RenderFontCatalogEntry>;
}

/// Complete backend-neutral service port consumed by UI and host effect drivers.
pub trait RenderServicePort {
    fn ui(&mut self) -> &mut dyn UiServices;

    fn custom_effects(&mut self) -> &mut dyn CustomEffectService;

    fn images(&mut self) -> &mut dyn RenderImageService;

    fn fonts(&mut self) -> &mut dyn RenderFontService;
}

/// Headless service implementation for contract tests and renderers with no resource support.
#[derive(Debug, Default)]
pub struct NullRenderServices;

impl TextService for NullRenderServices {
    fn prepare(
        &mut self,
        _input: &TextInput,
        _constraints: TextConstraints,
    ) -> (TextBlobId, TextMetrics) {
        (
            TextBlobId::default(),
            TextMetrics {
                size: fret_core::Size::default(),
                baseline: fret_core::Px(0.0),
            },
        )
    }

    fn release(&mut self, _blob: TextBlobId) {}
}

impl PathService for NullRenderServices {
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

impl SvgService for NullRenderServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
        SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: SvgId) -> bool {
        false
    }
}

impl MaterialService for NullRenderServices {
    fn register_material(
        &mut self,
        _desc: MaterialDescriptor,
    ) -> Result<MaterialId, MaterialRegistrationError> {
        Err(MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: MaterialId) -> bool {
        false
    }
}

impl CustomEffectService for NullRenderServices {
    fn register_custom_effect_v1(
        &mut self,
        _desc: CustomEffectDescriptorV1,
    ) -> Result<EffectId, CustomEffectRegistrationError> {
        Err(CustomEffectRegistrationError::Unsupported)
    }

    fn register_custom_effect_v2(
        &mut self,
        _desc: CustomEffectDescriptorV2,
    ) -> Result<EffectId, CustomEffectRegistrationError> {
        Err(CustomEffectRegistrationError::Unsupported)
    }

    fn register_custom_effect_v3(
        &mut self,
        _desc: CustomEffectDescriptorV3,
    ) -> Result<EffectId, CustomEffectRegistrationError> {
        Err(CustomEffectRegistrationError::Unsupported)
    }

    fn unregister_custom_effect(&mut self, _id: EffectId) -> bool {
        false
    }
}

impl RenderImageService for NullRenderServices {
    fn register_image(
        &mut self,
        _request: RenderImageRegistration<'_>,
    ) -> Result<ImageId, RenderImageRegistrationError> {
        Err(RenderImageRegistrationError::Unsupported)
    }

    fn update_image(&mut self, _update: RenderImageUpdate<'_>) -> RenderImageUpdateOutcome {
        RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::Unsupported)
    }

    fn unregister_image(&mut self, _image: ImageId) -> bool {
        false
    }
}

impl RenderFontService for NullRenderServices {
    fn add_fonts(&mut self, _fonts: Vec<Vec<u8>>) -> usize {
        0
    }

    fn set_font_families(&mut self, _config: &TextFontFamilyConfig) -> bool {
        false
    }

    fn set_locale(&mut self, _locale_bcp47: Option<&str>) -> bool {
        false
    }

    fn rescan_system_fonts(&mut self) -> bool {
        false
    }

    fn font_stack_key(&self) -> u64 {
        0
    }

    fn catalog(&mut self) -> Vec<RenderFontCatalogEntry> {
        Vec::new()
    }
}

impl RenderServicePort for NullRenderServices {
    fn ui(&mut self) -> &mut dyn UiServices {
        self
    }

    fn custom_effects(&mut self) -> &mut dyn CustomEffectService {
        self
    }

    fn images(&mut self) -> &mut dyn RenderImageService {
        self
    }

    fn fonts(&mut self) -> &mut dyn RenderFontService {
        self
    }
}
