use fret_render::{Renderer, WgpuContext};
use fret_runtime::Application;

use super::{OnGpuReadyHook, OnMainWindowCreatedHook};

pub(super) struct HookedDriver<D> {
    inner: D,
    on_main_window_created: Option<Box<OnMainWindowCreatedHook>>,
    on_gpu_ready: Option<Box<OnGpuReadyHook>>,
}

impl<D> HookedDriver<D> {
    pub(super) fn new(
        inner: D,
        on_main_window_created: Option<Box<OnMainWindowCreatedHook>>,
        on_gpu_ready: Option<Box<OnGpuReadyHook>>,
    ) -> Self {
        Self {
            inner,
            on_main_window_created,
            on_gpu_ready,
        }
    }
}

impl<D: super::WinitAppDriver> super::WinitAppDriver for HookedDriver<D> {
    type WindowState = D::WindowState;

    fn init(&mut self, app: &mut Application, main_window: fret_core::AppWindowId) {
        if let Some(hook) = self.on_main_window_created.take() {
            hook(app, main_window);
        }
        self.inner.init(app, main_window);
    }

    fn gpu_ready(&mut self, app: &mut Application, context: &WgpuContext, renderer: &mut Renderer) {
        let diag_renderer_perf =
            std::env::var_os("FRET_DIAG_RENDERER_PERF").is_some_and(|v| !v.is_empty());
        if diag_renderer_perf {
            renderer.set_perf_enabled(true);
        }
        if let Some(hook) = self.on_gpu_ready.take() {
            hook(app, context, renderer);
        }
        self.inner.gpu_ready(app, context, renderer);
    }

    fn hot_reload_global(
        &mut self,
        app: &mut Application,
        services: &mut dyn fret_core::UiServices,
    ) {
        self.inner.hot_reload_global(app, services);
    }

    fn hot_reload_window(
        &mut self,
        app: &mut Application,
        services: &mut dyn fret_core::UiServices,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
    ) {
        self.inner.hot_reload_window(app, services, window, state);
    }

    fn gpu_frame_prepare(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
        context: &WgpuContext,
        renderer: &mut Renderer,
        scale_factor: f32,
    ) {
        self.inner
            .gpu_frame_prepare(app, window, state, context, renderer, scale_factor);
    }

    fn record_engine_frame(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
        context: &WgpuContext,
        renderer: &mut Renderer,
        scale_factor: f32,
        tick_id: fret_runtime::TickId,
        frame_id: fret_runtime::FrameId,
    ) -> super::EngineFrameUpdate {
        self.inner.record_engine_frame(
            app,
            window,
            state,
            context,
            renderer,
            scale_factor,
            tick_id,
            frame_id,
        )
    }

    fn record_engine_commands(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
        context: &WgpuContext,
        renderer: &mut Renderer,
        scale_factor: f32,
        tick_id: fret_runtime::TickId,
        frame_id: fret_runtime::FrameId,
    ) -> Vec<wgpu::CommandBuffer> {
        self.inner.record_engine_commands(
            app,
            window,
            state,
            context,
            renderer,
            scale_factor,
            tick_id,
            frame_id,
        )
    }

    fn renderer_perf_sample(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
        sample: Option<fret_render::RendererPerfFrameSample>,
    ) {
        self.inner.renderer_perf_sample(app, window, state, sample);
    }

    fn viewport_input(&mut self, app: &mut Application, event: fret_core::ViewportInputEvent) {
        self.inner.viewport_input(app, event);
    }

    fn dock_op(&mut self, app: &mut Application, op: fret_core::DockOp) {
        self.inner.dock_op(app, op);
    }

    fn handle_command(
        &mut self,
        context: super::WinitCommandContext<'_, Self::WindowState>,
        command: fret_runtime::CommandId,
    ) {
        self.inner.handle_command(context, command);
    }

    fn handle_global_command(
        &mut self,
        context: super::WinitGlobalContext<'_>,
        command: fret_runtime::CommandId,
    ) {
        self.inner.handle_global_command(context, command);
    }

    fn handle_model_changes(
        &mut self,
        context: super::WinitWindowContext<'_, Self::WindowState>,
        changed: &[fret_runtime::ModelId],
    ) {
        self.inner.handle_model_changes(context, changed);
    }

    fn handle_global_changes(
        &mut self,
        context: super::WinitWindowContext<'_, Self::WindowState>,
        changed: &[std::any::TypeId],
    ) {
        self.inner.handle_global_changes(context, changed);
    }

    fn handle_resource_changes(
        &mut self,
        context: super::WinitWindowContext<'_, Self::WindowState>,
        changed: &[fret_runtime::resource::ResourceChange],
    ) {
        self.inner.handle_resource_changes(context, changed);
    }

    fn create_window_state(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
    ) -> Self::WindowState {
        self.inner.create_window_state(app, window)
    }

    fn handle_event(
        &mut self,
        context: super::WinitEventContext<'_, Self::WindowState>,
        event: &fret_core::Event,
    ) {
        self.inner.handle_event(context, event);
    }

    fn render(&mut self, context: super::WinitRenderContext<'_, Self::WindowState>) {
        self.inner.render(context);
    }

    fn window_create_spec(
        &mut self,
        app: &mut Application,
        request: &fret_runtime::CreateWindowRequest,
    ) -> Option<super::WindowCreateSpec> {
        self.inner.window_create_spec(app, request)
    }

    fn window_created(
        &mut self,
        app: &mut Application,
        request: &fret_runtime::CreateWindowRequest,
        new_window: fret_core::AppWindowId,
    ) {
        self.inner.window_created(app, request, new_window);
    }

    fn before_close_window(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
    ) -> bool {
        self.inner.before_close_window(app, window)
    }

    fn accessibility_activation_requested(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
    ) {
        self.inner
            .accessibility_activation_requested(app, window, state);
    }

    fn published_semantics_snapshot(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
    ) -> Option<fret_core::PublishedSemanticsSnapshot> {
        self.inner.published_semantics_snapshot(app, window, state)
    }

    fn accessibility_action(
        &mut self,
        app: &mut Application,
        state: &mut Self::WindowState,
        request: fret_core::SemanticsActionRequest,
    ) -> fret_core::SemanticsActionOutcome {
        self.inner.accessibility_action(app, state, request)
    }
}
