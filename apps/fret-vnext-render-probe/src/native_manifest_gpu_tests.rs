//! Authored native lifecycle frames submitted to offscreen GPU targets, without OS surfaces.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::mpsc;
use std::task::Poll;

use fret_core::{
    AppWindowId, Color, Event, FrameId, KeyCode, MouseButton, Point, PointerEvent, PointerId,
    PointerType, Px, Rect, SceneOp, Size, TextBlobId,
};
use fret_host_winit::{NativeLifecycleFrameDriver, NativeLifecyclePort};
use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, RenderBackend, RenderCapabilities, RenderFrame,
    RenderFrameSource, RenderServicePort, RenderTargetColorSpace, SurfaceCoordinates,
    SurfaceMetrics, SurfaceMetricsRevision, SurfaceMetricsUpdate,
};
use fret_render_wgpu::{RenderSceneParams, RenderSceneSourceSelection, WgpuBackend, WgpuContext};
use fret_runtime::lifecycle::{
    ApplicationLifecycleBootstrap, LifecycleFinalExitOutcome,
    LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest, LifecyclePortError,
    LifecycleWindowCloseOutcome, LifecycleWindowRequest,
};
use fret_runtime::resource::ScopeKey;
use fret_ui::authoring::{ElementNode, pressable};
use fret_ui::element::{
    ContainerProps, ElementKind, LayoutStyle, Length, PressableProps, SizeStyle, TextProps,
};
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, View, ViewCx};
use slotmap::KeyData;

#[path = "native_manifest_gpu_tests/text_reference.rs"]
mod text_reference;

#[path = "native_manifest_gpu_tests/nested_overlay.rs"]
mod nested_overlay;

#[path = "native_manifest_gpu_tests/global_change.rs"]
mod global_change;

#[path = "native_manifest_gpu_tests/unrelated_image.rs"]
mod unrelated_image;

#[path = "native_manifest_gpu_tests/virtual_results.rs"]
mod virtual_results;

#[path = "native_manifest_gpu_tests/window_transfer.rs"]
mod window_transfer;

#[path = "native_manifest_gpu_tests/device_health.rs"]
mod device_health;

#[path = "native_manifest_gpu_tests/initial_device_health.rs"]
mod initial_device_health;

#[path = "native_manifest_gpu_tests/exact_mounted.rs"]
mod exact_mounted;

#[path = "native_manifest_gpu_tests/managed_validation.rs"]
mod managed_validation;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const SIZE: (u32, u32) = (320, 240);

fn configure_manifest_fixture_renderer(renderer: &mut fret_render_wgpu::Renderer) {
    static DIRECT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let direct = *DIRECT.get_or_init(
        || match std::env::var("FRET_U28_DIRECT_COMPACT_REFERENCE") {
            Ok(value) if value == "0" => false,
            Ok(value) if value == "1" => true,
            Err(std::env::VarError::NotPresent) => false,
            value => panic!("FRET_U28_DIRECT_COMPACT_REFERENCE must be 0 or 1: {value:?}"),
        },
    );
    #[cfg(feature = "scene-encoding-reference")]
    {
        assert!(!renderer.direct_compact_reference_enabled());
        if direct {
            assert!(renderer.enable_direct_compact_reference());
        }
        assert_eq!(renderer.direct_compact_reference_enabled(), direct);
    }
    #[cfg(not(feature = "scene-encoding-reference"))]
    {
        let _ = renderer;
        assert!(
            !direct,
            "direct fixture mode requires scene-encoding-reference"
        );
    }
    eprintln!("U28 UI manifest fixture direct compact reference: {direct}");
}

fn assert_manifest_fixture_encoding_route(
    renderer: &fret_render_wgpu::Renderer,
    perf: &fret_render_wgpu::RenderPerfSnapshot,
) {
    #[cfg(feature = "scene-encoding-reference")]
    {
        let boundaries = [
            perf.scene_encoding_direct_frames,
            perf.scene_encoding_full_encode_calls,
            perf.scene_encoding_context_builds,
            perf.scene_encoding_key_builds,
            perf.scene_encoding_fragment_maintenance_calls,
            perf.scene_encoding_payload_alignment_calls,
            perf.scene_encoding_reusable_stores,
        ];
        eprintln!("U28 actual UI manifest encoding boundaries: {boundaries:?}");
        if renderer.direct_compact_reference_enabled() {
            assert_eq!(boundaries, [1, 1, 0, 0, 0, 0, 0]);
            assert_eq!(perf.scene_encoding_cache_hits, 0);
            assert_eq!(perf.scene_encoding_cache_misses, 0);
            assert_eq!(perf.scene_encoding_cache_last_miss_reasons, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_entries, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_hits, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_misses, 0);
            assert_eq!(perf.scene_chunk_encoding_key_cache_context_fingerprint, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_cache_hits, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_cache_misses, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_chunks_encoded, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_entries_live, 0);
            assert_eq!(perf.scene_chunk_encoding_payload_plan_candidate_segments, 0);
            assert_eq!(
                perf.scene_chunk_encoding_payload_reassembly_dry_run_candidates,
                0
            );
            assert_eq!(perf.geometry_upload.resident_stream_candidates, 0);
            assert_eq!(perf.geometry_upload.resident_stream_hits, 0);
        } else {
            assert_eq!(boundaries[0], 0);
            assert_eq!(&boundaries[2..], &[1, 1, 1, 1, 1]);
        }
    }
    #[cfg(not(feature = "scene-encoding-reference"))]
    let _ = (renderer, perf);
}

struct PixelFrame {
    perf: fret_render_wgpu::RenderPerfSnapshot,
    image_observed: Option<crate::report::ImageSnapshot>,
    image_rgba: Option<Vec<u8>>,
    sequence: u64,
    coordinates: SurfaceCoordinates,
    metrics: SurfaceMetrics,
    rgba: Vec<u8>,
    chunk_count: usize,
    text_ops: usize,
    text_blob_ids: HashSet<TextBlobId>,
    buffers: crate::scene_buffer_tests::BufferObservation,
}

#[derive(Default)]
struct Observations {
    image_resources_released: bool,
    images_live_at_release: Option<u64>,
    render_targets_live_at_release: Option<u64>,
    frames: Vec<PixelFrame>,
    render_calls: usize,
    release_started: usize,
    release_acknowledged: usize,
    services_during_release: usize,
    targets_dropped: usize,
    renderers_dropped: usize,
    live_text_blobs: u64,
    text_blobs_live_at_release: Option<u64>,
}

struct OpaqueTarget(Rc<RefCell<Observations>>);

impl Drop for OpaqueTarget {
    fn drop(&mut self) {
        let mut observed = self.0.borrow_mut();
        assert_eq!(observed.release_acknowledged, 1);
        observed.targets_dropped += 1;
    }
}

struct RendererDropObservation(Rc<RefCell<Observations>>);

impl Drop for RendererDropObservation {
    fn drop(&mut self) {
        self.0.borrow_mut().renderers_dropped += 1;
    }
}

struct OffscreenBackend {
    unrelated_image: Option<crate::unrelated_image::GpuFixture>,
    inner: WgpuBackend,
    observed: Rc<RefCell<Observations>>,
    // Fields drop in declaration order: observe only after the owned backend/renderer drops.
    _renderer_drop_observation: RendererDropObservation,
}

struct PreparedOffscreenFrame {
    perf: fret_render_wgpu::RenderPerfSnapshot,
    image_observed: Option<crate::report::ImageSnapshot>,
    sequence: u64,
    commands: wgpu::CommandBuffer,
    validation: wgpu::ErrorScopeGuard,
    coordinates: SurfaceCoordinates,
    metrics: SurfaceMetrics,
    chunk_count: usize,
    text_ops: usize,
    text_blob_ids: HashSet<TextBlobId>,
    buffers: crate::scene_buffer_tests::BufferObservation,
}

fn submit_readback(
    context: &WgpuContext,
    surface: &wgpu::Texture,
    commands: wgpu::CommandBuffer,
    validation: wgpu::ErrorScopeGuard,
) -> Vec<u8> {
    context.queue.submit([commands]);
    let (width, height) = (surface.width(), surface.height());
    let stride = (width * 4).div_ceil(256) * 256;
    let readback = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("U18a authored native pixels"),
        size: u64::from(stride) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = context.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        surface.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(height),
            },
        },
        surface.size(),
    );
    context.queue.submit([encoder.finish()]);
    let (completed_tx, completed_rx) = mpsc::channel();
    context
        .queue
        .on_submitted_work_done(move || completed_tx.send(()).expect("completion receiver"));
    let slice = readback.slice(..);
    let (mapped_tx, mapped_rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        mapped_tx.send(result).expect("map receiver")
    });
    context
        .device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("offscreen GPU completion/readback must succeed");
    completed_rx
        .recv()
        .expect("submitted work must complete before the presentation hook returns");
    mapped_rx
        .recv()
        .expect("map callback")
        .expect("readback mapping");
    let mapped = slice.get_mapped_range();
    let rgba: Vec<u8> = mapped
        .chunks_exact(stride as usize)
        .flat_map(|row| row[..width as usize * 4].iter().copied())
        .collect();
    drop(mapped);
    readback.unmap();
    assert!(
        pollster::block_on(validation.pop()).is_none(),
        "GPU validation must succeed"
    );
    rgba
}

fn texture(device: &wgpu::Device, metrics: SurfaceMetrics) -> wgpu::Texture {
    let (width, height) = metrics.physical_size();
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("U18a native manifest offscreen output"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

// SAFETY: this test backend never reads raw target handles. Its surface owns only a texture;
// present waits for all submitted work and readback, and release drops that texture before ack.
unsafe impl RenderBackend for OffscreenBackend {
    type Surface = Option<wgpu::Texture>;
    type PreparedFrame = PreparedOffscreenFrame;
    type Error = fret_render_wgpu::WgpuBackendError;

    fn check_health(&mut self) -> Result<(), Self::Error> {
        self.inner.check_health()
    }

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities {
            chunk_manifest: true,
            ..Default::default()
        }
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        let mut observed = self.observed.borrow_mut();
        observed.live_text_blobs = self
            .inner
            .renderer()
            .text_diagnostics_snapshot(FrameId(0))
            .blobs_live;
        if observed.release_started != 0 {
            observed.services_during_release += 1;
        }
        &mut self.inner
    }

    fn create_surface(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        Ok(Some(texture(&self.inner.context().device, metrics)))
    }

    fn update_metrics(
        &mut self,
        surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        *surface = Some(texture(&self.inner.context().device, update.metrics()));
        Ok(())
    }

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        if let Some(fixture) = &mut self.unrelated_image {
            fixture
                .apply_pending(&mut self.inner)
                .expect("apply actual unrelated image replacement");
        }
        let RenderFrameSource::ChunkManifest {
            manifest,
            debug_scene,
        } = frame.source()
        else {
            panic!("authored native frames must reach the GPU through their UI-owned manifest");
        };
        assert!(debug_scene.is_none());
        assert!(!manifest.entries().is_empty());
        // The complete Window manifest includes independently authored Entity children.
        let mut ids = HashSet::new();
        let mut text_ops = 0;
        for entry in manifest.entries() {
            let chunk = entry.chunk();
            assert!(chunk.closure().scope_unsupported_reasons().is_empty());
            let count = chunk
                .ops()
                .iter()
                .filter(|op| matches!(op, SceneOp::Text { .. }))
                .count();
            assert_eq!(count, chunk.text_blob_ids().len());
            text_ops += count;
            ids.extend(chunk.text_blob_ids().iter().copied());
        }
        assert!(!ids.is_empty());
        let live_text_blobs = self
            .inner
            .renderer()
            .text_diagnostics_snapshot(FrameId(frame.frame_id().get()))
            .blobs_live;
        assert!(live_text_blobs >= ids.len() as u64);

        let device = self.inner.context().device.clone();
        let queue = self.inner.context().queue.clone();
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let surface = surface.as_ref().expect("live offscreen target");
        let (width, height) = frame.metrics().physical_size();
        assert_eq!((surface.width(), surface.height()), (width, height));
        // A visible sentinel prevents a missing clear/render from passing on zeroed storage.
        queue.write_texture(
            surface.as_image_copy(),
            &[255, 0, 255, 255].repeat((width * height) as usize),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            surface.size(),
        );
        let view = surface.create_view(&Default::default());
        let clear = frame.clear();
        let commands = self.inner.renderer_mut().render_scene(
            &device,
            &queue,
            RenderSceneParams {
                format: FORMAT,
                target_view: &view,
                source: RenderSceneSourceSelection::chunk_manifest(manifest, None),
                clear: fret_render_wgpu::ClearColor(wgpu::Color {
                    r: f64::from(clear.red),
                    g: f64::from(clear.green),
                    b: f64::from(clear.blue),
                    a: f64::from(clear.alpha),
                }),
                scale_factor: frame.metrics().scale_factor() as f32,
                viewport_size: (width, height),
            },
        );
        let perf = self
            .inner
            .renderer_mut()
            .take_last_frame_perf_snapshot()
            .expect("required renderer work counters");
        assert_manifest_fixture_encoding_route(self.inner.renderer(), &perf);
        assert_eq!(perf.render_scene_source_chunk_manifest_frames, 1);
        assert_eq!(perf.render_scene_source_flat_compat_frames, 0);
        assert!(perf.text_draw_calls > 0);
        assert_eq!(perf.text_scene_resource_missing_glyph_resources, 0);
        let image_observed = self.unrelated_image.as_mut().map(|fixture| {
            fixture
                .observe(Some(&perf))
                .expect("actual image and fixed-target registry observations")
        });
        assert_eq!(
            self.inner
                .renderer()
                .text_diagnostics_snapshot(FrameId(frame.frame_id().get()))
                .frame_missing_glyphs,
            0,
            "authored text must resolve real glyphs before its pixel oracle is evaluated"
        );
        let mut observed = self.observed.borrow_mut();
        observed.render_calls += 1;
        observed.live_text_blobs = live_text_blobs;
        Ok(PreparedOffscreenFrame {
            perf,
            image_observed,
            sequence: frame.frame_id().get(),
            commands,
            validation,
            coordinates: frame.coordinates(),
            metrics: frame.metrics(),
            chunk_count: manifest.entries().len(),
            text_ops,
            text_blob_ids: ids,
            buffers: crate::scene_buffer_tests::BufferObservation::capture(manifest),
        })
    }

    fn present(
        &mut self,
        surface: &mut Self::Surface,
        prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        let rgba = submit_readback(
            self.inner.context(),
            surface.as_ref().expect("live offscreen target"),
            prepared.commands,
            prepared.validation,
        );
        let image_rgba = self.unrelated_image.as_ref().map(|fixture| {
            // Copy the actual source texture after UI completion, without another Renderer call.
            let context = self.inner.context();
            let encoder = context.device.create_command_encoder(&Default::default());
            let validation = context
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            submit_readback(
                context,
                fixture.image_texture(),
                encoder.finish(),
                validation,
            )
        });
        self.observed.borrow_mut().frames.push(PixelFrame {
            perf: prepared.perf,
            image_observed: prepared.image_observed,
            image_rgba,
            sequence: prepared.sequence,
            coordinates: prepared.coordinates,
            metrics: prepared.metrics,
            rgba,
            chunk_count: prepared.chunk_count,
            text_ops: prepared.text_ops,
            text_blob_ids: prepared.text_blob_ids,
            buffers: prepared.buffers,
        });
        Ok(())
    }

    fn discard(&mut self, _prepared: Self::PreparedFrame) {}

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        self.inner.classify_error(error)
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        if let Some(fixture) = self.unrelated_image.take() {
            fixture
                .release(&mut self.inner)
                .expect("explicit image and fixed-target unregister");
            self.observed.borrow_mut().image_resources_released = true;
        }
        let mut observed = self.observed.borrow_mut();
        assert_eq!(observed.release_started, 0);
        assert_eq!(
            observed.render_calls,
            observed.frames.len(),
            "all offscreen submissions must complete"
        );
        assert!(
            self.inner
                .renderer()
                .text_diagnostics_snapshot(FrameId(0))
                .blobs_live
                > 0
        );
        observed.release_started += 1;
        Ok(())
    }

    fn poll_release(&mut self, surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        let live_text_blobs = self
            .inner
            .renderer()
            .text_diagnostics_snapshot(FrameId(0))
            .blobs_live;
        assert_eq!(
            live_text_blobs, 0,
            "retire UI resources while the real renderer remains alive"
        );
        let mut observed = self.observed.borrow_mut();
        observed.live_text_blobs = live_text_blobs;
        if observed.image_resources_released {
            let perf = self
                .inner
                .renderer_mut()
                .take_perf_snapshot()
                .expect("resource release owner diagnostics");
            observed.images_live_at_release = Some(perf.gpu_images_live);
            observed.render_targets_live_at_release = Some(perf.gpu_render_targets_live);
        }
        observed.text_blobs_live_at_release = Some(live_text_blobs);
        assert_eq!(observed.release_started, 1);
        assert!(observed.services_during_release > 0);
        assert!(
            surface.take().is_some(),
            "drop the texture before acknowledging release"
        );
        observed.release_acknowledged += 1;
        Poll::Ready(Ok(()))
    }
}

fn fixed(width: f32, height: f32) -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Px(Px(width)),
            height: Length::Px(Px(height)),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn container(color: Color, width: f32, height: f32) -> ElementNode {
    ElementNode::new(ElementKind::Container(ContainerProps {
        background: Some(color),
        layout: fixed(width, height),
        ..Default::default()
    }))
}

struct WindowRoot {
    base: Color,
    child: Color,
    text: &'static str,
    overlay_text: &'static str,
    text_color: Color,
    open: bool,
}

impl View for WindowRoot {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let trigger = container(self.base, 320.0, 240.0).child(
            pressable(PressableProps {
                layout: fixed(280.0, 80.0),
                ..Default::default()
            })
            .on_activate(cx.listener(|view, _, _| {
                view.open = true;
                Ok(ActivateOutcome::none())
            }))
            .child(container(self.child, 280.0, 80.0).child(TextProps {
                color: Some(self.text_color),
                ..TextProps::new(self.text)
            })),
        );
        fret_ui::authoring::overlay::publication_overlay(
            self.open,
            trigger,
            container(
                Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.5,
                },
                320.0,
                240.0,
            ),
            container(Color::from_srgb_hex_rgb(0xffff00), 80.0, 40.0).child(TextProps {
                color: Some(self.text_color),
                ..TextProps::new(self.overlay_text)
            }),
        )
        .on_dismiss(cx.listener(|view, _, _| {
            view.open = false;
            Ok(ActivateOutcome::none())
        }))
    }
}

fn pixel(frame: &PixelFrame, x: u32, y: u32) -> [u8; 4] {
    let scale = frame.metrics.scale_factor() as u32;
    let offset = ((y * scale * frame.metrics.physical_size().0 + x * scale) * 4) as usize;
    frame.rgba[offset..offset + 4].try_into().unwrap()
}

fn assert_pixels(observed: &Observations, open: bool, base: [u8; 4], child: [u8; 4]) {
    let frame = observed.frames.last().expect("GPU pixels");
    assert_eq!(frame.chunk_count, 1, "the original fixture owns one chunk");
    let channel = |color: [u8; 4]| color.map(|value| if value == 255 { 188 } else { 0 });
    for (x, y, expected) in [(300, 200, base), (240, 60, child)] {
        let mut expected = if open { channel(expected) } else { expected };
        expected[3] = 255;
        let p = pixel(frame, x, y);
        assert!(
            p.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
            "base/child sample ({x},{y}): {p:?} expected {expected:?}"
        );
    }
    assert_eq!(frame.text_ops, if open { 2 } else { 1 });
    if open {
        assert_eq!(
            pixel(frame, 40, 30),
            [255, 255, 0, 255],
            "overlay content follows backdrop"
        );
        assert!(
            (2..30).any(|x| (2..24).any(|y| {
                let p = pixel(frame, x, y);
                p[0] > 200 && p[1] > 200 && p[2] > 100
            })),
            "the overlay's own glyph must draw over its yellow background"
        );
    } else {
        assert_eq!(
            pixel(frame, 40, 30),
            child,
            "closing restores the base child"
        );
    }
    assert!(
        (90..250).any(|x| (2..24).any(|y| {
            let p = pixel(frame, x, y);
            p[0] > 60 && p[1] > 60 && p[2] > 60
        })),
        "real shaped base text remains visible beyond the overlay"
    );
}

#[test]
#[ignore = "manual required-adapter authored native manifest pixels; offscreen GPU, no OS surface"]
fn native_manifest_two_windows_overlay_scale_and_close_submit_real_offscreen_pixels() {
    run_native_manifest_two_windows(false);
}

#[test]
#[ignore = "manual required-adapter shared-device native manifest pixels; offscreen GPU, no OS surface"]
fn native_manifest_two_windows_shared_device_isolates_text_and_close_with_real_offscreen_pixels() {
    run_native_manifest_two_windows(true);
}

fn required_hardware_context() -> WgpuContext {
    let context = pollster::block_on(WgpuContext::new()).expect("required hardware adapter");
    let info = context.adapter.get_info();
    assert!(matches!(
        info.device_type,
        wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
    ));
    #[cfg(target_os = "macos")]
    assert_eq!(info.backend, wgpu::Backend::Metal);
    eprintln!("authored native offscreen adapter: {info:?}");
    context
}

fn assert_unchanged_second_window(observed: &Observations, expected_frames: usize) {
    assert_eq!(observed.frames.len(), expected_frames);
    assert_eq!(observed.render_calls, expected_frames);
    assert_eq!(observed.release_started, 0);
    assert_eq!(observed.release_acknowledged, 0);
    assert_eq!(observed.targets_dropped, 0);
    assert_eq!(observed.renderers_dropped, 0);
    assert!(observed.live_text_blobs > 0);
    let initial = &observed.frames[0];
    let current = observed.frames.last().unwrap();
    assert_eq!(current.coordinates, initial.coordinates);
    assert_eq!(current.metrics, initial.metrics);
    assert_eq!(current.text_blob_ids, initial.text_blob_ids);
    assert_eq!(
        current.rgba, initial.rgba,
        "a new, uninteracted B submission must preserve every initial RGBA byte"
    );
}

fn run_native_manifest_two_windows(shared_device: bool) {
    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let observations: [_; 2] =
        std::array::from_fn(|_| Rc::new(RefCell::new(Observations::default())));
    let ids = [1u64, 2].map(|raw| AppWindowId::from(KeyData::from_ffi((1 << 32) | raw)));
    let contexts = if shared_device {
        let first = required_hardware_context();
        // Clone handles from exactly one device request; each backend still constructs a renderer.
        let second = first.clone();
        assert_eq!(first.device, second.device);
        assert_eq!(first.queue, second.queue);
        [first, second]
    } else {
        [required_hardware_context(), required_hardware_context()]
    };
    let backends = contexts.map(WgpuBackend::from_context);
    if shared_device {
        assert!(!std::ptr::eq(
            backends[0].renderer(),
            backends[1].renderer()
        ));
    }
    let mut port = NativeLifecyclePort::new();
    for ((id, observed), mut inner) in ids.into_iter().zip(&observations).zip(backends) {
        configure_manifest_fixture_renderer(inner.renderer_mut());
        crate::font_environment::configure(inner.renderer_mut()).expect("fixed bundled fonts");
        inner.renderer_mut().set_perf_enabled(true);
        port.register_opaque(
            id,
            OpaqueTarget(Rc::clone(observed)),
            SurfaceMetrics::initial(SIZE.0, SIZE.1),
            OffscreenBackend {
                inner,
                observed: Rc::clone(observed),
                unrelated_image: None,
                _renderer_drop_observation: RendererDropObservation(Rc::clone(observed)),
            },
        )
        .unwrap_or_else(|_| panic!("register exact offscreen target"));
        port.bind_registered_target(id)
            .unwrap_or_else(|_| panic!("bind exact offscreen target"));
    }
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach UI"));
    let roots = [(0xff0000, 0x0000ff), (0x00ff00, 0xff0000)];
    let requests = ids
        .into_iter()
        .zip(roots)
        .enumerate()
        .map(|(index, (id, (base, child)))| {
            let (text, overlay_text, text_color) = if shared_device && index == 1 {
                ("WWWWWWWWWWWWWWWWWWWW", "W", 0xffffc0)
            } else {
                ("MMMMMMMMMMMMMMMMMMMM", "M", 0xffffff)
            };
            LifecycleInitialWindowRequest::new(
                LifecycleWindowRequest::new(
                    id,
                    ScopeKey::from_u128(0x18a0_1000 + index as u128),
                    "authored native offscreen",
                    None,
                ),
                WindowRoot {
                    base: Color::from_srgb_hex_rgb(base),
                    child: Color::from_srgb_hex_rgb(child),
                    text,
                    overlay_text,
                    text_color: Color::from_srgb_hex_rgb(text_color),
                    open: false,
                },
            )
        })
        .collect();
    let opened = lifecycle.open_initial_window_batch(requests, |cx| {
        let mut members = Vec::new();
        for index in 0..2 {
            let window = cx.window(index).unwrap();
            let root = cx.take_root(index).unwrap();
            members.push(InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
                "native-offscreen",
                root,
            ));
        }
        let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
        port.ui_mut()
            .publish_initial_window_batch(authorization, members)
            .into_lifecycle_outcome(|_| LifecyclePortError::new(0x18a0_1000))
    });
    let windows = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => windows,
        _ => panic!("both authored Windows must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    for &window in &windows {
        frames
            .drive_window(&mut lifecycle, window)
            .expect("initial authored pixels");
    }
    let colors = [
        ([255, 0, 0, 255], [0, 0, 255, 255]),
        ([0, 255, 0, 255], [255, 0, 0, 255]),
    ];
    for (o, (base, child)) in observations.iter().zip(colors) {
        assert_pixels(&o.borrow(), false, base, child);
    }
    assert_ne!(
        observations[0].borrow().frames[0].coordinates.target(),
        observations[1].borrow().frames[0].coordinates.target()
    );
    if shared_device {
        let first = observations[0].borrow();
        let second = observations[1].borrow();
        let a = &first.frames[0];
        let b = &second.frames[0];
        let collisions: HashSet<_> = a
            .text_blob_ids
            .intersection(&b.text_blob_ids)
            .copied()
            .collect();
        eprintln!(
            "shared-device actual manifest TextBlobIds: A={:?}, B={:?}, collisions={collisions:?}",
            a.text_blob_ids, b.text_blob_ids
        );
        assert!(
            !collisions.is_empty(),
            "required real cross-renderer TextBlobId collision; never fabricate manifest IDs"
        );
        // Green is zero in both child backgrounds and 255 in both inks. Require visible ink
        // in one Window where the other's glyph footprint is empty, beyond a mere tint change.
        assert!(
            (2..250).any(|x| (2..24).any(|y| {
                let a = pixel(a, x, y)[1];
                let b = pixel(b, x, y)[1];
                (a > 200 && b == 0) || (b > 200 && a == 0)
            })),
            "M and W glyph footprints must visibly differ"
        );
        assert!(
            (90..250).any(|x| (2..24).any(|y| {
                let [r, g, b, alpha] = pixel(b, x, y);
                r > 200 && g > 200 && b > 100 && g.saturating_sub(b) > 20 && alpha == 255
            })),
            "B's W glyph must carry its own pale-yellow ink over its red child"
        );
        assert_unchanged_second_window(&second, 1);
    }

    let click = |frames: &mut NativeLifecycleFrameDriver, window| {
        let position = Point::new(Px(120.0), Px(60.0));
        for event in [
            PointerEvent::Down {
                pointer_id: PointerId(1),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_type: PointerType::Mouse,
            },
            PointerEvent::Up {
                pointer_id: PointerId(1),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_type: PointerType::Mouse,
            },
        ] {
            frames.enqueue_window_event(window, Event::Pointer(event));
        }
    };
    click(&mut frames, windows[0]);
    frames
        .drive_window(&mut lifecycle, windows[0])
        .expect("open first overlay");
    assert_pixels(&observations[0].borrow(), true, colors[0].0, colors[0].1);
    frames
        .drive_window(&mut lifecycle, windows[1])
        .expect("other Window remains current");
    assert_pixels(&observations[1].borrow(), false, colors[1].0, colors[1].1);
    assert_eq!(
        observations[1].borrow().frames[0].rgba,
        observations[1].borrow().frames[1].rgba,
        "another Window's overlay cannot change this unchanged frame"
    );
    if shared_device {
        assert_unchanged_second_window(&observations[1].borrow(), 2);
    }
    let scaled = SurfaceMetrics::new(
        SurfaceMetricsRevision::new(2).unwrap(),
        640,
        480,
        2.0,
        RenderTargetColorSpace::Srgb,
        true,
    )
    .unwrap();
    lifecycle
        .with_window_target(windows[0], |_, target| {
            target.renderer_mut().update_metrics(scaled).unwrap()
        })
        .unwrap();
    frames.enqueue_window_event(windows[0], Event::WindowScaleFactorChanged(2.0));
    frames
        .drive_window(&mut lifecycle, windows[0])
        .expect("scaled open overlay");
    assert_eq!(
        observations[0].borrow().frames.last().unwrap().metrics,
        scaled
    );
    assert_pixels(&observations[0].borrow(), true, colors[0].0, colors[0].1);
    if shared_device {
        frames
            .drive_window(&mut lifecycle, windows[1])
            .expect("uninteracted B submits after A scales on their shared device");
        let second = observations[1].borrow();
        assert_pixels(&second, false, colors[1].0, colors[1].1);
        assert_unchanged_second_window(&second, 3);
    }
    frames.enqueue_window_event(
        windows[0],
        Event::KeyDown {
            key: KeyCode::Escape,
            modifiers: Default::default(),
            repeat: false,
        },
    );
    frames
        .drive_window(&mut lifecycle, windows[0])
        .expect("dismiss scaled overlay");
    assert_pixels(&observations[0].borrow(), false, colors[0].0, colors[0].1);
    if shared_device {
        // Sample B's real renderer immediately around A's retirement through its existing port.
        lifecycle
            .with_window_target(windows[1], |_, target| {
                let _ = target.renderer_mut().services();
            })
            .expect("B services remain live before A closes");
        assert_unchanged_second_window(&observations[1].borrow(), 3);
    }
    assert!(matches!(
        lifecycle.close_window(windows[0]),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert_eq!(observations[0].borrow().targets_dropped, 1);
    assert_eq!(observations[1].borrow().release_started, 0);
    if shared_device {
        let first = observations[0].borrow();
        assert_eq!(first.release_started, 1);
        assert_eq!(first.release_acknowledged, 1);
        assert_eq!(first.text_blobs_live_at_release, Some(0));
        assert_eq!(first.live_text_blobs, 0);
        assert_eq!(first.renderers_dropped, 1);
        drop(first);
        lifecycle
            .with_window_target(windows[1], |_, target| {
                let _ = target.renderer_mut().services();
            })
            .expect("B services remain live after A's renderer is destroyed");
        assert_unchanged_second_window(&observations[1].borrow(), 3);
        frames
            .drive_window(&mut lifecycle, windows[1])
            .expect("uninteracted B submits and reads back after A's renderer is destroyed");
        let second = observations[1].borrow();
        assert_pixels(&second, false, colors[1].0, colors[1].1);
        assert_unchanged_second_window(&second, 4);
    }
    click(&mut frames, windows[1]);
    frames
        .drive_window(&mut lifecycle, windows[1])
        .expect("second Window still renders after first closes");
    assert_pixels(&observations[1].borrow(), true, colors[1].0, colors[1].1);
    if shared_device {
        let first = observations[0].borrow();
        let second = observations[1].borrow();
        let a = &first.frames[1];
        let b = second.frames.last().unwrap();
        // The overlay backgrounds are both yellow (blue=0); its independently shaped W must
        // still differ from A's retired M after a new submission on the surviving renderer.
        assert!(
            (2..30).any(|x| (2..24).any(|y| {
                let a = pixel(a, x, y)[2];
                let b = pixel(b, x, y)[2];
                (a > 100 && b == 0) || (b > 100 && a == 0)
            })),
            "B's new overlay must draw its own W after A's M renderer is destroyed"
        );
    }
    assert_eq!(
        observations[1]
            .borrow()
            .frames
            .last()
            .unwrap()
            .metrics
            .scale_factor(),
        1.0
    );
    assert!(matches!(
        lifecycle.close_window(windows[1]),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(!lifecycle.recovery_requested());
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    let expected_frames = [4, if shared_device { 5 } else { 3 }];
    for (observed, expected_frames) in observations.iter().zip(expected_frames) {
        let observed = observed.borrow();
        assert_eq!(observed.frames.len(), expected_frames);
        assert!(
            observed
                .frames
                .iter()
                .all(|frame| { frame.coordinates == observed.frames[0].coordinates }),
            "metrics and other-Window close preserve this exact target/binding"
        );
        assert_eq!(observed.release_acknowledged, 1);
        assert_eq!(observed.targets_dropped, 1);
        assert_eq!(observed.render_calls, observed.frames.len());
        if shared_device {
            assert_eq!(observed.text_blobs_live_at_release, Some(0));
            assert_eq!(observed.live_text_blobs, 0);
            assert_eq!(observed.renderers_dropped, 1);
        }
    }
    let devices = if shared_device {
        "one shared wgpu device/queue, independent renderers"
    } else {
        "separate wgpu devices"
    };
    println!(
        "authored native manifests: two logical Windows with {devices}, real text/chrome/overlay pixels, 1x->2x metrics, close isolation, GPU queue completion/readback and zero renderer blobs before release; offscreen targets only, no OS surface/native presentation, shared atlas, in-flight retirement, recovery or full-memory proof (present waits for completion)"
    );
}

#[test]
#[ignore = "manual required-adapter scroll-results pixels; offscreen GPU, no OS surface"]
fn native_manifest_scroll_results_wheel_clips_and_restores_real_offscreen_pixels() {
    use crate::workload::{Workbench, WorkloadSignals};
    use fret_ui::ScrollHandle;

    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let observed = Rc::new(RefCell::new(Observations::default()));
    let handle = ScrollHandle::default();
    let signals = Rc::new(WorkloadSignals {
        results_scroll: Some(handle.clone()),
        // The existing target is 320x240: controls occupy 80px, viewport ends at 192px.
        results_viewport_height: 112.0,
        ..Default::default()
    });
    let id = AppWindowId::from(KeyData::from_ffi((1 << 32) | 26));
    let mut inner = WgpuBackend::from_context(required_hardware_context());
    configure_manifest_fixture_renderer(inner.renderer_mut());
    crate::font_environment::configure(inner.renderer_mut()).expect("fixed bundled fonts");
    inner.renderer_mut().set_perf_enabled(true);
    let mut port = NativeLifecyclePort::new();
    port.register_opaque(
        id,
        OpaqueTarget(Rc::clone(&observed)),
        SurfaceMetrics::initial(SIZE.0, SIZE.1),
        OffscreenBackend {
            inner,
            observed: Rc::clone(&observed),
            unrelated_image: None,
            _renderer_drop_observation: RendererDropObservation(Rc::clone(&observed)),
        },
    )
    .unwrap_or_else(|_| panic!("register scroll offscreen target"));
    port.bind_registered_target(id)
        .unwrap_or_else(|_| panic!("bind scroll offscreen target"));
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach scroll UI"));
    let opened = lifecycle.open_initial_window_batch(
        vec![LifecycleInitialWindowRequest::new(
            LifecycleWindowRequest::new(
                id,
                ScopeKey::from_u128(0x26_5c01),
                "scroll offscreen",
                None,
            ),
            Workbench {
                rows: 32,
                signals: Rc::clone(&signals),
                panel: None,
                overlay_panel: None,
                global_panel: None,
                virtual_panel: None,
                scene_revision: 0,
                draft: String::new(),
            },
        )],
        |cx| {
            let window = cx.window(0).expect("staged scroll Window");
            let root = cx.take_root(0).expect("staged Workbench");
            let members = vec![InitialWindowUiBatchMember::new(
                window.platform_window(),
                Rect::new(Point::default(), Size::new(Px(320.0), Px(240.0))),
                "scroll-offscreen",
                root,
            )];
            let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
            port.ui_mut()
                .publish_initial_window_batch(authorization, members)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_5c01))
        },
    );
    let window = match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("scroll Workbench must commit"),
    };
    let mut frames = NativeLifecycleFrameDriver::default();
    frames
        .drive_window(&mut lifecycle, window)
        .expect("initial scroll pixels");
    let position = Point::new(Px(20.0), Px(20.0));
    for event in [
        PointerEvent::Down {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        },
        PointerEvent::Up {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        },
    ] {
        frames.enqueue_window_event(window, Event::Pointer(event));
    }
    frames
        .drive_window(&mut lifecycle, window)
        .expect("create real local panel");
    assert!(signals.panel_created.get());
    let initial = crate::report::ScrollSnapshot::capture(&handle);
    assert!(
        initial.is_scrollable(),
        "real computed extents: {initial:?}"
    );
    assert_eq!(initial.offset, (0.0, 0.0));
    assert!((initial.viewport_size.1 - 112.0).abs() <= 0.01);
    assert!((initial.content_size.1 - 704.0).abs() <= 0.01);
    let assert_color = |frame: &PixelFrame, x, y, expected: [u8; 4]| {
        // Match the documented linear 8-bit intermediate before the final sRGB blit.
        // See fret-render-wgpu/tests/output_srgb_transfer_conformance.rs.
        let linear = Color::from_srgb_hex_rgb(u32::from_be_bytes([
            0,
            expected[0],
            expected[1],
            expected[2],
        ]));
        let quantized = Color {
            r: (linear.r * 255.0).round() / 255.0,
            g: (linear.g * 255.0).round() / 255.0,
            b: (linear.b * 255.0).round() / 255.0,
            a: 1.0,
        };
        let [_, r, g, b] = quantized.to_srgb_hex_rgb().to_be_bytes();
        let expected = [r, g, b, expected[3]];
        let actual = pixel(frame, x, y);
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(&a, b)| a.abs_diff(b) <= 1),
            "scroll sample ({x},{y}): {actual:?}, expected {expected:?}"
        );
    };
    {
        let o = observed.borrow();
        let first = &o.frames[1];
        assert_eq!(o.frames[0].chunk_count, 1, "initial Workbench chunk");
        assert_eq!(
            first.chunk_count, 1,
            "the complete Window chunk includes the independent panel"
        );
        // x=280 is beyond the label ink; y=96 is inside row zero, away from boundaries.
        assert_color(first, 280, 96, [0x22, 0x29, 0x36, 255]);
        for (x, y) in [(280, 30), (280, 76), (280, 200), (280, 220)] {
            assert_color(first, x, y, [0x17, 0x1b, 0x24, 255]);
        }
        assert!(
            (2..240).any(|x| (82..98).any(|y| {
                let p = pixel(first, x, y);
                p[1] > 100 && p[1] > p[0]
            })),
            "nonempty shaped row text must reach real pixels"
        );
    }
    for (delta_y, expected_y) in [(-64.0, 64.0), (64.0, 0.0)] {
        let before = crate::report::ScrollSnapshot::capture(&handle);
        frames.enqueue_window_event(
            window,
            Event::Pointer(PointerEvent::Wheel {
                pointer_id: PointerId(1),
                position: Point::new(Px(20.0), Px(120.0)),
                delta: Point::new(Px(0.0), Px(delta_y)),
                modifiers: Default::default(),
                pointer_type: PointerType::Mouse,
            }),
        );
        let frame = frames
            .drive_window(&mut lifecycle, window)
            .expect("wheel GPU frame");
        let current = crate::report::ScrollSnapshot::capture(&handle);
        assert!(frame.report().input_progress());
        assert!(frame.report().render_progress() && frame.report().present_progress());
        assert_eq!(frames.pending_input_count(window), 0);
        assert_eq!(current.revision, before.revision + 1);
        assert!((current.offset.1 - expected_y).abs() <= 0.01);
        assert_eq!(current.viewport_size, initial.viewport_size);
        assert_eq!(current.content_size, initial.content_size);
        assert_eq!(signals.local_updates.get(), 0);
        assert_eq!(signals.scene_updates.get(), 0);
        let o = observed.borrow();
        let first = &o.frames[1];
        let current = o.frames.last().unwrap();
        assert_eq!(current.coordinates, first.coordinates);
        assert_eq!(current.metrics, first.metrics);
        assert_eq!(current.chunk_count, 1);
        assert!(current.text_ops > 0 && !current.text_blob_ids.is_empty());
        for (x, y) in [(280, 30), (280, 76), (280, 200), (280, 220)] {
            assert_eq!(
                pixel(current, x, y),
                pixel(first, x, y),
                "fixed chrome and clipping"
            );
        }
        // Entire chrome and below-viewport bands must stay fixed, including their text.
        let stride = SIZE.0 as usize * 4;
        assert_eq!(&current.rgba[..80 * stride], &first.rgba[..80 * stride]);
        assert_eq!(&current.rgba[192 * stride..], &first.rgba[192 * stride..]);
        if expected_y > 0.0 {
            // 16px within the viewport + 64px offset lands in row three (odd).
            assert_color(current, 280, 96, [0x29, 0x31, 0x40, 255]);
            assert_ne!(pixel(current, 280, 96), pixel(first, 280, 96));
            // This interior overlap maps initial y=148..188 to scrolled y=84..124.
            // Compare real glyph pixels at the exact integer translation, including AA.
            let is_ink = |p: [u8; 4]| p[1] > 100 && p[1] > p[0];
            let mut reference_ink = 0;
            let mut moved_ink = 0;
            for y in 84..124 {
                for x in 2..240 {
                    let reference = pixel(first, x, y + 64);
                    let actual = pixel(current, x, y);
                    assert_eq!(actual, reference, "64px row translation at ({x},{y})");
                    reference_ink += usize::from(is_ink(reference));
                    moved_ink += usize::from(is_ink(reference) != is_ink(pixel(first, x, y)));
                }
            }
            assert!(
                reference_ink > 0,
                "the translated crop must contain real glyph ink"
            );
            assert!(moved_ink > 0, "the crop must reject unshifted glyphs");
        } else {
            assert_eq!(
                current.rgba, first.rgba,
                "scrolling back restores every initial pixel"
            );
        }
    }
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(!lifecycle.recovery_requested());
    let mut exit = lifecycle.begin_final_exit();
    assert!(matches!(exit.poll(), LifecycleFinalExitOutcome::Exited));
    let o = observed.borrow();
    assert_eq!(o.frames.len(), 4);
    assert_eq!(o.render_calls, 4);
    assert_eq!(o.release_started, 1);
    assert_eq!(o.release_acknowledged, 1);
    assert_eq!(o.targets_dropped, 1);
    assert_eq!(o.renderers_dropped, 1);
    assert_eq!(o.text_blobs_live_at_release, Some(0));
    println!(
        "scroll-results: authored Workbench, real wheel, bounded clipping, fixed chrome, row pixels and exact scroll-back; hardware GPU completion/readback only, no OS surface or performance verdict"
    );
}

#[test]
#[ignore = "manual required-hardware connected text glyph pixels; offscreen GPU, no OS surface"]
fn native_manifest_connected_text_mirror_and_independent_preedit_submit_real_offscreen_pixels() {
    run_connected_text_pixels(false);
}

#[test]
#[ignore = "manual required-hardware fixed typing/IME Unicode pixels; offscreen GPU, no OS surface"]
fn native_manifest_fixed_typing_ime_cycles_submit_unicode_mirror_and_preedit_pixels() {
    run_connected_text_pixels(true);
}

fn run_connected_text_pixels(typing_cycles: bool) {
    // Keep all literal bands away from the viewport edge, with the same tuple in both Windows.
    const SIZE: (u32, u32) = (320, 280);
    use fret_core::ImeEvent;
    use fret_runtime::lifecycle::{
        ApplicationLifecycle, LifecycleExtensionOperationOutcome, LifecycleWindowId,
    };

    use crate::workload::{Workbench, WorkloadSignals, connected_panel_publication, fixed_height};

    // The literal oracle has no connection to Workbench signals or its edit listener. Its three
    // fixed-height rows use the mirror's typography, ink, background, width and integer origin.
    struct MirrorOracle {
        strings: &'static [&'static str],
    }

    impl View for MirrorOracle {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let strings = self.strings;
            fret_ui_primitives::container()
                .fill()
                .background(Color::from_srgb_hex_rgb(0x171b24))
                .child(
                    fret_ui_primitives::column()
                        .fill()
                        .child(fret_ui_primitives::container().layout(fixed_height(120.0)))
                        .keyed_children(strings.iter().enumerate().map(|(index, value)| {
                            (
                                index as u64,
                                fret_ui_primitives::text(*value)
                                    .layout(fixed_height(40.0))
                                    .color(Color::from_srgb_hex_rgb(0x3dbb99)),
                            )
                        })),
                )
        }
    }

    fn open<V: View>(
        lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<OffscreenBackend>>,
        id: AppWindowId,
        scope: u128,
        root: V,
    ) -> LifecycleWindowId {
        let opened = lifecycle.open_initial_window_batch(
            vec![LifecycleInitialWindowRequest::new(
                LifecycleWindowRequest::new(
                    id,
                    ScopeKey::from_u128(scope),
                    "connected text offscreen",
                    None,
                ),
                root,
            )],
            |cx| {
                let window = cx.window(0).expect("staged connected text Window");
                let root = cx.take_root(0).expect("staged connected text root");
                let members = vec![InitialWindowUiBatchMember::new(
                    window.platform_window(),
                    Rect::new(
                        Point::default(),
                        Size::new(Px(SIZE.0 as f32), Px(SIZE.1 as f32)),
                    ),
                    "connected-text-offscreen",
                    root,
                )];
                let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
                port.ui_mut()
                    .publish_initial_window_batch(authorization, members)
                    .into_lifecycle_outcome(|_| LifecyclePortError::new(0x267e_0020))
            },
        );
        match opened {
            LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
                assert_eq!(windows.len(), 1);
                windows[0]
            }
            _ => panic!("the connected text root must commit"),
        }
    }

    assert_eq!(std::env::var("FRET_TEXT_SYSTEM_FONTS").as_deref(), Ok("0"));
    assert_eq!(
        std::env::var("FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES").as_deref(),
        Ok("0")
    );
    let observations: [_; 2] =
        std::array::from_fn(|_| Rc::new(RefCell::new(Observations::default())));
    let ids = [27u64, 28].map(|raw| AppWindowId::from(KeyData::from_ffi((1 << 32) | raw)));
    let first = required_hardware_context();
    let literal_fields = if typing_cycles {
        text_reference::frames(&first, SIZE)
    } else {
        Vec::new()
    };
    let second = first.clone();
    let mut port = NativeLifecyclePort::new();
    for ((id, observed), context) in ids.into_iter().zip(&observations).zip([first, second]) {
        let mut inner = WgpuBackend::from_context(context);
        configure_manifest_fixture_renderer(inner.renderer_mut());
        crate::font_environment::configure(inner.renderer_mut()).expect("fixed bundled fonts");
        inner.renderer_mut().set_perf_enabled(true);
        port.register_opaque(
            id,
            OpaqueTarget(Rc::clone(observed)),
            SurfaceMetrics::initial(SIZE.0, SIZE.1),
            OffscreenBackend {
                inner,
                observed: Rc::clone(observed),
                unrelated_image: None,
                _renderer_drop_observation: RendererDropObservation(Rc::clone(observed)),
            },
        )
        .unwrap_or_else(|_| panic!("register connected text offscreen target"));
        port.bind_registered_target(id)
            .unwrap_or_else(|_| panic!("bind connected text offscreen target"));
    }
    let mut lifecycle = ApplicationLifecycleBootstrap::new(port)
        .attach_ui()
        .unwrap_or_else(|_| panic!("attach connected text UI"));
    let signals = Rc::new(WorkloadSignals {
        connected_text: true,
        ..Default::default()
    });
    let window = open(
        &mut lifecycle,
        ids[0],
        0x26_7e17_0020,
        Workbench {
            rows: 3,
            signals: Rc::clone(&signals),
            panel: None,
            overlay_panel: None,
            global_panel: None,
            virtual_panel: None,
            scene_revision: 0,
            draft: String::new(),
        },
    );
    let oracle_window = open(
        &mut lifecycle,
        ids[1],
        0x26_7e17_0021,
        MirrorOracle {
            strings: if typing_cycles {
                &["a😀z", "a😀文", "a😀文!"]
            } else {
                &["MMMM", "WWWW", "WMW"]
            },
        },
    );
    let mut frames = NativeLifecycleFrameDriver::default();
    for window in [window, oracle_window] {
        let frame = frames
            .drive_window(&mut lifecycle, window)
            .expect("initial connected text GPU submission and readback");
        assert!(frame.report().render_progress() && frame.report().present_progress());
    }
    let band = |frame: &PixelFrame, y: usize| {
        assert_eq!(frame.metrics.physical_size(), SIZE);
        assert_eq!(frame.metrics.scale_factor(), 1.0);
        let stride = SIZE.0 as usize * 4;
        frame.rgba[y * stride..(y + 40) * stride].to_vec()
    };
    {
        let o = observations[1].borrow();
        let oracle = &o.frames[0];
        let m = band(oracle, 120);
        let w = band(oracle, 160);
        let is_ink = |p: &[u8]| p[1] > 100 && p[1] > p[0];
        assert!(
            m.chunks_exact(4).any(is_ink),
            "the first literal needs glyph ink"
        );
        assert!(
            w.chunks_exact(4).any(is_ink),
            "the second literal needs glyph ink"
        );
        assert!(
            m.chunks_exact(4)
                .zip(w.chunks_exact(4))
                .any(|(m, w)| is_ink(m) != is_ink(w)),
            "the literal rows must have distinct glyph footprints"
        );
    }
    let assert_mirror = |expected_row: usize| {
        let actual = observations[0].borrow();
        let oracle = observations[1].borrow();
        let actual = band(actual.frames.last().unwrap(), 120);
        // The empty reference uses the interior spacer, keeping every compared band away
        // from the Window edge, whose clip/outline pixels are not part of a text row.
        let expected_y = match expected_row {
            0..=2 => 120 + expected_row * 40,
            3 => 80,
            _ => panic!("unknown literal mirror row"),
        };
        let expected = band(&oracle.frames[0], expected_y);
        let different = actual
            .chunks_exact(4)
            .zip(expected.chunks_exact(4))
            .enumerate()
            .filter_map(|(i, (a, b))| {
                (a != b).then_some((i % SIZE.0 as usize, i / SIZE.0 as usize))
            })
            .collect::<Vec<_>>();
        assert!(
            different.is_empty(),
            "every mirror pixel must match literal row {expected_row}; mismatches={} first={:?} last={:?}",
            different.len(),
            different.first(),
            different.last()
        );
    };
    let mut drive =
        |lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<OffscreenBackend>>,
         events: Vec<Event>,
         publish: bool| {
            let input = !events.is_empty();
            for event in events {
                frames.enqueue_window_event(window, event);
            }
            let frame = frames
                .drive_window(lifecycle, window)
                .expect("connected text GPU submission, completion and readback");
            assert_eq!(frame.report().input_progress(), input);
            assert_eq!(frame.report().publication_progress(), publish);
            assert!(frame.report().render_progress() && frame.report().present_progress());
            assert_eq!(frames.pending_input_count(window), 0);
            assert!(!lifecycle.recovery_requested());
        };
    let click = |y| {
        let position = Point::new(Px(20.0), Px(y));
        vec![
            Event::Pointer(PointerEvent::Down {
                pointer_id: PointerId(1),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_type: PointerType::Mouse,
            }),
            Event::Pointer(PointerEvent::Up {
                pointer_id: PointerId(1),
                position,
                button: MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_type: PointerType::Mouse,
            }),
        ]
    };
    drive(&mut lifecycle, click(20.0), true);
    assert!(signals.panel_created.get());
    drive(&mut lifecycle, click(100.0), false);
    if typing_cycles {
        // Literal expectations are independent of the script's own expected snapshots.
        const DRAFTS: [&str; 8] = [
            "a😀z",
            "a😀z",
            "a😀z",
            "a😀文",
            "a😀文",
            "a😀文",
            "a😀文!",
            "",
        ];
        const EDITS: [u64; 8] = [1, 1, 1, 2, 2, 2, 3, 4];
        const MIRROR_ROWS: [usize; 8] = [0, 0, 0, 1, 1, 1, 2, 3];
        let is_preedit_ink = |pixel: &[u8]| {
            pixel[2] > 120
                && pixel[2] > pixel[0].saturating_add(4)
                && pixel[0] > pixel[1].saturating_add(4)
        };
        let initial = observations[0].borrow().frames.last().unwrap().rgba.clone();
        let mut committed_field = Vec::new();
        for sequence in 1..=crate::typing::CYCLE_REQUESTS * 2 {
            let index = ((sequence - 1) % 8) as usize;
            let completed_cycles = (sequence - 1) / 8;
            let request = crate::typing::request(sequence).expect("unchanged fixed typing inputs");
            drive(
                &mut lifecycle,
                request.events,
                matches!(index, 0 | 3 | 6 | 7),
            );
            assert_eq!(signals.draft_observed.borrow().as_str(), DRAFTS[index]);
            assert_eq!(signals.mirror_observed.borrow().as_str(), DRAFTS[index]);
            assert_eq!(
                signals.text_edits.get(),
                completed_cycles * 4 + EDITS[index]
            );
            assert_mirror(MIRROR_ROWS[index]);
            let o = observations[0].borrow();
            let current = o.frames.last().unwrap();
            assert_eq!(
                current.sequence,
                sequence + 4,
                "the pixels belong to this exact input turn"
            );
            let differences = |expected_frame: &[u8]| {
                let mut count = 0;
                // The complete interior includes background, selection, glyphs, underline and
                // caret. Reference pixels use the same coordinates and rasterization phase.
                for y in 86..114 {
                    for x in 8..312 {
                        let actual = pixel(current, x, y);
                        let offset = ((y * SIZE.0 + x) * 4) as usize;
                        let expected: [u8; 4] =
                            expected_frame[offset..offset + 4].try_into().unwrap();
                        count += usize::from(actual != expected);
                    }
                }
                count
            };
            assert_eq!(
                differences(&literal_fields[index]),
                0,
                "literal field at request {sequence}"
            );
            if let Some((control, reason)) = match index {
                0 => Some((9, "caret shifted by one pixel")),
                1 => Some((10, "selection widened by three pixels")),
                2 => Some((8, "wrong marked glyph at the same insertion point")),
                _ => None,
            } {
                let mismatch_count = differences(&literal_fields[control]);
                assert!(mismatch_count > 0, "the field oracle must reject {reason}");
                eprintln!(
                    "request {sequence}: rejected {reason}, {mismatch_count} pixel differences"
                );
            }
            let field = band(current, 80);
            let ink_rows = field
                .chunks_exact(SIZE.0 as usize * 4)
                .filter(|row| row.chunks_exact(4).any(is_preedit_ink))
                .count();
            if matches!(index, 2 | 4) {
                assert!(
                    ink_rows >= 6,
                    "preedit glyph rows at request {sequence}: {ink_rows}"
                );
                if index == 4 {
                    assert_ne!(
                        field, committed_field,
                        "the second preedit must reach pixels"
                    );
                }
            } else {
                assert_eq!(
                    ink_rows, 0,
                    "marked ink must be absent at request {sequence}"
                );
            }
            if index == 3 {
                committed_field = field;
            }
            let stride = SIZE.0 as usize * 4;
            assert_eq!(&current.rgba[..80 * stride], &initial[..80 * stride]);
            assert_eq!(&current.rgba[160 * stride..], &initial[160 * stride..]);
        }
        assert!(signals.draft_observed.borrow().is_empty());
    } else {
        drive(&mut lifecycle, vec![Event::TextInput("MMMM".into())], true);
        assert_eq!(signals.draft_observed.borrow().as_str(), "MMMM");
        assert_eq!(signals.text_edits.get(), 1);
        assert_mirror(0);
        drive(
            &mut lifecycle,
            vec![
                Event::SetTextSelection {
                    anchor: 4,
                    focus: 0,
                },
                Event::TextInput("WWWW".into()),
            ],
            true,
        );
        assert_eq!(signals.draft_observed.borrow().as_str(), "WWWW");
        assert_eq!(signals.text_edits.get(), 2);
        assert_mirror(1);
        drive(
            &mut lifecycle,
            vec![Event::SetTextSelection {
                anchor: 3,
                focus: 1,
            }],
            false,
        );
        let selected_pixels = band(observations[0].borrow().frames.last().unwrap(), 80);
        drive(
            &mut lifecycle,
            vec![Event::Ime(ImeEvent::Preedit {
                text: "M".into(),
                cursor: Some((0, 1)),
            })],
            false,
        );
        assert_mirror(1);
        assert_eq!(signals.text_edits.get(), 2);
        let (preedit_pixels, panel_pixels) = {
            let o = observations[0].borrow();
            let current = o.frames.last().unwrap();
            let preedit = band(current, 80);
            let purple_ink = |pixel: &[u8]| {
                pixel[2] > 120
                    && pixel[2] > pixel[0].saturating_add(4)
                    && pixel[0] > pixel[1].saturating_add(4)
            };
            assert!(
                !selected_pixels.chunks_exact(4).any(purple_ink),
                "selection, base text and caret cannot satisfy the preedit ink oracle"
            );
            let ink_rows = preedit
                .chunks_exact(SIZE.0 as usize * 4)
                .filter(|row| row.chunks_exact(4).any(purple_ink))
                .count();
            assert!(
                ink_rows >= 6,
                "preedit needs glyph ink across multiple rows, excluding the underline: {ink_rows}"
            );
            assert_ne!(preedit, selected_pixels, "preedit must reach field pixels");
            (preedit, band(current, 40))
        };
        let authored = (signals.root_renders.get(), signals.local_renders.get());
        assert!(matches!(
            lifecycle.install_extension(connected_panel_publication()),
            LifecycleExtensionOperationOutcome::Committed { .. }
        ));
        drive(&mut lifecycle, Vec::new(), true);
        assert_eq!(signals.root_renders.get(), authored.0);
        assert_eq!(signals.local_renders.get(), authored.1 + 1);
        assert_eq!(signals.independent_panel_revision.get(), 1);
        assert_eq!(signals.local_updates.get(), 0);
        assert_eq!(signals.scene_updates.get(), 0);
        assert_mirror(1);
        assert_ne!(
            band(observations[0].borrow().frames.last().unwrap(), 40),
            panel_pixels,
            "the independent Resource publication must visibly update LocalPanel"
        );
        assert_eq!(
            band(observations[0].borrow().frames.last().unwrap(), 80),
            preedit_pixels,
            "an independent LocalPanel publication preserves every active-preedit field pixel"
        );
        drive(
            &mut lifecycle,
            vec![Event::TextInput("must stay uncommitted".into())],
            false,
        );
        assert_eq!(signals.text_edits.get(), 2);
        assert_eq!(signals.draft_observed.borrow().as_str(), "WWWW");
        assert_eq!(
            band(observations[0].borrow().frames.last().unwrap(), 80),
            preedit_pixels,
            "composition remains active and consumes ordinary input without changing pixels"
        );
        drive(
            &mut lifecycle,
            vec![
                Event::Ime(ImeEvent::Commit("M".into())),
                Event::TextInput("M".into()),
            ],
            true,
        );
        assert_eq!(signals.text_edits.get(), 3);
        assert_eq!(signals.draft_observed.borrow().as_str(), "WMW");
        assert_eq!(signals.mirror_observed.borrow().as_str(), "WMW");
        assert_mirror(2);
    }
    assert_unchanged_second_window(&observations[1].borrow(), 1);
    assert!(matches!(
        lifecycle.close_window(window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    // The literal oracle remains independently usable after the consumer renderer retires.
    frames
        .drive_window(&mut lifecycle, oracle_window)
        .expect("oracle readback after connected Workbench close");
    assert_unchanged_second_window(&observations[1].borrow(), 2);
    assert!(matches!(
        lifecycle.close_window(oracle_window),
        LifecycleWindowCloseOutcome::Closed { .. }
    ));
    assert!(!lifecycle.recovery_requested());
    assert!(
        ids.into_iter()
            .all(|id| lifecycle.window_for_platform(id).is_none())
    );
    let mut exit = lifecycle.begin_final_exit();
    let mut exited = false;
    for _ in 0..32 {
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending { .. } => {}
            LifecycleFinalExitOutcome::Exited => {
                exited = true;
                break;
            }
            _ => panic!("connected text final exit must finish without retention"),
        }
    }
    assert!(exited);
    let workbench_frames = if typing_cycles { 19 } else { 10 };
    for (observed, expected_frames) in observations.iter().zip([workbench_frames, 2]) {
        let o = observed.borrow();
        assert_eq!(o.frames.len(), expected_frames);
        assert_eq!(o.render_calls, expected_frames);
        assert!(o.frames.iter().all(|frame| {
            frame.coordinates == o.frames[0].coordinates && frame.metrics == o.frames[0].metrics
        }));
        assert_eq!(o.release_started, 1);
        assert_eq!(o.release_acknowledged, 1);
        assert_eq!(o.targets_dropped, 1);
        assert_eq!(o.renderers_dropped, 1);
        assert_eq!(o.text_blobs_live_at_release, Some(0));
        assert_eq!(o.live_text_blobs, 0);
    }
    if typing_cycles {
        println!(
            "typing-ime: two fixed eight-request cycles, Unicode literal mirror pixels, preedit/cancel glyph ink, unchanged chrome/rows and exact frame/close retirement; hardware GPU submission/completion/readback only, no native OS input or surface/performance verdict"
        );
    } else {
        println!(
            "connected text: actual Workbench edits and M/W/WMW literal glyph oracle, independent LocalPanel publication preserving active preedit, deduplicated commit, hardware GPU submission/completion/readback and close retirement; offscreen only, no native OS text-client or IME integration, virtualization or performance verdict"
        );
    }
}
