#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::future::{Ready, ready};
use std::pin::Pin;
use std::rc::Rc;
use std::task::Poll;
use std::task::{Context, RawWaker, RawWakerVTable, Waker};

use fret_render::{
    BackendFailure, BorrowedSurfaceTarget, RenderBackend, RenderCapabilities,
    RenderErrorDisposition, RenderFrame, RenderFrameId, RenderServicePort, SurfaceMetrics,
    SurfaceMetricsUpdate,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindMode {
    Accept,
    Reject,
    Fatal,
    Panic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameMode {
    Accept,
    Reject,
    RebindRequired,
    RebindOnce,
    Fatal,
    Panic,
}

#[derive(Debug)]
pub struct MockBackend {
    pub release_polls: Rc<Cell<u8>>,
    pub bind_mode: BindMode,
    pub rebind_mode: Rc<Cell<Option<BindMode>>>,
    pub metrics_mode: FrameMode,
    pub render_mode: Rc<Cell<FrameMode>>,
    pub render_occluded: Rc<Cell<bool>>,
    pub present_mode: FrameMode,
    pub health_mode: Rc<Cell<FrameMode>>,
    pub health_calls: Rc<Cell<usize>>,
    pub health_change_at: Rc<Cell<Option<(usize, FrameMode)>>>,
    pub services_calls: Rc<Cell<usize>>,
    pub create_surface_calls: Rc<Cell<usize>>,
    pub render_calls: Rc<Cell<usize>>,
    pub present_calls: Rc<Cell<usize>>,
    pub metrics_calls: Rc<Cell<usize>>,
    pub discard_calls: Rc<Cell<usize>>,
    pub begin_release_calls: Rc<Cell<usize>>,
    pub poll_release_calls: Rc<Cell<usize>>,
    pub last_metrics: Rc<Cell<Option<SurfaceMetrics>>>,
    pub chunk_manifests: Rc<RefCell<Vec<fret_core::SceneChunkManifest>>>,
    pub last_manifest_capacity: Rc<Cell<Option<usize>>>,
    services: fret_render::NullRenderServices,
}

pub struct DropProbe(pub Rc<Cell<usize>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_add(1));
    }
}

impl MockBackend {
    pub fn new(release_polls: u8) -> Self {
        Self {
            release_polls: Rc::new(Cell::new(release_polls)),
            bind_mode: BindMode::Accept,
            rebind_mode: Rc::new(Cell::new(None)),
            metrics_mode: FrameMode::Accept,
            render_mode: Rc::new(Cell::new(FrameMode::Accept)),
            render_occluded: Rc::new(Cell::new(false)),
            present_mode: FrameMode::Accept,
            health_mode: Rc::new(Cell::new(FrameMode::Accept)),
            health_calls: Rc::new(Cell::new(0)),
            health_change_at: Rc::new(Cell::new(None)),
            services_calls: Rc::new(Cell::new(0)),
            create_surface_calls: Rc::new(Cell::new(0)),
            render_calls: Rc::new(Cell::new(0)),
            present_calls: Rc::new(Cell::new(0)),
            metrics_calls: Rc::new(Cell::new(0)),
            discard_calls: Rc::new(Cell::new(0)),
            begin_release_calls: Rc::new(Cell::new(0)),
            poll_release_calls: Rc::new(Cell::new(0)),
            last_metrics: Rc::new(Cell::new(None)),
            chunk_manifests: Rc::new(RefCell::new(Vec::new())),
            last_manifest_capacity: Rc::new(Cell::new(None)),
            services: fret_render::NullRenderServices,
        }
    }

    pub fn with_bind_mode(mut self, bind_mode: BindMode) -> Self {
        self.bind_mode = bind_mode;
        self
    }

    pub fn with_rebind_mode(self, bind_mode: BindMode) -> Self {
        self.rebind_mode.set(Some(bind_mode));
        self
    }

    pub fn with_render_mode(self, render_mode: FrameMode) -> Self {
        self.render_mode.set(render_mode);
        self
    }

    pub fn with_metrics_mode(mut self, metrics_mode: FrameMode) -> Self {
        self.metrics_mode = metrics_mode;
        self
    }

    pub fn with_present_mode(mut self, present_mode: FrameMode) -> Self {
        self.present_mode = present_mode;
        self
    }
}

// SAFETY: the mock owns no raw target handle and only returns code-free test values.
unsafe impl RenderBackend for MockBackend {
    type Surface = ();
    type PreparedFrame = RenderFrameId;
    type Error = &'static str;

    fn check_health(&mut self) -> Result<(), Self::Error> {
        self.health_calls
            .set(self.health_calls.get().saturating_add(1));
        if let Some((call, mode)) = self.health_change_at.get()
            && self.health_calls.get() == call
        {
            self.health_mode.set(mode);
            self.health_change_at.set(None);
        }
        match self.health_mode.get() {
            FrameMode::Accept => Ok(()),
            FrameMode::Reject => Err("mock health rejected"),
            FrameMode::RebindRequired => Err("mock health needs rebind"),
            FrameMode::RebindOnce if self.health_calls.get() == 1 => {
                Err("mock health needs rebind")
            }
            FrameMode::RebindOnce => Ok(()),
            FrameMode::Fatal => Err("mock health fatal"),
            FrameMode::Panic => panic!("mock health panicked"),
        }
    }

    fn capabilities(&self) -> RenderCapabilities {
        RenderCapabilities::default()
    }

    fn services(&mut self) -> &mut dyn RenderServicePort {
        self.services_calls
            .set(self.services_calls.get().saturating_add(1));
        &mut self.services
    }

    fn create_surface(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Surface, Self::Error> {
        let calls = self.create_surface_calls.get().saturating_add(1);
        self.create_surface_calls.set(calls);
        let bind_mode = if calls > 1 {
            self.rebind_mode.get().unwrap_or(self.bind_mode)
        } else {
            self.bind_mode
        };
        match bind_mode {
            BindMode::Accept => Ok(()),
            BindMode::Reject => Err("mock bind rejected"),
            BindMode::Fatal => Err("mock bind fatal"),
            BindMode::Panic => panic!("mock bind panicked"),
        }
    }

    fn update_metrics(
        &mut self,
        _surface: &mut Self::Surface,
        update: SurfaceMetricsUpdate,
    ) -> Result<(), Self::Error> {
        self.metrics_calls
            .set(self.metrics_calls.get().saturating_add(1));
        self.last_metrics.set(Some(update.metrics()));
        match self.metrics_mode {
            FrameMode::Accept => Ok(()),
            FrameMode::Reject => Err("mock metrics rejected"),
            FrameMode::RebindRequired => Err("mock metrics needs rebind"),
            FrameMode::RebindOnce => Err("mock metrics needs rebind"),
            FrameMode::Fatal => Err("mock metrics fatal"),
            FrameMode::Panic => panic!("mock metrics panicked"),
        }
    }

    fn render(
        &mut self,
        _surface: &mut Self::Surface,
        frame: RenderFrame<'_>,
    ) -> Result<Self::PreparedFrame, Self::Error> {
        self.render_calls
            .set(self.render_calls.get().saturating_add(1));
        if let fret_render::RenderFrameSource::ChunkManifest {
            manifest,
            debug_scene,
        } = frame.source()
        {
            assert!(
                debug_scene.is_none(),
                "native input needs no diagnostic scene"
            );
            self.last_manifest_capacity
                .set(Some(manifest.entries_capacity()));
            self.chunk_manifests.borrow_mut().push(manifest.clone());
        }
        if self.render_occluded.get() {
            return Err("mock render occluded");
        }
        match self.render_mode.get() {
            FrameMode::Accept => Ok(frame.frame_id()),
            FrameMode::Reject => Err("mock render rejected"),
            FrameMode::RebindRequired => Err("mock render needs rebind"),
            FrameMode::RebindOnce if self.render_calls.get() == 1 => {
                Err("mock render needs rebind")
            }
            FrameMode::RebindOnce => Ok(frame.frame_id()),
            FrameMode::Fatal => Err("mock render fatal"),
            FrameMode::Panic => panic!("mock render panicked"),
        }
    }

    fn present(
        &mut self,
        _surface: &mut Self::Surface,
        _prepared: Self::PreparedFrame,
    ) -> Result<(), Self::Error> {
        self.present_calls
            .set(self.present_calls.get().saturating_add(1));
        match self.present_mode {
            FrameMode::Accept => Ok(()),
            FrameMode::Reject => Err("mock present rejected"),
            FrameMode::RebindRequired => Err("mock present needs rebind"),
            FrameMode::RebindOnce => Err("mock present needs rebind"),
            FrameMode::Fatal => Err("mock present fatal"),
            FrameMode::Panic => panic!("mock present panicked"),
        }
    }

    fn discard(&mut self, _prepared: Self::PreparedFrame) {
        self.discard_calls
            .set(self.discard_calls.get().saturating_add(1));
    }

    fn classify_render_error(&self, error: &Self::Error) -> RenderErrorDisposition {
        if *error == "mock render occluded" {
            RenderErrorDisposition::Occluded
        } else {
            RenderErrorDisposition::Failure(self.classify_error(error))
        }
    }

    fn classify_error(&self, error: &Self::Error) -> BackendFailure {
        if error.ends_with("fatal") {
            BackendFailure::Fatal
        } else if error.ends_with("needs rebind") {
            BackendFailure::RebindRequired
        } else {
            BackendFailure::Transient
        }
    }

    fn begin_release(&mut self, _surface: &mut Self::Surface) -> Result<(), Self::Error> {
        self.begin_release_calls
            .set(self.begin_release_calls.get().saturating_add(1));
        Ok(())
    }

    fn poll_release(&mut self, _surface: &mut Self::Surface) -> Poll<Result<(), Self::Error>> {
        self.poll_release_calls
            .set(self.poll_release_calls.get().saturating_add(1));
        let remaining = self.release_polls.get();
        if remaining == 0 {
            Poll::Ready(Ok(()))
        } else {
            self.release_polls.set(remaining.saturating_sub(1));
            Poll::Pending
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ReadyBootstrap {
    pub release_polls: u8,
}

impl ReadyBootstrap {
    pub const fn new(release_polls: u8) -> Self {
        Self { release_polls }
    }
}

impl fret_render::RenderBackendBootstrap for ReadyBootstrap {
    type Backend = MockBackend;
    type Error = &'static str;
    type Future = Ready<Result<Self::Backend, Self::Error>>;

    fn begin(
        &mut self,
        _target: &BorrowedSurfaceTarget<'_>,
        _metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        Ok(ready(Ok(MockBackend::new(self.release_polls))))
    }
}

pub fn noop_waker() -> Waker {
    unsafe fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    unsafe fn wake(_: *const ()) {}
    unsafe fn wake_by_ref(_: *const ()) {}
    unsafe fn drop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake_by_ref, drop);
    // SAFETY: the vtable never dereferences the null data pointer and performs no state changes.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

pub fn poll_once<F: std::future::Future>(future: Pin<&mut F>) -> Poll<F::Output> {
    let waker = noop_waker();
    let mut context = Context::from_waker(&waker);
    future.poll(&mut context)
}

pub fn frame_for(
    coordinates: fret_render::SurfaceCoordinates,
    metrics: SurfaceMetrics,
    frame_id: u64,
) -> RenderFrame<'static> {
    let scene = Box::leak(Box::new(fret_core::Scene::default()));
    RenderFrame::new(
        coordinates,
        RenderFrameId::new(frame_id).expect("test frame ids are non-zero"),
        fret_render::RenderFrameSource::FlatCompat { scene },
        fret_render::ClearColor::default(),
        metrics,
    )
}
