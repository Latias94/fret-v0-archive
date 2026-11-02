//! Manual hardware tests for reported Device::destroy(), not a physical driver reset.

use super::{WgpuBackend, WgpuBackendError};
use crate::{RenderError, SurfaceAcquireError, WgpuContext};
use fret_core::{AlphaMode, ImageColorInfo, ImageId, ImageUpdateDropReason, SvgId};
use fret_render::{
    BackendFailure, RenderBackend, RenderErrorDisposition, RenderImageRegistration,
    RenderImageRegistrationError, RenderImageUpdate, RenderImageUpdateOutcome,
    RenderRgba8ImageUpdate,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(10);
const PIXEL: [u8; 4] = [0, 160, 80, 255];
const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="#00a050"/></svg>"##;

fn required_context() -> WgpuContext {
    let backends = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::PRIMARY
    };
    let context = pollster::block_on(WgpuContext::new_with_backends(backends))
        .expect("device-health evidence requires a real adapter and device; absence must fail");
    let info = context.adapter.get_info();
    eprintln!("U26 device-health required adapter: {info:?}");
    assert!(
        matches!(
            info.device_type,
            wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::DiscreteGpu
        ),
        "a software/CPU or unidentified adapter is not hardware device-loss evidence: {info:?}",
    );
    assert_eq!(context.device_loss_reason(), None);
    context
}

fn registration() -> RenderImageRegistration<'static> {
    RenderImageRegistration {
        width: 1,
        height: 1,
        bytes: &PIXEL,
        color_info: ImageColorInfo::srgb_rgba(),
        alpha_mode: AlphaMode::Straight,
    }
}

fn register_owned_resources(backend: &mut WgpuBackend) -> (ImageId, SvgId) {
    let image = backend
        .services()
        .images()
        .register_image(registration())
        .expect("healthy backend must register its own image");
    let svg = backend.services().ui().register_svg(SVG);
    let second_reference = backend.services().ui().register_svg(SVG);
    assert_eq!(svg, second_reference);
    (image, svg)
}

fn drain_initial_gpu_work(context: &WgpuContext) {
    // This real buffer clear also drains earlier renderer initialization and image uploads on
    // the same queue. Successful construction alone is not evidence of completed GPU work.
    let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("U26 device-health initial GPU work"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.clear_buffer(&buffer, 0, None);
    let submission = context.queue.submit([encoder.finish()]);
    let (completed, completion) = mpsc::sync_channel(1);
    context.queue.on_submitted_work_done(move || {
        completed
            .send(())
            .expect("initial-work completion receiver");
    });
    let status = context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(DEADLINE),
        })
        .expect("initial GPU work must finish before Device::destroy");
    completion
        .try_recv()
        .expect("initial submission completion callback must have run before destroy");
    assert_eq!(context.device_loss_reason(), None);
    eprintln!("U26 device-health initial GPU work completed: {status:?}");
}

fn await_destroyed_callback(context: &WgpuContext) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let polled = context.device.poll(wgpu::PollType::Poll);
        if let Some(reason) = context.device_loss_reason() {
            assert_eq!(reason, wgpu::DeviceLostReason::Destroyed);
            return;
        }
        polled.expect("callback polling must not fail without a reported loss reason");
        assert!(
            Instant::now() < deadline,
            "Device::destroy must deliver its callback before the finite deadline",
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn assert_destroyed_and_cleanup_available(backend: &mut WgpuBackend, image: ImageId, svg: SvgId) {
    let original_renderer = std::ptr::from_ref(backend.renderer());
    for _ in 0..3 {
        let error = backend
            .check_health()
            .expect_err("reported loss rejects normal work");
        assert!(matches!(
            error,
            WgpuBackendError::DeviceLost {
                reason: wgpu::DeviceLostReason::Destroyed,
            }
        ));
        assert_eq!(backend.classify_error(&error), BackendFailure::Fatal);
        assert_eq!(
            backend.context().device_loss_reason(),
            Some(wgpu::DeviceLostReason::Destroyed),
        );
        assert!(std::ptr::eq(original_renderer, backend.renderer()));
        assert!(backend.images.contains_key(&image));
        assert_eq!(backend.images.len(), 1);
    }
    assert_eq!(
        backend.classify_error(&WgpuBackendError::Render(
            RenderError::SurfaceAcquireFailed {
                source: SurfaceAcquireError::Lost,
            }
        )),
        BackendFailure::Fatal,
        "reported shared-device loss must outrank a surface-only rebind",
    );
    assert_eq!(
        backend.classify_render_error(&WgpuBackendError::Render(
            RenderError::SurfaceAcquireFailed {
                source: SurfaceAcquireError::Occluded,
            }
        )),
        RenderErrorDisposition::Failure(BackendFailure::Fatal),
        "reported shared-device loss must outrank render-only occlusion",
    );

    assert_eq!(
        backend.services().images().register_image(registration()),
        Err(RenderImageRegistrationError::Unavailable),
    );
    let update = RenderImageUpdate::Rgba8(RenderRgba8ImageUpdate {
        image,
        stream_generation: 1,
        width: 1,
        height: 1,
        update_rect_px: None,
        bytes_per_row: 4,
        bytes: &PIXEL,
        color_info: ImageColorInfo::srgb_rgba(),
        alpha_mode: AlphaMode::Straight,
    });
    assert_eq!(
        backend.services().images().update_image(update),
        RenderImageUpdateOutcome::Dropped(ImageUpdateDropReason::RendererNotReady),
    );
    assert!(backend.images.contains_key(&image));
    assert!(backend.services().images().unregister_image(image));
    assert!(!backend.services().images().unregister_image(image));
    assert!(backend.images.is_empty());
    // The same service namespace must balance both pre-loss SVG references.
    assert!(backend.services().ui().unregister_svg(svg));
    assert!(backend.services().ui().unregister_svg(svg));
    assert!(!backend.services().ui().unregister_svg(svg));
    assert!(std::ptr::eq(original_renderer, backend.renderer()));
}

#[test]
#[ignore = "manual hardware test: requires a real GPU and destroys its completed-work device"]
fn actual_destroy_is_shared_by_cloned_contexts_and_both_backend_service_namespaces() {
    let context = required_context();
    let sibling_context = context.clone();
    assert!(Arc::ptr_eq(&context.device, &sibling_context.device));
    assert!(Arc::ptr_eq(&context.queue, &sibling_context.queue));
    let mut first = WgpuBackend::from_context(context);
    let mut second = WgpuBackend::from_context(sibling_context);
    let first_resources = register_owned_resources(&mut first);
    let second_resources = register_owned_resources(&mut second);
    // Resource IDs belong to their original renderer, even if local SlotMaps yield equal values.
    drain_initial_gpu_work(first.context());
    first.check_health().expect("first backend starts admitted");
    second
        .check_health()
        .expect("second backend starts admitted");

    let trigger = first.context().device.clone();
    trigger.destroy();
    await_destroyed_callback(first.context());
    assert_eq!(
        second.context().device_loss_reason(),
        Some(wgpu::DeviceLostReason::Destroyed),
        "a sibling must observe the callback without polling or consuming another event",
    );
    assert_destroyed_and_cleanup_available(&mut first, first_resources.0, first_resources.1);
    assert!(second.images.contains_key(&second_resources.0));
    assert_destroyed_and_cleanup_available(&mut second, second_resources.0, second_resources.1);

    let lost_context = first.context().clone();
    assert!(
        catch_unwind(AssertUnwindSafe(|| WgpuBackend::from_context(lost_context))).is_err(),
        "the infallible constructor must reject reported loss before Renderer::new",
    );
}

#[test]
#[ignore = "manual hardware test: requires distinct real devices and renderer construction"]
fn replacing_either_raw_handle_is_fatal_without_reporting_device_loss() {
    let context = required_context();
    let fresh = required_context();
    // Native handle equality can collide across independent Instance registries. Reach the
    // actual health admission instead of using that equality as a fixture precondition.
    eprintln!(
        "independent-instance handle equality: device={}, queue={}",
        context.device == fresh.device,
        context.queue == fresh.queue,
    );
    assert!(!Arc::ptr_eq(&context.device, &fresh.device));
    assert!(!Arc::ptr_eq(&context.queue, &fresh.queue));
    let mut replaced_device = WgpuBackend::from_context(context.clone());
    let mut replaced_queue = WgpuBackend::from_context(context.clone());
    assert_eq!(
        replaced_device.classify_error(&WgpuBackendError::Render(
            RenderError::SurfaceAcquireFailed {
                source: SurfaceAcquireError::Lost,
            }
        )),
        BackendFailure::RebindRequired,
    );
    assert_eq!(
        replaced_device.classify_error(&WgpuBackendError::DevicePoll(wgpu::PollError::Timeout)),
        BackendFailure::Fatal,
    );
    replaced_device.context.device = fresh.device.clone();
    replaced_queue.context.queue = fresh.queue.clone();
    for backend in [&mut replaced_device, &mut replaced_queue] {
        let error = backend
            .check_health()
            .expect_err("replaced handles must fail admission");
        assert!(matches!(error, WgpuBackendError::DeviceIdentityChanged));
        assert_eq!(backend.classify_error(&error), BackendFailure::Fatal);
        assert_eq!(backend.context().device_loss_reason(), None);
        assert_eq!(
            backend.services().images().register_image(registration()),
            Err(RenderImageRegistrationError::Unavailable),
        );
    }
    context
        .check_device_health()
        .expect("original device is unaffected");
    fresh
        .check_device_health()
        .expect("fresh device is unaffected");
    assert_eq!(context.device_loss_reason(), None);
    assert_eq!(fresh.device_loss_reason(), None);

    let mut invalid_context = context.clone();
    invalid_context.device = fresh.device.clone();
    assert!(
        catch_unwind(AssertUnwindSafe(|| WgpuBackend::from_context(
            invalid_context
        )))
        .is_err(),
        "raw-handle replacement must be rejected before constructing a renderer",
    );
}
