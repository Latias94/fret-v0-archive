use fret_core::{Event, UiServices, ViewportInputEvent};
use fret_render::{Renderer, RendererPerfFrameSample, WgpuContext};
use fret_runtime::{Application, FrameId, TickId};

use super::{
    EngineFrameUpdate, WindowCreateSpec, WinitCommandContext, WinitEventContext,
    WinitGlobalContext, WinitRenderContext, WinitWindowContext,
};

/// Trait-based runner driver integration.
///
/// New code should prefer the function-pointer adapter when you want a stable
/// “hot anchor” surface for dev hotpatch workflows (see ADR 0105).
///
/// This trait remains public as a compatibility surface while in-tree examples and higher-level
/// bootstrap layers are still generic over it. It is no longer the recommended advanced entry
/// path, and should mainly be used for existing trait-based integrations or generic low-level
/// driver plumbing that has not yet moved to that adapter.
///
/// TODO: Once the adapter covers all required hooks and in-tree call sites have migrated, remove
/// this trait from the public surface so only the function-pointer entrypoint remains.
pub trait WinitAppDriver {
    type WindowState;

    fn init(&mut self, _app: &mut Application, _main_window: fret_core::AppWindowId) {}

    fn gpu_ready(
        &mut self,
        _app: &mut Application,
        _context: &WgpuContext,
        _renderer: &mut Renderer,
    ) {
    }

    /// Dev-only hot reload hook.
    ///
    /// Runner callers should guarantee a "hard reset" boundary that does not require preserving
    /// any previously-registered callbacks. This is intentionally a best-effort hook that allows
    /// app code to reset retained UI runtime state without rebuilding app models.
    fn hot_reload_global(&mut self, _app: &mut Application, _services: &mut dyn UiServices) {}

    /// Dev-only hot reload hook.
    ///
    /// Default behavior is a no-op to keep production behavior unchanged. App code can implement
    /// this to reset per-window retained UI runtime state (e.g. `UiTree`) while preserving models.
    fn hot_reload_window(
        &mut self,
        _app: &mut Application,
        _services: &mut dyn UiServices,
        _window: fret_core::AppWindowId,
        _state: &mut Self::WindowState,
    ) {
    }

    #[allow(clippy::too_many_arguments)]
    fn gpu_frame_prepare(
        &mut self,
        _app: &mut Application,
        _window: fret_core::AppWindowId,
        _state: &mut Self::WindowState,
        _context: &WgpuContext,
        _renderer: &mut Renderer,
        _scale_factor: f32,
    ) {
    }

    #[allow(clippy::too_many_arguments)]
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
        EngineFrameUpdate {
            target_updates: Vec::new(),
            command_buffers: self.record_engine_commands(
                app,
                window,
                state,
                context,
                renderer,
                scale_factor,
                tick_id,
                frame_id,
            ),
            keepalive: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_engine_commands(
        &mut self,
        _app: &mut Application,
        _window: fret_core::AppWindowId,
        _state: &mut Self::WindowState,
        _context: &WgpuContext,
        _renderer: &mut Renderer,
        _scale_factor: f32,
        _tick_id: TickId,
        _frame_id: FrameId,
    ) -> Vec<wgpu::CommandBuffer> {
        Vec::new()
    }

    fn renderer_perf_sample(
        &mut self,
        _app: &mut Application,
        _window: fret_core::AppWindowId,
        _state: &mut Self::WindowState,
        _sample: Option<RendererPerfFrameSample>,
    ) {
    }

    fn scene_chunk_manifest(
        &mut self,
        _state: &mut Self::WindowState,
    ) -> fret_core::SceneChunkManifest {
        fret_core::SceneChunkManifest::default()
    }

    fn viewport_input(&mut self, _app: &mut Application, _event: ViewportInputEvent) {}

    fn dock_op(&mut self, _app: &mut Application, _op: fret_core::DockOp) {}

    fn handle_command(
        &mut self,
        _context: WinitCommandContext<'_, Self::WindowState>,
        _command: fret_runtime::CommandId,
    ) {
    }

    fn handle_global_command(
        &mut self,
        _context: WinitGlobalContext<'_>,
        _command: fret_runtime::CommandId,
    ) {
    }

    fn handle_model_changes(
        &mut self,
        _context: WinitWindowContext<'_, Self::WindowState>,
        _changed: &[fret_runtime::ModelId],
    ) {
    }

    fn handle_global_changes(
        &mut self,
        _context: WinitWindowContext<'_, Self::WindowState>,
        _changed: &[std::any::TypeId],
    ) {
    }

    fn handle_resource_changes(
        &mut self,
        _context: WinitWindowContext<'_, Self::WindowState>,
        _changed: &[fret_runtime::resource::ResourceChange],
    ) {
    }

    fn create_window_state(
        &mut self,
        app: &mut Application,
        window: fret_core::AppWindowId,
    ) -> Self::WindowState;

    fn handle_event(&mut self, context: WinitEventContext<'_, Self::WindowState>, event: &Event);

    fn render(&mut self, context: WinitRenderContext<'_, Self::WindowState>);

    fn window_create_spec(
        &mut self,
        _app: &mut Application,
        _request: &fret_runtime::CreateWindowRequest,
    ) -> Option<WindowCreateSpec> {
        None
    }

    fn window_created(
        &mut self,
        _app: &mut Application,
        _request: &fret_runtime::CreateWindowRequest,
        _new_window: fret_core::AppWindowId,
    ) {
    }

    fn before_close_window(
        &mut self,
        _app: &mut Application,
        _window: fret_core::AppWindowId,
    ) -> bool {
        true
    }

    /// Arms production of the initial semantics tree before the activation redraw begins.
    ///
    /// The runner invokes this in the same turn that consumes the platform activation request.
    /// Implementations must only request/prepare semantics here; publication remains owned by the
    /// normal post-render snapshot hook.
    fn accessibility_activation_requested(
        &mut self,
        _app: &mut Application,
        _window: fret_core::AppWindowId,
        _state: &mut Self::WindowState,
    ) {
    }

    /// Returns the exact semantics publication exposed to the platform adapter.
    ///
    /// The publication coordinates must remain paired with the snapshot so a later native action
    /// can be decoded into one fail-closed [`fret_core::SemanticsActionRequest`].
    fn published_semantics_snapshot(
        &mut self,
        _app: &mut Application,
        _window: fret_core::AppWindowId,
        _state: &mut Self::WindowState,
    ) -> Option<fret_core::PublishedSemanticsSnapshot> {
        None
    }

    /// Routes one backend-neutral accessibility request to the UI owner.
    ///
    /// Hosts translate and forward only. Validation, focus coordination, target dispatch, and the
    /// resulting outcome belong to the UI tree that produced the publication.
    fn accessibility_action(
        &mut self,
        _app: &mut Application,
        _state: &mut Self::WindowState,
        _request: fret_core::SemanticsActionRequest,
    ) -> fret_core::SemanticsActionOutcome {
        fret_core::SemanticsActionOutcome::Rejected(
            fret_core::SemanticsActionRejectReason::UnsupportedAction,
        )
    }
}
