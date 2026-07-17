use fret_core::{Event, UiServices, ViewportInputEvent};
use fret_render::{Renderer, RendererPerfFrameSample, WgpuContext};
use fret_runtime::{Application, FrameId, TickId};

use super::{
    EngineFrameUpdate, WindowCreateSpec, WinitAppDriver, WinitCommandContext, WinitEventContext,
    WinitGlobalContext, WinitHotReloadContext, WinitRenderContext, WinitWindowContext,
};

/// The recommended function-pointer based driver surface for `fret-launch`.
///
/// Prefer this over implementing the legacy driver trait for new advanced integrations. It keeps
/// runner wiring ergonomic while matching the repo''s hotpatch-friendly posture.
pub struct FnDriver<D, S> {
    driver_state: D,
    create_window_state: fn(&mut D, &mut Application, fret_core::AppWindowId) -> S,
    handle_event: for<'d, 'cx, 'e> fn(&'d mut D, WinitEventContext<'cx, S>, &'e Event),
    render: for<'d, 'cx> fn(&'d mut D, WinitRenderContext<'cx, S>),
    hooks: FnDriverHooks<D, S>,
}

impl<D, S> FnDriver<D, S> {
    pub fn new(
        driver_state: D,
        create_window_state: fn(&mut D, &mut Application, fret_core::AppWindowId) -> S,
        handle_event: for<'d, 'cx, 'e> fn(&'d mut D, WinitEventContext<'cx, S>, &'e Event),
        render: for<'d, 'cx> fn(&'d mut D, WinitRenderContext<'cx, S>),
    ) -> Self {
        Self {
            driver_state,
            create_window_state,
            handle_event,
            render,
            hooks: FnDriverHooks::default(),
        }
    }

    pub fn with_init(mut self, init: fn(&mut D, &mut Application, fret_core::AppWindowId)) -> Self {
        self.hooks.init = Some(init);
        self
    }

    pub fn with_gpu_ready(
        mut self,
        gpu_ready: fn(&mut D, &mut Application, &WgpuContext, &mut Renderer),
    ) -> Self {
        self.hooks.gpu_ready = Some(gpu_ready);
        self
    }

    pub fn with_hooks(mut self, f: impl FnOnce(&mut FnDriverHooks<D, S>)) -> Self {
        f(&mut self.hooks);
        self
    }

    pub fn hooks(&self) -> &FnDriverHooks<D, S> {
        &self.hooks
    }

    pub fn hooks_mut(&mut self) -> &mut FnDriverHooks<D, S> {
        &mut self.hooks
    }

    pub fn driver_state(&self) -> &D {
        &self.driver_state
    }

    pub fn driver_state_mut(&mut self) -> &mut D {
        &mut self.driver_state
    }
}

pub struct FnDriverHooks<D, S> {
    pub init: Option<FnDriverInitHook<D>>,
    pub gpu_ready: Option<FnDriverGpuReadyHook<D>>,
    pub hot_reload_global: Option<FnDriverHotReloadGlobalHook<D>>,
    pub hot_reload_window: Option<FnDriverHotReloadWindowHook<D, S>>,
    pub gpu_frame_prepare: Option<FnDriverGpuFramePrepareHook<D, S>>,
    pub record_engine_frame: Option<FnDriverRecordEngineFrameHook<D, S>>,
    pub renderer_perf_sample: Option<FnDriverRendererPerfSampleHook<D, S>>,
    pub scene_chunk_manifest: Option<FnDriverSceneChunkManifestHook<D, S>>,
    pub viewport_input: Option<FnDriverViewportInputHook<D>>,
    pub dock_op: Option<FnDriverDockOpHook<D>>,
    pub handle_command: Option<FnDriverHandleCommandHook<D, S>>,
    pub handle_global_command: Option<FnDriverHandleGlobalCommandHook<D>>,
    pub handle_model_changes: Option<FnDriverHandleModelChangesHook<D, S>>,
    pub handle_global_changes: Option<FnDriverHandleGlobalChangesHook<D, S>>,
    pub handle_resource_changes: Option<FnDriverHandleResourceChangesHook<D, S>>,
    pub window_create_spec: Option<FnDriverWindowCreateSpecHook<D>>,
    pub window_created: Option<FnDriverWindowCreatedHook<D>>,
    pub before_close_window: Option<FnDriverBeforeCloseWindowHook<D>>,
    pub accessibility_activation_requested:
        Option<FnDriverAccessibilityActivationRequestedHook<D, S>>,
    pub published_semantics_snapshot: Option<FnDriverPublishedSemanticsSnapshotHook<D, S>>,
    pub accessibility_action: Option<FnDriverAccessibilityActionHook<D, S>>,
}

pub type FnDriverInitHook<D> = fn(&mut D, &mut Application, fret_core::AppWindowId);
pub type FnDriverGpuReadyHook<D> = fn(&mut D, &mut Application, &WgpuContext, &mut Renderer);
pub type FnDriverHotReloadGlobalHook<D> = for<'d, 'cx> fn(&'d mut D, WinitGlobalContext<'cx>);
pub type FnDriverHotReloadWindowHook<D, S> =
    for<'d, 'cx> fn(&'d mut D, WinitHotReloadContext<'cx, S>);
pub type FnDriverGpuFramePrepareHook<D, S> = for<'d> fn(
    &'d mut D,
    &mut Application,
    fret_core::AppWindowId,
    &mut S,
    &WgpuContext,
    &mut Renderer,
    f32,
);
pub type FnDriverRecordEngineFrameHook<D, S> = for<'d> fn(
    &'d mut D,
    &mut Application,
    fret_core::AppWindowId,
    &mut S,
    &WgpuContext,
    &mut Renderer,
    f32,
    TickId,
    FrameId,
) -> EngineFrameUpdate;
pub type FnDriverRendererPerfSampleHook<D, S> = for<'d> fn(
    &'d mut D,
    &mut Application,
    fret_core::AppWindowId,
    &mut S,
    Option<RendererPerfFrameSample>,
);
pub type FnDriverSceneChunkManifestHook<D, S> =
    for<'d> fn(&'d mut D, &mut S) -> fret_core::SceneChunkManifest;
pub type FnDriverViewportInputHook<D> = fn(&mut D, &mut Application, ViewportInputEvent);
pub type FnDriverDockOpHook<D> = fn(&mut D, &mut Application, fret_core::DockOp);
pub type FnDriverHandleCommandHook<D, S> =
    for<'d, 'cx> fn(&'d mut D, WinitCommandContext<'cx, S>, fret_runtime::CommandId);
pub type FnDriverHandleGlobalCommandHook<D> =
    for<'d, 'cx> fn(&'d mut D, WinitGlobalContext<'cx>, fret_runtime::CommandId);
pub type FnDriverHandleModelChangesHook<D, S> =
    for<'d, 'cx> fn(&'d mut D, WinitWindowContext<'cx, S>, &'cx [fret_runtime::ModelId]);
pub type FnDriverHandleGlobalChangesHook<D, S> =
    for<'d, 'cx> fn(&'d mut D, WinitWindowContext<'cx, S>, &'cx [std::any::TypeId]);
pub type FnDriverHandleResourceChangesHook<D, S> = for<'d, 'cx> fn(
    &'d mut D,
    WinitWindowContext<'cx, S>,
    &'cx [fret_runtime::resource::ResourceChange],
);
pub type FnDriverWindowCreateSpecHook<D> =
    fn(&mut D, &mut Application, &fret_runtime::CreateWindowRequest) -> Option<WindowCreateSpec>;
pub type FnDriverWindowCreatedHook<D> =
    fn(&mut D, &mut Application, &fret_runtime::CreateWindowRequest, fret_core::AppWindowId);
pub type FnDriverBeforeCloseWindowHook<D> =
    fn(&mut D, &mut Application, fret_core::AppWindowId) -> bool;
pub type FnDriverAccessibilityActivationRequestedHook<D, S> =
    fn(&mut D, &mut Application, fret_core::AppWindowId, &mut S);
pub type FnDriverPublishedSemanticsSnapshotHook<D, S> =
    fn(
        &mut D,
        &mut Application,
        fret_core::AppWindowId,
        &mut S,
    ) -> Option<fret_core::PublishedSemanticsSnapshot>;
pub type FnDriverAccessibilityActionHook<D, S> = fn(
    &mut D,
    &mut Application,
    &mut S,
    fret_core::SemanticsActionRequest,
) -> fret_core::SemanticsActionOutcome;

impl<D, S> Default for FnDriverHooks<D, S> {
    fn default() -> Self {
        Self {
            init: None,
            gpu_ready: None,
            hot_reload_global: None,
            hot_reload_window: None,
            gpu_frame_prepare: None,
            record_engine_frame: None,
            renderer_perf_sample: None,
            scene_chunk_manifest: None,
            viewport_input: None,
            dock_op: None,
            handle_command: None,
            handle_global_command: None,
            handle_model_changes: None,
            handle_global_changes: None,
            handle_resource_changes: None,
            window_create_spec: None,
            window_created: None,
            before_close_window: None,
            accessibility_activation_requested: None,
            published_semantics_snapshot: None,
            accessibility_action: None,
        }
    }
}

impl<D, S> WinitAppDriver for FnDriver<D, S> {
    type WindowState = S;

    fn init(&mut self, app: &mut Application, main_window: fret_core::AppWindowId) {
        if let Some(init) = self.hooks.init {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(init);
                hot.call((&mut self.driver_state, app, main_window));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                init(&mut self.driver_state, app, main_window);
            }
        }
    }

    fn gpu_ready(&mut self, app: &mut Application, context: &WgpuContext, renderer: &mut Renderer) {
        if let Some(gpu_ready) = self.hooks.gpu_ready {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(gpu_ready);
                hot.call((&mut self.driver_state, app, context, renderer));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                gpu_ready(&mut self.driver_state, app, context, renderer);
            }
        }
    }

    fn hot_reload_global(&mut self, app: &mut Application, services: &mut dyn UiServices) {
        if let Some(f) = self.hooks.hot_reload_global {
            let cx = WinitGlobalContext { app, services };

            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, cx));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, cx);
            }
        }
    }

    fn hot_reload_window(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
    ) {
        if let Some(f) = self.hooks.hot_reload_window {
            let cx = WinitHotReloadContext {
                app,
                services,
                window,
                state,
            };

            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, cx));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, cx);
            }
        }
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
        if let Some(f) = self.hooks.gpu_frame_prepare {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((
                    &mut self.driver_state,
                    app,
                    window,
                    state,
                    context,
                    renderer,
                    scale_factor,
                ));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(
                    &mut self.driver_state,
                    app,
                    window,
                    state,
                    context,
                    renderer,
                    scale_factor,
                );
            }
        }
    }

    fn record_engine_frame(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
        context: &WgpuContext,
        renderer: &mut Renderer,
        scale_factor: f32,
        tick_id: TickId,
        frame_id: FrameId,
    ) -> EngineFrameUpdate {
        if let Some(f) = self.hooks.record_engine_frame {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                return hot.call((
                    &mut self.driver_state,
                    app,
                    window,
                    state,
                    context,
                    renderer,
                    scale_factor,
                    tick_id,
                    frame_id,
                ));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                return f(
                    &mut self.driver_state,
                    app,
                    window,
                    state,
                    context,
                    renderer,
                    scale_factor,
                    tick_id,
                    frame_id,
                );
            }
        }
        EngineFrameUpdate::default()
    }

    fn renderer_perf_sample(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
        sample: Option<RendererPerfFrameSample>,
    ) {
        if let Some(f) = self.hooks.renderer_perf_sample {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, app, window, state, sample));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, app, window, state, sample);
            }
        }
    }

    fn scene_chunk_manifest(
        &mut self,
        state: &mut Self::WindowState,
    ) -> fret_core::SceneChunkManifest {
        if let Some(f) = self.hooks.scene_chunk_manifest {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                return hot.call((&mut self.driver_state, state));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                return f(&mut self.driver_state, state);
            }
        }
        fret_core::SceneChunkManifest::default()
    }

    fn viewport_input(&mut self, app: &mut Application, event: ViewportInputEvent) {
        if let Some(f) = self.hooks.viewport_input {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, app, event));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, app, event);
            }
        }
    }

    fn dock_op(&mut self, app: &mut Application, op: fret_core::DockOp) {
        if let Some(f) = self.hooks.dock_op {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, app, op));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, app, op);
            }
        }
    }

    fn handle_command(
        &mut self,
        context: WinitCommandContext<'_, Self::WindowState>,
        command: fret_runtime::CommandId,
    ) {
        if let Some(f) = self.hooks.handle_command {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, context, command));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, context, command);
            }
        }
    }

    fn handle_global_command(
        &mut self,
        context: WinitGlobalContext<'_>,
        command: fret_runtime::CommandId,
    ) {
        if let Some(f) = self.hooks.handle_global_command {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, context, command));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, context, command);
            }
        }
    }

    fn handle_model_changes(
        &mut self,
        context: WinitWindowContext<'_, Self::WindowState>,
        changed: &[fret_runtime::ModelId],
    ) {
        if let Some(f) = self.hooks.handle_model_changes {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, context, changed));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, context, changed);
            }
        }
    }

    fn handle_global_changes(
        &mut self,
        context: WinitWindowContext<'_, Self::WindowState>,
        changed: &[std::any::TypeId],
    ) {
        if let Some(f) = self.hooks.handle_global_changes {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, context, changed));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, context, changed);
            }
        }
    }

    fn handle_resource_changes(
        &mut self,
        context: WinitWindowContext<'_, Self::WindowState>,
        changed: &[fret_runtime::resource::ResourceChange],
    ) {
        if let Some(f) = self.hooks.handle_resource_changes {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, context, changed));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, context, changed);
            }
        }
    }

    fn create_window_state(&mut self, app: &mut Application, window: fret_core::AppWindowId) -> S {
        (self.create_window_state)(&mut self.driver_state, app, window)
    }

    fn handle_event(&mut self, context: WinitEventContext<'_, Self::WindowState>, event: &Event) {
        (self.handle_event)(&mut self.driver_state, context, event)
    }

    fn render(&mut self, context: WinitRenderContext<'_, Self::WindowState>) {
        (self.render)(&mut self.driver_state, context)
    }

    fn window_create_spec(
        &mut self,
        app: &mut Application,
        request: &fret_runtime::CreateWindowRequest,
    ) -> Option<WindowCreateSpec> {
        if let Some(f) = self.hooks.window_create_spec {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                return hot.call((&mut self.driver_state, app, request));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                return f(&mut self.driver_state, app, request);
            }
        }
        None
    }

    fn window_created(
        &mut self,
        app: &mut Application,
        request: &fret_runtime::CreateWindowRequest,
        new_window: fret_core::AppWindowId,
    ) {
        if let Some(f) = self.hooks.window_created {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, app, request, new_window));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, app, request, new_window);
            }
        }
    }

    fn before_close_window(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
    ) -> bool {
        if let Some(f) = self.hooks.before_close_window {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                return hot.call((&mut self.driver_state, app, window));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                return f(&mut self.driver_state, app, window);
            }
        }
        true
    }

    fn accessibility_activation_requested(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
    ) {
        if let Some(f) = self.hooks.accessibility_activation_requested {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                hot.call((&mut self.driver_state, app, window, state));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                f(&mut self.driver_state, app, window, state);
            }
        }
    }

    fn published_semantics_snapshot(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
        state: &mut Self::WindowState,
    ) -> Option<fret_core::PublishedSemanticsSnapshot> {
        if let Some(f) = self.hooks.published_semantics_snapshot {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                return hot.call((&mut self.driver_state, app, window, state));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                return f(&mut self.driver_state, app, window, state);
            }
        }
        None
    }

    fn accessibility_action(
        &mut self,
        app: &mut Application,
        state: &mut Self::WindowState,
        request: fret_core::SemanticsActionRequest,
    ) -> fret_core::SemanticsActionOutcome {
        if let Some(f) = self.hooks.accessibility_action {
            #[cfg(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32")))]
            {
                let mut hot = subsecond::HotFn::current(f);
                return hot.call((&mut self.driver_state, app, state, request));
            }

            #[cfg(not(all(feature = "hotpatch-subsecond", not(target_arch = "wasm32"))))]
            {
                return f(&mut self.driver_state, app, state, request);
            }
        }
        fret_core::SemanticsActionOutcome::Rejected(
            fret_core::SemanticsActionRejectReason::UnsupportedAction,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn create_window_state(
        _driver: &mut (),
        _app: &mut Application,
        _window: fret_core::AppWindowId,
    ) -> u32 {
        0
    }

    fn handle_event(_driver: &mut (), _context: WinitEventContext<'_, u32>, _event: &Event) {}

    fn render(_driver: &mut (), _context: WinitRenderContext<'_, u32>) {}

    fn scene_chunk_manifest_hook(
        _driver: &mut (),
        state: &mut u32,
    ) -> fret_core::SceneChunkManifest {
        *state = state.saturating_add(1);
        let chunk = fret_core::SceneChunk::from_ops(Arc::from([fret_core::SceneOp::PushLayer {
            layer: *state,
        }]));
        let mut manifest = fret_core::SceneChunkManifest::default();
        manifest.push(fret_core::SceneChunkManifestEntry::new(
            chunk,
            fret_core::Rect::default(),
            fret_core::Point::default(),
        ));
        manifest
    }

    fn accessibility_activation_requested_hook(
        _driver: &mut (),
        _app: &mut Application,
        _window: fret_core::AppWindowId,
        state: &mut u32,
    ) {
        *state = state.saturating_add(1);
    }

    #[test]
    fn fn_driver_forwards_scene_chunk_manifest_hook() {
        let mut driver = FnDriver::new((), create_window_state, handle_event, render)
            .with_hooks(|hooks| hooks.scene_chunk_manifest = Some(scene_chunk_manifest_hook));
        let mut state = 41;

        let manifest = WinitAppDriver::scene_chunk_manifest(&mut driver, &mut state);

        assert_eq!(state, 42);
        assert_eq!(manifest.len(), 1);
        assert_eq!(manifest.ops_len(), 1);
    }

    #[test]
    fn fn_driver_forwards_accessibility_activation_before_redraw() {
        let mut driver =
            FnDriver::new((), create_window_state, handle_event, render).with_hooks(|hooks| {
                hooks.accessibility_activation_requested =
                    Some(accessibility_activation_requested_hook);
            });
        let mut app = Application::new();
        let mut state = 41;

        WinitAppDriver::accessibility_activation_requested(
            &mut driver,
            &mut app,
            fret_core::AppWindowId::default(),
            &mut state,
        );

        assert_eq!(state, 42);
    }
}
