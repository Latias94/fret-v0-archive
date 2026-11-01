use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Result, ensure};
use fret_core::{AlphaMode, ImageId, RenderTargetId};
use fret_render::RenderTargetColorSpace;
use fret_render_wgpu::{
    ImageColorSpace, ImageDescriptor, RenderPerfSnapshot, RenderTargetDescriptor,
    UploadedRgba8Image, WgpuBackend,
};

use crate::report::ImageSnapshot;

pub(crate) const CYCLE_REQUESTS: u64 = 2;

pub(crate) struct Request {
    pub step: &'static str,
    pub size: (u32, u32),
    pub bytes: Vec<u8>,
}

pub(crate) fn request(sequence: u64) -> Result<Request> {
    ensure!(sequence > 0, "image request sequence starts at one");
    let green = !sequence.is_multiple_of(2);
    let size = if green { (128, 32) } else { (64, 32) };
    Ok(Request {
        step: if green {
            "replace_green_128x32"
        } else {
            "replace_red_64x32"
        },
        size,
        bytes: if green {
            [0, 255, 0, 255]
        } else {
            [255, 0, 0, 255]
        }
        .repeat((size.0 * size.1) as usize),
    })
}

struct Pending {
    input_id: u64,
    sequence: u64,
    request: Request,
}

/// Probe-local commands and code-free results, never a source of authored UI state.
pub(crate) struct Control {
    pending: Option<Pending>,
    target: Option<RenderTargetId>,
    pub latest: Option<ImageSnapshot>,
    pub released: bool,
    pub diagnostics: bool,
}

impl Control {
    pub fn new(diagnostics: bool) -> Self {
        Self {
            pending: None,
            target: None,
            latest: None,
            released: false,
            diagnostics,
        }
    }

    pub fn target(&self) -> Option<RenderTargetId> {
        self.target
    }

    pub fn queue(&mut self, input_id: u64, sequence: u64, request: Request) -> Result<()> {
        ensure!(
            input_id > 0 && sequence > 0,
            "image input and sequence must be nonzero"
        );
        ensure!(
            self.pending.is_none() && !self.released,
            "an image request is pending or released"
        );
        self.pending = Some(Pending {
            input_id,
            sequence,
            request,
        });
        Ok(())
    }
}

/// Concrete renderer resources stay in their backend owner, outside Runtime or View products.
pub(crate) struct GpuFixture {
    control: Rc<RefCell<Control>>,
    image: ImageId,
    image_texture: UploadedRgba8Image,
    target: RenderTargetId,
    _target_texture: UploadedRgba8Image,
    input_id: u64,
    sequence: u64,
    source_bytes: u64,
    upload_bytes: u64,
    baseline: Option<(u64, u64)>,
}

fn texture(inner: &WgpuBackend, size: (u32, u32), bytes: &[u8]) -> UploadedRgba8Image {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = inner
        .context()
        .device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("U26 owned image witness"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
    let view = texture.create_view(&Default::default());
    let uploaded = UploadedRgba8Image {
        texture,
        view,
        size,
        format,
        color_space: ImageColorSpace::Linear,
    };
    uploaded.write_region(&inner.context().queue, (0, 0), size, size.0 * 4, bytes);
    uploaded
}

fn descriptor(uploaded: &UploadedRgba8Image) -> ImageDescriptor {
    ImageDescriptor {
        view: uploaded.view.clone(),
        size: uploaded.size,
        format: uploaded.format,
        color_space: uploaded.color_space,
        alpha_mode: AlphaMode::Opaque,
    }
}

impl GpuFixture {
    pub fn new(inner: &mut WgpuBackend, control: Rc<RefCell<Control>>) -> Result<Self> {
        ensure!(
            control.borrow().target.is_none(),
            "image fixture was already initialized"
        );
        let image_texture = texture(inner, (64, 32), &[255, 0, 0, 255].repeat(64 * 32));
        let image = inner
            .renderer_mut()
            .register_image(descriptor(&image_texture));
        let mut quadrants = Vec::with_capacity(64 * 32 * 4);
        for y in 0..32 {
            for x in 0..64 {
                quadrants.extend_from_slice(match (x < 32, y < 16) {
                    (true, true) => &[0, 255, 255, 255],
                    (false, true) => &[255, 255, 0, 255],
                    (true, false) => &[0, 0, 255, 255],
                    (false, false) => &[255, 255, 255, 255],
                });
            }
        }
        let target_texture = texture(inner, (64, 32), &quadrants);
        let target = inner
            .renderer_mut()
            .register_render_target(RenderTargetDescriptor {
                view: target_texture.view.clone(),
                size: target_texture.size,
                format: target_texture.format,
                color_space: RenderTargetColorSpace::Linear,
                metadata: Default::default(),
            });
        control.borrow_mut().target = Some(target);
        Ok(Self {
            control,
            image,
            image_texture,
            target,
            _target_texture: target_texture,
            input_id: 0,
            sequence: 0,
            source_bytes: 0,
            upload_bytes: 0,
            baseline: None,
        })
    }

    pub fn apply_pending(&mut self, inner: &mut WgpuBackend) -> Result<bool> {
        let pending = self.control.borrow_mut().pending.take();
        let Some(Pending {
            input_id,
            sequence,
            request,
        }) = pending
        else {
            return Ok(false);
        };
        ensure!(
            self.sequence.checked_add(1) == Some(sequence),
            "image replacement sequence skipped or repeated"
        );
        let uploaded = texture(inner, request.size, &request.bytes);
        ensure!(
            inner
                .renderer_mut()
                .update_image(self.image, descriptor(&uploaded)),
            "owned unrelated ImageId became stale"
        );
        self.image_texture = uploaded;
        self.input_id = input_id;
        self.sequence = sequence;
        self.source_bytes = request.bytes.len() as u64;
        self.upload_bytes = u64::from(request.size.0 * 4) * u64::from(request.size.1);
        Ok(true)
    }

    pub fn observe(&mut self, perf: Option<&RenderPerfSnapshot>) -> Result<ImageSnapshot> {
        let diagnostics = self.control.borrow().diagnostics;
        let deltas = if diagnostics {
            let perf = perf.ok_or_else(|| anyhow::anyhow!("image diagnostics snapshot missing"))?;
            let now = (
                perf.gpu_image_registry_generation,
                perf.gpu_render_target_registry_generation,
            );
            if self.baseline.is_none() {
                ensure!(
                    self.sequence == 0,
                    "image generation baseline missed startup"
                );
            }
            let base = *self.baseline.get_or_insert(now);
            (
                Some(
                    now.0
                        .checked_sub(base.0)
                        .ok_or_else(|| anyhow::anyhow!("image registry reset"))?,
                ),
                Some(
                    now.1
                        .checked_sub(base.1)
                        .ok_or_else(|| anyhow::anyhow!("target registry reset"))?,
                ),
            )
        } else {
            (None, None)
        };
        let snapshot = ImageSnapshot {
            input_id: self.input_id,
            sequence: self.sequence,
            image_size: self.image_texture.size,
            source_bytes: self.source_bytes,
            upload_bytes: self.upload_bytes,
            image_generation_delta: deltas.0,
            target_generation_delta: deltas.1,
        };
        self.control.borrow_mut().latest = Some(snapshot);
        Ok(snapshot)
    }

    #[cfg(test)]
    pub fn image_id(&self) -> ImageId {
        self.image
    }

    #[cfg(test)]
    pub fn image_texture(&self) -> &wgpu::Texture {
        &self.image_texture.texture
    }

    pub fn release(self, inner: &mut WgpuBackend) -> Result<()> {
        ensure!(
            self.control.borrow().pending.is_none(),
            "image fixture released with a pending request"
        );
        ensure!(
            inner.renderer_mut().unregister_image(self.image),
            "unrelated ImageId was not live at release"
        );
        ensure!(
            inner.renderer_mut().unregister_render_target(self.target),
            "fixed external target was not live at release"
        );
        self.control.borrow_mut().released = true;
        Ok(())
    }
}
