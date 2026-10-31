#[cfg(test)]
use crate::widget::TestNodeBehavior;
use crate::{
    Theme, declarative,
    elements::GlobalElementId,
    widget::{
        CommandAvailability, CommandCx, EventCx, Invalidation, LayoutCx, PaintCx,
        PlatformTextInputCx, SemanticsCx,
    },
};
use fret_core::time::{Duration, Instant};
use fret_core::{
    AppWindowId, Color, Corners, Event, KeyCode, NodeId, Point, PointerEvent, PointerId, Px, Rect,
    Scene, SceneOp, SemanticsNode, SemanticsRole, SemanticsRoot, SemanticsSnapshot, Size,
    TextConstraints, Transform2D, UiServices, ViewId,
};
use fret_runtime::{
    CommandId, Effect, FrameId, InputContext, InputDispatchPhase, KeyChord, ModelId, Platform,
    PlatformCapabilities, TickId,
};
use slotmap::{Key, SecondaryMap, SlotMap};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::sync::{Mutex, OnceLock};

mod bounds_tree;
mod commands;
mod controlled_text;
pub(crate) use controlled_text::PreparedControlledTextTopology;
mod debug;
mod detached;
pub(crate) use detached::{
    DetachedUiSubtree, PreparedUiSubtreeDetachment, PreparedUiSubtreeReattachment,
};
mod dispatch;
mod dispatch_snapshot;
mod fixed_topology_patch;
pub(crate) use fixed_topology_patch::{PreparedFixedTopologyPatch, RetiredKernelFragment};
mod frame_arena;
mod hit_test;
mod identity;
pub(crate) use identity::StableNodeHandle;
use identity::{LiveTopologyEpoch, LiveTopologyIndex};
mod invalidation_dedup;
mod kernel_transfer;
pub(crate) use kernel_transfer::PreparedKernelTransfer;
mod layers;
mod layout;
mod measure;
mod node_storage;
mod observation;
mod paint;
mod paint_cache;
pub(crate) mod paint_style;
mod physical_owner;
mod pointer_gesture;
mod prepaint;
pub(crate) use prepaint::PrepaintAfterLayoutInputs;
#[cfg(test)]
pub(crate) use prepaint::VirtualListPrepaintWindowOutput;
mod profiling;
mod propagation_depth;
mod semantics;
mod shortcuts;
mod small_list;
mod ui_tree_accessibility;
mod ui_tree_accessors;
mod ui_tree_actions;
mod ui_tree_debug;
mod ui_tree_default;
mod ui_tree_focus;
mod ui_tree_input_snapshot;
mod ui_tree_invalidation;
mod ui_tree_invalidation_walk;
mod ui_tree_mutation;
mod ui_tree_outside_press;
mod ui_tree_scratch;
mod ui_tree_semantics;
mod ui_tree_subtree_layout_dirty;
mod ui_tree_text_input;
mod ui_tree_view_cache;
mod ui_tree_widget;
mod util;
mod view_boundary;
use debug::{
    DebugLayoutStackFrame, DebugPaintStackFrame, DebugViewCacheRootRecord,
    DebugWidgetMeasureStackFrame, UiDebugHoverDeclarativeInvalidationCounts,
    UiDebugLayoutDirtySource,
};
pub use debug::{
    PointerOcclusion, UiDebugBoundaryStats, UiDebugCacheRootReuseReason, UiDebugCacheRootStats,
    UiDebugCleanGeometrySolveSkipRejection, UiDebugCommandAvailabilityHotspot, UiDebugDirtyView,
    UiDebugFrameStats, UiDebugGlobalChangeHotspot, UiDebugGlobalChangeUnobserved, UiDebugHitTest,
    UiDebugHoverDeclarativeInvalidationHotspot, UiDebugInvalidationDetail,
    UiDebugInvalidationSource, UiDebugInvalidationWalk, UiDebugLayerInfo,
    UiDebugLayoutDirtyDescendant, UiDebugLayoutEngineMeasureChildHotspot,
    UiDebugLayoutEngineMeasureHotspot, UiDebugLayoutEngineSolve, UiDebugLayoutHotspot,
    UiDebugLayoutRequestBuildRoot, UiDebugLayoutRootApply, UiDebugModelChangeHotspot,
    UiDebugModelChangeUnobserved, UiDebugNotifyRequest, UiDebugPaintTextPrepareHotspot,
    UiDebugPaintWidgetHotspot, UiDebugPrepaintAction, UiDebugPrepaintActionKind,
    UiDebugRetainedVirtualListReconcile, UiDebugRetainedVirtualListReconcileKind,
    UiDebugScrollAxis, UiDebugScrollHandleChange, UiDebugScrollHandleChangeKind,
    UiDebugScrollLayoutKindProfile, UiDebugScrollLayoutPassKind, UiDebugScrollLayoutPhaseProfile,
    UiDebugScrollLayoutProfile, UiDebugScrollNodeTelemetry,
    UiDebugScrollOverflowObservationTelemetry, UiDebugScrollbarTelemetry,
    UiDebugTextConstraintsSnapshot, UiDebugVirtualListWindow,
    UiDebugVirtualListWindowShiftApplyMode, UiDebugVirtualListWindowShiftKind,
    UiDebugVirtualListWindowShiftReason, UiDebugVirtualListWindowShiftSample,
    UiDebugVirtualListWindowSource, UiDebugWidgetMeasureHotspot, UiInputArbitrationSnapshot,
};
pub(crate) use debug::{
    UiDebugVirtualListWindowShiftClassificationInput, classify_virtual_list_window_shift,
    fallback_virtual_list_window_shift_detail,
};
use frame_arena::FrameArenaScratch;
use identity::{ElementNodeIndex, ElementNodeIndexLiveLookup};
use invalidation_dedup::{InvalidationDedupTable, InvalidationVisited};
use measure::{DebugMeasureChildRecord, MeasureReentrancyDiagnostics, MeasureStackKey};
use observation::{
    GlobalObservationIndex, ObservationIndex, ObservationIndexRecordStats,
    ObservationIndexRemoveStats, ObservationMask, ObservationSubscriber,
};
use profiling::{
    LayoutNodeProfileConfig, LayoutNodeProfileState, MeasureNodeProfileConfig,
    MeasureNodeProfileState, ScrollLayoutKindProfileScope,
};
use propagation_depth::PropagationDepthCacheEntry;
#[cfg(test)]
use util::event_allows_hit_test_path_cache_reuse;
use util::{
    TouchPointerDownOutsideCandidate, event_position, interactive_resize_stable_frames_required,
    pointer_type_supports_hover, rect_aabb_transformed, text_wrap_width_bucket_px,
    text_wrap_width_small_step_bucket_px, text_wrap_width_small_step_max_dw_px,
};

#[cfg(feature = "diagnostics")]
pub use debug::{
    UiDebugDispatchSnapshot, UiDebugDispatchSnapshotNode, UiDebugDispatchSnapshotParityReport,
    UiDebugOverlayPolicyDecisionWrite, UiDebugParentSeverWrite, UiDebugRemoveSubtreeFrameContext,
    UiDebugRemoveSubtreeOutcome, UiDebugRemoveSubtreeRecord, UiDebugSetChildrenWrite,
    UiDebugSetLayerVisibleWrite,
};

use hit_test::HitTestPathRoutingCacheState;
use layers::UiLayer;
pub use layers::{OverlayRootOptions, UiLayerId};
use node_storage::{
    ChildrenWritePolicy, Node, NodeKernel, NodeMeasureCache, NodeMeasureCacheKey,
    PrepaintHitTestCache, ViewCacheFlags,
};
pub use paint_cache::PaintCachePolicy;
use paint_cache::{PaintCacheEntry, PaintCacheKey, WindowPaintReplayState};
pub(crate) use pointer_gesture::{
    PointerDownSnapshot, PointerGestureLedger, PointerGestureOwnerKind,
};
use shortcuts::{
    KeydownShortcutParams, PendingShortcut, PointerDownOutsideOutcome, PointerDownOutsideParams,
};
use small_list::{SmallCopyList, SmallNodeList};
pub use view_boundary::{
    BoundarySceneFragmentEntry, BoundarySceneFragmentId, BoundarySceneFragmentProduct,
    BoundarySceneFragmentProductError, BoundarySceneFragmentRejectReason,
};
use view_boundary::{DirtyViewFrontier, PaintCacheEntryState, ViewBoundaryStore};

use dispatch_snapshot::DispatchSnapshotFrameProductState;
pub(crate) use dispatch_snapshot::UiDispatchSnapshot;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct NodePaintPassthrough {
    pub(crate) paint_children: bool,
    pub(crate) clip: bool,
    pub(crate) clip_corner_radii: Option<Corners>,
    pub(crate) foreground: Option<Color>,
}

fn record_layout_invalidation_transition(count: &mut u32, before: bool, after: bool) {
    if before == after {
        return;
    }
    if after {
        *count = count.saturating_add(1);
    } else {
        debug_assert!(*count > 0);
        *count = count.saturating_sub(1);
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct InvalidationFlags {
    pub layout: bool,
    pub paint: bool,
    pub hit_test: bool,
}

impl InvalidationFlags {
    pub fn mark(&mut self, inv: Invalidation) {
        match inv {
            Invalidation::Paint => self.paint = true,
            Invalidation::Layout => {
                self.layout = true;
                self.paint = true;
            }
            Invalidation::HitTest => {
                self.hit_test = true;
                self.layout = true;
                self.paint = true;
            }
            Invalidation::HitTestOnly => {
                self.hit_test = true;
                self.paint = true;
            }
        }
    }

    pub fn clear(&mut self) {
        self.layout = false;
        self.paint = false;
        self.hit_test = false;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowCommandActionAvailabilitySnapshotSignature {
    pub(crate) window: Option<AppWindowId>,
    pub(crate) base_root: Option<NodeId>,
    pub(crate) active_focus_layers: Vec<NodeId>,
    pub(crate) barrier_root: Option<NodeId>,
    pub(crate) focus: Option<NodeId>,
    pub(crate) pending: WindowRuntimeSnapshotPendingSignature,
    pub(crate) commands: WindowCommandActionAvailabilityCommandSetSignature,
    pub(crate) command_availability_revision: u64,
    /// Cache key for action-availability publishing.
    ///
    /// This intentionally excludes pointer-arbitration state and dispatch-phase noise so
    /// high-frequency pointer-move traffic does not keep invalidating the whole snapshot when
    /// the actual command-gating inputs are unchanged.
    pub(crate) input_ctx: WindowCommandActionAvailabilityInputSignature,
    pub(crate) key_contexts: Vec<Arc<str>>,
    pub(crate) command_registry_revision: u64,
    pub(crate) menu_bar_present: bool,
}

impl WindowCommandActionAvailabilitySnapshotSignature {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            window: _,
            base_root: _,
            active_focus_layers: _,
            barrier_root: _,
            focus: _,
            pending,
            commands,
            command_availability_revision: _,
            input_ctx,
            key_contexts,
            command_registry_revision: _,
            menu_bar_present: _,
        } = self;
        let _: &[Arc<str>] = key_contexts;
        pending.retained_product_is_code_free()
            && commands.retained_product_is_code_free()
            && input_ctx.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowRuntimeSnapshotPendingSignature {
    pub(crate) declarative_roots: Vec<NodeId>,
    pub(crate) post_layout_refine_frame: Option<FrameId>,
}

impl WindowRuntimeSnapshotPendingSignature {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            declarative_roots: _,
            post_layout_refine_frame: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WindowCommandActionAvailabilityCommandSetSignature {
    AllRegisteredWidgetCommands,
    FilteredWidgetCommands(Vec<CommandId>),
}

impl WindowCommandActionAvailabilityCommandSetSignature {
    fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::AllRegisteredWidgetCommands => true,
            Self::FilteredWidgetCommands(commands) => {
                let _: &[CommandId] = commands;
                true
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowCommandActionAvailabilityInputSignature {
    pub(crate) platform: Platform,
    pub(crate) caps: PlatformCapabilities,
    pub(crate) ui_has_modal: bool,
    pub(crate) focus_is_text_input: bool,
    pub(crate) text_boundary_mode: fret_runtime::TextBoundaryMode,
    pub(crate) edit_can_undo: bool,
    pub(crate) edit_can_redo: bool,
    pub(crate) router_can_back: bool,
    pub(crate) router_can_forward: bool,
}

impl WindowCommandActionAvailabilityInputSignature {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            platform: _,
            caps,
            ui_has_modal: _,
            focus_is_text_input: _,
            text_boundary_mode: _,
            edit_can_undo: _,
            edit_can_redo: _,
            router_can_back: _,
            router_can_forward: _,
        } = self;
        let _: &PlatformCapabilities = caps;
        true
    }
}

impl From<&InputContext> for WindowCommandActionAvailabilityInputSignature {
    fn from(input_ctx: &InputContext) -> Self {
        Self {
            platform: input_ctx.platform,
            caps: input_ctx.caps.clone(),
            ui_has_modal: input_ctx.ui_has_modal,
            focus_is_text_input: input_ctx.focus_is_text_input,
            text_boundary_mode: input_ctx.text_boundary_mode,
            edit_can_undo: input_ctx.edit_can_undo,
            edit_can_redo: input_ctx.edit_can_redo,
            router_can_back: input_ctx.router_can_back,
            router_can_forward: input_ctx.router_can_forward,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowFocusTraversalAvailabilityCacheKey {
    pub(crate) frame_id: FrameId,
    pub(crate) dispatch_snapshot_generation: u64,
    pub(crate) dispatch_snapshot_topology_epoch: LiveTopologyEpoch,
    pub(crate) window: Option<AppWindowId>,
    pub(crate) active_layer_roots: Vec<NodeId>,
    pub(crate) barrier_root: Option<NodeId>,
    pub(crate) scope_root: Option<NodeId>,
    pub(crate) resolved_scope_root: Option<NodeId>,
    pub(crate) command_availability_revision: u64,
    pub(crate) layout_ready: bool,
    pub(crate) inspection_active: bool,
}

impl WindowFocusTraversalAvailabilityCacheKey {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            frame_id: _,
            dispatch_snapshot_generation: _,
            dispatch_snapshot_topology_epoch: _,
            window: _,
            active_layer_roots: _,
            barrier_root: _,
            scope_root: _,
            resolved_scope_root: _,
            command_availability_revision: _,
            layout_ready: _,
            inspection_active: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone)]
pub(crate) struct WindowFocusTraversalAvailabilityCacheEntry {
    pub(crate) key: WindowFocusTraversalAvailabilityCacheKey,
    pub(crate) availability: CommandAvailability,
    pub(crate) needs_layout_refine: bool,
}

impl WindowFocusTraversalAvailabilityCacheEntry {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            key,
            availability,
            needs_layout_refine: _,
        } = self;
        let availability_is_code_free = match availability {
            CommandAvailability::NotHandled
            | CommandAvailability::Available
            | CommandAvailability::Blocked => true,
        };
        key.retained_product_is_code_free() && availability_is_code_free
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::tree) struct WindowCommandAvailabilityInterestCacheKey {
    pub(in crate::tree) frame_id: FrameId,
    pub(in crate::tree) command_availability_revision: u64,
    pub(in crate::tree) window: Option<AppWindowId>,
}

impl WindowCommandAvailabilityInterestCacheKey {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            frame_id: _,
            command_availability_revision: _,
            window: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone)]
pub(in crate::tree) struct WindowCommandAvailabilityInterestCache {
    pub(in crate::tree) key: WindowCommandAvailabilityInterestCacheKey,
    pub(in crate::tree) by_node: HashMap<NodeId, commands::DeclarativeCommandAvailabilityInterest>,
}

impl WindowCommandAvailabilityInterestCache {
    fn retained_product_is_code_free(&self) -> bool {
        let Self { key, by_node } = self;
        key.retained_product_is_code_free()
            && by_node.values().all(
                commands::DeclarativeCommandAvailabilityInterest::retained_product_is_code_free,
            )
    }
}

#[derive(Debug, Default)]
pub(in crate::tree) struct CommandRoutingSnapshotState {
    command_availability_revision: u64,
    action_availability_signature: Option<WindowCommandActionAvailabilitySnapshotSignature>,
    focus_traversal_availability: Option<WindowFocusTraversalAvailabilityCacheEntry>,
    command_availability_interest: Option<WindowCommandAvailabilityInterestCache>,
}

impl CommandRoutingSnapshotState {
    pub(in crate::tree) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            command_availability_revision: _,
            action_availability_signature,
            focus_traversal_availability,
            command_availability_interest,
        } = self;
        action_availability_signature.as_ref().is_none_or(
            WindowCommandActionAvailabilitySnapshotSignature::retained_product_is_code_free,
        ) && focus_traversal_availability
            .as_ref()
            .is_none_or(WindowFocusTraversalAvailabilityCacheEntry::retained_product_is_code_free)
            && command_availability_interest
                .as_ref()
                .is_none_or(WindowCommandAvailabilityInterestCache::retained_product_is_code_free)
    }

    pub(in crate::tree) fn command_availability_revision(&self) -> u64 {
        self.command_availability_revision
    }

    pub(in crate::tree) fn bump_command_availability_revision(&mut self) {
        self.command_availability_revision = self.command_availability_revision.wrapping_add(1);
        self.invalidate_cached_routes();
    }

    pub(in crate::tree) fn invalidate_cached_routes(&mut self) {
        self.focus_traversal_availability = None;
        self.command_availability_interest = None;
    }

    pub(in crate::tree) fn action_availability_signature(
        &self,
    ) -> Option<&WindowCommandActionAvailabilitySnapshotSignature> {
        self.action_availability_signature.as_ref()
    }

    pub(in crate::tree) fn set_action_availability_signature(
        &mut self,
        signature: WindowCommandActionAvailabilitySnapshotSignature,
    ) {
        self.action_availability_signature = Some(signature);
    }

    pub(in crate::tree) fn clear_action_availability_signature(&mut self) {
        self.action_availability_signature = None;
    }

    pub(in crate::tree) fn focus_traversal_availability(
        &self,
    ) -> Option<&WindowFocusTraversalAvailabilityCacheEntry> {
        self.focus_traversal_availability.as_ref()
    }

    pub(in crate::tree) fn set_focus_traversal_availability(
        &mut self,
        entry: WindowFocusTraversalAvailabilityCacheEntry,
    ) {
        self.focus_traversal_availability = Some(entry);
    }

    pub(in crate::tree) fn command_availability_interest(
        &self,
    ) -> Option<&WindowCommandAvailabilityInterestCache> {
        self.command_availability_interest.as_ref()
    }

    pub(in crate::tree) fn command_availability_interest_mut(
        &mut self,
    ) -> Option<&mut WindowCommandAvailabilityInterestCache> {
        self.command_availability_interest.as_mut()
    }

    pub(in crate::tree) fn reset_command_availability_interest(
        &mut self,
        cache: WindowCommandAvailabilityInterestCache,
    ) {
        self.command_availability_interest = Some(cache);
    }
}

/// Retained UI tree and per-window interaction state machine.
///
/// `UiTree` owns the widget/node graph for a single window and is responsible for:
/// - mounting declarative element roots,
/// - routing input events and commands,
/// - running layout and producing paint scenes,
/// - producing semantics snapshots for accessibility backends,
/// - tracking focus/capture/hover and other interaction state across frames.
///
/// Higher-level driver layers (e.g. `fret-bootstrap`) orchestrate when and how a `UiTree` is
/// ticked and provide portable services through [`fret_runtime::Application`].
pub struct UiTree {
    nodes: SlotMap<NodeId, Node>,
    element_node_index: ElementNodeIndex,
    activation_handlers: HashMap<GlobalElementId, crate::authoring::UiHandlerBinding>,
    overlay_dismiss_handlers: HashMap<GlobalElementId, crate::authoring::UiHandlerBinding>,
    text_edit_handlers: HashMap<GlobalElementId, crate::authoring::UiHandlerBinding>,
    live_topology: LiveTopologyIndex,
    layers: SlotMap<UiLayerId, UiLayer>,
    layer_order: Vec<UiLayerId>,
    root_to_layer: HashMap<NodeId, UiLayerId>,
    base_layer: Option<UiLayerId>,
    focus: Option<NodeId>,
    pending_focus_target: Option<GlobalElementId>,
    captured: HashMap<PointerId, NodeId>,
    pointer_gestures: crate::tree::pointer_gesture::PointerGestureLedger,
    active_touch_drag_target: HashMap<PointerId, GlobalElementId>,
    last_pointer_move_hit: HashMap<PointerId, Option<NodeId>>,
    touch_pointer_down_outside_candidates: HashMap<PointerId, TouchPointerDownOutsideCandidate>,
    hit_test_path_cache: HitTestPathRoutingCacheState,
    hit_test_bounds_trees: bounds_tree::HitTestBoundsTrees,
    last_internal_drag_target: Option<NodeId>,
    window: Option<AppWindowId>,
    ime_allowed: bool,
    ime_composing: bool,
    suppress_text_input_until_key_up: Option<KeyCode>,
    pending_shortcut: PendingShortcut,
    replaying_pending_shortcut: bool,
    alt_menu_bar_arm_key: Option<KeyCode>,
    alt_menu_bar_canceled: bool,
    observed_in_layout: ObservationIndex,
    observed_in_paint: ObservationIndex,
    observed_globals_in_layout: GlobalObservationIndex,
    observed_globals_in_paint: GlobalObservationIndex,
    measure_stack: Vec<MeasureStackKey>,
    measure_cache_this_frame: HashMap<MeasureStackKey, Size>,
    frame_arena: FrameArenaScratch,
    paint_pass: u64,
    scratch_pending_invalidations: HashMap<NodeId, u8>,
    scratch_node_stack: Vec<NodeId>,
    scratch_element_nodes: Vec<(GlobalElementId, NodeId)>,
    scratch_paint_observed_deps_presence: HashSet<GlobalElementId>,
    scratch_paint_observed_deps_presence_active: bool,
    scratch_bounds_records: Vec<(GlobalElementId, Rect)>,
    scratch_element_root_bounds_records: Vec<(GlobalElementId, NodeId, NodeId, Rect)>,
    scratch_prev_element_root_bounds_records: Vec<(GlobalElementId, NodeId, NodeId, Rect)>,
    scratch_visual_bounds_records: Vec<(GlobalElementId, Rect)>,
    measure_reentrancy_diagnostics: MeasureReentrancyDiagnostics,
    layout_engine: crate::layout_engine::TaffyLayoutEngine,
    layout_call_depth: u32,
    layout_performed_nodes: Vec<NodeId>,
    layout_invalidations_count: u32,
    last_layout_frame_id: Option<FrameId>,
    last_layout_bounds: Option<Rect>,
    last_layout_scale_factor: Option<f32>,
    interactive_resize_active: bool,
    interactive_resize_needs_full_rebuild: bool,
    interactive_resize_stable_frames: u8,
    interactive_resize_last_updated_frame: Option<FrameId>,
    interactive_resize_last_bounds_delta: Option<(fret_core::Px, fret_core::Px)>,
    clean_geometry_scroll_side_effect_fallback_nodes: Vec<NodeId>,
    viewport_roots: Vec<(NodeId, Rect)>,
    current_frame_viewport_roots: Vec<(NodeId, Rect)>,
    retained_viewport_root_bounds: HashMap<NodeId, Rect>,
    pending_barrier_relayouts: Vec<NodeId>,
    pending_declarative_window_snapshot_roots: HashSet<NodeId>,
    pending_post_layout_window_runtime_snapshot_refine: bool,
    dispatch_snapshot_products: DispatchSnapshotFrameProductState,
    command_routing_snapshots: CommandRoutingSnapshotState,

    #[cfg(debug_assertions)]
    debug_last_declarative_render_root_frame_id: Option<FrameId>,

    debug_enabled: bool,
    debug_retained_state_ever_used: bool,
    debug_stats: UiDebugFrameStats,
    debug_view_cache_roots: Vec<DebugViewCacheRootRecord>,
    debug_view_cache_contained_relayout_roots: Vec<NodeId>,
    debug_paint_cache_replays: HashMap<NodeId, u32>,
    debug_paint_widget_exclusive_started: Option<Instant>,
    debug_layout_request_build_roots: Vec<UiDebugLayoutRequestBuildRoot>,
    debug_layout_root_applies: Vec<UiDebugLayoutRootApply>,
    debug_layout_engine_solves: Vec<UiDebugLayoutEngineSolve>,
    debug_clean_geometry_solve_skip_rejections:
        HashMap<NodeId, UiDebugCleanGeometrySolveSkipRejection>,
    debug_layout_hotspots: Vec<UiDebugLayoutHotspot>,
    debug_layout_inclusive_hotspots: Vec<UiDebugLayoutHotspot>,
    debug_layout_stack: Vec<DebugLayoutStackFrame>,
    debug_layout_dirty_sources: HashMap<NodeId, UiDebugLayoutDirtySource>,
    debug_widget_measure_hotspots: Vec<UiDebugWidgetMeasureHotspot>,
    debug_widget_measure_stack: Vec<DebugWidgetMeasureStackFrame>,
    debug_paint_widget_hotspots: Vec<UiDebugPaintWidgetHotspot>,
    debug_paint_text_prepare_hotspots: Vec<UiDebugPaintTextPrepareHotspot>,
    debug_paint_stack: Vec<DebugPaintStackFrame>,
    debug_measure_children: HashMap<NodeId, HashMap<NodeId, DebugMeasureChildRecord>>,
    debug_invalidation_walks: Vec<UiDebugInvalidationWalk>,
    debug_model_change_hotspots: Vec<UiDebugModelChangeHotspot>,
    debug_model_change_unobserved: Vec<UiDebugModelChangeUnobserved>,
    debug_global_change_hotspots: Vec<UiDebugGlobalChangeHotspot>,
    debug_global_change_unobserved: Vec<UiDebugGlobalChangeUnobserved>,
    debug_command_availability_hotspots: Vec<UiDebugCommandAvailabilityHotspot>,
    debug_hover_edge_this_frame: bool,
    debug_hover_declarative_invalidations:
        HashMap<NodeId, UiDebugHoverDeclarativeInvalidationCounts>,
    debug_dirty_views: Vec<UiDebugDirtyView>,
    #[cfg(feature = "diagnostics")]
    debug_notify_requests: Vec<UiDebugNotifyRequest>,
    debug_virtual_list_windows: Vec<UiDebugVirtualListWindow>,
    debug_virtual_list_window_shift_samples: Vec<UiDebugVirtualListWindowShiftSample>,
    debug_retained_virtual_list_reconciles: Vec<UiDebugRetainedVirtualListReconcile>,
    debug_scroll_handle_changes: Vec<UiDebugScrollHandleChange>,
    debug_scroll_nodes: Vec<UiDebugScrollNodeTelemetry>,
    debug_scrollbars: Vec<UiDebugScrollbarTelemetry>,
    debug_prepaint_actions: Vec<UiDebugPrepaintAction>,
    #[cfg(feature = "diagnostics")]
    debug_set_children_writes: HashMap<NodeId, UiDebugSetChildrenWrite>,
    #[cfg(feature = "diagnostics")]
    debug_parent_sever_writes: HashMap<NodeId, UiDebugParentSeverWrite>,
    #[cfg(feature = "diagnostics")]
    debug_layer_visible_writes: Vec<UiDebugSetLayerVisibleWrite>,
    #[cfg(feature = "diagnostics")]
    debug_overlay_policy_decisions: Vec<UiDebugOverlayPolicyDecisionWrite>,
    #[cfg(feature = "diagnostics")]
    debug_remove_subtree_frame_context: HashMap<NodeId, UiDebugRemoveSubtreeFrameContext>,
    #[cfg(feature = "diagnostics")]
    debug_removed_subtrees: Vec<UiDebugRemoveSubtreeRecord>,
    #[cfg(feature = "diagnostics")]
    debug_reachable_from_layer_roots: Option<(FrameId, HashSet<NodeId>)>,
    #[cfg(feature = "diagnostics")]
    debug_dispatch_snapshot: Option<UiDispatchSnapshot>,
    #[cfg(feature = "diagnostics")]
    debug_text_constraints_measured: HashMap<NodeId, TextConstraints>,
    #[cfg(feature = "diagnostics")]
    debug_text_constraints_prepared: HashMap<NodeId, TextConstraints>,

    view_cache_enabled: bool,
    paint_cache_policy: PaintCachePolicy,
    inspection_active: bool,
    window_paint_replay: WindowPaintReplayState,
    interaction_cache: prepaint::InteractionCacheState,
    view_boundaries: ViewBoundaryStore,
    retained_paint_cache_entries: slotmap::SecondaryMap<NodeId, PaintCacheEntryState>,

    dirty_view_frontier: DirtyViewFrontier,
    last_redraw_request_tick: Option<TickId>,

    propagation_depth_generation: u32,
    propagation_depth_cache: SecondaryMap<NodeId, PropagationDepthCacheEntry>,
    propagation_chain: Vec<NodeId>,
    propagation_entries: Vec<(u8, u32, u64, NodeId, Invalidation)>,
    invalidation_dedup: InvalidationDedupTable,
    invalidated_layout_nodes: u32,
    invalidated_paint_nodes: u32,
    invalidated_hit_test_nodes: u32,

    semantics: Option<Arc<SemanticsSnapshot>>,
    accessibility: crate::accessibility::AccessibilityState,
    semantics_dirty: bool,
    semantics_dirty_all: bool,
    semantics_requested: bool,
    layout_node_profile: Option<LayoutNodeProfileState>,
    measure_node_profile: Option<MeasureNodeProfileState>,
    scroll_layout_kind_profile_stack: Vec<ScrollLayoutKindProfileScope>,
    deferred_cleanup: Vec<NodeKernel>,
}

impl UiTree {
    #[cfg(test)]
    pub(crate) fn legacy_global_observation_ids_for_test(
        &self,
    ) -> [HashSet<fret_runtime::LegacyGlobalId>; 2] {
        [
            self.observed_globals_in_layout
                .by_id
                .keys()
                .copied()
                .collect(),
            self.observed_globals_in_paint
                .by_id
                .keys()
                .copied()
                .collect(),
        ]
    }

    /// Whether every retained node uses the sealed production kernel.
    ///
    /// The production kernel stores only concrete mechanism state and runtime-issued IDs. Test
    /// behavior trait objects deliberately keep a product incomplete so test-only extensibility
    /// cannot accidentally justify a production attribution proof. Compiling diagnostics support
    /// does not change this classification by itself. A tree that has actually enabled debug
    /// recording remains incomplete because its retained telemetry can contain unowned static
    /// callsite strings.
    pub(crate) fn retained_product_is_code_free(&self, mut node_visits: Option<&mut u64>) -> bool {
        let Self {
            nodes,
            element_node_index,
            activation_handlers,
            overlay_dismiss_handlers,
            text_edit_handlers,
            live_topology,
            layers,
            layer_order: _,
            root_to_layer: _,
            base_layer: _,
            focus: _,
            pending_focus_target: _,
            captured: _,
            pointer_gestures,
            active_touch_drag_target: _,
            last_pointer_move_hit: _,
            touch_pointer_down_outside_candidates,
            hit_test_path_cache,
            hit_test_bounds_trees,
            last_internal_drag_target: _,
            window: _,
            ime_allowed: _,
            ime_composing: _,
            suppress_text_input_until_key_up: _,
            pending_shortcut,
            replaying_pending_shortcut: _,
            alt_menu_bar_arm_key: _,
            alt_menu_bar_canceled: _,
            observed_in_layout,
            observed_in_paint,
            observed_globals_in_layout,
            observed_globals_in_paint,
            measure_stack,
            measure_cache_this_frame,
            frame_arena,
            paint_pass: _,
            scratch_pending_invalidations: _,
            scratch_node_stack: _,
            scratch_element_nodes: _,
            scratch_paint_observed_deps_presence: _,
            scratch_paint_observed_deps_presence_active: _,
            scratch_bounds_records: _,
            scratch_element_root_bounds_records: _,
            scratch_prev_element_root_bounds_records: _,
            scratch_visual_bounds_records: _,
            measure_reentrancy_diagnostics,
            layout_engine,
            layout_call_depth: _,
            layout_performed_nodes: _,
            layout_invalidations_count: _,
            last_layout_frame_id: _,
            last_layout_bounds: _,
            last_layout_scale_factor: _,
            interactive_resize_active: _,
            interactive_resize_needs_full_rebuild: _,
            interactive_resize_stable_frames: _,
            interactive_resize_last_updated_frame: _,
            interactive_resize_last_bounds_delta: _,
            clean_geometry_scroll_side_effect_fallback_nodes: _,
            viewport_roots: _,
            current_frame_viewport_roots: _,
            retained_viewport_root_bounds: _,
            pending_barrier_relayouts: _,
            pending_declarative_window_snapshot_roots: _,
            pending_post_layout_window_runtime_snapshot_refine: _,
            dispatch_snapshot_products,
            command_routing_snapshots,
            #[cfg(debug_assertions)]
                debug_last_declarative_render_root_frame_id: _,
            debug_enabled,
            debug_retained_state_ever_used,
            debug_stats: _,
            debug_view_cache_roots: _,
            debug_view_cache_contained_relayout_roots: _,
            debug_paint_cache_replays: _,
            debug_paint_widget_exclusive_started: _,
            debug_layout_request_build_roots: _,
            debug_layout_root_applies: _,
            debug_layout_engine_solves: _,
            debug_clean_geometry_solve_skip_rejections: _,
            debug_layout_hotspots: _,
            debug_layout_inclusive_hotspots: _,
            debug_layout_stack: _,
            debug_layout_dirty_sources: _,
            debug_widget_measure_hotspots: _,
            debug_widget_measure_stack: _,
            debug_paint_widget_hotspots: _,
            debug_paint_text_prepare_hotspots: _,
            debug_paint_stack: _,
            debug_measure_children: _,
            debug_invalidation_walks: _,
            debug_model_change_hotspots: _,
            debug_model_change_unobserved: _,
            debug_global_change_hotspots: _,
            debug_global_change_unobserved: _,
            debug_command_availability_hotspots: _,
            debug_hover_edge_this_frame: _,
            debug_hover_declarative_invalidations: _,
            debug_dirty_views: _,
            #[cfg(feature = "diagnostics")]
                debug_notify_requests: _,
            debug_virtual_list_windows: _,
            debug_virtual_list_window_shift_samples: _,
            debug_retained_virtual_list_reconciles: _,
            debug_scroll_handle_changes: _,
            debug_scroll_nodes: _,
            debug_scrollbars: _,
            debug_prepaint_actions: _,
            #[cfg(feature = "diagnostics")]
                debug_set_children_writes: _,
            #[cfg(feature = "diagnostics")]
                debug_parent_sever_writes: _,
            #[cfg(feature = "diagnostics")]
                debug_layer_visible_writes: _,
            #[cfg(feature = "diagnostics")]
                debug_overlay_policy_decisions: _,
            #[cfg(feature = "diagnostics")]
                debug_remove_subtree_frame_context: _,
            #[cfg(feature = "diagnostics")]
                debug_removed_subtrees: _,
            #[cfg(feature = "diagnostics")]
                debug_reachable_from_layer_roots: _,
            #[cfg(feature = "diagnostics")]
                debug_dispatch_snapshot: _,
            #[cfg(feature = "diagnostics")]
                debug_text_constraints_measured: _,
            #[cfg(feature = "diagnostics")]
                debug_text_constraints_prepared: _,
            view_cache_enabled: _,
            paint_cache_policy,
            inspection_active: _,
            window_paint_replay,
            interaction_cache,
            view_boundaries,
            retained_paint_cache_entries,
            dirty_view_frontier,
            last_redraw_request_tick: _,
            propagation_depth_generation: _,
            propagation_depth_cache,
            propagation_chain: _,
            propagation_entries: _,
            invalidation_dedup,
            invalidated_layout_nodes: _,
            invalidated_paint_nodes: _,
            invalidated_hit_test_nodes: _,
            semantics,
            accessibility,
            semantics_dirty: _,
            semantics_dirty_all: _,
            semantics_requested: _,
            layout_node_profile,
            measure_node_profile,
            scroll_layout_kind_profile_stack,
            deferred_cleanup,
        } = self;

        !debug_enabled
            && !debug_retained_state_ever_used
            && element_node_index.retained_product_is_code_free()
            && activation_handlers
                .values()
                .all(crate::authoring::UiHandlerBinding::retained_product_is_code_free)
            && overlay_dismiss_handlers
                .values()
                .all(crate::authoring::UiHandlerBinding::retained_product_is_code_free)
            && text_edit_handlers
                .values()
                .all(crate::authoring::UiHandlerBinding::retained_product_is_code_free)
            && live_topology.retained_product_is_code_free()
            && layers
                .values()
                .all(crate::tree::layers::UiLayer::retained_product_is_code_free)
            && pointer_gestures.retained_product_is_code_free()
            && touch_pointer_down_outside_candidates
                .values()
                .all(TouchPointerDownOutsideCandidate::retained_product_is_code_free)
            && hit_test_path_cache.retained_product_is_code_free()
            && hit_test_bounds_trees.retained_product_is_code_free()
            && observed_in_layout.retained_product_is_code_free()
            && observed_in_paint.retained_product_is_code_free()
            && observed_globals_in_layout.retained_product_is_code_free()
            && observed_globals_in_paint.retained_product_is_code_free()
            && pending_shortcut.retained_product_is_code_free()
            && measure_stack
                .iter()
                .all(MeasureStackKey::retained_product_is_code_free)
            && measure_cache_this_frame
                .keys()
                .all(MeasureStackKey::retained_product_is_code_free)
            && frame_arena.retained_product_is_code_free()
            && measure_reentrancy_diagnostics.retained_product_is_code_free()
            && layout_engine.retained_product_is_code_free()
            && dispatch_snapshot_products.retained_product_is_code_free()
            && command_routing_snapshots.retained_product_is_code_free()
            && paint_cache_policy.retained_product_is_code_free()
            && window_paint_replay.retained_product_is_code_free()
            && interaction_cache.retained_product_is_code_free()
            && view_boundaries.retained_product_is_code_free()
            && retained_paint_cache_entries
                .values()
                .all(PaintCacheEntryState::retained_product_is_code_free)
            && dirty_view_frontier.retained_product_is_code_free()
            && propagation_depth_cache
                .values()
                .all(PropagationDepthCacheEntry::retained_product_is_code_free)
            && invalidation_dedup.retained_product_is_code_free()
            && semantics.as_ref().is_none_or(|snapshot| {
                // SemanticsSnapshot is the sealed fret-core accessibility DTO. The runtime-owned
                // tree retains no platform callback or decoded provider value through this leaf.
                let _: &SemanticsSnapshot = snapshot;
                true
            })
            && accessibility.retained_product_is_code_free()
            && layout_node_profile
                .as_ref()
                .is_none_or(LayoutNodeProfileState::retained_product_is_code_free)
            && measure_node_profile
                .as_ref()
                .is_none_or(MeasureNodeProfileState::retained_product_is_code_free)
            && scroll_layout_kind_profile_stack
                .iter()
                .all(ScrollLayoutKindProfileScope::retained_product_is_code_free)
            && nodes.values().all(|node| {
                if let Some(visits) = node_visits.as_deref_mut() {
                    *visits = visits.saturating_add(1);
                }
                node.retained_product_is_code_free()
            })
            && deferred_cleanup
                .iter()
                .all(NodeKernel::retained_product_is_code_free)
    }
}

#[cfg(test)]
thread_local! {
    static COMMAND_AVAILABILITY_INTEREST_PROBE_COUNT: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
    static COMMAND_AVAILABILITY_INTEREST_PROBE_ENABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    static COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_COUNT: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
    static COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_ENABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
    static COMMAND_AVAILABILITY_WIDGET_PROBE_COUNT: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
    static COMMAND_AVAILABILITY_WIDGET_PROBE_ENABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn reset_command_availability_interest_probe_count() {
    COMMAND_AVAILABILITY_INTEREST_PROBE_COUNT.with(|count| count.set(0));
    COMMAND_AVAILABILITY_INTEREST_PROBE_ENABLED.with(|enabled| enabled.set(true));
}

#[cfg(test)]
pub(crate) fn record_command_availability_interest_probe() {
    COMMAND_AVAILABILITY_INTEREST_PROBE_ENABLED.with(|enabled| {
        if enabled.get() {
            COMMAND_AVAILABILITY_INTEREST_PROBE_COUNT.with(|count| {
                count.set(count.get().saturating_add(1));
            });
        }
    });
}

#[cfg(test)]
pub(crate) fn take_command_availability_interest_probe_count() -> usize {
    COMMAND_AVAILABILITY_INTEREST_PROBE_ENABLED.with(|enabled| enabled.set(false));
    COMMAND_AVAILABILITY_INTEREST_PROBE_COUNT.with(|count| count.get())
}

#[cfg(test)]
pub(crate) fn reset_command_availability_subtree_interest_probe_count() {
    COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_COUNT.with(|count| count.set(0));
    COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_ENABLED.with(|enabled| enabled.set(true));
}

#[cfg(test)]
pub(crate) fn record_command_availability_subtree_interest_probe() {
    COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_ENABLED.with(|enabled| {
        if enabled.get() {
            COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_COUNT.with(|count| {
                count.set(count.get().saturating_add(1));
            });
        }
    });
}

#[cfg(test)]
pub(crate) fn take_command_availability_subtree_interest_probe_count() -> usize {
    COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_ENABLED.with(|enabled| enabled.set(false));
    COMMAND_AVAILABILITY_SUBTREE_INTEREST_PROBE_COUNT.with(|count| count.get())
}

#[cfg(test)]
pub(crate) fn reset_command_availability_widget_probe_count() {
    COMMAND_AVAILABILITY_WIDGET_PROBE_COUNT.with(|count| count.set(0));
    COMMAND_AVAILABILITY_WIDGET_PROBE_ENABLED.with(|enabled| enabled.set(true));
}

#[cfg(test)]
pub(crate) fn record_command_availability_widget_probe() {
    COMMAND_AVAILABILITY_WIDGET_PROBE_ENABLED.with(|enabled| {
        if enabled.get() {
            COMMAND_AVAILABILITY_WIDGET_PROBE_COUNT.with(|count| {
                count.set(count.get().saturating_add(1));
            });
        }
    });
}

#[cfg(test)]
pub(crate) fn take_command_availability_widget_probe_count() -> usize {
    COMMAND_AVAILABILITY_WIDGET_PROBE_ENABLED.with(|enabled| enabled.set(false));
    COMMAND_AVAILABILITY_WIDGET_PROBE_COUNT.with(|count| count.get())
}

#[cfg(test)]
mod tests;
