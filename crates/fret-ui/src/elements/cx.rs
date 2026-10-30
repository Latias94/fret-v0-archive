use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::hash::Hash;
use std::panic::{AssertUnwindSafe, Location, catch_unwind, resume_unwind};
use std::sync::Arc;
#[cfg(debug_assertions)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use smallvec::SmallVec;

use fret_core::input::PointerType;
use fret_core::window::{ColorScheme, ContrastPreference, ForcedColorsMode};
use fret_core::{
    AppWindowId, Color, Edges, EffectChain, EffectMode, EffectQuality, NodeId, Px, Rect,
};
use fret_runtime::census::FrameCodeCarrier;
use fret_runtime::ui_integration::{
    finish_frame_carrier, finish_frame_carrier_without_reap, request_ui_placement_work_restart,
};
use fret_runtime::window_publication::ViewPlacementId;
use fret_runtime::{
    Application, CommandId, Effect, FrameId, Model, ModelId, ModelUpdateError, TimerToken,
};

use crate::action::OnHoverChange;
use crate::action::{
    AccessibilityActionHooks, ActionRouteHooks, CommandActionHooks, CommandAvailabilityActionHooks,
    KeyActionHooks, LayerInteractionActionHooks, OnAccessibilityNumericStep,
    OnAccessibilitySetNumericValue, OnActivate, OnActivateFocus, OnCommand, OnCommandAvailability,
    OnKeyDown, OnLayerInteractionPointerMove, OnLayerInteractionRequest, OnPinchGesture,
    OnPointerCancel, OnPointerDown, OnPointerMove, OnPointerUp, OnPressablePointerDown,
    OnPressablePointerMove, OnPressablePointerUp, OnRovingActiveChange, OnRovingNavigate,
    OnRovingTypeahead, OnSelectableTextActivateSpan, OnTimer, OnWheel, PointerActionHooks,
    PressableActionHooks, PressableHoverActionHooks, PressablePointerUpResult, RovingActionHooks,
    SelectableTextActionHooks, TimerActionHooks,
};
use crate::canvas::{
    CanvasPaintHooks, CanvasPainter, CanvasPrepaintCx, OnCanvasPaint, OnCanvasPrepaint,
};
use crate::element::{
    AnyElement, BackdropSourceGroupProps, CanvasProps, ColumnProps, CompositeGroupProps,
    ContainerProps, EffectLayerProps, ElementKind, FlexProps, FocusTraversalGateProps,
    ForegroundScopeProps, GridProps, HitTestGateProps, HoverRegionProps, ImageProps,
    InteractivityGateProps, LayoutQueryRegionProps, LayoutStyle, ManagedSurfaceProps,
    MaskLayerProps, OpacityProps, PointerRegionProps, PressableProps, PressableState,
    ResizablePanelGroupProps, RowProps, ScrollProps, ScrollbarProps, SelectableTextProps,
    SpacerProps, SpinnerProps, StackProps, StyledTextProps, SvgIconProps, SvgImageProps,
    TextAreaProps, TextInputProps, TextProps, ViewportSurfaceProps, VirtualListOptions,
    VirtualListProps, VisualTransformProps,
};
use crate::element_key::ElementKey;
use crate::interaction_snapshot::{
    InteractionIdentityLineage, InteractionIdentitySegment, InteractionPlacement,
    InteractionTargetCatalog,
};
use crate::managed_surface::{
    ManagedSurfaceCommandAvailabilityCx, ManagedSurfaceCommandCx, ManagedSurfaceEventCx,
    ManagedSurfaceHooks, ManagedSurfaceLayoutCx, ManagedSurfacePaintCx, ManagedSurfacePrepaintCx,
    OnManagedSurfaceCommand, OnManagedSurfaceCommandAvailability, OnManagedSurfaceEvent,
    OnManagedSurfaceLayout, OnManagedSurfacePaint, OnManagedSurfacePrepaint,
};
use crate::overlay_placement::{AnchoredPanelLayoutTrace, Side};
use crate::virtual_list::VirtualListState;
use crate::widget::Invalidation;
use crate::{SvgSource, Theme};
use fret_core::window::WindowMetricsService;

use super::hash::{callsite_hash, derive_child_id, stable_hash};
use super::runtime::EnvironmentQueryKey;
#[cfg(feature = "diagnostics")]
use super::runtime::IdentityDiagnosticsRecord;
use super::{ContinuousFrames, ElementRuntime, GlobalElementId, WindowElementState, global_root};

fn chain_timer_handlers(existing: Option<OnTimer>, handler: OnTimer) -> Option<OnTimer> {
    match existing {
        None => Some(handler),
        Some(prev) => Some(Arc::new(move |cx, token| {
            prev(cx, token) || handler(cx, token)
        })),
    }
}

/// Per-frame view construction context passed to declarative element constructors.
///
/// `ElementContext` exposes:
/// - a mutable handle to the runtime [`Application`] (`cx.app`),
/// - the current window id and frame id,
/// - helper constructors for common element kinds (containers, text, input, overlays, etc.),
/// - access to theme and environment queries.
///
/// It is created and owned by [`crate::UiTree`] and should be treated as an ephemeral,
/// frame-scoped API.
pub struct ElementContext<'a> {
    pub app: &'a mut Application,
    pub window: AppWindowId,
    pub frame_id: FrameId,
    pub bounds: Rect,
    #[cfg(debug_assertions)]
    render_pass_id: u64,
    window_state: &'a mut WindowElementState,
    stack: Vec<GlobalElementId>,
    frame_providers: Vec<FrameProvider>,
    observation_owner_overrides: Vec<GlobalElementId>,
    state_slot_owners: HashMap<GlobalElementId, GlobalElementId>,
    callsite_counters: Vec<CallsiteCounters>,
    interaction_lineages: Vec<InteractionIdentityLineage>,
    interaction_placements: Vec<InteractionPlacement>,
    view_placement_element_observations: HashMap<GlobalElementId, Option<ViewPlacementId>>,
    interaction_targets: InteractionTargetCatalog,
    view_cache_should_reuse: Option<&'a mut dyn FnMut(NodeId) -> bool>,
    virtual_window_render_seeds:
        Option<&'a HashMap<GlobalElementId, crate::virtual_list::VirtualWindowRenderSeed>>,
    published_environment: Option<crate::environment::PublishedEnvironment>,
}

/// Explicit access contract for APIs that only need to land UI through an [`ElementContext`].
///
/// This keeps extracted helper/render-authoring surfaces free to accept a narrower context-access
/// capability instead of hard-coding the concrete element context or relying on implicit `Deref`
/// bridges from facade types.
pub trait ElementContextAccess<'a> {
    fn elements(&mut self) -> &mut ElementContext<'a>;
}

impl<'a> ElementContextAccess<'a> for ElementContext<'a> {
    fn elements(&mut self) -> &mut ElementContext<'a> {
        self
    }
}

type CallsiteCounters = SmallVec<[(u64, u32); 16]>;

enum InteractionIdentityStep {
    Inherit(InteractionIdentitySegment),
    StableName(InteractionIdentitySegment),
    Poison,
}

enum InteractionCallsiteKind {
    Positional,
    StableName(Arc<str>),
    Poison,
}

#[cfg(debug_assertions)]
static NEXT_RENDER_PASS_ID: AtomicU64 = AtomicU64::new(1);

#[cfg(debug_assertions)]
fn next_render_pass_id() -> u64 {
    NEXT_RENDER_PASS_ID.fetch_add(1, Ordering::Relaxed)
}

struct FrameProvider {
    owner: GlobalElementId,
    carrier: FrameCodeCarrier<Box<dyn Any>>,
}

impl FrameProvider {
    fn finish(self) {
        finish_frame_carrier(self.carrier);
    }

    fn finish_without_reap(self) {
        finish_frame_carrier_without_reap(self.carrier);
    }
}

struct LocalModelSlot<T> {
    model: Option<Model<T>>,
}

#[cfg(debug_assertions)]
#[derive(Default)]
struct RenderEvaluationCallsiteDiagnostics {
    last_render_pass_id: u64,
    calls_in_render_pass: u32,
}

#[cfg(debug_assertions)]
fn note_call_in_render_evaluation(
    diagnostics: &mut RenderEvaluationCallsiteDiagnostics,
    render_pass_id: u64,
) -> bool {
    if diagnostics.last_render_pass_id != render_pass_id {
        diagnostics.last_render_pass_id = render_pass_id;
        diagnostics.calls_in_render_pass = 0;
    }
    diagnostics.calls_in_render_pass = diagnostics.calls_in_render_pass.saturating_add(1);
    diagnostics.calls_in_render_pass == 2
}

impl<T> Default for LocalModelSlot<T> {
    fn default() -> Self {
        Self { model: None }
    }
}

fn bump_callsite_counter(counters: &mut CallsiteCounters, callsite: u64) -> u64 {
    for (seen, next) in counters.iter_mut() {
        if *seen != callsite {
            continue;
        }
        let slot = (*next) as u64;
        *next = next.saturating_add(1);
        return slot;
    }
    counters.push((callsite, 1));
    0
}

impl<'a> ElementContext<'a> {
    pub(crate) fn collect_children(
        &mut self,
        children: impl IntoIterator<Item = AnyElement>,
    ) -> Vec<AnyElement> {
        children.into_iter().collect()
    }

    pub(crate) fn retained_virtual_list_row_any_element(
        &mut self,
        key: crate::ItemKey,
        index: usize,
        row: &crate::windowed_surface_host::RetainedVirtualListRowFn,
    ) -> AnyElement {
        let observation_owner = self.observation_owner();
        self.keyed(key, |cx| {
            let boundary = cx.root_id();
            cx.window_state.begin_retained_subtree_scope(boundary);
            cx.observation_owner_overrides.push(observation_owner);
            let element = (row)(cx, index);
            let popped_owner = cx.observation_owner_overrides.pop();
            debug_assert_eq!(popped_owner, Some(observation_owner));
            cx.record_retained_subtree_declarative_membership(
                boundary,
                std::slice::from_ref(&element),
            );
            cx.window_state.end_retained_subtree_scope(boundary);
            cx.window_state
                .declare_retained_subtree_boundary(element.id, boundary);
            element
        })
    }

    pub fn new(
        app: &'a mut Application,
        runtime: &'a mut ElementRuntime,
        window: AppWindowId,
        bounds: Rect,
        root: GlobalElementId,
    ) -> Self {
        let frame_id = app.frame_id();
        runtime.prepare_window_for_frame(window, frame_id);

        let window_state = runtime.for_window_mut(window);
        window_state.mark_authoring_identity_seen(root);

        Self {
            app,
            window,
            frame_id,
            bounds,
            #[cfg(debug_assertions)]
            render_pass_id: next_render_pass_id(),
            window_state,
            stack: vec![root],
            frame_providers: Vec::new(),
            observation_owner_overrides: Vec::new(),
            state_slot_owners: HashMap::new(),
            callsite_counters: vec![CallsiteCounters::new()],
            interaction_lineages: vec![InteractionIdentityLineage::Unstable],
            interaction_placements: vec![InteractionPlacement::WindowRoot],
            view_placement_element_observations: HashMap::new(),
            interaction_targets: InteractionTargetCatalog::default(),
            view_cache_should_reuse: None,
            virtual_window_render_seeds: None,
            published_environment: None,
        }
    }

    pub(crate) fn set_view_cache_should_reuse(&mut self, f: &'a mut dyn FnMut(NodeId) -> bool) {
        self.view_cache_should_reuse = Some(f);
    }

    pub(crate) fn set_observation_owner_override(&mut self, owner: GlobalElementId) {
        debug_assert!(self.observation_owner_overrides.is_empty());
        self.observation_owner_overrides.push(owner);
    }

    pub fn new_for_root_name(
        app: &'a mut Application,
        runtime: &'a mut ElementRuntime,
        window: AppWindowId,
        bounds: Rect,
        root_name: &str,
    ) -> Self {
        let root = global_root(window, root_name);
        #[cfg(feature = "diagnostics")]
        {
            let cx = Self::new(app, runtime, window, bounds, root);
            cx.window_state
                .record_debug_root(cx.frame_id, root, root_name);
            cx
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            Self::new(app, runtime, window, bounds, root)
        }
    }

    /// Request full widget-command action availability for a window-level command surface.
    ///
    /// Surfaces such as global command palettes intentionally consume the complete host command
    /// catalog. Narrower surfaces should prefer
    /// [`Self::request_window_command_action_availability_for_commands`] so dense component frames
    /// do not pay for unrelated widget-command probes.
    pub fn request_all_window_command_action_availability(&mut self) {
        self.window_state.request_all_command_action_availability();
    }

    /// Request widget-command action availability for a caller-owned command set.
    ///
    /// The runtime keeps the default snapshot publisher conservative when no surface declares a
    /// demand. Once surfaces do declare demand, only the requested widget commands are published;
    /// omitted commands remain unknown to cross-surface gating rather than disabled.
    pub fn request_window_command_action_availability_for_commands(
        &mut self,
        commands: impl IntoIterator<Item = CommandId>,
    ) {
        self.window_state
            .request_command_action_availability_for_commands(commands);
    }

    pub(crate) fn new_for_existing_window_state(
        app: &'a mut Application,
        window: AppWindowId,
        bounds: Rect,
        root: GlobalElementId,
        window_state: &'a mut WindowElementState,
    ) -> Self {
        let frame_id = app.frame_id();
        window_state.mark_authoring_identity_seen(root);
        Self {
            app,
            window,
            frame_id,
            bounds,
            #[cfg(debug_assertions)]
            render_pass_id: next_render_pass_id(),
            window_state,
            stack: vec![root],
            frame_providers: Vec::new(),
            observation_owner_overrides: Vec::new(),
            state_slot_owners: HashMap::new(),
            callsite_counters: vec![CallsiteCounters::new()],
            interaction_lineages: vec![InteractionIdentityLineage::Unstable],
            interaction_placements: vec![InteractionPlacement::WindowRoot],
            view_placement_element_observations: HashMap::new(),
            interaction_targets: InteractionTargetCatalog::default(),
            view_cache_should_reuse: None,
            virtual_window_render_seeds: None,
            published_environment: None,
        }
    }

    pub(crate) fn new_for_window_publication(
        app: &'a mut Application,
        window: AppWindowId,
        bounds: Rect,
        root: GlobalElementId,
        root_name: &str,
        window_state: &'a mut WindowElementState,
    ) -> Self {
        let mut cx = Self::new_for_existing_window_state(app, window, bounds, root, window_state);
        let lineage = InteractionIdentityLineage::window_root(root_name);
        cx.interaction_targets
            .record(root, InteractionPlacement::WindowRoot, &lineage);
        cx.interaction_lineages[0] = lineage;
        cx
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new_for_window_placement_patch(
        app: &'a mut Application,
        window: AppWindowId,
        bounds: Rect,
        root: GlobalElementId,
        placement: InteractionPlacement,
        lineage: InteractionIdentityLineage,
        window_state: &'a mut WindowElementState,
    ) -> Self {
        let mut cx = Self::new_for_existing_window_state(app, window, bounds, root, window_state);
        let observed_placement = match placement {
            InteractionPlacement::WindowRoot => None,
            InteractionPlacement::View(placement) => Some(placement),
        };
        cx.view_placement_element_observations
            .insert(root, observed_placement);
        cx.interaction_targets.record(root, placement, &lineage);
        cx.interaction_placements[0] = placement;
        cx.interaction_lineages[0] = lineage;
        cx
    }

    pub(crate) fn set_virtual_window_render_seeds(
        &mut self,
        seeds: &'a HashMap<GlobalElementId, crate::virtual_list::VirtualWindowRenderSeed>,
    ) {
        self.virtual_window_render_seeds = Some(seeds);
    }

    pub(crate) fn set_published_environment(
        &mut self,
        environment: crate::environment::PublishedEnvironment,
    ) {
        self.published_environment = Some(environment);
    }

    fn theme_cache_fingerprint(&self) -> u64 {
        self.published_environment.as_ref().map_or_else(
            || Theme::global(&*self.app).revision(),
            |environment| environment.cache_key().fingerprint(),
        )
    }

    /// Framework-internal diagnostics hook for repeated same-callsite use within one render
    /// evaluation.
    ///
    /// This is not a public authoring API; it exists so higher-level facade code can reuse the
    /// kernel's identity/evaluation substrate instead of maintaining duplicate bookkeeping.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn note_repeated_call_in_render_evaluation_at(
        &mut self,
        loc: &'static Location<'static>,
    ) -> bool {
        let key = (loc.file(), loc.line(), loc.column());
        self.keyed_at(loc, key, |cx| {
            let render_pass_id = cx.render_pass_id;
            cx.root_state(
                RenderEvaluationCallsiteDiagnostics::default,
                |diagnostics| note_call_in_render_evaluation(diagnostics, render_pass_id),
            )
        })
    }

    #[cfg(not(debug_assertions))]
    #[doc(hidden)]
    pub fn note_repeated_call_in_render_evaluation_at(
        &mut self,
        _loc: &'static Location<'static>,
    ) -> bool {
        false
    }

    pub fn root_id(&self) -> GlobalElementId {
        *self.stack.last().expect("root exists")
    }

    fn current_interaction_lineage(&self) -> InteractionIdentityLineage {
        self.interaction_lineages
            .last()
            .cloned()
            .expect("interaction lineage exists for the current element scope")
    }

    pub(crate) fn placement_authoring_context_seed(
        &self,
    ) -> (InteractionPlacement, InteractionIdentityLineage) {
        let placement = *self
            .interaction_placements
            .last()
            .expect("interaction placement exists for the current lowering scope");
        (placement, self.current_interaction_lineage())
    }

    fn push_interaction_identity(
        &mut self,
        element: GlobalElementId,
        step: InteractionIdentityStep,
    ) {
        let current = self.current_interaction_lineage();
        let lineage = match step {
            InteractionIdentityStep::Inherit(segment) => current.inherit(segment),
            InteractionIdentityStep::StableName(segment) => current.stable_name(segment),
            InteractionIdentityStep::Poison => current.poison(),
        };
        let placement = *self
            .interaction_placements
            .last()
            .expect("interaction placement exists for the current lowering scope");
        let observed_placement = match placement {
            InteractionPlacement::WindowRoot => None,
            InteractionPlacement::View(placement) => Some(placement),
        };
        match self.view_placement_element_observations.entry(element) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(observed_placement);
            }
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                entry.insert(None);
            }
        }
        self.interaction_targets
            .record(element, placement, &lineage);
        self.interaction_lineages.push(lineage);
    }

    fn pop_interaction_identity(&mut self) {
        self.interaction_lineages
            .pop()
            .expect("interaction identity scope must be balanced");
        debug_assert_eq!(self.interaction_lineages.len(), self.stack.len());
    }

    pub(crate) fn with_interaction_view_placement<R>(
        &mut self,
        placement: ViewPlacementId,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        self.interaction_placements
            .push(InteractionPlacement::View(placement));
        let previous = self.current_interaction_lineage();
        let view_lineage = previous.view_placement(placement);
        *self
            .interaction_lineages
            .last_mut()
            .expect("View interaction lineage has a current element scope") = view_lineage;
        let output = f(self);
        self.interaction_placements
            .pop()
            .expect("View interaction placement must be balanced");
        *self
            .interaction_lineages
            .last_mut()
            .expect("View interaction lineage has a current element scope") = previous;
        output
    }

    pub(crate) fn take_interaction_target_catalog(&mut self) -> InteractionTargetCatalog {
        std::mem::take(&mut self.interaction_targets)
    }

    pub(crate) fn take_view_placement_element_index(
        &mut self,
    ) -> crate::interaction_snapshot::ViewPlacementElementIndex {
        crate::interaction_snapshot::ViewPlacementElementIndex::from_observations(std::mem::take(
            &mut self.view_placement_element_observations,
        ))
    }

    fn observation_owner(&self) -> GlobalElementId {
        self.window_state
            .current_view_cache_root()
            .or_else(|| self.observation_owner_overrides.last().copied())
            .unwrap_or_else(|| self.root_id())
    }

    pub(crate) fn application_mut(&mut self) -> &mut Application {
        self.app
    }

    pub(crate) fn new_any_element(
        &mut self,
        id: GlobalElementId,
        kind: ElementKind,
        children: Vec<AnyElement>,
    ) -> AnyElement {
        let layout_direction = self
            .provided::<fret_core::LayoutDirection>()
            .copied()
            .unwrap_or_default();
        AnyElement::new(id, kind, children).with_layout_direction(layout_direction)
    }

    fn collect_declarative_subtree_membership(
        &self,
        children: &[AnyElement],
    ) -> (Vec<GlobalElementId>, Vec<GlobalElementId>) {
        let mut elements: Vec<GlobalElementId> = Vec::with_capacity(children.len());
        let mut layout_query_regions: Vec<GlobalElementId> = Vec::new();

        let mut stack: Vec<&AnyElement> = children.iter().rev().collect();
        while let Some(element) = stack.pop() {
            elements.push(element.id);
            if matches!(element.kind, ElementKind::LayoutQueryRegion(_)) {
                layout_query_regions.push(element.id);
            }

            if matches!(element.kind, ElementKind::ViewCache(_)) && element.children.is_empty() {
                if let Some(recorded) = self.window_state.view_cache_elements_for_root(element.id) {
                    elements.extend(recorded.iter().copied().filter(|id| *id != element.id));
                }
                self.window_state
                    .extend_view_cache_layout_query_regions_for_root(
                        element.id,
                        &mut layout_query_regions,
                    );
            }

            for child in element.children.iter().rev() {
                stack.push(child);
            }
        }

        (elements, layout_query_regions)
    }

    fn record_view_cache_declarative_subtree_membership(
        &mut self,
        root: GlobalElementId,
        children: &[AnyElement],
    ) {
        let (elements, layout_query_regions) =
            self.collect_declarative_subtree_membership(children);
        self.window_state.record_view_cache_subtree_membership(
            root,
            elements,
            layout_query_regions,
        );
    }

    fn record_retained_subtree_declarative_membership(
        &mut self,
        boundary: GlobalElementId,
        children: &[AnyElement],
    ) {
        let (elements, layout_query_regions) =
            self.collect_declarative_subtree_membership(children);
        self.window_state.record_retained_subtree_membership(
            boundary,
            elements,
            layout_query_regions,
        );
    }

    /// Returns the nearest ancestor state value of type `S` in the current element scope stack.
    ///
    /// This is a lightweight building block for component-layer "provider" patterns (e.g. Radix
    /// `DirectionProvider`) without requiring a dedicated runtime context mechanism.
    pub fn inherited_state<S: Any>(&self) -> Option<&S> {
        self.inherited_state_where(|_state: &S| true)
    }

    /// Like `inherited_state`, but allows skipping "inactive" states while continuing to search.
    ///
    /// This is useful when a state entry remains allocated but temporarily holds no active value
    /// (e.g. an `Option<T>` that is `None` outside of a scope).
    pub fn inherited_state_where<S: Any>(&self, predicate: impl Fn(&S) -> bool) -> Option<&S> {
        let state_kind = self.app.legacy_element_state_kind_id_if_registered::<S>()?;
        for &id in self.stack.iter().rev() {
            let Some(any) = self.window_state.state_any_ref(id, state_kind) else {
                continue;
            };
            let Some(state) = any.downcast_ref::<S>() else {
                continue;
            };
            if predicate(state) {
                return Some(state);
            }
        }
        None
    }

    /// Returns the nearest value installed via [`Self::provide`] for type `S`.
    pub fn provided<S: Any>(&self) -> Option<&S> {
        self.provided_where(|_state: &S| true)
    }

    /// Like [`Self::provided`], but allows filtering values while continuing the ancestor search.
    pub fn provided_where<S: Any>(&self, predicate: impl Fn(&S) -> bool) -> Option<&S> {
        self.frame_providers.iter().rev().find_map(|provider| {
            if !self.stack.contains(&provider.owner) {
                return None;
            }
            provider
                .carrier
                .value()
                .downcast_ref::<S>()
                .filter(|value| predicate(value))
        })
    }

    /// Returns the last known `NodeId` for a declarative element, if available.
    ///
    /// This is intentionally a last-known query surface: authoritative render-time correctness
    /// paths should prefer live window-frame or attached-tree resolution instead of treating this
    /// as the current attached node.
    ///
    /// It remains safe to call during element rendering because it reads from the `ElementCx`'s
    /// already borrowed window state, avoiding re-entrant global-state leases.
    pub fn node_for_element(&self, element: GlobalElementId) -> Option<NodeId> {
        self.window_state.node_entry(element).map(|e| e.node)
    }

    /// Returns the current-frame node mapping for `element`, if available.
    ///
    /// The authoritative liveness signal is the retained `node_entry` record being touched in the
    /// current frame (`last_seen_frame == self.frame_id`).
    pub fn live_node_for_element(&mut self, element: GlobalElementId) -> Option<NodeId> {
        self.window_state
            .node_entry(element)
            .and_then(|entry| (entry.last_seen_frame == self.frame_id).then_some(entry.node))
    }

    pub fn focused_element(&self) -> Option<GlobalElementId> {
        self.window_state.focused_element
    }

    pub fn is_focused_element(&self, element: GlobalElementId) -> bool {
        self.window_state.focused_element == Some(element)
    }

    /// Returns `true` when the currently focused element is `element` itself or any descendant in
    /// the declarative element tree for this window.
    pub fn is_focus_within_element(&mut self, element: GlobalElementId) -> bool {
        let Some(focused) = self.focused_element() else {
            return false;
        };
        if focused == element {
            return true;
        }

        let root_node = crate::declarative::node_for_element_in_window_frame(
            &mut *self.app,
            self.window,
            element,
        )
        .or_else(|| self.window_state.node_entry(element).map(|e| e.node));
        let Some(root_node) = root_node else {
            return false;
        };
        let focused_node = crate::declarative::node_for_element_in_window_frame(
            &mut *self.app,
            self.window,
            focused,
        )
        .or_else(|| self.window_state.node_entry(focused).map(|e| e.node));
        let Some(focused_node) = focused_node else {
            return false;
        };

        crate::declarative::node_contains_in_window_frame(
            &mut *self.app,
            self.window,
            root_node,
            focused_node,
        )
    }

    pub fn has_active_text_selection(&self) -> bool {
        self.window_state.active_text_selection().is_some()
    }

    pub fn has_active_text_selection_in_root(&self, root: GlobalElementId) -> bool {
        self.window_state
            .active_text_selection()
            .is_some_and(|selection| selection.root == root)
    }

    pub(crate) fn sync_focused_element_from_focused_node(&mut self, focused: Option<NodeId>) {
        self.window_state.focused_element = focused.and_then(|node| {
            crate::declarative::frame::frame_element_record_for_node(
                &mut *self.app,
                self.window,
                node,
            )
            .map(|record| record.element)
            .or_else(|| self.window_state.element_for_node(node))
        });
    }

    /// Returns the last frame's bounds for a declarative element, if available.
    ///
    /// This is safe to call during element rendering: it reads from the `ElementCx`'s already
    /// borrowed window state, avoiding re-entrant global-state leases.
    pub fn last_bounds_for_element(&self, element: GlobalElementId) -> Option<Rect> {
        self.window_state.last_bounds(element)
    }

    /// Returns the last frame's **visual** bounds (post-`render_transform` AABB) for a declarative
    /// element, if available.
    ///
    /// This is intended for anchored overlay policies that must track render transforms (ADR 0083)
    /// without mixing layout transforms into the layout solver.
    pub fn last_visual_bounds_for_element(&self, element: GlobalElementId) -> Option<Rect> {
        self.window_state
            .last_visual_bounds(element)
            .or_else(|| self.window_state.last_bounds(element))
    }

    /// Returns the last recorded root bounds for the element's root, if available.
    ///
    /// This is safe to call during element rendering for the same reason as
    /// `last_bounds_for_element`.
    pub fn root_bounds_for_element(&self, element: GlobalElementId) -> Option<Rect> {
        if let Some(bounds) = self.window_state.element_root_bounds(element) {
            return Some(bounds);
        }
        let root = self.window_state.node_entry(element).map(|e| e.root)?;
        self.window_state.root_bounds(root)
    }

    /// Consume a transient event flag for the current element.
    ///
    /// This returns `true` at most once per recorded event (clear-on-read).
    pub fn take_transient(&mut self, key: u64) -> bool {
        let element = self.root_id();
        self.take_transient_for(element, key)
    }

    /// Consume a transient event flag for the specified element.
    ///
    /// This returns `true` at most once per recorded event (clear-on-read).
    pub fn take_transient_for(&mut self, element: GlobalElementId, key: u64) -> bool {
        self.window_state.take_transient_event(element, key)
    }

    pub fn with_root_name<R>(&mut self, root_name: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let root = global_root(self.window, root_name);
        let parent = self.root_id();
        let root_lineage = self
            .current_interaction_lineage()
            .inherit(InteractionIdentitySegment::NamedRoot(Arc::from(root_name)));

        let prev_stack = std::mem::take(&mut self.stack);
        let prev_counters = std::mem::take(&mut self.callsite_counters);
        let prev_lineages = std::mem::take(&mut self.interaction_lineages);

        self.stack = vec![root];
        self.callsite_counters = vec![CallsiteCounters::new()];
        self.interaction_lineages = vec![root_lineage.clone()];
        let placement = *self
            .interaction_placements
            .last()
            .expect("interaction placement exists for a named root");
        self.interaction_targets
            .record(root, placement, &root_lineage);
        self.window_state.mark_authoring_identity_seen(root);
        self.window_state
            .record_retained_authoring_identity(root, parent);

        let out = f(self);

        self.stack = prev_stack;
        self.callsite_counters = prev_counters;
        self.interaction_lineages = prev_lineages;

        out
    }

    /// Runs `f` and then restores the current callsite counters to their previous state.
    ///
    /// This is useful when you need to "probe-render" a subtree (e.g. to compute derived
    /// information like `focus_within`) without consuming callsite slots and disturbing
    /// subsequent element identity in the real render pass.
    pub fn with_callsite_counters_snapshot<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let prev_stack = self.stack.clone();
        let prev_counters = self.callsite_counters.clone();
        let prev_lineages = self.interaction_lineages.clone();
        let prev_interaction_targets = self.interaction_targets.clone();

        let out = f(self);

        debug_assert_eq!(
            self.stack.len(),
            prev_stack.len(),
            "element stack depth must be balanced"
        );
        debug_assert_eq!(
            self.callsite_counters.len(),
            prev_counters.len(),
            "callsite counters stack depth must be balanced"
        );

        self.stack = prev_stack;
        self.callsite_counters = prev_counters;
        self.interaction_lineages = prev_lineages;
        self.interaction_targets = prev_interaction_targets;
        debug_assert_eq!(self.callsite_counters.len(), self.stack.len());
        debug_assert_eq!(self.interaction_lineages.len(), self.stack.len());
        out
    }

    /// Request a window redraw (one-shot).
    ///
    /// Use this after mutating state/models to schedule a repaint.
    ///
    /// Notes:
    /// - This does not guarantee frame-driven progression. If you need to advance without input
    ///   events (animations, progressive rendering), prefer `request_animation_frame()` or
    ///   `begin_continuous_frames()`.
    /// - This is not a timer: callers that need continuous progression must keep requesting frames.
    pub fn request_frame(&mut self) {
        self.app.request_redraw(self.window);
    }

    /// Mark the nearest cache root as needing a paint notification on the next mount.
    ///
    /// This is a lightweight way to force paint-cache roots to rerun paint (e.g. while animating
    /// opacity/transform) without necessarily requesting a new animation frame from the runner.
    pub fn notify_for_animation_frame(&mut self) {
        // Drive invalidation from the current element, letting propagation and cache-root
        // truncation pick the appropriate boundary (e.g. nearest view-cache root when enabled).
        self.window_state
            .request_notify_for_animation_frame(self.root_id());
    }

    /// Request the next animation frame for this window.
    ///
    /// Use this for frame-driven updates that must advance without input events.
    ///
    /// This is a one-shot request. Prefer `begin_continuous_frames()` when driving animations from
    /// declarative UI code.
    pub fn request_animation_frame(&mut self) {
        self.notify_for_animation_frame();
        self.app
            .push_effect(Effect::RequestAnimationFrame(self.window));
    }

    /// Begin a "continuous frames" lease for this window.
    ///
    /// This is the preferred way for declarative UI to drive animations: while the returned
    /// lease is held, the mount pass will continue requesting animation frames.
    pub fn begin_continuous_frames(&mut self) -> ContinuousFrames {
        let lease = self
            .window_state
            .begin_continuous_frames(Some(self.root_id()));
        self.request_animation_frame();
        lease
    }

    /// Request a one-shot timer event routed to the given element.
    ///
    /// This records the timer target in the current window element runtime, enabling
    /// `Event::Timer { token }` to be dispatched to the element's `on_timer` hook.
    pub fn set_timer_for(&mut self, element: GlobalElementId, token: TimerToken, after: Duration) {
        self.window_state.timer_targets.insert(
            token,
            crate::elements::runtime::TimerTarget::Element(element),
        );
        self.app.push_effect(Effect::SetTimer {
            window: Some(self.window),
            token,
            after,
            repeat: None,
        });
    }

    /// Request a one-shot timer event routed to the current element.
    pub fn set_timer(&mut self, token: TimerToken, after: Duration) {
        let element = self.root_id();
        self.set_timer_for(element, token, after);
    }

    /// Cancel a previously requested timer and clear its routing entry for this window.
    pub fn cancel_timer(&mut self, token: TimerToken) {
        self.window_state.timer_targets.remove(&token);
        self.app.push_effect(Effect::CancelTimer { token });
    }

    #[track_caller]
    pub fn scope<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let loc = Location::caller();
        let callsite = callsite_hash(loc);
        self.enter_with_callsite(
            loc,
            callsite,
            None,
            None,
            InteractionCallsiteKind::Positional,
            f,
        )
    }

    #[doc(hidden)]
    pub fn scope_at<R>(
        &mut self,
        loc: &'static Location<'static>,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let callsite = callsite_hash(loc);
        self.enter_with_callsite(
            loc,
            callsite,
            None,
            None,
            InteractionCallsiteKind::Positional,
            f,
        )
    }

    pub(crate) fn reserve_structural_callsite_at(&mut self, loc: &'static Location<'static>) {
        let callsite = callsite_hash(loc);
        let counters = self
            .callsite_counters
            .last_mut()
            .expect("callsite counters exist");
        let _ = bump_callsite_counter(counters, callsite);
    }

    pub(crate) fn canonical_keyed_child_id_at(
        &self,
        loc: &'static Location<'static>,
        fingerprint: u64,
    ) -> GlobalElementId {
        derive_child_id(self.root_id(), callsite_hash(loc), fingerprint)
    }

    pub(crate) fn record_canonical_key_identity(
        &mut self,
        element: GlobalElementId,
        identity: crate::element_key::CanonicalElementKeyIdentity,
    ) {
        self.window_state
            .record_canonical_key_identity(element, identity);
    }

    pub(crate) fn canonical_keyed_at<R>(
        &mut self,
        loc: &'static Location<'static>,
        element: GlobalElementId,
        key: &ElementKey,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let parent = self.root_id();
        self.window_state.mark_authoring_identity_seen(element);
        self.window_state
            .record_retained_authoring_identity(element, parent);
        #[cfg(feature = "diagnostics")]
        self.window_state.record_debug_child(
            self.frame_id,
            parent,
            element,
            loc.file(),
            loc.line(),
            loc.column(),
            Some(key.fingerprint()),
            Some("canonical-keyed-child"),
            0,
        );
        self.stack.push(element);
        self.push_interaction_identity(
            element,
            InteractionIdentityStep::StableName(InteractionIdentitySegment::CanonicalKey {
                file: Arc::from(loc.file()),
                line: loc.line(),
                column: loc.column(),
                key: key.clone(),
            }),
        );
        self.callsite_counters.push(CallsiteCounters::new());
        let out = f(self);
        self.callsite_counters.pop();
        self.stack.pop();
        self.pop_interaction_identity();
        out
    }

    #[track_caller]
    pub fn keyed<K: Hash, R>(&mut self, key: K, f: impl FnOnce(&mut Self) -> R) -> R {
        let loc = Location::caller();
        self.keyed_at(loc, key, f)
    }

    #[doc(hidden)]
    pub fn keyed_at<K: Hash, R>(
        &mut self,
        loc: &'static Location<'static>,
        key: K,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let caller = callsite_hash(loc);
        let key_hash = stable_hash(&key);
        self.enter_with_callsite(
            loc,
            caller,
            Some(key_hash),
            None,
            InteractionCallsiteKind::Poison,
            f,
        )
    }

    pub(crate) fn framework_scope<R>(
        &mut self,
        namespace: &'static str,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        const FRAMEWORK_SCOPE_NAMESPACE: &str = "fret-ui.framework-scope.v1";

        let parent = self.root_id();
        let id = derive_child_id(
            parent,
            stable_hash(&FRAMEWORK_SCOPE_NAMESPACE),
            stable_hash(&namespace),
        );
        self.window_state.mark_authoring_identity_seen(id);
        self.window_state
            .record_retained_authoring_identity(id, parent);
        self.stack.push(id);
        self.push_interaction_identity(
            id,
            InteractionIdentityStep::Inherit(InteractionIdentitySegment::Framework(Arc::from(
                namespace,
            ))),
        );
        self.callsite_counters.push(CallsiteCounters::new());
        let output = f(self);
        self.callsite_counters.pop();
        self.stack.pop();
        self.pop_interaction_identity();
        output
    }

    #[track_caller]
    pub fn named<R>(&mut self, name: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let loc = Location::caller();
        let caller = callsite_hash(loc);
        let key_hash = stable_hash(&name);
        self.enter_with_callsite(
            loc,
            caller,
            Some(key_hash),
            Some(name),
            InteractionCallsiteKind::StableName(Arc::from(name)),
            f,
        )
    }

    fn with_virtual_list_state<R>(&mut self, f: impl FnOnce(&mut VirtualListState) -> R) -> R {
        let element = self.root_id();
        self.window_state.with_virtual_list_state(element, f)
    }

    /// Component/internal identity lane: accesses root-scoped state stored under the current
    /// `root_id()`.
    ///
    /// This is keyed by the root identity and a runtime-issued state kind, so it is a shared slot
    /// per element root.
    /// Repeated calls with the same state type under the same root intentionally see the same
    /// state. If you need multiple independent slots of the same type, create a child scope first
    /// via [`Self::scope`], [`Self::keyed`], or another helper that allocates a distinct root id.
    pub fn root_state<S: Any, R>(
        &mut self,
        init: impl FnOnce() -> S,
        f: impl FnOnce(&mut S) -> R,
    ) -> R {
        let id = self.root_id();
        self.state_for(id, init, f)
    }

    /// Component/internal identity lane: accesses helper-local state stored under a synthetic
    /// callsite-derived slot.
    ///
    /// Unlike [`Self::root_state`], this does not use the current `root_id()` directly. The slot is
    /// derived from `(current_root, caller_location, call_index_at_that_location)` so distinct
    /// callsites of the same state type do not collide.
    ///
    /// This is the correct primitive for helper-owned internals that want React hook-like slot
    /// semantics without allocating a visible child scope in the element stack. The derived slot is
    /// intentionally **not** pushed onto the inherited-state stack, so descendants cannot observe
    /// it via [`Self::inherited_state`].
    ///
    /// If a helper needs to touch the same slot more than once during one render pass, either do
    /// all work inside a single closure or allocate the slot once via [`Self::slot_id`] and then
    /// use [`Self::state_for`] for repeated accesses.
    ///
    /// When the helper may be invoked from a reorderable collection, prefer wrapping the caller in
    /// [`Self::keyed`] (or use [`Self::keyed_slot_state`]) so the surrounding identity stays stable
    /// across insertions and reordering.
    #[track_caller]
    pub fn slot_state<S: Any, R>(
        &mut self,
        init: impl FnOnce() -> S,
        f: impl FnOnce(&mut S) -> R,
    ) -> R {
        let loc = Location::caller();
        let id = self.callsite_state_slot_id(loc, None);
        self.state_for(id, init, f)
    }

    /// Like [`Self::slot_state`], but derives the synthetic slot from `(callsite, key)`.
    ///
    /// This mirrors [`Self::keyed`]: repeated renders with the same key reuse the same state slot
    /// even if sibling order changes.
    #[track_caller]
    pub fn keyed_slot_state<K: Hash, S: Any, R>(
        &mut self,
        key: K,
        init: impl FnOnce() -> S,
        f: impl FnOnce(&mut S) -> R,
    ) -> R {
        let loc = Location::caller();
        let id = self.callsite_state_slot_id(loc, Some(stable_hash(&key)));
        self.state_for(id, init, f)
    }

    /// Allocates a synthetic callsite-derived state slot id without pushing a child scope.
    ///
    /// Use this when one helper invocation needs to read/write the same helper-local slot multiple
    /// times during a single render pass.
    #[track_caller]
    pub fn slot_id(&mut self) -> GlobalElementId {
        let loc = Location::caller();
        self.slot_id_at(loc)
    }

    /// Like [`Self::slot_id`], but keys the synthetic slot by `(callsite, key)`.
    ///
    /// This is useful for helper-local state inside reorderable collections where sibling order is
    /// not stable across renders.
    #[track_caller]
    pub fn keyed_slot_id<K: Hash>(&mut self, key: K) -> GlobalElementId {
        let loc = Location::caller();
        self.keyed_slot_id_at(loc, key)
    }

    /// Like [`Self::slot_id`], but anchors the synthetic slot at an explicit caller location.
    #[doc(hidden)]
    pub fn slot_id_at(&mut self, loc: &'static Location<'static>) -> GlobalElementId {
        self.callsite_state_slot_id(loc, None)
    }

    /// Like [`Self::keyed_slot_id`], but anchors the synthetic slot at an explicit caller
    /// location.
    #[doc(hidden)]
    pub fn keyed_slot_id_at<K: Hash>(
        &mut self,
        loc: &'static Location<'static>,
        key: K,
    ) -> GlobalElementId {
        self.callsite_state_slot_id(loc, Some(stable_hash(&key)))
    }

    /// Component/internal identity lane: returns a helper-local model handle stored under a
    /// synthetic callsite-derived slot.
    ///
    /// This is the model-handle counterpart to [`Self::slot_state`]: the slot identity is local to
    /// this helper invocation and stable across frames, so callers can create copy-paste-friendly
    /// local `Model<T>` state without abusing root-scoped [`Self::root_state`].
    #[track_caller]
    pub fn local_model<T: Any>(&mut self, init: impl FnOnce() -> T) -> Model<T> {
        let slot = self.slot_id();
        self.local_model_for(slot, init)
    }

    /// Like [`Self::local_model`], but anchors the synthetic slot at an explicit caller location.
    #[doc(hidden)]
    pub fn local_model_at<T: Any>(
        &mut self,
        loc: &'static Location<'static>,
        init: impl FnOnce() -> T,
    ) -> Model<T> {
        let slot = self.slot_id_at(loc);
        self.local_model_for(slot, init)
    }

    /// Like [`Self::local_model`], but keys the synthetic slot by `(callsite, key)`.
    ///
    /// Prefer this when one helper is invoked from a reorderable collection or when several local
    /// models are authored through a shared helper and need explicit, stable names.
    #[track_caller]
    pub fn local_model_keyed<K: Hash, T: Any>(
        &mut self,
        key: K,
        init: impl FnOnce() -> T,
    ) -> Model<T> {
        let slot = self.keyed_slot_id(key);
        self.local_model_for(slot, init)
    }

    /// Like [`Self::local_model_keyed`], but anchors the synthetic slot at an explicit caller
    /// location.
    #[doc(hidden)]
    pub fn local_model_keyed_at<K: Hash, T: Any>(
        &mut self,
        loc: &'static Location<'static>,
        key: K,
        init: impl FnOnce() -> T,
    ) -> Model<T> {
        let slot = self.keyed_slot_id_at(loc, key);
        self.local_model_for(slot, init)
    }

    /// Accesses state stored under an explicit element identity.
    pub fn state_for<S: Any, R>(
        &mut self,
        element: GlobalElementId,
        init: impl FnOnce() -> S,
        f: impl FnOnce(&mut S) -> R,
    ) -> R {
        let state_kind = self.app.legacy_element_state_kind_id::<S>();
        let owner = self.root_id();
        if self.state_slot_owners.get(&element) == Some(&owner) {
            self.window_state
                .record_owner_scoped_slot_state_access(element, state_kind, owner);
        } else {
            self.window_state
                .record_element_identity_state_access(element, state_kind, owner);
        }
        self.window_state
            .with_state_mut(element, state_kind, init, f)
    }

    /// Component/internal identity lane: returns a model handle stored under an explicit element
    /// identity.
    ///
    /// This is the explicit-identity counterpart to [`Self::local_model`] and
    /// [`Self::local_model_keyed`]. Prefer it when a helper must bind a `Model<T>` to a stable
    /// overlay/portal/root id instead of a callsite-derived slot.
    ///
    /// Like [`Self::state_for`], storage is keyed by element identity and a runtime-issued kind.
    /// Different model value
    /// types may therefore share one explicit element id, while multiple models of the same type
    /// still need distinct explicit ids.
    pub fn model_for<T: Any>(
        &mut self,
        element: GlobalElementId,
        init: impl FnOnce() -> T,
    ) -> Model<T> {
        self.local_model_for(element, init)
    }

    fn local_model_for<T: Any>(
        &mut self,
        slot: GlobalElementId,
        init: impl FnOnce() -> T,
    ) -> Model<T> {
        let model = self.state_for(slot, LocalModelSlot::<T>::default, |st| st.model.clone());
        match model {
            Some(model) => model,
            None => {
                let model = self.app.models_mut().insert(init());
                self.state_for(slot, LocalModelSlot::<T>::default, |st| {
                    st.model = Some(model.clone());
                });
                model
            }
        }
    }

    /// Installs `value` as an inherited provider value for the current subtree.
    ///
    /// Provider values are frame-local code carriers. They are destroyed when this lexical scope
    /// exits and never enter retained element state, caches, or a Window publication.
    pub fn provide<S: Any, R>(&mut self, value: S, f: impl FnOnce(&mut Self) -> R) -> R {
        // This legacy erased API has no placement-owned vNext provider surface yet. Keep its
        // carrier on the Application owner rather than inventing a false Entity or placement
        // attribution during migration.
        let carrier = self
            .app
            .bind_frame_carrier(
                self.app.origin(),
                "ElementContext provider",
                Box::new(value) as Box<dyn Any>,
            )
            .expect("provider construction requires an open frame");
        self.frame_providers.push(FrameProvider {
            owner: self.root_id(),
            carrier,
        });
        let result = catch_unwind(AssertUnwindSafe(|| f(self)));
        let provider = self
            .frame_providers
            .pop()
            .expect("a provider scope retains its frame carrier until exit");
        match result {
            Ok(output) => {
                provider.finish();
                output
            }
            Err(panic) => {
                if !self.app.commit_innermost_captured_unwind_first_fault() {
                    request_ui_placement_work_restart(self.app);
                }
                provider.finish_without_reap();
                resume_unwind(panic)
            }
        }
    }

    pub fn observe_model<T>(&mut self, model: &Model<T>, invalidation: Invalidation) {
        self.observe_model_id(model.id(), invalidation);
    }

    pub fn read_model<T: Any, R>(
        &mut self,
        model: &Model<T>,
        invalidation: Invalidation,
        f: impl FnOnce(&mut Application, &T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.observe_model(model, invalidation);
        model.read(&mut *self.app, f)
    }

    pub fn read_model_ref<T: Any, R>(
        &mut self,
        model: &Model<T>,
        invalidation: Invalidation,
        f: impl FnOnce(&T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.observe_model(model, invalidation);
        self.app.models().read(model, f)
    }

    pub fn get_model_copied<T: Any + Copy>(
        &mut self,
        model: &Model<T>,
        invalidation: Invalidation,
    ) -> Option<T> {
        self.read_model_ref(model, invalidation, |v| *v).ok()
    }

    pub fn get_model_cloned<T: Any + Clone>(
        &mut self,
        model: &Model<T>,
        invalidation: Invalidation,
    ) -> Option<T> {
        self.read_model_ref(model, invalidation, Clone::clone).ok()
    }

    pub fn observe_model_id(&mut self, model: ModelId, invalidation: Invalidation) {
        let id = self.observation_owner();
        self.window_state.record_observed_deps_presence(id);
        let list = self
            .window_state
            .observed_models_next
            .entry(id)
            .or_default();
        if list
            .iter()
            .any(|(m, inv)| *m == model && *inv == invalidation)
        {
            return;
        }
        list.push((model, invalidation));
    }

    pub fn observe_global<T: Any>(&mut self, invalidation: Invalidation) {
        self.observe_global_id(TypeId::of::<T>(), invalidation);
    }

    pub fn observe_global_id(&mut self, global: TypeId, invalidation: Invalidation) {
        let global = self.app.legacy_global_id_for_type_id(global);
        let id = self.observation_owner();
        self.window_state.record_observed_deps_presence(id);
        let list = self
            .window_state
            .observed_globals_next
            .entry(id)
            .or_default();
        if list
            .iter()
            .any(|(g, inv)| *g == global && *inv == invalidation)
        {
            return;
        }
        list.push((global, invalidation));
    }

    fn observe_environment_query(&mut self, key: EnvironmentQueryKey, invalidation: Invalidation) {
        let id = self.observation_owner();
        let list = self
            .window_state
            .observed_environment_next
            .entry(id)
            .or_default();
        if list
            .iter()
            .any(|(k, inv)| *k == key && *inv == invalidation)
        {
            return;
        }
        list.push((key, invalidation));
    }

    pub fn observe_layout_query_region(
        &mut self,
        region: GlobalElementId,
        invalidation: Invalidation,
    ) {
        let id = self.observation_owner();
        let list = self
            .window_state
            .observed_layout_queries_next
            .entry(id)
            .or_default();
        if list
            .iter()
            .any(|(r, inv)| *r == region && *inv == invalidation)
        {
            return;
        }
        list.push((region, invalidation));
    }

    pub fn layout_query_bounds(
        &mut self,
        region: GlobalElementId,
        invalidation: Invalidation,
    ) -> Option<Rect> {
        self.observe_layout_query_region(region, invalidation);
        self.last_bounds_for_element(region)
    }

    pub fn environment_viewport_bounds(&mut self, invalidation: Invalidation) -> Rect {
        self.observe_environment_query(EnvironmentQueryKey::ViewportSize, invalidation);
        self.window_state.committed_viewport_bounds()
    }

    pub fn environment_viewport_width(&mut self, invalidation: Invalidation) -> Px {
        self.environment_viewport_bounds(invalidation).size.width
    }

    pub fn environment_viewport_height(&mut self, invalidation: Invalidation) -> Px {
        self.environment_viewport_bounds(invalidation).size.height
    }

    pub fn environment_scale_factor(&mut self, invalidation: Invalidation) -> f32 {
        self.observe_environment_query(EnvironmentQueryKey::ScaleFactor, invalidation);
        self.window_state.committed_scale_factor()
    }

    pub fn environment_color_scheme(&mut self, invalidation: Invalidation) -> Option<ColorScheme> {
        self.observe_environment_query(EnvironmentQueryKey::ColorScheme, invalidation);
        self.window_state.committed_color_scheme()
    }

    pub fn environment_prefers_reduced_motion(
        &mut self,
        invalidation: Invalidation,
    ) -> Option<bool> {
        self.observe_environment_query(EnvironmentQueryKey::PrefersReducedMotion, invalidation);
        self.window_state.committed_prefers_reduced_motion()
    }

    pub fn environment_text_scale_factor(&mut self, invalidation: Invalidation) -> Option<f32> {
        self.observe_environment_query(EnvironmentQueryKey::TextScaleFactor, invalidation);
        self.window_state.committed_text_scale_factor()
    }

    pub fn environment_prefers_reduced_transparency(
        &mut self,
        invalidation: Invalidation,
    ) -> Option<bool> {
        self.observe_environment_query(
            EnvironmentQueryKey::PrefersReducedTransparency,
            invalidation,
        );
        self.window_state.committed_prefers_reduced_transparency()
    }

    pub fn environment_accent_color(&mut self, invalidation: Invalidation) -> Option<Color> {
        self.observe_environment_query(EnvironmentQueryKey::AccentColor, invalidation);
        self.window_state.committed_accent_color()
    }

    pub fn environment_prefers_contrast(
        &mut self,
        invalidation: Invalidation,
    ) -> Option<ContrastPreference> {
        self.observe_environment_query(EnvironmentQueryKey::PrefersContrast, invalidation);
        self.window_state.committed_contrast_preference()
    }

    pub fn environment_forced_colors_mode(
        &mut self,
        invalidation: Invalidation,
    ) -> Option<ForcedColorsMode> {
        self.observe_environment_query(EnvironmentQueryKey::ForcedColorsMode, invalidation);
        self.window_state.committed_forced_colors_mode()
    }

    pub fn environment_safe_area_insets(&mut self, invalidation: Invalidation) -> Option<Edges> {
        self.observe_environment_query(EnvironmentQueryKey::SafeAreaInsets, invalidation);
        self.window_state.committed_safe_area_insets()
    }

    pub fn environment_occlusion_insets(&mut self, invalidation: Invalidation) -> Option<Edges> {
        self.observe_environment_query(EnvironmentQueryKey::OcclusionInsets, invalidation);
        self.window_state.committed_occlusion_insets()
    }

    pub fn environment_primary_pointer_type(&mut self, invalidation: Invalidation) -> PointerType {
        self.observe_environment_query(EnvironmentQueryKey::PrimaryPointerType, invalidation);
        self.window_state.committed_primary_pointer_type()
    }

    pub fn environment_primary_pointer_can_hover(
        &mut self,
        invalidation: Invalidation,
        default_when_unknown: bool,
    ) -> bool {
        match self.environment_primary_pointer_type(invalidation) {
            PointerType::Touch => false,
            PointerType::Unknown => default_when_unknown,
            PointerType::Mouse | PointerType::Pen => true,
        }
    }

    pub fn environment_primary_pointer_is_coarse(
        &mut self,
        invalidation: Invalidation,
        default_when_unknown: bool,
    ) -> bool {
        match self.environment_primary_pointer_type(invalidation) {
            PointerType::Touch => true,
            PointerType::Unknown => default_when_unknown,
            PointerType::Mouse | PointerType::Pen => false,
        }
    }

    pub fn diagnostics_record_overlay_placement_anchored_panel(
        &mut self,
        overlay_root_name: Option<&str>,
        anchor_element: Option<GlobalElementId>,
        content_element: Option<GlobalElementId>,
        trace: AnchoredPanelLayoutTrace,
    ) {
        #[cfg(feature = "diagnostics")]
        self.window_state.record_overlay_placement_anchored_panel(
            self.frame_id,
            overlay_root_name.map(Arc::<str>::from),
            anchor_element,
            content_element,
            trace,
        );
        #[cfg(not(feature = "diagnostics"))]
        let _ = (overlay_root_name, anchor_element, content_element, trace);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn diagnostics_record_overlay_placement_placed_rect(
        &mut self,
        overlay_root_name: Option<&str>,
        anchor_element: Option<GlobalElementId>,
        content_element: Option<GlobalElementId>,
        outer: Rect,
        anchor: Rect,
        placed: Rect,
        side: Option<Side>,
    ) {
        #[cfg(feature = "diagnostics")]
        self.window_state.record_overlay_placement_placed_rect(
            self.frame_id,
            overlay_root_name.map(Arc::<str>::from),
            anchor_element,
            content_element,
            outer,
            anchor,
            placed,
            side,
        );
        #[cfg(not(feature = "diagnostics"))]
        let _ = (
            overlay_root_name,
            anchor_element,
            content_element,
            outer,
            anchor,
            placed,
            side,
        );
    }

    pub fn theme(&mut self) -> &Theme {
        if self.published_environment.is_none() {
            self.observe_global::<Theme>(Invalidation::Layout);
        }
        self.published_environment.as_ref().map_or_else(
            || Theme::global(&*self.app),
            |environment| environment.theme(),
        )
    }

    #[track_caller]
    pub fn for_each_keyed<T, K: Hash>(
        &mut self,
        items: &[T],
        mut key: impl FnMut(&T) -> K,
        mut f: impl FnMut(&mut Self, usize, &T),
    ) {
        let loc = Location::caller();
        #[cfg(feature = "diagnostics")]
        let list_id = callsite_hash(loc);
        self.scope(|cx| {
            let mut first_dup: Option<(u64, usize, usize)> = None;
            let mut seen: HashMap<u64, usize> = HashMap::new();
            for (index, item) in items.iter().enumerate() {
                let k = key(item);
                let key_hash = stable_hash(&k);
                if first_dup.is_none()
                    && let Some(prev) = seen.insert(key_hash, index)
                {
                    first_dup = Some((key_hash, prev, index));
                }
                cx.keyed(k, |cx| f(cx, index, item));
            }

            if let Some((key_hash, a, b)) = first_dup
                && cfg!(debug_assertions)
                && items.len() > 1
            {
                let element_path: Option<String> = {
                    #[cfg(feature = "diagnostics")]
                    {
                        cx.window_state.debug_path_for_element(cx.root_id())
                    }
                    #[cfg(not(feature = "diagnostics"))]
                    {
                        None
                    }
                };

                #[cfg(feature = "diagnostics")]
                {
                    let element = cx.root_id();
                    let frame_id = cx.frame_id;
                    cx.window_state.record_identity_warning(
                        IdentityDiagnosticsRecord::DuplicateKeyedListItemKeyHash {
                            frame_id,
                            element,
                            list_id,
                            key_hash,
                            first_index: a,
                            second_index: b,
                            file: Arc::<str>::from(loc.file()),
                            line: loc.line(),
                            column: loc.column(),
                        },
                    );
                }

                tracing::warn!(
                    file = loc.file(),
                    line = loc.line(),
                    column = loc.column(),
                    key_hash = format_args!("{key_hash:#x}"),
                    first_index = a,
                    second_index = b,
                    element_path = element_path.as_deref().unwrap_or("<unknown>"),
                    "duplicate keyed list item key hash; element state may collide"
                );
            }
        });
    }

    #[track_caller]
    pub fn for_each_unkeyed<T: Hash>(
        &mut self,
        items: &[T],
        mut f: impl FnMut(&mut Self, usize, &T),
    ) {
        let loc = Location::caller();
        let list_id = callsite_hash(loc);
        let fingerprints: Vec<u64> = items.iter().map(stable_hash).collect();
        self.window_state
            .cur_unkeyed_fingerprints
            .insert(list_id, fingerprints.clone());

        if let Some(prev) = self.window_state.prev_unkeyed_fingerprints.get(&list_id)
            && prev != &fingerprints
            && items.len() > 1
            && cfg!(debug_assertions)
        {
            let element_path: Option<String> = {
                #[cfg(feature = "diagnostics")]
                {
                    self.window_state.debug_path_for_element(self.root_id())
                }
                #[cfg(not(feature = "diagnostics"))]
                {
                    None
                }
            };
            #[cfg(feature = "diagnostics")]
            {
                let element = self.root_id();
                let frame_id = self.frame_id;
                self.window_state.record_identity_warning(
                    IdentityDiagnosticsRecord::UnkeyedListOrderChanged {
                        frame_id,
                        element,
                        list_id,
                        previous_len: prev.len(),
                        next_len: fingerprints.len(),
                        file: Arc::<str>::from(loc.file()),
                        line: loc.line(),
                        column: loc.column(),
                    },
                );
            }
            tracing::warn!(
                list_id = format_args!("{list_id:#x}"),
                file = loc.file(),
                line = loc.line(),
                column = loc.column(),
                element_path = element_path.as_deref().unwrap_or("<unknown>"),
                "unkeyed element list order changed; add explicit keys to preserve state"
            );
        }

        self.scope(|cx| {
            for (index, item) in items.iter().enumerate() {
                let index_key = index as u64;
                cx.enter_with_callsite(
                    loc,
                    list_id,
                    Some(index_key),
                    None,
                    InteractionCallsiteKind::Poison,
                    |cx| f(cx, index, item),
                );
            }
        });
    }

    fn enter_with_callsite<R>(
        &mut self,
        _loc: &'static Location<'static>,
        callsite: u64,
        key_hash: Option<u64>,
        _debug_name: Option<&str>,
        interaction_kind: InteractionCallsiteKind,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let parent = self.root_id();
        let counters = self
            .callsite_counters
            .last_mut()
            .expect("callsite counters exist");
        let slot = bump_callsite_counter(counters, callsite);

        let child_salt = key_hash.unwrap_or(slot);
        let id = derive_child_id(parent, callsite, child_salt);
        let interaction_step = match interaction_kind {
            InteractionCallsiteKind::Positional => {
                InteractionIdentityStep::Inherit(InteractionIdentitySegment::PositionalCallsite {
                    file: Arc::from(_loc.file()),
                    line: _loc.line(),
                    column: _loc.column(),
                    slot,
                })
            }
            InteractionCallsiteKind::StableName(name) => {
                InteractionIdentityStep::StableName(InteractionIdentitySegment::NamedCallsite {
                    file: Arc::from(_loc.file()),
                    line: _loc.line(),
                    column: _loc.column(),
                    name,
                })
            }
            InteractionCallsiteKind::Poison => InteractionIdentityStep::Poison,
        };
        self.window_state.mark_authoring_identity_seen(id);
        self.window_state
            .record_retained_authoring_identity(id, parent);

        #[cfg(feature = "diagnostics")]
        self.window_state.record_debug_child(
            self.frame_id,
            parent,
            id,
            _loc.file(),
            _loc.line(),
            _loc.column(),
            key_hash,
            _debug_name,
            slot,
        );

        self.stack.push(id);
        self.push_interaction_identity(id, interaction_step);
        self.callsite_counters.push(CallsiteCounters::new());
        let out = f(self);
        self.callsite_counters.pop();
        self.stack.pop();
        self.pop_interaction_identity();
        out
    }

    fn explicit_keyed_child_id<K: Hash + ?Sized>(&self, key: &K) -> GlobalElementId {
        const EXPLICIT_KEYED_CHILD_NAMESPACE: &str = "fret-ui.explicit-keyed-child.v1";

        derive_child_id(
            self.root_id(),
            stable_hash(&EXPLICIT_KEYED_CHILD_NAMESPACE),
            stable_hash(key),
        )
    }

    fn enter_with_explicit_key<K: Hash + ?Sized, R>(
        &mut self,
        _loc: &'static Location<'static>,
        key: &K,
        f: impl FnOnce(&mut Self, GlobalElementId) -> R,
    ) -> R {
        let _parent = self.root_id();
        let _key_hash = stable_hash(key);
        let id = self.explicit_keyed_child_id(key);
        self.window_state.mark_authoring_identity_seen(id);
        self.window_state
            .record_retained_authoring_identity(id, _parent);

        #[cfg(feature = "diagnostics")]
        self.window_state.record_debug_child(
            self.frame_id,
            _parent,
            id,
            _loc.file(),
            _loc.line(),
            _loc.column(),
            Some(_key_hash),
            Some("explicit-keyed-child"),
            0,
        );

        self.stack.push(id);
        self.push_interaction_identity(id, InteractionIdentityStep::Poison);
        self.callsite_counters.push(CallsiteCounters::new());
        let out = f(self, id);
        self.callsite_counters.pop();
        self.stack.pop();
        self.pop_interaction_identity();
        out
    }

    /// Derives a path-independent child identity for an explicit integration key.
    ///
    /// This low-level lane is reserved for relationships that must name an element before its
    /// subtree is mounted, such as an accessibility `controls` target across a portal. The key
    /// must be unique among explicit-keyed children of the current root.
    #[doc(hidden)]
    pub fn explicit_keyed_element_id<K: Hash + ?Sized>(&self, key: &K) -> GlobalElementId {
        self.explicit_keyed_child_id(key)
    }

    fn callsite_state_slot_id(
        &mut self,
        loc: &'static Location<'static>,
        key_hash: Option<u64>,
    ) -> GlobalElementId {
        let parent = self.root_id();
        let callsite = callsite_hash(loc);
        let counters = self
            .callsite_counters
            .last_mut()
            .expect("callsite counters exist");
        let slot = bump_callsite_counter(counters, callsite);
        let child_salt = key_hash.unwrap_or(slot);
        let id = derive_child_id(parent, callsite, child_salt);
        self.state_slot_owners.entry(id).or_insert(parent);
        id
    }

    #[track_caller]
    pub fn container<I>(
        &mut self,
        props: ContainerProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Container(props), children)
        })
    }

    /// Creates a `Semantics` layout wrapper around the subtree.
    ///
    /// `Semantics` is intentionally input- and paint-transparent, but it **does** participate in
    /// layout via `SemanticsProps.layout`. Use it when you need a semantics node boundary (tree
    /// structure) or wrapper-only semantics features (e.g. a focusable semantics node).
    ///
    /// If you only need to stamp `test_id` / `label` / `role` / `value` for diagnostics or UI
    /// automation, prefer attaching `SemanticsDecoration` to an existing element via
    /// `AnyElement::attach_semantics(...)` to avoid introducing a layout node.
    #[track_caller]
    pub fn semantics<I>(
        &mut self,
        props: crate::element::SemanticsProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Semantics(props), children)
        })
    }

    #[track_caller]
    pub fn semantic_flex<I>(
        &mut self,
        props: crate::element::SemanticFlexProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::SemanticFlex(props), children)
        })
    }

    #[track_caller]
    pub fn focus_scope<I>(
        &mut self,
        props: crate::element::FocusScopeProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::FocusScope(props), children)
        })
    }

    #[track_caller]
    pub fn view_cache<I>(
        &mut self,
        props: crate::element::ViewCacheProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let should_reuse = cx
                .window_state
                .node_entry(id)
                .map(|e| e.node)
                .and_then(|node| cx.view_cache_should_reuse.as_mut().map(|f| f(node)))
                .unwrap_or(false);

            let theme_revision = cx.theme_cache_fingerprint();
            let scale_factor = cx
                .app
                .global::<WindowMetricsService>()
                .and_then(|svc| svc.scale_factor(cx.window))
                .unwrap_or(1.0);

            // View-cache keys must incorporate any "external" dependencies that can affect the
            // cached subtree without triggering a normal invalidation walk (e.g. environment
            // queries, layout queries).
            //
            // When reusing, depend on the previously-recorded deps for this cache root. When
            // re-rendering, the key is refreshed from `*_next` after the closure runs.
            let scale_bits = scale_factor.to_bits();
            let deps_key_rendered = if should_reuse {
                (
                    cx.window_state.environment_deps_fingerprint_rendered(id),
                    cx.window_state.layout_query_deps_fingerprint_rendered(id),
                )
            } else {
                (0, 0)
            };
            let key = stable_hash(&(
                theme_revision,
                scale_bits,
                props.cache_key,
                deps_key_rendered.0,
                deps_key_rendered.1,
            ));

            let key_matches = if should_reuse {
                let matches = cx.window_state.view_cache_key_matches_and_touch(id, key);
                if !matches {
                    cx.window_state.record_view_cache_key_mismatch(id);
                }
                matches
            } else {
                false
            };

            let replay_membership_ready = should_reuse
                && cx
                    .window_state
                    .view_cache_has_recorded_subtree_membership(id);
            let reuse = should_reuse && key_matches && replay_membership_ready;

            let children: Vec<AnyElement> = if reuse {
                cx.window_state.mark_view_cache_reuse_root(id);
                cx.window_state.inherit_view_cache_state_if_recorded(id);
                cx.window_state
                    .record_retained_view_cache_authoring_identities_if_recorded(id);
                cx.window_state
                    .touch_view_cache_layout_query_regions_if_recorded(id);
                cx.window_state
                    .touch_observed_models_for_element_if_recorded(id);
                cx.window_state
                    .touch_observed_globals_for_element_if_recorded(id);
                cx.window_state
                    .touch_observed_environment_for_element_if_recorded(id);
                cx.window_state
                    .touch_observed_layout_queries_for_element_if_recorded(id);
                Vec::new()
            } else {
                cx.window_state.begin_view_cache_scope(id);
                let built = f(cx);
                let children = cx.collect_children(built);
                cx.record_view_cache_declarative_subtree_membership(id, &children);
                cx.window_state.end_view_cache_scope(id);

                let deps_key_next = (
                    cx.window_state.environment_deps_fingerprint_next(id),
                    cx.window_state.layout_query_deps_fingerprint_next(id),
                );
                let key = stable_hash(&(
                    theme_revision,
                    scale_bits,
                    props.cache_key,
                    deps_key_next.0,
                    deps_key_next.1,
                ));
                cx.window_state.set_view_cache_key(id, key);
                children
            };
            cx.new_any_element(id, ElementKind::ViewCache(props), children)
        })
    }

    /// Explicit keep-alive cache root for cases where the element producer may be skipped by view caching.
    ///
    /// This mirrors the "reuse" side of `view_cache(...)`, but makes the decision explicit:
    /// - When `keep_alive=true`, the subtree is kept alive even if `f` is not executed.
    /// - When `keep_alive=false`, `f` is always executed (no implicit reuse).
    ///
    /// This is a mechanism-layer escape hatch intended for overlay synthesis and similar systems
    /// that must preserve subtree liveness when the normal authoring closure does not run.
    #[track_caller]
    pub fn view_cache_keep_alive<I>(
        &mut self,
        props: crate::element::ViewCacheProps,
        keep_alive: bool,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();

            let theme_revision = cx.theme_cache_fingerprint();
            let scale_factor = cx
                .app
                .global::<WindowMetricsService>()
                .and_then(|svc| svc.scale_factor(cx.window))
                .unwrap_or(1.0);
            let scale_bits = scale_factor.to_bits();

            if keep_alive
                && cx
                    .window_state
                    .view_cache_has_recorded_subtree_membership(id)
            {
                cx.window_state.mark_prunable_view_cache_reuse_root(id);
                cx.window_state.inherit_view_cache_state_if_recorded(id);
                cx.window_state
                    .touch_view_cache_layout_query_regions_if_recorded(id);
                cx.window_state
                    .touch_observed_models_for_element_if_recorded(id);
                cx.window_state
                    .touch_observed_globals_for_element_if_recorded(id);
                cx.window_state
                    .touch_observed_environment_for_element_if_recorded(id);
                cx.window_state
                    .touch_observed_layout_queries_for_element_if_recorded(id);

                // Preserve the previously-recorded key (if any); this root is being kept alive
                // explicitly rather than via normal key-matched reuse.
                let _ = (theme_revision, scale_bits);
                return cx.new_any_element(id, ElementKind::ViewCache(props), Vec::new());
            }

            cx.window_state.begin_view_cache_scope(id);
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.record_view_cache_declarative_subtree_membership(id, &children);
            cx.window_state.end_view_cache_scope(id);

            let deps_key_next = (
                cx.window_state.environment_deps_fingerprint_next(id),
                cx.window_state.layout_query_deps_fingerprint_next(id),
            );
            let key = stable_hash(&(
                theme_revision,
                scale_bits,
                props.cache_key,
                deps_key_next.0,
                deps_key_next.1,
            ));
            cx.window_state.set_view_cache_key(id, key);

            cx.new_any_element(id, ElementKind::ViewCache(props), children)
        })
    }

    #[track_caller]
    pub fn focus_scope_with_id<I>(
        &mut self,
        props: crate::element::FocusScopeProps,
        f: impl FnOnce(&mut Self, GlobalElementId) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx, id);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::FocusScope(props), children)
        })
    }

    #[track_caller]
    pub fn layout_query_region_with_id<I>(
        &mut self,
        props: LayoutQueryRegionProps,
        f: impl FnOnce(&mut Self, GlobalElementId) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx, id);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::LayoutQueryRegion(props), children)
        })
    }

    #[track_caller]
    pub fn layout_query_region<I>(
        &mut self,
        props: LayoutQueryRegionProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.layout_query_region_with_id(props, |cx, _id| f(cx))
    }

    /// Creates a `Semantics` layout wrapper around the subtree and passes its element id.
    ///
    /// See [`Self::semantics`] for guidance on when to use `Semantics` vs `attach_semantics`
    /// (`SemanticsDecoration`).
    #[track_caller]
    pub fn semantics_with_id<I>(
        &mut self,
        props: crate::element::SemanticsProps,
        f: impl FnOnce(&mut Self, GlobalElementId) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx, id);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Semantics(props), children)
        })
    }

    /// Creates a semantics wrapper whose identity is derived from an explicit integration key.
    ///
    /// Unlike ordinary authoring identity, this does not depend on a source callsite. Use it only
    /// when another subtree must predict the element identity before this subtree is mounted.
    #[doc(hidden)]
    #[track_caller]
    pub fn semantics_with_explicit_key<K, I>(
        &mut self,
        key: K,
        props: crate::element::SemanticsProps,
        f: impl FnOnce(&mut Self, GlobalElementId) -> I,
    ) -> AnyElement
    where
        K: Hash,
        I: IntoIterator<Item = AnyElement>,
    {
        let loc = Location::caller();
        self.enter_with_explicit_key(loc, &key, |cx, id| {
            let built = f(cx, id);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Semantics(props), children)
        })
    }

    #[track_caller]
    pub fn opacity<I>(&mut self, opacity: f32, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        let props = OpacityProps {
            opacity: opacity.clamp(0.0, 1.0),
            ..Default::default()
        };
        self.opacity_props(props, f)
    }

    #[track_caller]
    pub fn opacity_props<I>(
        &mut self,
        props: OpacityProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Opacity(props), children)
        })
    }

    #[track_caller]
    pub fn foreground_scope<I>(
        &mut self,
        foreground: fret_core::Color,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.foreground_scope_props(
            ForegroundScopeProps {
                foreground: Some(foreground),
                ..Default::default()
            },
            f,
        )
    }

    #[track_caller]
    pub fn foreground_scope_props<I>(
        &mut self,
        props: ForegroundScopeProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::ForegroundScope(props), children)
        })
    }

    #[track_caller]
    pub fn effect_layer<I>(
        &mut self,
        mode: EffectMode,
        chain: EffectChain,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.effect_layer_props(
            EffectLayerProps {
                mode,
                chain,
                ..Default::default()
            },
            f,
        )
    }

    #[track_caller]
    pub fn effect_layer_props<I>(
        &mut self,
        props: EffectLayerProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::EffectLayer(props), children)
        })
    }

    #[track_caller]
    pub fn backdrop_source_group_v1<I>(
        &mut self,
        pyramid: Option<fret_core::scene::CustomEffectPyramidRequestV1>,
        quality: EffectQuality,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.backdrop_source_group_v1_props(
            BackdropSourceGroupProps {
                pyramid,
                quality,
                ..Default::default()
            },
            f,
        )
    }

    #[track_caller]
    pub fn backdrop_source_group_v1_props<I>(
        &mut self,
        props: BackdropSourceGroupProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::BackdropSourceGroup(props), children)
        })
    }

    #[track_caller]
    pub fn mask_layer<I>(
        &mut self,
        mask: fret_core::scene::Mask,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.mask_layer_props(
            MaskLayerProps {
                layout: LayoutStyle::default(),
                mask,
            },
            f,
        )
    }

    #[track_caller]
    pub fn mask_layer_props<I>(
        &mut self,
        props: MaskLayerProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::MaskLayer(props), children)
        })
    }

    #[track_caller]
    pub fn composite_group<I>(
        &mut self,
        mode: fret_core::scene::BlendMode,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.composite_group_props(
            CompositeGroupProps {
                layout: LayoutStyle::default(),
                mode,
                quality: EffectQuality::Auto,
            },
            f,
        )
    }

    #[track_caller]
    pub fn composite_group_props<I>(
        &mut self,
        props: CompositeGroupProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::CompositeGroup(props), children)
        })
    }

    #[track_caller]
    pub fn visual_transform<I>(
        &mut self,
        transform: fret_core::Transform2D,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.visual_transform_props(
            VisualTransformProps {
                layout: LayoutStyle::default(),
                transform,
            },
            f,
        )
    }

    #[track_caller]
    pub fn render_transform<I>(
        &mut self,
        transform: fret_core::Transform2D,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.render_transform_props(
            crate::element::RenderTransformProps {
                layout: LayoutStyle::default(),
                transform,
            },
            f,
        )
    }

    #[track_caller]
    pub fn fractional_render_transform<I>(
        &mut self,
        translate_x_fraction: f32,
        translate_y_fraction: f32,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.fractional_render_transform_props(
            crate::element::FractionalRenderTransformProps {
                layout: LayoutStyle::default(),
                translate_x_fraction,
                translate_y_fraction,
            },
            f,
        )
    }

    #[track_caller]
    pub fn visual_transform_props<I>(
        &mut self,
        props: VisualTransformProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::VisualTransform(props), children)
        })
    }

    #[track_caller]
    pub fn render_transform_props<I>(
        &mut self,
        props: crate::element::RenderTransformProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::RenderTransform(props), children)
        })
    }

    #[track_caller]
    pub fn fractional_render_transform_props<I>(
        &mut self,
        props: crate::element::FractionalRenderTransformProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::FractionalRenderTransform(props), children)
        })
    }

    #[track_caller]
    pub fn anchored_props<I>(
        &mut self,
        props: crate::element::AnchoredProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Anchored(props), children)
        })
    }

    #[track_caller]
    pub fn interactivity_gate<I>(
        &mut self,
        present: bool,
        interactive: bool,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.interactivity_gate_props(
            InteractivityGateProps {
                present,
                interactive,
                ..Default::default()
            },
            f,
        )
    }

    #[track_caller]
    pub fn interactivity_gate_props<I>(
        &mut self,
        props: InteractivityGateProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::InteractivityGate(props), children)
        })
    }

    #[track_caller]
    pub fn hit_test_gate<I>(&mut self, hit_test: bool, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.hit_test_gate_props(
            HitTestGateProps {
                hit_test,
                ..Default::default()
            },
            f,
        )
    }

    #[track_caller]
    pub fn hit_test_gate_props<I>(
        &mut self,
        props: HitTestGateProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::HitTestGate(props), children)
        })
    }

    #[track_caller]
    pub fn focus_traversal_gate<I>(
        &mut self,
        traverse: bool,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.focus_traversal_gate_props(
            FocusTraversalGateProps {
                traverse,
                ..Default::default()
            },
            f,
        )
    }

    #[track_caller]
    pub fn focus_traversal_gate_props<I>(
        &mut self,
        props: FocusTraversalGateProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::FocusTraversalGate(props), children)
        })
    }

    #[track_caller]
    pub fn pressable<I>(
        &mut self,
        props: PressableProps,
        f: impl FnOnce(&mut Self, PressableState) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let hovered = cx.window_state.hovered_pressable == Some(id);
            let hovered_raw = cx.window_state.hovered_pressable_raw == Some(id);
            let hovered_raw_below_barrier =
                cx.window_state.hovered_pressable_raw_below_barrier == Some(id);
            let pressed = cx.window_state.pressed_pressable == Some(id);
            let focused = cx.window_state.focused_element == Some(id);
            cx.pressable_clear_on_activate();
            cx.pressable_clear_on_activate_focus();
            cx.pressable_clear_on_clipboard_write_completed();
            cx.pressable_clear_on_hover_change();
            let built = f(
                cx,
                PressableState {
                    hovered,
                    hovered_raw,
                    hovered_raw_below_barrier,
                    pressed,
                    focused,
                },
            );
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Pressable(props), children)
        })
    }

    #[track_caller]
    pub fn pressable_with_id<I>(
        &mut self,
        props: PressableProps,
        f: impl FnOnce(&mut Self, PressableState, GlobalElementId) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let hovered = cx.window_state.hovered_pressable == Some(id);
            let hovered_raw = cx.window_state.hovered_pressable_raw == Some(id);
            let hovered_raw_below_barrier =
                cx.window_state.hovered_pressable_raw_below_barrier == Some(id);
            let pressed = cx.window_state.pressed_pressable == Some(id);
            let focused = cx.window_state.focused_element == Some(id);
            cx.pressable_clear_on_activate();
            cx.pressable_clear_on_activate_focus();
            cx.pressable_clear_on_clipboard_write_completed();
            cx.pressable_clear_on_hover_change();
            let built = f(
                cx,
                PressableState {
                    hovered,
                    hovered_raw,
                    hovered_raw_below_barrier,
                    pressed,
                    focused,
                },
                id,
            );
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Pressable(props), children)
        })
    }

    #[track_caller]
    pub fn pressable_with_id_props<I>(
        &mut self,
        f: impl FnOnce(&mut Self, PressableState, GlobalElementId) -> (PressableProps, I),
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| cx.pressable_with_id_props_in_scope(f))
    }

    /// Creates a pressable whose identity is derived from an explicit integration key.
    ///
    /// This is reserved for cross-subtree relationships that must predict the pressable identity
    /// before it is mounted, such as an accessibility `controls` target across a portal.
    #[doc(hidden)]
    #[track_caller]
    pub fn pressable_with_explicit_key_props<K, I>(
        &mut self,
        key: K,
        f: impl FnOnce(&mut Self, PressableState, GlobalElementId) -> (PressableProps, I),
    ) -> AnyElement
    where
        K: Hash,
        I: IntoIterator<Item = AnyElement>,
    {
        let loc = Location::caller();
        self.enter_with_explicit_key(loc, &key, |cx, _id| cx.pressable_with_id_props_in_scope(f))
    }

    fn pressable_with_id_props_in_scope<I>(
        &mut self,
        f: impl FnOnce(&mut Self, PressableState, GlobalElementId) -> (PressableProps, I),
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        let id = self.root_id();
        let hovered = self.window_state.hovered_pressable == Some(id);
        let hovered_raw = self.window_state.hovered_pressable_raw == Some(id);
        let hovered_raw_below_barrier =
            self.window_state.hovered_pressable_raw_below_barrier == Some(id);
        let pressed = self.window_state.pressed_pressable == Some(id);
        let focused = self.window_state.focused_element == Some(id);
        self.pressable_clear_on_activate();
        self.pressable_clear_on_activate_focus();
        self.pressable_clear_on_clipboard_write_completed();
        self.pressable_clear_on_pointer_down();
        self.pressable_clear_on_hover_change();
        let (props, children) = f(
            self,
            PressableState {
                hovered,
                hovered_raw,
                hovered_raw_below_barrier,
                pressed,
                focused,
            },
            id,
        );
        let children = self.collect_children(children);
        self.new_any_element(id, ElementKind::Pressable(props), children)
    }

    /// Register a component-owned activation handler for the current pressable element.
    ///
    /// This is a policy hook mechanism (ADR 0074): components decide what activation does (model
    /// writes, overlay requests, command dispatch), while the runtime remains mechanism-only.
    pub fn pressable_on_activate(&mut self, handler: OnActivate) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_activate = Some(handler);
        });
    }

    pub fn pressable_on_activate_for(&mut self, element: GlobalElementId, handler: OnActivate) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_activate = Some(handler);
        });
    }

    /// Register a focus-capable activation handler for the current pressable element.
    ///
    /// This is for policy surfaces that must restore focus to another declarative element after
    /// activation while keeping the default `pressable_on_activate` contract stable.
    pub fn pressable_on_activate_focus(&mut self, handler: OnActivateFocus) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_activate_focus = Some(handler);
        });
    }

    pub fn pressable_on_activate_focus_for(
        &mut self,
        element: GlobalElementId,
        handler: OnActivateFocus,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_activate_focus = Some(handler);
        });
    }

    pub fn pressable_add_on_activate(&mut self, handler: OnActivate) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_activate = match hooks.on_activate.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, reason| {
                        prev(cx, reason);
                        next(cx, reason);
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_activate_for(&mut self, element: GlobalElementId, handler: OnActivate) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_activate = match hooks.on_activate.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, reason| {
                        prev(cx, reason);
                        next(cx, reason);
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_activate_focus(&mut self, handler: OnActivateFocus) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_activate_focus = match hooks.on_activate_focus.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, reason| {
                        prev(cx, reason);
                        next(cx, reason);
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_activate_focus_for(
        &mut self,
        element: GlobalElementId,
        handler: OnActivateFocus,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_activate_focus = match hooks.on_activate_focus.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, reason| {
                        prev(cx, reason);
                        next(cx, reason);
                    }))
                }
            };
        });
    }

    pub fn pressable_clear_on_activate(&mut self) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_activate = None;
        });
    }

    pub fn pressable_clear_on_activate_focus(&mut self) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_activate_focus = None;
        });
    }

    /// Bind a direct numeric `SetValue` operation to the current semantics target.
    pub fn accessibility_on_set_numeric_value(&mut self, handler: OnAccessibilitySetNumericValue) {
        self.root_state(AccessibilityActionHooks::default, |hooks| {
            hooks.on_set_numeric_value = Some(handler);
        });
    }

    pub fn accessibility_on_set_numeric_value_for(
        &mut self,
        element: GlobalElementId,
        handler: OnAccessibilitySetNumericValue,
    ) {
        self.state_for(element, AccessibilityActionHooks::default, |hooks| {
            hooks.on_set_numeric_value = Some(handler);
        });
    }

    /// Bind direct one-step numeric operations to the current semantics target.
    pub fn accessibility_on_increment(&mut self, handler: OnAccessibilityNumericStep) {
        self.root_state(AccessibilityActionHooks::default, |hooks| {
            hooks.on_increment = Some(handler);
        });
    }

    pub fn accessibility_on_increment_for(
        &mut self,
        element: GlobalElementId,
        handler: OnAccessibilityNumericStep,
    ) {
        self.state_for(element, AccessibilityActionHooks::default, |hooks| {
            hooks.on_increment = Some(handler);
        });
    }

    pub fn accessibility_on_decrement(&mut self, handler: OnAccessibilityNumericStep) {
        self.root_state(AccessibilityActionHooks::default, |hooks| {
            hooks.on_decrement = Some(handler);
        });
    }

    pub fn accessibility_on_decrement_for(
        &mut self,
        element: GlobalElementId,
        handler: OnAccessibilityNumericStep,
    ) {
        self.state_for(element, AccessibilityActionHooks::default, |hooks| {
            hooks.on_decrement = Some(handler);
        });
    }

    /// Clear all direct numeric accessibility bindings for the current target before rebuilding
    /// a component that no longer supports them.
    pub fn accessibility_clear_numeric_actions(&mut self) {
        self.root_state(AccessibilityActionHooks::default, |hooks| {
            *hooks = AccessibilityActionHooks::default();
        });
    }

    pub fn accessibility_clear_numeric_actions_for(&mut self, element: GlobalElementId) {
        self.state_for(element, AccessibilityActionHooks::default, |hooks| {
            *hooks = AccessibilityActionHooks::default();
        });
    }

    /// Register a component-owned activation handler for interactive spans in the current
    /// selectable text element.
    ///
    /// This is a policy hook mechanism (ADR 0074): components decide what activation does
    /// (open URL, dispatch command, etc.), while the runtime remains mechanism-only.
    pub fn selectable_text_on_activate_span(&mut self, handler: OnSelectableTextActivateSpan) {
        self.root_state(SelectableTextActionHooks::default, |hooks| {
            hooks.on_activate_span = Some(handler);
        });
    }

    pub fn selectable_text_on_activate_span_for(
        &mut self,
        element: GlobalElementId,
        handler: OnSelectableTextActivateSpan,
    ) {
        self.state_for(element, SelectableTextActionHooks::default, |hooks| {
            hooks.on_activate_span = Some(handler);
        });
    }

    pub fn selectable_text_clear_on_activate_span(&mut self) {
        self.root_state(SelectableTextActionHooks::default, |hooks| {
            hooks.on_activate_span = None;
        });
    }

    pub fn selectable_text_clear_on_activate_span_for(&mut self, element: GlobalElementId) {
        self.state_for(element, SelectableTextActionHooks::default, |hooks| {
            hooks.on_activate_span = None;
        });
    }

    /// Register a component-owned pointer down handler for the current pressable element.
    ///
    /// This is a policy hook mechanism (ADR 0074): components can opt into Radix-style "select on
    /// mouse down" semantics without changing the default click-like activation behavior.
    pub fn pressable_on_pointer_down(&mut self, handler: OnPressablePointerDown) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_down = Some(handler);
        });
    }

    pub fn pressable_on_pointer_move(&mut self, handler: OnPressablePointerMove) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_move = Some(handler);
        });
    }

    pub fn pressable_on_pointer_up(&mut self, handler: OnPressablePointerUp) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_up = Some(handler);
        });
    }

    pub fn pressable_on_clipboard_write_completed(
        &mut self,
        handler: crate::action::OnPressableClipboardWriteCompleted,
    ) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_clipboard_write_completed = Some(handler);
        });
    }

    pub fn pressable_on_pointer_down_for(
        &mut self,
        element: GlobalElementId,
        handler: OnPressablePointerDown,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_pointer_down = Some(handler);
        });
    }

    pub fn pressable_on_pointer_move_for(
        &mut self,
        element: GlobalElementId,
        handler: OnPressablePointerMove,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_pointer_move = Some(handler);
        });
    }

    pub fn pressable_on_pointer_up_for(
        &mut self,
        element: GlobalElementId,
        handler: OnPressablePointerUp,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_pointer_up = Some(handler);
        });
    }

    pub fn pressable_on_clipboard_write_completed_for(
        &mut self,
        element: GlobalElementId,
        handler: crate::action::OnPressableClipboardWriteCompleted,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_clipboard_write_completed = Some(handler);
        });
    }

    pub fn pressable_add_on_pointer_down(&mut self, handler: OnPressablePointerDown) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_down = match hooks.on_pointer_down.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| {
                        let prev_result = prev(cx, down);
                        let next_result = next(cx, down);
                        use crate::action::PressablePointerDownResult as R;
                        match (prev_result, next_result) {
                            (R::SkipDefaultAndStopPropagation, _)
                            | (_, R::SkipDefaultAndStopPropagation) => {
                                R::SkipDefaultAndStopPropagation
                            }
                            (R::SkipDefault, _) | (_, R::SkipDefault) => R::SkipDefault,
                            _ => R::Continue,
                        }
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_pointer_move(&mut self, handler: OnPressablePointerMove) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_move = match hooks.on_pointer_move.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, mv| {
                        let prev_handled = prev(cx, mv);
                        let next_handled = next(cx, mv);
                        prev_handled || next_handled
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_pointer_up(&mut self, handler: OnPressablePointerUp) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_up = match hooks.on_pointer_up.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, up| {
                        let prev_result = prev(cx, up);
                        let next_result = next(cx, up);
                        match (prev_result, next_result) {
                            (PressablePointerUpResult::SkipActivate, _)
                            | (_, PressablePointerUpResult::SkipActivate) => {
                                PressablePointerUpResult::SkipActivate
                            }
                            _ => PressablePointerUpResult::Continue,
                        }
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_pointer_down_for(
        &mut self,
        element: GlobalElementId,
        handler: OnPressablePointerDown,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_pointer_down = match hooks.on_pointer_down.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| {
                        let prev_result = prev(cx, down);
                        let next_result = next(cx, down);
                        use crate::action::PressablePointerDownResult as R;
                        match (prev_result, next_result) {
                            (R::SkipDefaultAndStopPropagation, _)
                            | (_, R::SkipDefaultAndStopPropagation) => {
                                R::SkipDefaultAndStopPropagation
                            }
                            (R::SkipDefault, _) | (_, R::SkipDefault) => R::SkipDefault,
                            _ => R::Continue,
                        }
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_pointer_move_for(
        &mut self,
        element: GlobalElementId,
        handler: OnPressablePointerMove,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_pointer_move = match hooks.on_pointer_move.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, mv| {
                        let prev_handled = prev(cx, mv);
                        let next_handled = next(cx, mv);
                        prev_handled || next_handled
                    }))
                }
            };
        });
    }

    pub fn pressable_add_on_pointer_up_for(
        &mut self,
        element: GlobalElementId,
        handler: OnPressablePointerUp,
    ) {
        self.state_for(element, PressableActionHooks::default, |hooks| {
            hooks.on_pointer_up = match hooks.on_pointer_up.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, up| {
                        let prev_result = prev(cx, up);
                        let next_result = next(cx, up);
                        match (prev_result, next_result) {
                            (PressablePointerUpResult::SkipActivate, _)
                            | (_, PressablePointerUpResult::SkipActivate) => {
                                PressablePointerUpResult::SkipActivate
                            }
                            _ => PressablePointerUpResult::Continue,
                        }
                    }))
                }
            };
        });
    }

    pub fn pressable_clear_on_pointer_down(&mut self) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_down = None;
        });
    }

    pub fn pressable_clear_on_pointer_move(&mut self) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_move = None;
        });
    }

    pub fn pressable_clear_on_pointer_up(&mut self) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_pointer_up = None;
        });
    }

    pub fn pressable_clear_on_clipboard_write_completed(&mut self) {
        self.root_state(PressableActionHooks::default, |hooks| {
            hooks.on_clipboard_write_completed = None;
        });
    }

    /// Register a component-owned hover change handler for the current pressable element.
    ///
    /// This is a mechanism-only hook: the runtime tracks hover deterministically and invokes
    /// component code on hover transitions, without baking hover policy into `fret-ui`.
    pub fn pressable_on_hover_change(&mut self, handler: OnHoverChange) {
        self.root_state(PressableHoverActionHooks::default, |hooks| {
            hooks.on_hover_change = Some(handler);
        });
    }

    pub fn pressable_add_on_hover_change(&mut self, handler: OnHoverChange) {
        self.root_state(PressableHoverActionHooks::default, |hooks| {
            hooks.on_hover_change = match hooks.on_hover_change.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, hovered| {
                        prev(cx, hovered);
                        next(cx, hovered);
                    }))
                }
            };
        });
    }

    pub fn pressable_clear_on_hover_change(&mut self) {
        self.root_state(PressableHoverActionHooks::default, |hooks| {
            hooks.on_hover_change = None;
        });
    }

    #[track_caller]
    pub fn pointer_region<I>(
        &mut self,
        props: PointerRegionProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.pointer_region_clear_on_pointer_down();
            cx.pointer_region_clear_on_pointer_move();
            cx.pointer_region_clear_on_pointer_up();
            cx.pointer_region_clear_on_wheel();
            cx.pointer_region_clear_on_pinch_gesture();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::PointerRegion(props), children)
        })
    }

    #[track_caller]
    pub fn text_input_region<I>(
        &mut self,
        props: crate::element::TextInputRegionProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.text_input_region_clear_on_text_input();
            cx.text_input_region_clear_on_ime();
            cx.text_input_region_clear_on_clipboard_read_text();
            cx.text_input_region_clear_on_clipboard_read_failed();
            cx.text_input_region_clear_on_set_selection();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::TextInputRegion(props), children)
        })
    }

    pub fn internal_drag_region<I>(
        &mut self,
        props: crate::element::InternalDragRegionProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.internal_drag_region_clear_on_internal_drag();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::InternalDragRegion(props), children)
        })
    }

    pub fn internal_drag_region_on_internal_drag(
        &mut self,
        handler: crate::action::OnInternalDrag,
    ) {
        self.root_state(crate::action::InternalDragActionHooks::default, |hooks| {
            hooks.on_internal_drag = Some(handler);
        });
    }

    pub fn internal_drag_region_clear_on_internal_drag(&mut self) {
        self.root_state(crate::action::InternalDragActionHooks::default, |hooks| {
            hooks.on_internal_drag = None;
        });
    }

    pub fn external_drag_region<I>(
        &mut self,
        props: crate::element::ExternalDragRegionProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.external_drag_region_clear_on_external_drag();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::ExternalDragRegion(props), children)
        })
    }

    pub fn external_drag_region_on_external_drag(
        &mut self,
        handler: crate::action::OnExternalDrag,
    ) {
        self.root_state(crate::action::ExternalDragActionHooks::default, |hooks| {
            hooks.on_external_drag = Some(handler);
        });
    }

    pub fn external_drag_region_clear_on_external_drag(&mut self) {
        self.root_state(crate::action::ExternalDragActionHooks::default, |hooks| {
            hooks.on_external_drag = None;
        });
    }

    /// Register a component-owned pointer down handler for the current pointer region element.
    ///
    /// This is a mechanism-only hook point: components decide what a pointer down does (open a
    /// context menu, start a drag, request focus, etc.), while the runtime remains policy-free.
    pub fn pointer_region_on_pointer_down(&mut self, handler: OnPointerDown) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_down = Some(handler);
        });
    }

    pub fn pointer_region_add_on_pointer_down(&mut self, handler: OnPointerDown) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_down = match hooks.on_pointer_down.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| prev(cx, down) || next(cx, down)))
                }
            };
        });
    }

    pub fn pointer_region_clear_on_pointer_down(&mut self) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_down = None;
        });
    }

    /// Register a component-owned pointer move handler for the current pointer region element.
    ///
    /// This hook is invoked when the pointer region receives `PointerEvent::Move` events via
    /// normal hit-testing or pointer capture.
    pub fn pointer_region_on_pointer_move(&mut self, handler: OnPointerMove) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_move = Some(handler);
        });
    }

    pub fn pointer_region_add_on_pointer_move(&mut self, handler: OnPointerMove) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_move = match hooks.on_pointer_move.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, mv| prev(cx, mv) || next(cx, mv)))
                }
            };
        });
    }

    pub fn pointer_region_clear_on_pointer_move(&mut self) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_move = None;
        });
    }

    /// Register a component-owned pointer up handler for the current pointer region element.
    ///
    /// This hook is invoked when the pointer region receives `PointerEvent::Up` events via
    /// normal hit-testing or pointer capture.
    pub fn pointer_region_on_pointer_up(&mut self, handler: OnPointerUp) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_up = Some(handler);
        });
    }

    /// Register a component-owned pointer cancel handler for the current pointer region element.
    ///
    /// This hook is invoked when the runtime receives `Event::PointerCancel` for a pointer stream
    /// that was previously interacting with this region (typically via pointer capture).
    pub fn pointer_region_on_pointer_cancel(&mut self, handler: OnPointerCancel) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_cancel = Some(handler);
        });
    }

    pub fn pointer_region_on_wheel(&mut self, handler: OnWheel) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_wheel = Some(handler);
        });
    }

    pub fn pointer_region_on_pinch_gesture(&mut self, handler: OnPinchGesture) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pinch_gesture = Some(handler);
        });
    }

    pub fn pointer_region_add_on_pointer_up(&mut self, handler: OnPointerUp) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_up = match hooks.on_pointer_up.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, up| prev(cx, up) || next(cx, up)))
                }
            };
        });
    }

    pub fn pointer_region_add_on_wheel(&mut self, handler: OnWheel) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_wheel = match hooks.on_wheel.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, wheel| {
                        prev(cx, wheel) || next(cx, wheel)
                    }))
                }
            };
        });
    }

    pub fn pointer_region_add_on_pinch_gesture(&mut self, handler: OnPinchGesture) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pinch_gesture = match hooks.on_pinch_gesture.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, pinch| {
                        prev(cx, pinch) || next(cx, pinch)
                    }))
                }
            };
        });
    }

    pub fn pointer_region_clear_on_pointer_up(&mut self) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pointer_up = None;
        });
    }

    pub fn pointer_region_clear_on_wheel(&mut self) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_wheel = None;
        });
    }

    pub fn pointer_region_clear_on_pinch_gesture(&mut self) {
        self.root_state(PointerActionHooks::default, |hooks| {
            hooks.on_pinch_gesture = None;
        });
    }

    pub fn text_input_region_on_text_input(
        &mut self,
        handler: crate::action::OnTextInputRegionTextInput,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_text_input = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_text_input(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_text_input = None;
            },
        );
    }

    pub fn text_input_region_on_ime(&mut self, handler: crate::action::OnTextInputRegionIme) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_ime = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_ime(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_ime = None;
            },
        );
    }

    pub fn text_input_region_on_clipboard_read_text(
        &mut self,
        handler: crate::action::OnTextInputRegionClipboardReadText,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_clipboard_read_text = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_clipboard_read_text(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_clipboard_read_text = None;
            },
        );
    }

    pub fn text_input_region_on_clipboard_read_failed(
        &mut self,
        handler: crate::action::OnTextInputRegionClipboardReadFailed,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_clipboard_read_failed = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_clipboard_read_failed(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_clipboard_read_failed = None;
            },
        );
    }

    pub fn text_input_region_on_set_selection(
        &mut self,
        handler: crate::action::OnTextInputRegionSetSelection,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_set_selection = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_set_selection(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_set_selection = None;
            },
        );
    }

    pub fn text_input_region_on_platform_text_input_query(
        &mut self,
        handler: crate::action::OnTextInputRegionPlatformTextInputQuery,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_platform_text_input_query = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_platform_text_input_query(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_platform_text_input_query = None;
            },
        );
    }

    pub fn text_input_region_on_platform_text_input_replace_text_in_range_utf16(
        &mut self,
        handler: crate::action::OnTextInputRegionPlatformTextInputReplaceTextInRangeUtf16,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_platform_text_input_replace_text_in_range_utf16 = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_platform_text_input_replace_text_in_range_utf16(&mut self) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_platform_text_input_replace_text_in_range_utf16 = None;
            },
        );
    }

    pub fn text_input_region_on_platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        handler: crate::action::OnTextInputRegionPlatformTextInputReplaceAndMarkTextInRangeUtf16,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_platform_text_input_replace_and_mark_text_in_range_utf16 = Some(handler);
            },
        );
    }

    pub fn text_input_region_clear_on_platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
    ) {
        self.root_state(
            crate::action::TextInputRegionActionHooks::default,
            |hooks| {
                hooks.on_platform_text_input_replace_and_mark_text_in_range_utf16 = None;
            },
        );
    }

    pub fn key_on_key_down_for(&mut self, element: GlobalElementId, handler: OnKeyDown) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down = Some(handler);
        });
    }

    pub fn key_on_key_down_focused_for(&mut self, element: GlobalElementId, handler: OnKeyDown) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down_focused = Some(handler);
        });
    }

    pub fn key_add_on_key_down_for(&mut self, element: GlobalElementId, handler: OnKeyDown) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down = match hooks.on_key_down.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| prev(cx, down) || next(cx, down)))
                }
            };
        });
    }

    pub fn key_prepend_on_key_down_for(&mut self, element: GlobalElementId, handler: OnKeyDown) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down = match hooks.on_key_down.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| next(cx, down) || prev(cx, down)))
                }
            };
        });
    }

    pub fn key_clear_on_key_down_for(&mut self, element: GlobalElementId) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down = None;
        });
    }

    pub fn key_clear_on_key_down_focused_for(&mut self, element: GlobalElementId) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down_focused = None;
        });
    }

    pub fn key_on_key_down_capture_for(&mut self, element: GlobalElementId, handler: OnKeyDown) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down_capture = Some(handler);
        });
    }

    pub fn key_add_on_key_down_capture_for(
        &mut self,
        element: GlobalElementId,
        handler: OnKeyDown,
    ) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down_capture = match hooks.on_key_down_capture.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| prev(cx, down) || next(cx, down)))
                }
            };
        });
    }

    pub fn key_prepend_on_key_down_capture_for(
        &mut self,
        element: GlobalElementId,
        handler: OnKeyDown,
    ) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down_capture = match hooks.on_key_down_capture.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, down| next(cx, down) || prev(cx, down)))
                }
            };
        });
    }

    pub fn key_clear_on_key_down_capture_for(&mut self, element: GlobalElementId) {
        self.state_for(element, KeyActionHooks::default, |hooks| {
            hooks.on_key_down_capture = None;
        });
    }

    pub fn command_on_command_for(&mut self, element: GlobalElementId, handler: OnCommand) {
        self.state_for(element, CommandActionHooks::default, |hooks| {
            hooks.on_command = Some(handler);
        });
    }

    pub fn action_on_command_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
        handler: OnCommand,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.set_on_command(owner, handler);
        });
    }

    pub fn action_route_fallback_root(&mut self, element: GlobalElementId) {
        self.window_state
            .declare_action_route_fallback_root(element);
    }

    pub fn action_add_on_command_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
        handler: OnCommand,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.add_on_command(owner, handler);
        });
    }

    pub fn action_clear_on_command_for_owner<Owner: Any>(&mut self, element: GlobalElementId) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.clear_on_command(owner);
        });
    }

    pub fn command_add_on_command_for(&mut self, element: GlobalElementId, handler: OnCommand) {
        self.state_for(element, CommandActionHooks::default, |hooks| {
            hooks.on_command = match hooks.on_command.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, command| {
                        prev(cx, command.clone()) || next(cx, command)
                    }))
                }
            };
        });
    }

    pub fn command_prepend_on_command_for(&mut self, element: GlobalElementId, handler: OnCommand) {
        self.state_for(element, CommandActionHooks::default, |hooks| {
            hooks.on_command = match hooks.on_command.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, command| {
                        next(cx, command.clone()) || prev(cx, command)
                    }))
                }
            };
        });
    }

    pub fn command_clear_on_command_for(&mut self, element: GlobalElementId) {
        self.state_for(element, CommandActionHooks::default, |hooks| {
            hooks.on_command = None;
        });
    }

    pub fn command_on_command_availability_for(
        &mut self,
        element: GlobalElementId,
        handler: OnCommandAvailability,
    ) {
        self.state_for(element, CommandAvailabilityActionHooks::default, |hooks| {
            hooks.on_command_availability = Some(handler);
        });
    }

    pub fn action_on_command_availability_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
        handler: OnCommandAvailability,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.set_on_command_availability(owner, handler);
        });
    }

    pub fn action_on_command_availability_for_command_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
        command: CommandId,
        handler: OnCommandAvailability,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.set_on_command_availability_for_command(owner, command, handler);
        });
    }

    pub fn action_add_on_command_availability_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
        handler: OnCommandAvailability,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.add_on_command_availability(owner, handler);
        });
    }

    pub fn action_add_on_command_availability_for_command_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
        command: CommandId,
        handler: OnCommandAvailability,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.add_on_command_availability_for_command(owner, command, handler);
        });
    }

    pub fn action_clear_on_command_availability_for_owner<Owner: Any>(
        &mut self,
        element: GlobalElementId,
    ) {
        let owner = TypeId::of::<Owner>();
        self.state_for(element, ActionRouteHooks::default, |hooks| {
            hooks.clear_on_command_availability(owner);
        });
    }

    pub fn command_add_on_command_availability_for(
        &mut self,
        element: GlobalElementId,
        handler: OnCommandAvailability,
    ) {
        self.state_for(element, CommandAvailabilityActionHooks::default, |hooks| {
            hooks.on_command_availability = match hooks.on_command_availability.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, command| {
                        let availability = prev(cx, command.clone());
                        if availability != crate::widget::CommandAvailability::NotHandled {
                            return availability;
                        }
                        next(cx, command)
                    }))
                }
            };
        });
    }

    pub fn command_prepend_on_command_availability_for(
        &mut self,
        element: GlobalElementId,
        handler: OnCommandAvailability,
    ) {
        self.state_for(element, CommandAvailabilityActionHooks::default, |hooks| {
            hooks.on_command_availability = match hooks.on_command_availability.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, command| {
                        let availability = next(cx, command.clone());
                        if availability != crate::widget::CommandAvailability::NotHandled {
                            return availability;
                        }
                        prev(cx, command)
                    }))
                }
            };
        });
    }

    pub fn command_clear_on_command_availability_for(&mut self, element: GlobalElementId) {
        self.state_for(element, CommandAvailabilityActionHooks::default, |hooks| {
            hooks.on_command_availability = None;
        });
    }

    /// Replace the timer handler installed for `element`.
    ///
    /// This is an overwrite operation. Use it only when the current layer owns the entire timer
    /// dispatch for the element.
    ///
    /// Helper/bridge code that may coexist with other timer hooks on the same element should
    /// prefer [`Self::timer_add_on_timer_for`] so it does not silently clobber previously
    /// installed handlers.
    pub fn timer_on_timer_for(&mut self, element: GlobalElementId, handler: OnTimer) {
        let frame_id = self.frame_id;
        self.state_for(element, TimerActionHooks::default, |hooks| {
            hooks.on_timer = Some(handler);
            hooks.on_timer_frame = Some(frame_id);
        });
    }

    /// Append a timer handler to `element` without clobbering earlier handlers.
    ///
    /// Handlers run in registration order and short-circuit on the first one that returns `true`.
    /// This is the safer choice for layered policy/helper surfaces that do not exclusively own the
    /// element's timer routing.
    pub fn timer_add_on_timer_for(&mut self, element: GlobalElementId, handler: OnTimer) {
        let frame_id = self.frame_id;
        self.state_for(element, TimerActionHooks::default, |hooks| {
            if hooks.on_timer_frame != Some(frame_id) {
                hooks.on_timer = None;
                hooks.on_timer_frame = Some(frame_id);
            }
            hooks.on_timer = chain_timer_handlers(hooks.on_timer.clone(), handler);
        });
    }

    pub fn timer_clear_on_timer_for(&mut self, element: GlobalElementId) {
        self.state_for(element, TimerActionHooks::default, |hooks| {
            hooks.on_timer = None;
            hooks.on_timer_frame = None;
        });
    }

    /// Register a component-owned interaction handler for the current layer interaction root.
    ///
    /// This is intended for overlay policy code that composes
    /// `render_layer_interaction_root_with_hooks(...)` and
    /// wants full control over dismissal semantics (ADR 0074).
    pub fn layer_interaction_on_request(&mut self, handler: OnLayerInteractionRequest) {
        self.root_state(LayerInteractionActionHooks::default, |hooks| {
            hooks.on_request = Some(handler);
        });
    }

    /// Register a component-owned pointer-move observer for the current layer interaction root.
    ///
    /// This is used for overlay policies that need global pointer movement (e.g. submenu
    /// safe-hover corridors) without making the overlay hit-testable outside its content.
    pub fn layer_interaction_on_pointer_move(&mut self, handler: OnLayerInteractionPointerMove) {
        self.root_state(LayerInteractionActionHooks::default, |hooks| {
            hooks.on_pointer_move = Some(handler);
        });
    }

    pub fn layer_interaction_add_on_request(&mut self, handler: OnLayerInteractionRequest) {
        self.root_state(LayerInteractionActionHooks::default, |hooks| {
            hooks.on_request = match hooks.on_request.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, req| {
                        prev(cx, req);
                        next(cx, req);
                    }))
                }
            };
        });
    }

    pub fn layer_interaction_add_on_pointer_move(
        &mut self,
        handler: OnLayerInteractionPointerMove,
    ) {
        self.root_state(LayerInteractionActionHooks::default, |hooks| {
            hooks.on_pointer_move = match hooks.on_pointer_move.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, mv| prev(cx, mv) || next(cx, mv)))
                }
            };
        });
    }

    pub fn layer_interaction_clear_on_request(&mut self) {
        self.root_state(LayerInteractionActionHooks::default, |hooks| {
            hooks.on_request = None;
        });
    }

    pub fn layer_interaction_clear_on_pointer_move(&mut self) {
        self.root_state(LayerInteractionActionHooks::default, |hooks| {
            hooks.on_pointer_move = None;
        });
    }

    /// Register a component-owned roving active-change handler for the current roving element.
    ///
    /// This hook is invoked when the roving container changes focus among its children due to
    /// keyboard navigation (arrow keys, Home/End, or typeahead).
    ///
    /// Components can implement “automatic activation” (e.g. Tabs) by updating selection models
    /// here, keeping selection policy out of the runtime (ADR 0074).
    pub fn roving_on_active_change(&mut self, handler: OnRovingActiveChange) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_active_change = Some(handler);
        });
    }

    pub fn roving_add_on_active_change(&mut self, handler: OnRovingActiveChange) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_active_change = match hooks.on_active_change.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, idx| {
                        prev(cx, idx);
                        next(cx, idx);
                    }))
                }
            };
        });
    }

    pub fn roving_clear_on_active_change(&mut self) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_active_change = None;
        });
    }

    /// Register a component-owned roving typeahead handler for the current roving element.
    ///
    /// When set, the runtime forwards alphanumeric key presses to this handler so components can
    /// decide how typeahead should work (buffering, prefix matching, wrapping, etc.).
    pub fn roving_on_typeahead(&mut self, handler: OnRovingTypeahead) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_typeahead = Some(handler);
        });
    }

    pub fn roving_add_on_typeahead(&mut self, handler: OnRovingTypeahead) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_typeahead = match hooks.on_typeahead.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, it| {
                        prev(cx, it.clone()).or_else(|| next(cx, it))
                    }))
                }
            };
        });
    }

    pub fn roving_clear_on_typeahead(&mut self) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_typeahead = None;
        });
    }

    pub fn roving_on_key_down(&mut self, handler: OnKeyDown) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_key_down.clear();
            hooks.on_key_down.push(handler);
        });
    }

    pub fn roving_add_on_key_down(&mut self, handler: OnKeyDown) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_key_down.push(handler);
        });
    }

    pub fn roving_clear_on_key_down(&mut self) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_key_down.clear();
        });
    }

    /// Register a component-owned roving navigation handler for the current roving element.
    ///
    /// This is invoked for key down events that bubble through the roving container so component
    /// code can decide which child should become focused (arrow keys, Home/End, etc.).
    pub fn roving_on_navigate(&mut self, handler: OnRovingNavigate) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_navigate = Some(handler);
        });
    }

    pub fn roving_add_on_navigate(&mut self, handler: OnRovingNavigate) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_navigate = match hooks.on_navigate.clone() {
                None => Some(handler),
                Some(prev) => {
                    let next = handler.clone();
                    Some(Arc::new(move |cx, it| match prev(cx, it.clone()) {
                        crate::action::RovingNavigateResult::NotHandled => next(cx, it),
                        other => other,
                    }))
                }
            };
        });
    }

    pub fn roving_clear_on_navigate(&mut self) {
        self.root_state(RovingActionHooks::default, |hooks| {
            hooks.on_navigate = None;
        });
    }

    #[track_caller]
    pub fn stack<I>(&mut self, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.stack_props(StackProps::default(), f)
    }

    #[track_caller]
    pub fn stack_props<I>(
        &mut self,
        props: StackProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Stack(props), children)
        })
    }

    #[track_caller]
    pub fn column<I>(&mut self, props: ColumnProps, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Column(props), children)
        })
    }

    #[track_caller]
    pub fn row<I>(&mut self, props: RowProps, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Row(props), children)
        })
    }

    #[track_caller]
    pub fn spacer(&mut self, props: SpacerProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Spacer(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn text(&mut self, text: impl Into<std::sync::Arc<str>>) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Text(TextProps::new(text)), Vec::new())
        })
    }

    #[track_caller]
    pub fn text_props(&mut self, props: TextProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Text(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn styled_text(&mut self, rich: fret_core::AttributedText) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(
                id,
                ElementKind::StyledText(StyledTextProps::new(rich)),
                Vec::new(),
            )
        })
    }

    #[track_caller]
    pub fn styled_text_props(&mut self, props: StyledTextProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::StyledText(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn selectable_text(&mut self, rich: fret_core::AttributedText) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.selectable_text_clear_on_activate_span();
            cx.new_any_element(
                id,
                ElementKind::SelectableText(SelectableTextProps::new(rich)),
                Vec::new(),
            )
        })
    }

    #[track_caller]
    pub fn selectable_text_with_id_props(
        &mut self,
        f: impl FnOnce(&mut Self, GlobalElementId) -> SelectableTextProps,
    ) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.selectable_text_clear_on_activate_span();
            let props = f(cx, id);
            cx.new_any_element(id, ElementKind::SelectableText(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn selectable_text_props(&mut self, props: SelectableTextProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.selectable_text_clear_on_activate_span();
            cx.new_any_element(id, ElementKind::SelectableText(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn text_input(&mut self, props: TextInputProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::TextInput(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn text_input_with_id_props(
        &mut self,
        f: impl FnOnce(&mut Self, GlobalElementId) -> TextInputProps,
    ) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            let props = f(cx, id);
            cx.new_any_element(id, ElementKind::TextInput(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn text_area(&mut self, props: TextAreaProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::TextArea(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn text_area_with_id_props(
        &mut self,
        f: impl FnOnce(&mut Self, GlobalElementId) -> TextAreaProps,
    ) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            let props = f(cx, id);
            cx.new_any_element(id, ElementKind::TextArea(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn resizable_panel_group<I>(
        &mut self,
        props: ResizablePanelGroupProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::ResizablePanelGroup(props), children)
        })
    }

    #[track_caller]
    pub fn image(&mut self, image: fret_core::ImageId) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Image(ImageProps::new(image)), Vec::new())
        })
    }

    #[track_caller]
    pub fn image_props(&mut self, props: ImageProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Image(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn canvas(
        &mut self,
        props: CanvasProps,
        paint: impl for<'p> Fn(&mut CanvasPainter<'p>) + 'static,
    ) -> AnyElement {
        let on_paint: OnCanvasPaint = Arc::new(paint);
        self.scope(|cx| {
            let id = cx.root_id();
            cx.state_for(id, CanvasPaintHooks::default, |hooks| {
                hooks.on_paint = Some(on_paint.clone());
            });
            cx.new_any_element(id, ElementKind::Canvas(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn canvas_with_prepaint(
        &mut self,
        mut props: CanvasProps,
        prepaint: impl for<'p> Fn(&mut CanvasPrepaintCx<'p>) + 'static,
        paint: impl for<'p> Fn(&mut CanvasPainter<'p>) + 'static,
    ) -> AnyElement {
        props.prepaint = true;
        let on_prepaint: OnCanvasPrepaint = Arc::new(prepaint);
        let on_paint: OnCanvasPaint = Arc::new(paint);
        self.scope(|cx| {
            let id = cx.root_id();
            cx.state_for(id, CanvasPaintHooks::default, |hooks| {
                hooks.on_prepaint = Some(on_prepaint.clone());
                hooks.on_paint = Some(on_paint.clone());
            });
            cx.new_any_element(id, ElementKind::Canvas(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn managed_surface<I>(
        &mut self,
        props: ManagedSurfaceProps,
        layout: impl for<'p, 'q> Fn(&mut ManagedSurfaceLayoutCx<'p, 'q>) + 'static,
        paint: impl for<'p, 'q> Fn(&mut ManagedSurfacePaintCx<'p, 'q>) + 'static,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        let on_layout: OnManagedSurfaceLayout = Arc::new(layout);
        let on_paint: OnManagedSurfacePaint = Arc::new(paint);
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.state_for(id, ManagedSurfaceHooks::default, |hooks| {
                hooks.on_layout = Some(on_layout.clone());
                hooks.on_prepaint = None;
                hooks.on_paint = Some(on_paint.clone());
                hooks.on_event = None;
                hooks.on_command = None;
                hooks.on_command_availability = None;
            });
            cx.new_any_element(id, ElementKind::ManagedSurface(props), children)
        })
    }

    #[track_caller]
    pub fn managed_surface_with_prepaint<I>(
        &mut self,
        mut props: ManagedSurfaceProps,
        layout: impl for<'p, 'q> Fn(&mut ManagedSurfaceLayoutCx<'p, 'q>) + 'static,
        prepaint: impl for<'p, 'q> Fn(&mut ManagedSurfacePrepaintCx<'p, 'q>) + 'static,
        paint: impl for<'p, 'q> Fn(&mut ManagedSurfacePaintCx<'p, 'q>) + 'static,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        props.prepaint = true;
        let on_layout: OnManagedSurfaceLayout = Arc::new(layout);
        let on_prepaint: OnManagedSurfacePrepaint = Arc::new(prepaint);
        let on_paint: OnManagedSurfacePaint = Arc::new(paint);
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.state_for(id, ManagedSurfaceHooks::default, |hooks| {
                hooks.on_layout = Some(on_layout.clone());
                hooks.on_prepaint = Some(on_prepaint.clone());
                hooks.on_paint = Some(on_paint.clone());
                hooks.on_event = None;
                hooks.on_command = None;
                hooks.on_command_availability = None;
            });
            cx.new_any_element(id, ElementKind::ManagedSurface(props), children)
        })
    }

    pub fn managed_surface_on_event_for(
        &mut self,
        element: GlobalElementId,
        handler: impl for<'p, 'q> Fn(&mut ManagedSurfaceEventCx<'p, 'q>, &fret_core::Event) + 'static,
    ) {
        let on_event: OnManagedSurfaceEvent = Arc::new(handler);
        self.state_for(element, ManagedSurfaceHooks::default, |hooks| {
            hooks.on_event = Some(on_event);
        });
    }

    pub fn managed_surface_on_command_for(
        &mut self,
        element: GlobalElementId,
        handler: impl for<'p, 'q> Fn(&mut ManagedSurfaceCommandCx<'p, 'q>, &CommandId) -> bool + 'static,
    ) {
        let on_command: OnManagedSurfaceCommand = Arc::new(handler);
        self.state_for(element, ManagedSurfaceHooks::default, |hooks| {
            hooks.on_command = Some(on_command);
        });
    }

    pub fn managed_surface_on_command_availability_for(
        &mut self,
        element: GlobalElementId,
        handler: impl for<'p, 'q> Fn(
            &mut ManagedSurfaceCommandAvailabilityCx<'p, 'q>,
            &CommandId,
        ) -> crate::widget::CommandAvailability
        + 'static,
    ) {
        let on_command_availability: OnManagedSurfaceCommandAvailability = Arc::new(handler);
        self.state_for(element, ManagedSurfaceHooks::default, |hooks| {
            hooks.on_command_availability = Some(on_command_availability);
        });
    }

    #[track_caller]
    pub fn viewport_surface(&mut self, target: fret_core::RenderTargetId) -> AnyElement {
        self.viewport_surface_props(ViewportSurfaceProps::new(target))
    }

    #[track_caller]
    pub fn viewport_surface_mapped(
        &mut self,
        target: fret_core::RenderTargetId,
        target_px_size: (u32, u32),
        fit: fret_core::ViewportFit,
    ) -> AnyElement {
        self.viewport_surface_props(ViewportSurfaceProps {
            target_px_size,
            fit,
            ..ViewportSurfaceProps::new(target)
        })
    }

    #[track_caller]
    pub fn viewport_surface_props(&mut self, props: ViewportSurfaceProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::ViewportSurface(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn svg_icon(&mut self, svg: SvgSource) -> AnyElement {
        self.svg_icon_props(SvgIconProps::new(svg))
    }

    #[track_caller]
    pub fn svg_icon_props(&mut self, props: SvgIconProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::SvgIcon(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn svg_image(&mut self, svg: SvgSource) -> AnyElement {
        self.svg_image_props(SvgImageProps::new(svg))
    }

    #[track_caller]
    pub fn svg_image_props(&mut self, props: SvgImageProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::SvgImage(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn spinner(&mut self) -> AnyElement {
        self.spinner_props(SpinnerProps::default())
    }

    #[track_caller]
    pub fn spinner_props(&mut self, props: SpinnerProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Spinner(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn hover_region<I>(
        &mut self,
        props: HoverRegionProps,
        f: impl FnOnce(&mut Self, bool) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let hovered = cx.window_state.hovered_hover_region == Some(id);
            let built = f(cx, hovered);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::HoverRegion(props), children)
        })
    }

    #[track_caller]
    pub fn wheel_region<I>(
        &mut self,
        props: crate::element::WheelRegionProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::WheelRegion(props), children)
        })
    }

    #[track_caller]
    pub fn scroll_content_transform<I>(
        &mut self,
        props: crate::element::ScrollContentTransformProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::ScrollContentTransform(props), children)
        })
    }

    #[track_caller]
    pub fn scroll<I>(&mut self, props: ScrollProps, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Scroll(props), children)
        })
    }

    #[track_caller]
    pub fn scrollbar(&mut self, props: ScrollbarProps) -> AnyElement {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.new_any_element(id, ElementKind::Scrollbar(props), Vec::new())
        })
    }

    #[track_caller]
    pub fn virtual_list<F, I>(
        &mut self,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        f: F,
    ) -> AnyElement
    where
        F: FnOnce(&mut Self, &[crate::virtual_list::VirtualItem]) -> I,
        I: IntoIterator<Item = AnyElement>,
    {
        self.virtual_list_with_layout(LayoutStyle::default(), len, options, scroll_handle, f)
    }

    #[track_caller]
    pub fn virtual_list_with_range_extractor<F, I>(
        &mut self,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        range_extractor: impl FnOnce(crate::virtual_list::VirtualRange) -> Vec<usize>,
        f: F,
    ) -> AnyElement
    where
        F: FnOnce(&mut Self, &[crate::virtual_list::VirtualItem]) -> I,
        I: IntoIterator<Item = AnyElement>,
    {
        self.virtual_list_with_layout_and_range_extractor(
            LayoutStyle::default(),
            len,
            options,
            scroll_handle,
            range_extractor,
            f,
        )
    }

    #[track_caller]
    pub fn virtual_list_with_layout<F, I>(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        f: F,
    ) -> AnyElement
    where
        F: FnOnce(&mut Self, &[crate::virtual_list::VirtualItem]) -> I,
        I: IntoIterator<Item = AnyElement>,
    {
        self.virtual_list_with_layout_and_range_extractor(
            layout,
            len,
            options,
            scroll_handle,
            crate::virtual_list::default_range_extractor,
            f,
        )
    }

    #[track_caller]
    pub fn virtual_list_with_layout_and_range_extractor<F, I>(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        range_extractor: impl FnOnce(crate::virtual_list::VirtualRange) -> Vec<usize>,
        f: F,
    ) -> AnyElement
    where
        F: FnOnce(&mut Self, &[crate::virtual_list::VirtualItem]) -> I,
        I: IntoIterator<Item = AnyElement>,
    {
        self.virtual_list_with_layout_and_keys(
            layout,
            len,
            options,
            scroll_handle,
            None,
            |i| i as crate::ItemKey,
            range_extractor,
            f,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn virtual_list_with_layout_and_keys<F, I>(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        initial_window_item_count: Option<usize>,
        item_key_at: impl FnMut(usize) -> crate::ItemKey,
        range_extractor: impl FnOnce(crate::virtual_list::VirtualRange) -> Vec<usize>,
        f: F,
    ) -> AnyElement
    where
        F: FnOnce(&mut Self, &[crate::virtual_list::VirtualItem]) -> I,
        I: IntoIterator<Item = AnyElement>,
    {
        self.virtual_list_with_layout_and_keys_and_window(
            layout,
            len,
            options,
            scroll_handle,
            None,
            initial_window_item_count,
            None,
            item_key_at,
            range_extractor,
            f,
        )
        .expect("an unbound virtual list cannot receive a retained render seed")
        .0
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn virtual_list_with_layout_and_keys_and_window<F, I>(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        placement: Option<ViewPlacementId>,
        initial_window_item_count: Option<usize>,
        expected_keys: Option<&[crate::ItemKey]>,
        mut item_key_at: impl FnMut(usize) -> crate::ItemKey,
        range_extractor: impl FnOnce(crate::virtual_list::VirtualRange) -> Vec<usize>,
        f: F,
    ) -> Result<
        (AnyElement, Option<crate::virtual_list::VirtualRange>, u64),
        crate::virtual_list::VirtualWindowSeedError,
    >
    where
        F: FnOnce(&mut Self, &[crate::virtual_list::VirtualItem]) -> I,
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();

            let key_cache = match options.measure_mode {
                crate::element::VirtualListMeasureMode::Measured => {
                    crate::element::VirtualListKeyCacheMode::AllKeys
                }
                crate::element::VirtualListMeasureMode::Fixed => options.key_cache,
                crate::element::VirtualListMeasureMode::Known => options.key_cache,
            };
            let render_seed = placement.and_then(|placement| {
                let seed = cx.virtual_window_render_seeds?.get(&id).cloned()?;
                Some((placement, seed))
            });
            let environment = cx
                .published_environment
                .as_ref()
                .map(crate::environment::PublishedEnvironment::cache_key);
            if let (Some(keys), Some((placement, seed))) = (expected_keys, render_seed.as_ref())
                && seed.has_same_revision_key_mismatch(id, *placement, options.items_revision, keys)
            {
                return Err(crate::virtual_list::VirtualWindowSeedError::ItemsRevisionKeyMismatch);
            }

            let scroll_handle = scroll_handle.clone();

            struct VirtualListRangeSelection {
                range: Option<crate::virtual_list::VirtualRange>,
                effective_overscan: usize,
                deferred_overscan_catchup: bool,
                extent_revision: u64,
            }

            let frame_id = cx.app.frame_id();
            let range_selection = cx.with_virtual_list_state(|state| {
                if let Some(placement) = placement {
                    if let Some((seed_placement, seed)) = render_seed.as_ref()
                        && *seed_placement == placement
                        && seed.matches_binding(id, placement)
                    {
                        if !seed.adopt_receiver_state(state) {
                            return Err(
                                crate::virtual_list::VirtualWindowSeedError::ReceiverStateMismatch,
                            );
                        }
                    } else {
                        state.prepare_bound_scroll_receiver();
                    }
                }
                let had_render_seed = render_seed.is_some();
                let render_seed = render_seed.and_then(|(placement, seed)| {
                    if !seed.matches_extent_spec(id, placement, &options, key_cache) {
                        return None;
                    }
                    if !seed.matches_environment(environment) {
                        // Keep the viewport hint while rebuilding environment-dependent extents
                        // and requested membership from the current options.
                        seed.adopt_viewport_hint(state);
                        return None;
                    }
                    if !seed.adopt_extent_and_placement_state(state) {
                        return None;
                    }
                    Some((placement, seed))
                });
                let axis = options.axis;
                let (viewport, mut offset) = state.axis_viewport_and_offset(axis);
                let pending_scroll_command = state.pending_scroll_command(&scroll_handle, frame_id);
                let scroll_to_item_command =
                    pending_scroll_command.and_then(|(_, command)| match command {
                        crate::scroll::VirtualListScrollCommand::Item { index, strategy } => {
                            Some((index, strategy))
                        }
                        crate::scroll::VirtualListScrollCommand::Offset(_) => None,
                    });
                let offset_command =
                    pending_scroll_command.and_then(|(_, command)| match command {
                        crate::scroll::VirtualListScrollCommand::Offset(offset) => Some(offset),
                        crate::scroll::VirtualListScrollCommand::Item { .. } => None,
                    });

                // For large scroll jumps, rendering the full overscan window can produce a
                // one-frame layout spike (we're attaching and solving many item roots at once).
                //
                // Prefer rendering the true visible window for the jump frame and let overscan
                // catch up on subsequent frames.
                let mut overscan_for_range = if scroll_to_item_command.is_some() {
                    0
                } else {
                    crate::virtual_list::overscan_for_items_change(
                        options.measure_mode,
                        key_cache,
                        state.items_revision,
                        state.metrics.count(),
                        options.items_revision,
                        len,
                        options.overscan,
                    )
                };
                let initial_viewport_overscan_deferral = options.overscan > 0
                    && viewport.0 > 0.0
                    && len > 0
                    && state.has_final_viewport
                    && state.initial_viewport_overscan_catchup < options.overscan
                    && matches!(
                        (options.measure_mode, key_cache),
                        (
                            crate::element::VirtualListMeasureMode::Fixed
                                | crate::element::VirtualListMeasureMode::Known,
                            crate::element::VirtualListKeyCacheMode::VisibleOnly,
                        )
                    );
                if initial_viewport_overscan_deferral {
                    overscan_for_range = state.initial_viewport_overscan_catchup;
                    state.initial_viewport_overscan_catchup = options.overscan.min(
                        state.initial_viewport_overscan_catchup.saturating_add(
                            crate::virtual_list::INITIAL_VIEWPORT_OVERSCAN_CATCHUP_STEP,
                        ),
                    );
                }
                if options.overscan == 0 || len == 0 {
                    state.initial_viewport_overscan_catchup = 0;
                }

                let mut deferred_overscan_catchup =
                    overscan_for_range < options.overscan && options.overscan > 0;

                let prev_anchor = if viewport.0 > 0.0 && len > 0 {
                    state.metrics.visible_range(offset, viewport, 0).map(|r| {
                        let idx = r.start_index;
                        let key = if idx >= len {
                            idx as crate::ItemKey
                        } else {
                            match key_cache {
                                crate::element::VirtualListKeyCacheMode::AllKeys => state
                                    .metrics
                                    .cached_key(idx)
                                    .unwrap_or_else(|| item_key_at(idx)),
                                crate::element::VirtualListKeyCacheMode::VisibleOnly => {
                                    item_key_at(idx)
                                }
                            }
                        };
                        let start = state.metrics.offset_for_index(idx);
                        let offset_in_viewport = Px((offset.0 - start.0).max(0.0));
                        (key, offset_in_viewport)
                    })
                } else {
                    None
                };

                let prev_cfg = (
                    state.metrics.estimate(),
                    state.metrics.gap(),
                    state.metrics.scroll_margin(),
                );
                let cfg = (
                    options.estimate_row_height,
                    options.gap,
                    options.scroll_margin,
                );
                let needs_rebuild = state.items_revision != options.items_revision
                    || state.metrics.count() != len
                    || state.key_cache != key_cache
                    || state.metrics.mode() != options.measure_mode
                    || prev_cfg != cfg;

                if needs_rebuild {
                    state.items_revision = options.items_revision;
                    state.key_cache = key_cache;

                    if options.measure_mode == crate::element::VirtualListMeasureMode::Known
                        && let Some(height_at) = options.known_row_height_at.as_ref()
                    {
                        state.metrics.reconfigure_known_key_cache(
                            len,
                            options.estimate_row_height,
                            options.gap,
                            options.scroll_margin,
                            key_cache,
                            &mut item_key_at,
                            |index| height_at(index),
                        );
                    } else {
                        state.metrics.reconfigure_key_cache(
                            options.measure_mode,
                            len,
                            options.estimate_row_height,
                            options.gap,
                            options.scroll_margin,
                            key_cache,
                            &mut item_key_at,
                        );
                    }

                    let has_deferred_scroll = scroll_to_item_command.is_some();
                    if !has_deferred_scroll {
                        let seed_anchor_offset =
                            render_seed.as_ref().and_then(|(placement, seed)| {
                                seed.anchor_offset_after_reconfigure(
                                    id,
                                    *placement,
                                    len,
                                    &options,
                                    key_cache,
                                    &state.metrics,
                                )
                            });
                        let restored_offset = match seed_anchor_offset {
                            Some(Some(offset)) => Some(offset),
                            Some(None) => Some(Px(0.0)),
                            None if key_cache
                                == crate::element::VirtualListKeyCacheMode::AllKeys =>
                            {
                                prev_anchor.and_then(|(key, offset_in_viewport)| {
                                    let index = state.metrics.cached_index(key)?;
                                    let start = state.metrics.offset_for_index(index);
                                    let desired = Px(start.0 + offset_in_viewport.0);
                                    Some(state.metrics.clamp_offset(desired, viewport))
                                })
                            }
                            None => None,
                        };
                        if let Some(restored_offset) = restored_offset {
                            let prev = scroll_handle.offset();
                            match axis {
                                fret_core::Axis::Vertical => scroll_handle.set_offset_internal(
                                    fret_core::Point::new(prev.x, restored_offset),
                                ),
                                fret_core::Axis::Horizontal => scroll_handle.set_offset_internal(
                                    fret_core::Point::new(restored_offset, prev.y),
                                ),
                            }
                            state.set_axis_offset(axis, restored_offset);
                            offset = restored_offset;
                        }
                    }
                } else {
                    state.metrics.ensure_with_mode(
                        options.measure_mode,
                        len,
                        options.estimate_row_height,
                        options.gap,
                        options.scroll_margin,
                    );
                }

                let render_seed = render_seed.as_ref().and_then(|(placement, seed)| {
                    seed.compatible_range(
                        id,
                        *placement,
                        len,
                        &options,
                        key_cache,
                        state.metrics.extent_revision(),
                    )
                });

                let viewport = Px(viewport.0.max(0.0));
                let offset = state.metrics.clamp_offset(offset, viewport);

                state.deferred_scroll_offset_hint = None;

                let mut range = render_seed;
                if let Some(render_seed) = render_seed {
                    overscan_for_range = render_seed.overscan;
                    deferred_overscan_catchup = overscan_for_range < options.overscan;
                }
                if range.is_none() && !had_render_seed {
                    range = state.render_window_range.filter(|r| {
                        r.count == len
                            && r.overscan == overscan_for_range
                            && r.start_index <= r.end_index
                    });
                }
                if range.is_none() && !had_render_seed {
                    range = state.window_range.filter(|r| {
                        r.count == len
                            && r.overscan == overscan_for_range
                            && r.start_index <= r.end_index
                    });
                }

                // When a scroll handle offset changes out-of-band (wheel, inertial scroll, or a
                // component-driven `set_offset`), the handle's current offset may lead the
                // element-local `state.offset_*` which is only updated during layout.
                //
                // If we are rerendering this frame, compute the visible range against the latest
                // scroll handle offset so "window jump" frames can rebuild the correct visible
                // items without requiring a follow-up rerender.
                let mut preview_offset = offset;
                if state.has_final_viewport
                    && viewport.0 > 0.0
                    && len > 0
                    && let Some(command_offset) = offset_command
                {
                    let command_axis = match axis {
                        fret_core::Axis::Vertical => command_offset.y,
                        fret_core::Axis::Horizontal => command_offset.x,
                    };
                    let command_axis = state.metrics.clamp_offset(command_axis, viewport);
                    if (command_axis.0 - offset.0).abs() > 0.01 {
                        // If the handle jumps far outside the previously committed visible range,
                        // skip overscan for this render so we don't attach/solve a large window of
                        // off-screen items in a single frame.
                        if overscan_for_range > 0 {
                            let prev_visible = state.metrics.visible_range(offset, viewport, 0);
                            let next_visible =
                                state.metrics.visible_range(command_axis, viewport, 0);
                            let large_jump = match (prev_visible, next_visible) {
                                (Some(prev), Some(next)) => {
                                    let prev_len = prev
                                        .end_index
                                        .saturating_sub(prev.start_index)
                                        .saturating_add(1);
                                    let threshold = prev_len
                                        .saturating_mul(4)
                                        .max(options.overscan.saturating_mul(8));
                                    next.start_index.abs_diff(prev.start_index) > threshold
                                }
                                _ => {
                                    let delta_px = (command_axis.0 - offset.0).abs();
                                    delta_px > (viewport.0 * 3.0)
                                }
                            };

                            if large_jump {
                                overscan_for_range = 0;
                                range = None;
                            }
                        }
                        preview_offset = command_axis;
                    }
                }

                // Preview deferred scroll-to-item requests during render so we compute the correct
                // visible range without consuming the request. The final layout pass will apply
                // the scroll offset and clear the request.
                if state.has_final_viewport
                    && viewport.0 > 0.0
                    && len > 0
                    && let Some((index, strategy)) = scroll_to_item_command
                {
                    let desired = state
                        .metrics
                        .scroll_offset_for_item(index, viewport, offset, strategy);
                    let desired = state.metrics.clamp_offset(desired, viewport);
                    preview_offset = desired;
                    state.deferred_scroll_offset_hint = Some(desired);
                    range = state
                        .metrics
                        .visible_range(desired, viewport, overscan_for_range);
                }

                if state.has_final_viewport && viewport.0 > 0.0 && len > 0 {
                    let visible = state.metrics.visible_range(preview_offset, viewport, 0);
                    if let (Some(prev), Some(visible)) = (range, visible) {
                        let prev_visible_len = prev
                            .end_index
                            .saturating_sub(prev.start_index)
                            .saturating_add(1);
                        let visible_len = visible
                            .end_index
                            .saturating_sub(visible.start_index)
                            .saturating_add(1);

                        let win_start = prev.start_index.saturating_sub(prev.overscan);
                        let win_end =
                            (prev.end_index + prev.overscan).min(prev.count.saturating_sub(1));
                        let out_of_window =
                            visible.start_index < win_start || visible.end_index > win_end;

                        // If the viewport grows (e.g. after intrinsic probes settle), the stored
                        // render-derived window may under-estimate the visible span while still
                        // appearing "within overscan". Force a one-shot recompute so we don't get
                        // stuck in a too-small window forever under view-cache reuse.
                        if visible_len > prev_visible_len || out_of_window {
                            range = state.metrics.visible_range(
                                preview_offset,
                                viewport,
                                overscan_for_range,
                            );
                        }
                    } else if range.is_none() {
                        range = state.metrics.visible_range(
                            preview_offset,
                            viewport,
                            overscan_for_range,
                        );
                    }
                } else if range.is_none() {
                    range = state
                        .metrics
                        .visible_range(offset, viewport, overscan_for_range);
                    if range.is_none()
                        && len > 0
                        && let Some(initial_window_item_count) = initial_window_item_count
                    {
                        let initial_window_item_count = initial_window_item_count.max(1).min(len);
                        overscan_for_range = 0;
                        range = Some(crate::virtual_list::VirtualRange {
                            start_index: 0,
                            end_index: initial_window_item_count.saturating_sub(1),
                            overscan: 0,
                            count: len,
                        });
                    }
                }

                state.render_window_range = range;
                Ok(VirtualListRangeSelection {
                    range,
                    effective_overscan: overscan_for_range,
                    deferred_overscan_catchup,
                    extent_revision: state.metrics.extent_revision(),
                })
            })?;

            if range_selection.deferred_overscan_catchup {
                cx.request_frame();
            }

            let mut indices = range_selection
                .range
                .map(range_extractor)
                .unwrap_or_default()
                .into_iter()
                .filter(|&idx| idx < len)
                .collect::<Vec<_>>();
            indices.extend(options.pinned_indices.iter().copied());
            indices.sort_unstable();
            indices.dedup();

            let visible_items = cx.with_virtual_list_state(|state| {
                indices
                    .iter()
                    .map(|&idx| {
                        let key = if idx >= len {
                            idx as crate::ItemKey
                        } else {
                            match key_cache {
                                crate::element::VirtualListKeyCacheMode::AllKeys => state
                                    .metrics
                                    .cached_key(idx)
                                    .unwrap_or_else(|| item_key_at(idx)),
                                crate::element::VirtualListKeyCacheMode::VisibleOnly => {
                                    item_key_at(idx)
                                }
                            }
                        };
                        state.metrics.virtual_item(idx, key)
                    })
                    .collect::<Vec<_>>()
            });

            let built = f(cx, &visible_items);
            let children = cx.collect_children(built);
            let rendered_range = range_selection.range;
            let element = cx.new_any_element(
                id,
                ElementKind::VirtualList(VirtualListProps {
                    layout,
                    axis: options.axis,
                    len,
                    items_revision: options.items_revision,
                    estimate_row_height: options.estimate_row_height,
                    measure_mode: options.measure_mode,
                    key_cache,
                    overscan: options.overscan,
                    effective_overscan: range_selection.effective_overscan,
                    keep_alive: options.keep_alive,
                    scroll_margin: options.scroll_margin,
                    gap: options.gap,
                    scroll_handle,
                    visible_items,
                }),
                children,
            );
            Ok((element, rendered_range, range_selection.extent_revision))
        })
    }

    #[track_caller]
    pub fn flex<I>(&mut self, props: FlexProps, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Flex(props), children)
        })
    }

    #[track_caller]
    pub fn roving_flex<I>(
        &mut self,
        props: crate::element::RovingFlexProps,
        f: impl FnOnce(&mut Self) -> I,
    ) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            cx.roving_clear_on_active_change();
            cx.roving_clear_on_typeahead();
            cx.roving_clear_on_key_down();
            cx.roving_clear_on_navigate();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::RovingFlex(props), children)
        })
    }

    #[track_caller]
    pub fn grid<I>(&mut self, props: GridProps, f: impl FnOnce(&mut Self) -> I) -> AnyElement
    where
        I: IntoIterator<Item = AnyElement>,
    {
        self.scope(|cx| {
            let id = cx.root_id();
            let built = f(cx);
            let children = cx.collect_children(built);
            cx.new_any_element(id, ElementKind::Grid(props), children)
        })
    }

    /// Virtualized list helper that enforces stable element identity by entering a keyed scope
    /// for each visible row.
    ///
    /// Prefer this over index-identity list rendering for any dynamic collection that can reorder,
    /// so element-local state (caret/selection/scroll) does not “stick to positions”.
    #[track_caller]
    pub fn virtual_list_keyed(
        &mut self,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl FnMut(usize) -> crate::ItemKey,
        row: impl FnMut(&mut Self, usize) -> AnyElement,
    ) -> AnyElement {
        self.virtual_list_keyed_with_layout(
            LayoutStyle::default(),
            len,
            options,
            scroll_handle,
            key_at,
            row,
        )
    }

    /// Retained-host VirtualList helper (ADR 0192).
    ///
    /// This is an opt-in surface that stores `'static` row callbacks in element-local state so
    /// the runtime can attach/detach row subtrees when a cache root reuses without rerendering.
    #[track_caller]
    pub fn virtual_list_keyed_retained(
        &mut self,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn,
        row: crate::windowed_surface_host::RetainedVirtualListRowFn,
    ) -> AnyElement {
        self.virtual_list_keyed_retained_with_layout(
            LayoutStyle::default(),
            len,
            options,
            scroll_handle,
            key_at,
            row,
        )
    }

    #[track_caller]
    pub fn virtual_list_keyed_retained_fn(
        &mut self,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl Fn(usize) -> crate::ItemKey + 'static,
        row: impl for<'b> Fn(&mut ElementContext<'b>, usize) -> AnyElement + 'static,
    ) -> AnyElement {
        self.virtual_list_keyed_retained_with_layout_fn(
            LayoutStyle::default(),
            len,
            options,
            scroll_handle,
            key_at,
            row,
        )
    }

    #[track_caller]
    pub fn virtual_list_keyed_retained_with_layout(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn,
        row: crate::windowed_surface_host::RetainedVirtualListRowFn,
    ) -> AnyElement {
        self.virtual_list_keyed_retained_with_layout_and_range_extractor(
            layout,
            len,
            options,
            scroll_handle,
            key_at,
            crate::virtual_list::default_range_extractor,
            row,
        )
    }

    #[track_caller]
    pub fn virtual_list_keyed_retained_with_layout_fn(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl Fn(usize) -> crate::ItemKey + 'static,
        row: impl for<'b> Fn(&mut ElementContext<'b>, usize) -> AnyElement + 'static,
    ) -> AnyElement {
        let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn = Arc::new(key_at);
        let row: crate::windowed_surface_host::RetainedVirtualListRowFn = Arc::new(row);
        self.virtual_list_keyed_retained_with_layout(
            layout,
            len,
            options,
            scroll_handle,
            key_at,
            row,
        )
    }

    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub fn virtual_list_keyed_retained_with_layout_and_range_extractor(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn,
        range_extractor: crate::windowed_surface_host::RetainedVirtualListRangeExtractor,
        row: crate::windowed_surface_host::RetainedVirtualListRowFn,
    ) -> AnyElement {
        let key_at_for_keys = Arc::clone(&key_at);
        self.virtual_list_with_layout_and_keys(
            layout,
            len,
            options,
            scroll_handle,
            None,
            move |i| (key_at_for_keys)(i),
            range_extractor,
            move |cx, items| {
                let host = cx.root_id();
                cx.window_state
                    .with_retained_virtual_list_host_state(host, |_| {});
                cx.root_state(
                    || crate::windowed_surface_host::RetainedVirtualListHostCallbacks {
                        key_at: Arc::clone(&key_at),
                        row: Arc::clone(&row),
                        range_extractor,
                    },
                    |st| {
                        st.key_at = Arc::clone(&key_at);
                        st.row = Arc::clone(&row);
                        st.range_extractor = range_extractor;
                    },
                );

                items
                    .iter()
                    .copied()
                    .map(|item| {
                        cx.retained_virtual_list_row_any_element(item.key, item.index, &row)
                    })
                    .collect::<Vec<_>>()
            },
        )
    }

    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub fn virtual_list_keyed_retained_with_layout_and_range_extractor_fn(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl Fn(usize) -> crate::ItemKey + 'static,
        range_extractor: crate::windowed_surface_host::RetainedVirtualListRangeExtractor,
        row: impl for<'b> Fn(&mut ElementContext<'b>, usize) -> AnyElement + 'static,
    ) -> AnyElement {
        let key_at: crate::windowed_surface_host::RetainedVirtualListKeyAtFn = Arc::new(key_at);
        let row: crate::windowed_surface_host::RetainedVirtualListRowFn = Arc::new(row);
        self.virtual_list_keyed_retained_with_layout_and_range_extractor(
            layout,
            len,
            options,
            scroll_handle,
            key_at,
            range_extractor,
            row,
        )
    }

    #[track_caller]
    pub fn virtual_list_keyed_with_range_extractor(
        &mut self,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl FnMut(usize) -> crate::ItemKey,
        range_extractor: impl FnOnce(crate::virtual_list::VirtualRange) -> Vec<usize>,
        row: impl FnMut(&mut Self, usize) -> AnyElement,
    ) -> AnyElement {
        self.virtual_list_keyed_with_layout_and_range_extractor(
            LayoutStyle::default(),
            len,
            options,
            scroll_handle,
            key_at,
            range_extractor,
            row,
        )
    }

    #[track_caller]
    pub fn virtual_list_keyed_with_layout(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl FnMut(usize) -> crate::ItemKey,
        row: impl FnMut(&mut Self, usize) -> AnyElement,
    ) -> AnyElement {
        self.virtual_list_keyed_with_layout_and_range_extractor(
            layout,
            len,
            options,
            scroll_handle,
            key_at,
            crate::virtual_list::default_range_extractor,
            row,
        )
    }

    #[track_caller]
    #[allow(clippy::too_many_arguments)]
    pub fn virtual_list_keyed_with_layout_and_range_extractor(
        &mut self,
        layout: LayoutStyle,
        len: usize,
        options: VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        key_at: impl FnMut(usize) -> crate::ItemKey,
        range_extractor: impl FnOnce(crate::virtual_list::VirtualRange) -> Vec<usize>,
        mut row: impl FnMut(&mut Self, usize) -> AnyElement,
    ) -> AnyElement {
        let loc = Location::caller();
        self.virtual_list_with_layout_and_keys(
            layout,
            len,
            options,
            scroll_handle,
            None,
            key_at,
            range_extractor,
            |cx, items| {
                if cfg!(debug_assertions) && items.len() > 1 {
                    let mut first_dup: Option<(crate::ItemKey, usize, usize)> = None;
                    let mut seen: HashMap<crate::ItemKey, usize> = HashMap::new();
                    for (pos, item) in items.iter().enumerate() {
                        if first_dup.is_none()
                            && let Some(prev) = seen.insert(item.key, pos)
                        {
                            first_dup = Some((item.key, prev, pos));
                        }
                    }

                    if let Some((key, a, b)) = first_dup {
                        let element_path: Option<String> = {
                            #[cfg(feature = "diagnostics")]
                            {
                                cx.window_state.debug_path_for_element(cx.root_id())
                            }
                            #[cfg(not(feature = "diagnostics"))]
                            {
                                None
                            }
                        };

                        tracing::warn!(
                            file = loc.file(),
                            line = loc.line(),
                            column = loc.column(),
                            key = format_args!("{key:#x}"),
                            first_visible_pos = a,
                            second_visible_pos = b,
                            element_path = element_path.as_deref().unwrap_or("<unknown>"),
                            "duplicate virtual_list item key; element identity may collide"
                        );
                    }
                }

                items
                    .iter()
                    .copied()
                    .map(|item| cx.keyed(item.key, |cx| row(cx, item.index)))
                    .collect::<Vec<_>>()
            },
        )
    }
}

#[cfg(test)]
mod tests {

    use super::ElementContext;
    use super::ElementRuntime;
    use super::GlobalElementId;
    use super::chain_timer_handlers;
    use crate::action::{FocusActionCx, OnTimer, TimerActionHooks};
    use fret_core::{AppWindowId, Point, Px, Rect, Size};
    use fret_runtime::census::CodeCarrierKind;
    use fret_runtime::{Application, Entity, RuntimeRestartReason, TimerToken};
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Provider(u32);

    struct PanickingProvider(Rc<Cell<u32>>);

    impl Drop for PanickingProvider {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional frame provider drop panic");
        }
    }

    struct PanickingReaperEntity(Rc<Cell<u32>>);

    impl Drop for PanickingReaperEntity {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional provider reaper panic");
        }
    }

    struct ReaperCascade {
        _child: Entity<PanickingReaperEntity>,
    }

    struct ReaperTrigger {
        _entity: Entity<ReaperCascade>,
    }

    fn invoke_timer_handler(
        handler: &OnTimer,
        app: &mut Application,
        window: AppWindowId,
        target: GlobalElementId,
        token: TimerToken,
    ) -> bool {
        let mut requested_focus = None;
        let mut cx = FocusActionCx::new(
            app,
            window,
            target,
            None,
            None,
            None,
            &mut requested_focus,
            None,
        );
        handler(&mut cx, token)
    }

    #[test]
    fn probe_render_restores_interaction_catalog_and_callsite_identity() {
        fn structural_child_id(cx: &mut ElementContext<'_>) -> GlobalElementId {
            cx.scope(|cx| cx.root_id())
        }

        let mut app = Application::new();
        let window = AppWindowId::default();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let root = GlobalElementId(0x3444_5011);
        let mut window_state = super::WindowElementState::default();
        let mut cx = ElementContext::new_for_window_publication(
            &mut app,
            window,
            bounds,
            root,
            "probe-interaction-root",
            &mut window_state,
        );
        let before = cx.interaction_targets.clone();

        let probed = cx.with_callsite_counters_snapshot(|cx| {
            cx.keyed("probe-only-hash-key", |_cx| {});
            structural_child_id(cx)
        });

        assert_eq!(cx.interaction_targets, before);
        let real = structural_child_id(&mut cx);
        assert_eq!(real, probed);
        assert_ne!(cx.interaction_targets, before);
    }

    #[test]
    fn providers_are_lexical_frame_carriers_not_retained_element_state() {
        let mut app = Application::new();
        let origin = app.origin();
        let window = AppWindowId::default();
        let root = GlobalElementId(1);
        let mut runtime = ElementRuntime::default();
        let mut cx = ElementContext::new(
            &mut app,
            &mut runtime,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(100.0), Px(100.0)),
            ),
            root,
        );

        cx.provide(Provider(1), |cx| {
            assert_eq!(cx.provided::<Provider>(), Some(&Provider(1)));
            assert_eq!(
                cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
                1
            );
            cx.scope(|cx| {
                assert_eq!(cx.provided::<Provider>(), Some(&Provider(1)));
                cx.provide(Provider(2), |cx| {
                    assert_eq!(cx.provided::<Provider>(), Some(&Provider(2)));
                    assert_eq!(
                        cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
                        2
                    );
                });
                assert_eq!(cx.provided::<Provider>(), Some(&Provider(1)));
            });
            cx.with_root_name("isolated-provider-root", |cx| {
                assert_eq!(cx.provided::<Provider>(), None);
            });
        });

        assert_eq!(cx.provided::<Provider>(), None);
        assert_eq!(
            cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
            0
        );
        drop(cx);
        assert_eq!(
            runtime
                .for_window(window)
                .expect("provider Window state")
                .legacy_element_state_entry_count_for_tests(),
            0
        );
    }

    #[test]
    fn provider_scope_is_restored_after_callback_panic() {
        let mut app = Application::new();
        let origin = app.origin();
        let window = AppWindowId::default();
        let mut runtime = ElementRuntime::default();
        let mut cx = ElementContext::new(
            &mut app,
            &mut runtime,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(100.0), Px(100.0)),
            ),
            GlobalElementId(2),
        );

        let result = catch_unwind(AssertUnwindSafe(|| {
            cx.provide(Provider(7), |cx| {
                assert_eq!(cx.provided::<Provider>(), Some(&Provider(7)));
                panic!("intentional provider callback panic");
            });
        }));

        let panic = result.expect_err("the provider callback must resume its original panic");
        assert_eq!(
            panic.downcast_ref::<&str>(),
            Some(&"intentional provider callback panic")
        );
        assert_eq!(cx.provided::<Provider>(), None);
        assert_eq!(
            cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
            0
        );
        assert_eq!(
            cx.app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        drop(cx);
        assert_eq!(
            runtime
                .for_window(window)
                .expect("provider Window state")
                .legacy_element_state_entry_count_for_tests(),
            0
        );
    }

    #[test]
    fn provider_destructor_panic_is_isolated_and_leaves_a_frame_census_blocker() {
        let mut app = Application::new();
        let origin = app.origin();
        let window = AppWindowId::default();
        let mut runtime = ElementRuntime::default();
        let mut cx = ElementContext::new(
            &mut app,
            &mut runtime,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(100.0), Px(100.0)),
            ),
            GlobalElementId(3),
        );
        let drops = Rc::new(Cell::new(0));

        let result = catch_unwind(AssertUnwindSafe(|| {
            cx.provide(PanickingProvider(Rc::clone(&drops)), |_| 41)
        }));

        assert_eq!(result.expect("provider drop panic must be isolated"), 41);
        assert_eq!(drops.get(), 1);
        assert_eq!(
            cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            cx.app.restart_reason(),
            Some(RuntimeRestartReason::UiFrameCarrierDropPanicked {
                owner: origin.owner(),
            })
        );
        drop(cx);
        assert_eq!(
            runtime
                .for_window(window)
                .expect("provider Window state")
                .legacy_element_state_entry_count_for_tests(),
            0
        );
    }

    #[test]
    fn provider_callback_panic_remains_primary_when_provider_drop_panics() {
        let mut app = Application::new();
        let origin = app.origin();
        let window = AppWindowId::default();
        let mut runtime = ElementRuntime::default();
        let mut cx = ElementContext::new(
            &mut app,
            &mut runtime,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(100.0), Px(100.0)),
            ),
            GlobalElementId(4),
        );
        let drops = Rc::new(Cell::new(0));

        let result = catch_unwind(AssertUnwindSafe(|| {
            cx.provide(PanickingProvider(Rc::clone(&drops)), |_| {
                panic!("intentional provider callback panic")
            });
        }));

        let panic = result.expect_err("the callback panic must remain primary");
        assert_eq!(
            panic.downcast_ref::<&str>(),
            Some(&"intentional provider callback panic")
        );
        assert_eq!(drops.get(), 1);
        assert_eq!(
            cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
            1
        );
        assert_eq!(
            cx.app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
    }

    #[test]
    fn provider_callback_panic_remains_primary_when_cleanup_reaps_an_entity_panic() {
        let mut app = Application::new();
        let origin = app.origin();
        let reaper_drops = Rc::new(Cell::new(0));
        let child = app
            .new_entity(PanickingReaperEntity(Rc::clone(&reaper_drops)))
            .expect("child Entity");
        let parent = app
            .new_entity(ReaperCascade { _child: child })
            .expect("parent Entity");
        let window = AppWindowId::default();
        let mut runtime = ElementRuntime::default();
        let mut cx = ElementContext::new(
            &mut app,
            &mut runtime,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(100.0), Px(100.0)),
            ),
            GlobalElementId(5),
        );

        let result = catch_unwind(AssertUnwindSafe(|| {
            cx.provide(ReaperTrigger { _entity: parent }, |_| {
                panic!("intentional provider callback panic")
            });
        }));

        let panic = result.expect_err("the callback panic must remain primary");
        assert_eq!(
            panic.downcast_ref::<&str>(),
            Some(&"intentional provider callback panic")
        );
        assert_eq!(reaper_drops.get(), 0);
        assert_eq!(
            cx.app.census().count(origin, CodeCarrierKind::FrameLocal),
            0,
            "the provider carrier must unregister without running the unrelated owner reaper",
        );
        assert_eq!(
            cx.app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        drop(cx);

        let reaper_panic = catch_unwind(AssertUnwindSafe(|| app.poll_async_work()))
            .expect_err("the deferred provider owner-reap panic must reach the safe boundary");
        assert_eq!(
            reaper_panic.downcast_ref::<&str>(),
            Some(&"intentional provider reaper panic")
        );
        assert_eq!(reaper_drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed),
            "the deferred owner-reap panic cannot replace the callback's primary reason"
        );
    }

    #[test]
    fn chained_timer_handlers_fall_through_until_one_handles() {
        let calls = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let calls_for_first = calls.clone();
        let calls_for_second = calls.clone();
        let handler = chain_timer_handlers(
            Some(Arc::new(move |_cx, _token| {
                calls_for_first
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("first");
                false
            })),
            Arc::new(move |_cx, _token| {
                calls_for_second
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("second");
                true
            }),
        )
        .expect("combined timer handler");

        let window = AppWindowId::default();
        let target = GlobalElementId(7);
        let token = TimerToken(9);
        let mut app = Application::new();

        assert!(invoke_timer_handler(
            &handler, &mut app, window, target, token
        ));
        assert_eq!(
            calls.lock().unwrap_or_else(|e| e.into_inner()).as_slice(),
            &["first", "second"]
        );
    }

    #[test]
    fn chained_timer_handlers_short_circuit_after_first_handled() {
        let calls = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let calls_for_first = calls.clone();
        let calls_for_second = calls.clone();
        let handler = chain_timer_handlers(
            Some(Arc::new(move |_cx, _token| {
                calls_for_first
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("first");
                true
            })),
            Arc::new(move |_cx, _token| {
                calls_for_second
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("second");
                true
            }),
        )
        .expect("combined timer handler");

        let window = AppWindowId::default();
        let target = GlobalElementId(8);
        let token = TimerToken(10);
        let mut app = Application::new();

        assert!(invoke_timer_handler(
            &handler, &mut app, window, target, token
        ));
        assert_eq!(
            calls.lock().unwrap_or_else(|e| e.into_inner()).as_slice(),
            &["first"]
        );
    }

    #[test]
    fn additive_timer_handlers_rebuild_across_frames() {
        fn render_timer_handler(
            app: &mut Application,
            runtime: &mut ElementRuntime,
            window: AppWindowId,
            element: GlobalElementId,
            label: &'static str,
            calls: Arc<Mutex<Vec<&'static str>>>,
        ) {
            let mut cx = ElementContext::new(
                app,
                runtime,
                window,
                Rect::new(
                    Point::new(Px(0.0), Px(0.0)),
                    Size::new(Px(100.0), Px(100.0)),
                ),
                element,
            );
            cx.timer_add_on_timer_for(
                element,
                Arc::new(move |_cx, _token| {
                    calls.lock().unwrap_or_else(|e| e.into_inner()).push(label);
                    true
                }),
            );
        }

        fn timer_handler(
            runtime: &ElementRuntime,
            window: AppWindowId,
            element: GlobalElementId,
            state_kind: fret_runtime::LegacyGlobalId,
        ) -> crate::action::OnTimer {
            runtime
                .for_window(window)
                .and_then(|state| state.state_any_ref(element, state_kind))
                .and_then(|state| state.downcast_ref::<TimerActionHooks>())
                .and_then(|hooks| hooks.on_timer.clone())
                .expect("timer handler")
        }

        let window = AppWindowId::default();
        let element = GlobalElementId(42);
        let token = TimerToken(7);
        let calls = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let mut app = Application::new();
        let mut runtime = ElementRuntime::default();

        render_timer_handler(
            &mut app,
            &mut runtime,
            window,
            element,
            "frame0",
            calls.clone(),
        );
        let timer_state_kind = app
            .legacy_element_state_kind_id_if_registered::<TimerActionHooks>()
            .expect("timer state kind");
        assert!(invoke_timer_handler(
            &timer_handler(&runtime, window, element, timer_state_kind),
            &mut app,
            window,
            element,
            token,
        ));
        assert_eq!(
            calls.lock().unwrap_or_else(|e| e.into_inner()).as_slice(),
            &["frame0"]
        );

        app.advance_frame();
        render_timer_handler(
            &mut app,
            &mut runtime,
            window,
            element,
            "frame1",
            calls.clone(),
        );
        assert!(invoke_timer_handler(
            &timer_handler(&runtime, window, element, timer_state_kind),
            &mut app,
            window,
            element,
            token,
        ));

        assert_eq!(
            calls.lock().unwrap_or_else(|e| e.into_inner()).as_slice(),
            &["frame0", "frame1"],
            "additive timer handlers must not keep wrapping the previous frame's chain"
        );
    }
}
