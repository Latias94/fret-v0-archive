use std::any::Any;
use std::collections::{HashMap, HashSet};
#[cfg(feature = "diagnostics")]
use std::sync::Mutex;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use fret_core::{
    AppWindowId, Color, ColorScheme, ContrastPreference, Edges, ForcedColorsMode, NodeId,
    PointerType, Rect,
};
use fret_runtime::{CommandId, FrameId, LegacyGlobalId, ModelId, TimerToken};
#[cfg(feature = "diagnostics")]
use slotmap::Key as _;
use smallvec::SmallVec;
#[cfg(feature = "diagnostics")]
use std::sync::Arc as StdArc;

use crate::element_key::CanonicalElementKeyIdentity;
#[cfg(feature = "diagnostics")]
use crate::overlay_placement::{AnchoredPanelLayoutTrace, Side};
use crate::widget::Invalidation;

use super::GlobalElementId;
use super::hash::stable_hash;

#[cfg(test)]
mod closed_catalog_tests;
mod kernel_state;

use self::kernel_state::{KernelStateMembership, TwoFrameKernelStateStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TimerTarget {
    Element(GlobalElementId),
    Node(NodeId),
}

impl TimerTarget {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Element(element) => {
                let _: &GlobalElementId = element;
                true
            }
            Self::Node(node) => {
                let _: &NodeId = node;
                true
            }
        }
    }
}

/// Selects traversal for one audit call; never stores retained-state validity.
#[derive(Clone, Copy)]
enum ElementStateCatalogAudit {
    Full,
    NormalPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum EnvironmentQueryKey {
    ViewportSize,
    ScaleFactor,
    ColorScheme,
    PrefersReducedMotion,
    TextScaleFactor,
    PrefersReducedTransparency,
    AccentColor,
    PrefersContrast,
    ForcedColorsMode,
    PrimaryPointerType,
    SafeAreaInsets,
    OcclusionInsets,
}

impl EnvironmentQueryKey {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::ViewportSize
            | Self::ScaleFactor
            | Self::ColorScheme
            | Self::PrefersReducedMotion
            | Self::TextScaleFactor
            | Self::PrefersReducedTransparency
            | Self::AccentColor
            | Self::PrefersContrast
            | Self::ForcedColorsMode
            | Self::PrimaryPointerType
            | Self::SafeAreaInsets
            | Self::OcclusionInsets => true,
        }
    }
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct WindowElementDiagnosticsSnapshot {
    pub focused_element: Option<GlobalElementId>,
    pub focused_element_node: Option<NodeId>,
    pub focused_element_bounds: Option<Rect>,
    pub focused_element_visual_bounds: Option<Rect>,
    pub active_text_selection: Option<(GlobalElementId, GlobalElementId)>,
    pub hovered_pressable: Option<GlobalElementId>,
    pub hovered_pressable_node: Option<NodeId>,
    pub hovered_pressable_bounds: Option<Rect>,
    pub hovered_pressable_visual_bounds: Option<Rect>,
    pub pressed_pressable: Option<GlobalElementId>,
    pub pressed_pressable_node: Option<NodeId>,
    pub pressed_pressable_bounds: Option<Rect>,
    pub pressed_pressable_visual_bounds: Option<Rect>,
    pub hovered_hover_region: Option<GlobalElementId>,
    pub wants_continuous_frames: bool,
    pub continuous_frame_leases: Vec<ContinuousFrameLeaseDiagnosticsSnapshot>,
    pub animation_frame_request_roots: Vec<AnimationFrameRequestRootDiagnosticsSnapshot>,
    pub observed_models: Vec<(GlobalElementId, Vec<(u64, Invalidation)>)>,
    pub observed_globals: Vec<(GlobalElementId, Vec<(String, Invalidation)>)>,
    pub observed_layout_queries: Vec<ElementObservedLayoutQueriesDiagnosticsSnapshot>,
    pub layout_query_regions: Vec<LayoutQueryRegionDiagnosticsSnapshot>,
    pub environment: EnvironmentQueryDiagnosticsSnapshot,
    pub observed_environment: Vec<ElementObservedEnvironmentDiagnosticsSnapshot>,
    pub view_cache_reuse_roots: Vec<GlobalElementId>,
    pub view_cache_reuse_root_element_counts: Vec<(GlobalElementId, u32)>,
    pub view_cache_reuse_root_element_samples: Vec<ViewCacheReuseRootElementsSample>,
    pub rendered_state_entries: u64,
    pub next_state_entries: u64,
    pub state_entries_total: u64,
    pub nodes_count: u64,
    pub bounds_entries_total: u64,
    pub timer_targets_count: u64,
    pub transient_events_count: u64,
    pub view_cache_state_key_roots_count: u64,
    pub view_cache_state_key_entries_total: u64,
    pub view_cache_element_roots_count: u64,
    pub view_cache_element_entries_total: u64,
    pub view_cache_key_mismatch_roots_count: u64,
    /// Detached-but-retained node roots kept alive by retained virtual surfaces (ADR 0177).
    ///
    /// This is part of the window's explicit liveness root set under view-cache reuse (ADR 0176).
    pub retained_keep_alive_roots_len: u32,
    pub retained_keep_alive_roots_head: Vec<NodeId>,
    pub retained_keep_alive_roots_tail: Vec<NodeId>,
    pub node_entry_root_overwrites: Vec<NodeEntryRootOverwrite>,
    pub identity_warnings: Vec<IdentityDiagnosticsRecord>,
    pub overlay_placement: Vec<OverlayPlacementDiagnosticsRecord>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct ContinuousFrameLeaseDiagnosticsSnapshot {
    pub element: GlobalElementId,
    pub count: u32,
    pub debug_path: Option<String>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct AnimationFrameRequestRootDiagnosticsSnapshot {
    pub element: GlobalElementId,
    pub debug_path: Option<String>,
}

#[cfg(feature = "diagnostics")]
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum OverlayPlacementDiagnosticsRecord {
    /// Anchored panel placement solved via `overlay_placement` (e.g. popper-like overlays).
    AnchoredPanel(OverlayAnchoredPanelPlacementDiagnosticsRecord),
    /// A higher-level overlay placed via an external policy (e.g. Radix Select item-aligned mode).
    PlacedRect(OverlayPlacedRectDiagnosticsRecord),
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct OverlayAnchoredPanelPlacementDiagnosticsRecord {
    pub frame_id: FrameId,
    pub overlay_root_name: Option<StdArc<str>>,
    pub anchor_element: Option<GlobalElementId>,
    pub content_element: Option<GlobalElementId>,
    pub trace: AnchoredPanelLayoutTrace,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct OverlayPlacedRectDiagnosticsRecord {
    pub frame_id: FrameId,
    pub overlay_root_name: Option<StdArc<str>>,
    pub anchor_element: Option<GlobalElementId>,
    pub content_element: Option<GlobalElementId>,
    pub outer: Rect,
    pub anchor: Rect,
    pub placed: Rect,
    pub side: Option<Side>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct LayoutQueryRegionDiagnosticsSnapshot {
    pub region: GlobalElementId,
    pub name: Option<StdArc<str>>,
    pub revision: u64,
    pub changed_this_frame: bool,
    /// Last committed bounds (i.e. what `layout_query_bounds` reads).
    pub committed_bounds: Option<Rect>,
    /// Best-effort current bounds observed during the current frame.
    pub current_bounds: Option<Rect>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct ElementObservedLayoutQueriesDiagnosticsSnapshot {
    pub element: GlobalElementId,
    pub deps_fingerprint: u64,
    pub regions: Vec<ObservedLayoutQueryRegionDiagnosticsSnapshot>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct ObservedLayoutQueryRegionDiagnosticsSnapshot {
    pub region: GlobalElementId,
    pub invalidation: Invalidation,
    pub region_revision: u64,
    pub region_changed_this_frame: bool,
    pub region_name: Option<StdArc<str>>,
    pub region_committed_bounds: Option<Rect>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct EnvironmentQueryDiagnosticsSnapshot {
    pub viewport_bounds: Rect,
    pub scale_factor: f32,
    pub color_scheme: Option<ColorScheme>,
    pub prefers_reduced_motion: Option<bool>,
    pub text_scale_factor: Option<f32>,
    pub prefers_reduced_transparency: Option<bool>,
    pub accent_color: Option<Color>,
    pub contrast_preference: Option<ContrastPreference>,
    pub forced_colors_mode: Option<ForcedColorsMode>,
    pub primary_pointer_type: PointerType,
    pub safe_area_insets: Option<Edges>,
    pub occlusion_insets: Option<Edges>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct ElementObservedEnvironmentDiagnosticsSnapshot {
    pub element: GlobalElementId,
    pub deps_fingerprint: u64,
    pub keys: Vec<ObservedEnvironmentKeyDiagnosticsSnapshot>,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct ObservedEnvironmentKeyDiagnosticsSnapshot {
    pub key: StdArc<str>,
    pub invalidation: Invalidation,
    pub key_revision: u64,
    pub key_changed_this_frame: bool,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct ViewCacheReuseRootElementsSample {
    pub root: GlobalElementId,
    pub node: Option<NodeId>,
    pub elements_len: u32,
    pub elements_head: Vec<GlobalElementId>,
    pub elements_tail: Vec<GlobalElementId>,
}

/// Build-time view-cache boundary state keyed by declarative `GlobalElementId`.
///
/// This intentionally remains in `WindowElementState` instead of `ViewBoundaryState`: it owns the
/// rendered/next build identity records that are available before retained-node runtime boundary
/// state is refreshed. `ViewBoundaryState` is keyed by `NodeId`, while cache-hit subtree liveness is
/// revalidated during mount and can rebind recorded global element membership to the current live
/// retained nodes.
#[derive(Default)]
struct ViewCacheBuildBoundaryStore {
    rendered: HashMap<GlobalElementId, ViewCacheBuildBoundaryFrame>,
    next: HashMap<GlobalElementId, ViewCacheBuildBoundaryFrame>,
    rendered_element_roots: HashMap<GlobalElementId, SmallVec<[GlobalElementId; 2]>>,
    next_element_roots: HashMap<GlobalElementId, SmallVec<[GlobalElementId; 2]>>,
    // Prebuilt declarative children can install state before their eventual cache scope begins.
    // This index binds those exact code-free accesses to the cache boundary once its concrete
    // `AnyElement` membership is known; it is cleared at every frame boundary.
    current_frame_state_accesses: HashMap<GlobalElementId, SmallVec<[ElementStateAccess; 2]>>,
    resolved_roots: HashSet<GlobalElementId>,
    key_mismatch_roots: HashSet<GlobalElementId>,
    reuse_roots: HashSet<GlobalElementId>,
    // Explicit keep-alive remains a migration-only pruning path. Ordinary key-matched reuse must
    // validate the complete recorded membership before replaying any retained product.
    prunable_reuse_roots: HashSet<GlobalElementId>,
    stack: Vec<GlobalElementId>,
}

#[derive(Default)]
struct ViewCacheBuildBoundaryFrame {
    cache_key: Option<u64>,
    state_accesses: Option<Vec<ElementStateAccess>>,
    kernel_state_memberships: Option<HashSet<KernelStateMembership>>,
    layout_query_regions: Option<Vec<LayoutQueryRegionId>>,
    authoring_identities: Option<Vec<GlobalElementId>>,
    identity_edges: Option<Vec<AuthoringIdentityEdge>>,
    elements: Option<Vec<GlobalElementId>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ElementStateKey {
    element: GlobalElementId,
    kind: LegacyGlobalId,
}

impl ElementStateKey {
    const fn new(element: GlobalElementId, kind: LegacyGlobalId) -> Self {
        Self { element, kind }
    }

    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            element: _,
            kind: _,
        } = self;
        true
    }
}

#[derive(Clone, Copy)]
struct ElementStateAccess {
    key: ElementStateKey,
    owner: GlobalElementId,
    kind: ElementStateAccessKind,
}

#[derive(Clone, Copy)]
enum ElementStateAccessKind {
    ElementIdentity,
    OwnerScopedSlot,
}

impl ElementStateAccessKind {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::ElementIdentity | Self::OwnerScopedSlot => true,
        }
    }
}

impl ElementStateAccess {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            key,
            owner: _,
            kind,
        } = self;
        key.retained_product_is_code_free() && kind.retained_product_is_code_free()
    }
}

impl ViewCacheBuildBoundaryFrame {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            cache_key: _,
            state_accesses,
            kernel_state_memberships,
            layout_query_regions: _,
            authoring_identities: _,
            identity_edges,
            elements: _,
        } = self;
        state_accesses.as_ref().is_none_or(|accesses| {
            accesses
                .iter()
                .all(ElementStateAccess::retained_product_is_code_free)
        }) && kernel_state_memberships.as_ref().is_none_or(|memberships| {
            memberships
                .iter()
                .all(KernelStateMembership::retained_product_is_code_free)
        }) && identity_edges.as_ref().is_none_or(|edges| {
            edges
                .iter()
                .all(AuthoringIdentityEdge::retained_product_is_code_free)
        })
    }

    fn is_empty(&self) -> bool {
        self.cache_key.is_none()
            && self.state_accesses.is_none()
            && self.kernel_state_memberships.is_none()
            && self.layout_query_regions.is_none()
            && self.authoring_identities.is_none()
            && self.identity_edges.is_none()
            && self.elements.is_none()
    }
}

/// Code-free per-frame membership for explicit command-availability fallback roots.
///
/// A fallback root may be any accepted element, so its lifetime is independent from cache-boundary
/// metadata. Cache reuse touches mounted descendants through this store without retaining hooks.
#[derive(Default)]
struct ActionRouteFallbackRootStore {
    declared: HashSet<ActionRouteFallbackRootId>,
    rendered: HashSet<ActionRouteFallbackRootId>,
    next: HashSet<ActionRouteFallbackRootId>,
}

#[derive(Default)]
struct RetainedSubtreeProductFrame {
    state_accesses: Vec<ElementStateAccess>,
    kernel_state_memberships: HashSet<KernelStateMembership>,
    layout_query_regions: Vec<LayoutQueryRegionId>,
    identity_edges: Vec<AuthoringIdentityEdge>,
    elements: Vec<GlobalElementId>,
}

#[derive(Clone, Copy)]
struct AuthoringIdentityEdge {
    identity: GlobalElementId,
    parent: GlobalElementId,
}

impl AuthoringIdentityEdge {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            identity: _,
            parent: _,
        } = self;
        true
    }
}

fn close_accepted_authoring_identities(
    mut accepted: HashSet<GlobalElementId>,
    identity_edges: &[AuthoringIdentityEdge],
) -> HashSet<GlobalElementId> {
    let mut parents = HashMap::with_capacity(identity_edges.len());
    for edge in identity_edges.iter().copied() {
        if let Some(previous) = parents.insert(edge.identity, edge.parent) {
            debug_assert_eq!(
                previous, edge.parent,
                "one authoring identity must not have multiple parents"
            );
        }
    }

    let mut pending = accepted.iter().copied().collect::<Vec<_>>();
    while let Some(identity) = pending.pop() {
        if let Some(&parent) = parents.get(&identity)
            && accepted.insert(parent)
        {
            pending.push(parent);
        }
    }
    accepted
}

impl RetainedSubtreeProductFrame {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            state_accesses,
            kernel_state_memberships,
            layout_query_regions: _,
            identity_edges,
            elements: _,
        } = self;
        state_accesses
            .iter()
            .all(ElementStateAccess::retained_product_is_code_free)
            && kernel_state_memberships
                .iter()
                .all(KernelStateMembership::retained_product_is_code_free)
            && identity_edges
                .iter()
                .all(AuthoringIdentityEdge::retained_product_is_code_free)
    }

    fn retain_products_for_elements(
        &mut self,
        boundary: GlobalElementId,
        accepted_elements: &HashSet<GlobalElementId>,
    ) {
        let mut accepted_identities = HashSet::with_capacity(
            self.identity_edges
                .len()
                .saturating_add(accepted_elements.len())
                .saturating_add(1),
        );
        if !accepted_elements.is_empty() {
            accepted_identities.insert(boundary);
            accepted_identities.extend(accepted_elements.iter().copied());
        }
        let accepted_identities =
            close_accepted_authoring_identities(accepted_identities, &self.identity_edges);

        self.identity_edges
            .retain(|edge| accepted_identities.contains(&edge.identity));
        self.state_accesses.retain(|access| match access.kind {
            ElementStateAccessKind::ElementIdentity => {
                accepted_identities.contains(&access.key.element)
            }
            ElementStateAccessKind::OwnerScopedSlot => accepted_identities.contains(&access.owner),
        });
        self.kernel_state_memberships
            .retain(|membership| accepted_identities.contains(&membership.element()));
    }
}

/// Accepted mounted element to retained-row product membership.
///
/// Retained rows record state and sealed membership in a dedicated scope stack. The stack must
/// remain independent from `ViewCacheBuildBoundaryStore::stack`: only a real `ViewCache` may become
/// an observation/invalidation owner through `current_view_cache_root`.
#[derive(Default)]
struct RetainedSubtreeBoundaryStore {
    declared: HashMap<GlobalElementId, GlobalElementId>,
    rendered_bindings: HashMap<GlobalElementId, GlobalElementId>,
    next_bindings: HashMap<GlobalElementId, GlobalElementId>,
    rendered_products: HashMap<GlobalElementId, RetainedSubtreeProductFrame>,
    next_products: HashMap<GlobalElementId, RetainedSubtreeProductFrame>,
    stack: Vec<GlobalElementId>,
}

impl RetainedSubtreeBoundaryStore {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            declared: _,
            rendered_bindings: _,
            next_bindings: _,
            rendered_products,
            next_products,
            stack: _,
        } = self;
        rendered_products
            .values()
            .chain(next_products.values())
            .all(RetainedSubtreeProductFrame::retained_product_is_code_free)
    }

    fn prepare_for_frame(&mut self) {
        for boundary in self.declared.values() {
            self.next_products.remove(boundary);
        }
        self.declared.clear();
        std::mem::swap(&mut self.rendered_bindings, &mut self.next_bindings);
        self.next_bindings.clear();
        std::mem::swap(&mut self.rendered_products, &mut self.next_products);
        self.next_products.clear();
        self.stack.clear();
    }

    fn begin_scope(&mut self, boundary: GlobalElementId) {
        self.stack.push(boundary);
        self.next_products.insert(
            boundary,
            RetainedSubtreeProductFrame {
                identity_edges: vec![AuthoringIdentityEdge {
                    identity: boundary,
                    parent: boundary,
                }],
                ..Default::default()
            },
        );
    }

    fn end_scope(&mut self, boundary: GlobalElementId) {
        let popped = self.stack.pop();
        debug_assert_eq!(popped, Some(boundary));

        let Some(frame) = self.next_products.get_mut(&boundary) else {
            return;
        };
        let mut seen_state = HashSet::with_capacity(frame.state_accesses.len());
        frame
            .state_accesses
            .retain(|access| seen_state.insert(access.key));
        let mut seen_regions = HashSet::with_capacity(frame.layout_query_regions.len());
        frame
            .layout_query_regions
            .retain(|&region| seen_regions.insert(region));
        let mut identity_parents = HashMap::with_capacity(frame.identity_edges.len());
        frame.identity_edges.retain(|edge| {
            let Some(previous) = identity_parents.insert(edge.identity, edge.parent) else {
                return true;
            };
            debug_assert_eq!(
                previous, edge.parent,
                "one retained authoring identity must not have multiple parents"
            );
            false
        });
        let mut seen_elements = HashSet::with_capacity(frame.elements.len());
        frame
            .elements
            .retain(|&element| seen_elements.insert(element));
    }

    fn record_state_key_access(&mut self, access: ElementStateAccess) {
        for boundary in self.stack.iter().copied() {
            self.next_products
                .entry(boundary)
                .or_default()
                .state_accesses
                .push(access);
        }
    }

    fn record_kernel_state_membership(&mut self, membership: KernelStateMembership) {
        for index in 0..self.stack.len() {
            let boundary = self.stack[index];
            self.record_kernel_state_membership_for_boundary(boundary, membership);
        }
        if let Some(boundary) = self.next_bindings.get(&membership.element()).copied() {
            self.record_kernel_state_membership_for_boundary(boundary, membership);
        }
    }

    fn record_kernel_state_membership_for_boundary(
        &mut self,
        boundary: GlobalElementId,
        membership: KernelStateMembership,
    ) {
        let Some(frame) = self.next_products.get_mut(&boundary) else {
            return;
        };
        frame.kernel_state_memberships.insert(membership);
    }

    fn record_authoring_identity(&mut self, identity: GlobalElementId, parent: GlobalElementId) {
        for boundary in self.stack.iter().copied() {
            self.next_products
                .entry(boundary)
                .or_default()
                .identity_edges
                .push(AuthoringIdentityEdge { identity, parent });
        }
    }

    fn record_exact_subtree_membership(
        &mut self,
        boundary: GlobalElementId,
        elements: Vec<GlobalElementId>,
        layout_query_regions: Vec<LayoutQueryRegionId>,
    ) {
        let mut accepted = HashSet::with_capacity(elements.len());
        let mut exact_elements = Vec::with_capacity(elements.len());
        for element in elements {
            if accepted.insert(element) {
                exact_elements.push(element);
            }
        }

        let frame = self.next_products.entry(boundary).or_default();
        frame.retain_products_for_elements(boundary, &accepted);
        let mut seen_regions = HashSet::with_capacity(layout_query_regions.len());
        frame.layout_query_regions = layout_query_regions
            .into_iter()
            .filter(|region| {
                accepted.contains(&GlobalElementId::from(*region)) && seen_regions.insert(*region)
            })
            .collect();
        frame.elements = exact_elements;
    }

    fn declare(&mut self, element: GlobalElementId, boundary: GlobalElementId) {
        self.declared.insert(element, boundary);
    }

    fn admit_if_declared(&mut self, element: GlobalElementId) {
        let Some(boundary) = self.declared.remove(&element) else {
            return;
        };
        self.rendered_bindings.remove(&element);
        self.next_bindings.insert(element, boundary);
    }

    fn touch(&mut self, element: GlobalElementId) -> Option<GlobalElementId> {
        if let Some(&boundary) = self.next_bindings.get(&element) {
            return Some(boundary);
        }
        let boundary = self.rendered_bindings.remove(&element)?;
        self.next_bindings.insert(element, boundary);
        Some(boundary)
    }

    fn take_rendered_product(
        &mut self,
        boundary: GlobalElementId,
    ) -> Option<RetainedSubtreeProductFrame> {
        if self.next_products.contains_key(&boundary) {
            return None;
        }
        self.rendered_products.remove(&boundary)
    }

    fn has_next_product(&self, boundary: GlobalElementId) -> bool {
        self.next_products.contains_key(&boundary)
    }

    fn set_next_product(
        &mut self,
        boundary: GlobalElementId,
        product: RetainedSubtreeProductFrame,
    ) {
        self.next_products.insert(boundary, product);
    }

    #[cfg(test)]
    fn elements_for_boundary(&self, boundary: GlobalElementId) -> Option<&[GlobalElementId]> {
        self.next_products
            .get(&boundary)
            .or_else(|| self.rendered_products.get(&boundary))
            .map(|frame| frame.elements.as_slice())
    }

    #[cfg(test)]
    fn contains_state_access(&self, boundary: GlobalElementId, key: ElementStateKey) -> bool {
        self.next_products
            .get(&boundary)
            .or_else(|| self.rendered_products.get(&boundary))
            .is_some_and(|frame| frame.state_accesses.iter().any(|access| access.key == key))
    }

    fn remove(&mut self, element: GlobalElementId) -> Option<GlobalElementId> {
        let declared = self.declared.remove(&element);
        let next = self.next_bindings.remove(&element);
        let rendered = self.rendered_bindings.remove(&element);
        let boundary = declared.or(next).or(rendered);
        debug_assert!(
            [declared, next, rendered]
                .into_iter()
                .flatten()
                .all(|candidate| Some(candidate) == boundary),
            "one retained element must not reference multiple product boundaries"
        );
        if let Some(boundary) = boundary {
            self.rendered_products.remove(&boundary);
            self.next_products.remove(&boundary);
            self.stack.retain(|candidate| *candidate != boundary);
        }
        boundary
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ActionRouteFallbackRootId(u64);

impl From<GlobalElementId> for ActionRouteFallbackRootId {
    fn from(root: GlobalElementId) -> Self {
        Self(root.0)
    }
}

impl From<ActionRouteFallbackRootId> for GlobalElementId {
    fn from(root: ActionRouteFallbackRootId) -> Self {
        Self(root.0)
    }
}

impl ActionRouteFallbackRootStore {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            declared: _,
            rendered: _,
            next: _,
        } = self;
        true
    }

    fn prepare_for_frame(&mut self) {
        std::mem::swap(&mut self.rendered, &mut self.next);
        self.next.clear();
        self.declared.clear();
    }

    fn declare(&mut self, root: GlobalElementId) {
        self.declared.insert(ActionRouteFallbackRootId::from(root));
    }

    fn admit_if_declared(&mut self, root: GlobalElementId) {
        let root = ActionRouteFallbackRootId::from(root);
        if self.declared.remove(&root) {
            self.rendered.remove(&root);
            self.next.insert(root);
        }
    }

    fn touch(&mut self, root: GlobalElementId) {
        let root = ActionRouteFallbackRootId::from(root);
        if self.next.contains(&root) {
            return;
        }
        if self.rendered.remove(&root) {
            self.next.insert(root);
        }
    }

    fn roots(&self) -> Vec<GlobalElementId> {
        debug_assert!(self.next.is_disjoint(&self.rendered));
        let mut roots: Vec<GlobalElementId> = self
            .next
            .iter()
            .chain(self.rendered.iter())
            .copied()
            .map(GlobalElementId::from)
            .collect();
        roots.sort_by_key(|root| root.0);
        roots
    }
}

impl ViewCacheBuildBoundaryStore {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            rendered,
            next,
            rendered_element_roots: _,
            next_element_roots: _,
            current_frame_state_accesses,
            resolved_roots: _,
            key_mismatch_roots: _,
            reuse_roots: _,
            prunable_reuse_roots: _,
            stack: _,
        } = self;
        rendered
            .values()
            .chain(next.values())
            .all(ViewCacheBuildBoundaryFrame::retained_product_is_code_free)
            && current_frame_state_accesses
                .values()
                .flatten()
                .all(ElementStateAccess::retained_product_is_code_free)
    }

    fn prepare_for_frame(&mut self) {
        self.key_mismatch_roots.clear();
        std::mem::swap(&mut self.rendered, &mut self.next);
        self.next.clear();
        std::mem::swap(
            &mut self.rendered_element_roots,
            &mut self.next_element_roots,
        );
        self.next_element_roots.clear();
        self.current_frame_state_accesses.clear();
        self.resolved_roots.clear();
        self.reuse_roots.clear();
        self.prunable_reuse_roots.clear();
        self.stack.clear();
    }

    fn record_authoring_identity(&mut self, element: GlobalElementId) {
        for idx in 0..self.stack.len() {
            let root = self.stack[idx];
            self.next
                .entry(root)
                .or_default()
                .authoring_identities
                .get_or_insert_with(Vec::new)
                .push(element);
        }
    }

    fn record_authoring_identity_edge(
        &mut self,
        identity: GlobalElementId,
        parent: GlobalElementId,
    ) {
        for &root in &self.stack {
            self.next
                .entry(root)
                .or_default()
                .identity_edges
                .get_or_insert_with(Vec::new)
                .push(AuthoringIdentityEdge { identity, parent });
        }
    }

    fn record_element_membership(&mut self, element: GlobalElementId) {
        for idx in 0..self.stack.len() {
            let root = self.stack[idx];
            self.next
                .entry(root)
                .or_default()
                .elements
                .get_or_insert_with(Vec::new)
                .push(element);
        }
    }

    fn record_state_access(&mut self, access: ElementStateAccess) {
        let identity = match access.kind {
            ElementStateAccessKind::ElementIdentity => access.key.element,
            ElementStateAccessKind::OwnerScopedSlot => access.owner,
        };
        self.current_frame_state_accesses
            .entry(identity)
            .or_default()
            .push(access);

        for idx in 0..self.stack.len() {
            let root = self.stack[idx];
            self.next
                .entry(root)
                .or_default()
                .state_accesses
                .get_or_insert_with(Vec::new)
                .push(access);
        }
    }

    fn record_kernel_state_membership(&mut self, membership: KernelStateMembership) {
        let element = membership.element();
        let mut has_current_owner = !self.stack.is_empty();
        for index in 0..self.stack.len() {
            let root = self.stack[index];
            Self::record_kernel_state_membership_for_root(&mut self.next, root, membership);
        }
        if let Some(roots) = self.next_element_roots.get(&element) {
            has_current_owner |= !roots.is_empty();
            for root in roots.iter().copied() {
                Self::record_kernel_state_membership_for_root(&mut self.next, root, membership);
            }
        }
        if has_current_owner {
            return;
        }
        if let Some(roots) = self.rendered_element_roots.get(&element) {
            for root in roots
                .iter()
                .copied()
                .filter(|root| !self.resolved_roots.contains(root))
            {
                Self::record_kernel_state_membership_for_root(&mut self.next, root, membership);
            }
        }
    }

    fn record_kernel_state_membership_for_root(
        frames: &mut HashMap<GlobalElementId, ViewCacheBuildBoundaryFrame>,
        root: GlobalElementId,
        membership: KernelStateMembership,
    ) {
        frames
            .entry(root)
            .or_default()
            .kernel_state_memberships
            .get_or_insert_with(HashSet::new)
            .insert(membership);
    }

    fn begin_scope(&mut self, root: GlobalElementId) {
        if let Some(elements) = self
            .next
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
            .cloned()
        {
            Self::remove_root_from_element_index(&mut self.next_element_roots, root, &elements);
        }
        self.resolved_roots.remove(&root);
        self.stack.push(root);
        let frame = self.next.entry(root).or_default();
        frame.state_accesses = None;
        frame.kernel_state_memberships = None;
        frame.layout_query_regions = None;
        frame.authoring_identities = None;
        frame.identity_edges = Some(vec![AuthoringIdentityEdge {
            identity: root,
            parent: root,
        }]);
        frame.elements = Some(vec![root]);
        self.remove_empty_next(root);
    }

    fn end_scope(&mut self, root: GlobalElementId) {
        let popped = self.stack.pop();
        debug_assert_eq!(popped, Some(root));

        let Some(frame) = self.next.get_mut(&root) else {
            return;
        };
        if let Some(accesses) = frame.state_accesses.as_mut() {
            let mut seen: HashSet<ElementStateKey> = HashSet::with_capacity(accesses.len());
            accesses.retain(|access| seen.insert(access.key));
        }
        if let Some(regions) = frame.layout_query_regions.as_mut() {
            let mut seen: HashSet<LayoutQueryRegionId> = HashSet::with_capacity(regions.len());
            regions.retain(|&region| seen.insert(region));
        }
        if let Some(identities) = frame.authoring_identities.as_mut() {
            let mut seen: HashSet<GlobalElementId> = HashSet::with_capacity(identities.len());
            identities.retain(|&id| seen.insert(id));
        }
        if let Some(edges) = frame.identity_edges.as_mut() {
            let mut identity_parents = HashMap::with_capacity(edges.len());
            edges.retain(|edge| {
                let Some(previous) = identity_parents.insert(edge.identity, edge.parent) else {
                    return true;
                };
                debug_assert_eq!(
                    previous, edge.parent,
                    "one authoring identity must not have multiple parents"
                );
                false
            });
        }
        if let Some(elements) = frame.elements.as_mut() {
            let mut seen: HashSet<GlobalElementId> = HashSet::with_capacity(elements.len());
            elements.retain(|&id| seen.insert(id));
        }
        self.remove_empty_next(root);
    }

    fn mark_reuse_root(&mut self, root: GlobalElementId) {
        self.reuse_roots.insert(root);
    }

    fn mark_prunable_reuse_root(&mut self, root: GlobalElementId) {
        self.reuse_roots.insert(root);
        self.prunable_reuse_roots.insert(root);
    }

    fn reuse_root_allows_membership_pruning(&self, root: GlobalElementId) -> bool {
        self.prunable_reuse_roots.contains(&root)
    }

    fn should_reuse_root(&self, root: GlobalElementId) -> bool {
        self.reuse_roots.contains(&root)
    }

    fn reuse_roots(&self) -> impl Iterator<Item = GlobalElementId> + '_ {
        self.reuse_roots.iter().copied()
    }

    fn current_root(&self) -> Option<GlobalElementId> {
        self.stack.last().copied()
    }

    fn key_matches_and_touch(&mut self, root: GlobalElementId, key: u64) -> bool {
        if let Some(next_key) = self.next.get(&root).and_then(|frame| frame.cache_key) {
            return next_key == key;
        }
        let Some(prev) = self.rendered.get(&root).and_then(|frame| frame.cache_key) else {
            return false;
        };
        if prev != key {
            return false;
        }
        self.set_key(root, key);
        true
    }

    fn set_key(&mut self, root: GlobalElementId, key: u64) {
        self.next.entry(root).or_default().cache_key = Some(key);
    }

    fn touch_cache_key(&mut self, root: GlobalElementId) {
        let Some(cache_key) = self.rendered.get(&root).and_then(|frame| frame.cache_key) else {
            return;
        };
        let next = self.next.entry(root).or_default();
        if next.cache_key.is_none() {
            next.cache_key = Some(cache_key);
        }
        self.remove_empty_next(root);
    }

    fn record_key_mismatch(&mut self, root: GlobalElementId) {
        self.key_mismatch_roots.insert(root);
    }

    fn key_mismatch(&self, root: GlobalElementId) -> bool {
        self.key_mismatch_roots.contains(&root)
    }

    fn rendered_state_accesses(&self, root: GlobalElementId) -> Option<&Vec<ElementStateAccess>> {
        self.rendered
            .get(&root)
            .and_then(|frame| frame.state_accesses.as_ref())
    }

    fn set_next_state_accesses(
        &mut self,
        root: GlobalElementId,
        accesses: Vec<ElementStateAccess>,
    ) {
        self.next.entry(root).or_default().state_accesses = Some(accesses);
    }

    fn rendered_kernel_state_memberships(
        &self,
        root: GlobalElementId,
    ) -> Option<&HashSet<KernelStateMembership>> {
        self.rendered
            .get(&root)
            .and_then(|frame| frame.kernel_state_memberships.as_ref())
    }

    fn next_kernel_state_memberships(
        &self,
        root: GlobalElementId,
    ) -> Option<&HashSet<KernelStateMembership>> {
        self.next
            .get(&root)
            .and_then(|frame| frame.kernel_state_memberships.as_ref())
    }

    fn inherit_rendered_kernel_state_memberships(
        &mut self,
        root: GlobalElementId,
    ) -> Option<HashSet<KernelStateMembership>> {
        let memberships = self.rendered_kernel_state_memberships(root)?.clone();
        for membership in memberships.iter().copied() {
            Self::record_kernel_state_membership_for_root(&mut self.next, root, membership);
            self.record_kernel_state_membership(membership);
        }
        Some(memberships)
    }

    fn set_next_kernel_state_memberships(
        &mut self,
        root: GlobalElementId,
        memberships: HashSet<KernelStateMembership>,
    ) {
        self.next.entry(root).or_default().kernel_state_memberships =
            (!memberships.is_empty()).then_some(memberships);
        self.remove_empty_next(root);
    }

    fn take_rendered_layout_query_regions(
        &mut self,
        root: GlobalElementId,
    ) -> Option<Vec<LayoutQueryRegionId>> {
        self.rendered
            .get_mut(&root)
            .and_then(|frame| frame.layout_query_regions.take())
    }

    fn set_next_layout_query_regions(
        &mut self,
        root: GlobalElementId,
        regions: Vec<LayoutQueryRegionId>,
    ) {
        self.next.entry(root).or_default().layout_query_regions =
            (!regions.is_empty()).then_some(regions);
        self.remove_empty_next(root);
    }

    fn layout_query_regions_for_root(
        &self,
        root: GlobalElementId,
    ) -> Option<&[LayoutQueryRegionId]> {
        if let Some(frame) = self.next.get(&root) {
            return Some(frame.layout_query_regions.as_deref().unwrap_or(&[]));
        }
        self.rendered
            .get(&root)
            .and_then(|frame| frame.layout_query_regions.as_deref())
    }

    fn rendered_authoring_identities(
        &self,
        root: GlobalElementId,
    ) -> Option<&Vec<GlobalElementId>> {
        self.rendered
            .get(&root)
            .and_then(|frame| frame.authoring_identities.as_ref())
    }

    fn set_next_authoring_identities(
        &mut self,
        root: GlobalElementId,
        identities: Vec<GlobalElementId>,
    ) {
        self.next.entry(root).or_default().authoring_identities = Some(identities);
    }

    fn record_subtree_elements(&mut self, root: GlobalElementId, elements: Vec<GlobalElementId>) {
        self.replace_subtree_elements(root, elements);
    }

    fn replace_subtree_elements(&mut self, root: GlobalElementId, elements: Vec<GlobalElementId>) {
        let accepted = elements.iter().copied().collect();
        self.replace_subtree_elements_with_accepted(root, elements, &accepted);
    }

    fn replace_subtree_elements_with_accepted(
        &mut self,
        root: GlobalElementId,
        elements: Vec<GlobalElementId>,
        accepted: &HashSet<GlobalElementId>,
    ) {
        if let Some(memberships) = self
            .next
            .get_mut(&root)
            .and_then(|frame| frame.kernel_state_memberships.as_mut())
        {
            memberships.retain(|membership| accepted.contains(&membership.element()));
        }
        if let Some(previous) = self
            .next
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
        {
            Self::remove_root_from_element_index(&mut self.next_element_roots, root, previous);
        }

        for element in &elements {
            let roots = self.next_element_roots.entry(*element).or_default();
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        self.next.entry(root).or_default().elements = Some(elements);
        self.resolved_roots.insert(root);
    }

    fn record_exact_subtree_membership(
        &mut self,
        root: GlobalElementId,
        elements: Vec<GlobalElementId>,
        layout_query_regions: Vec<LayoutQueryRegionId>,
    ) {
        let mut accepted = HashSet::with_capacity(elements.len().saturating_add(1));
        accepted.insert(root);
        let mut exact_elements = Vec::with_capacity(elements.len().saturating_add(1));
        exact_elements.push(root);
        for element in elements {
            if accepted.insert(element) {
                exact_elements.push(element);
            }
        }

        let mut indexed_accesses = Vec::new();
        for element in &exact_elements {
            if let Some(accesses) = self.current_frame_state_accesses.get(element) {
                indexed_accesses.extend(accesses.iter().copied());
            }
        }

        let frame = self.next.entry(root).or_default();
        if !indexed_accesses.is_empty() {
            frame
                .state_accesses
                .get_or_insert_with(Vec::new)
                .extend(indexed_accesses);
        }
        let accepted_identities = close_accepted_authoring_identities(
            accepted.clone(),
            frame.identity_edges.as_deref().unwrap_or(&[]),
        );
        if let Some(accesses) = frame.state_accesses.as_mut() {
            accesses.retain(|access| match access.kind {
                ElementStateAccessKind::ElementIdentity => {
                    accepted_identities.contains(&access.key.element)
                }
                ElementStateAccessKind::OwnerScopedSlot => {
                    accepted_identities.contains(&access.owner)
                }
            });
        }
        if let Some(memberships) = frame.kernel_state_memberships.as_mut() {
            memberships.retain(|membership| accepted_identities.contains(&membership.element()));
        }
        if let Some(identities) = frame.authoring_identities.as_mut() {
            identities.retain(|identity| accepted_identities.contains(identity));
        }
        if let Some(edges) = frame.identity_edges.as_mut() {
            edges.retain(|edge| accepted_identities.contains(&edge.identity));
        }
        let mut seen_regions = HashSet::with_capacity(layout_query_regions.len());
        frame.layout_query_regions = Some(
            layout_query_regions
                .into_iter()
                .filter(|region| {
                    accepted.contains(&GlobalElementId::from(*region))
                        && seen_regions.insert(*region)
                })
                .collect(),
        );
        self.replace_subtree_elements_with_accepted(root, exact_elements, &accepted);
    }

    fn forget_subtree_elements(&mut self, root: GlobalElementId) {
        if let Some(elements) = self
            .rendered
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
            .cloned()
        {
            Self::remove_root_from_element_index(&mut self.rendered_element_roots, root, &elements);
        }
        if let Some(elements) = self
            .next
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
            .cloned()
        {
            Self::remove_root_from_element_index(&mut self.next_element_roots, root, &elements);
        }
        Self::forget_subtree_elements_in(&mut self.rendered, root);
        Self::forget_subtree_elements_in(&mut self.next, root);
        self.resolved_roots.insert(root);
    }

    fn remove_root_from_element_index(
        index: &mut HashMap<GlobalElementId, SmallVec<[GlobalElementId; 2]>>,
        root: GlobalElementId,
        elements: &[GlobalElementId],
    ) {
        for element in elements {
            let mut remove_entry = false;
            if let Some(roots) = index.get_mut(element) {
                roots.retain(|candidate| *candidate != root);
                remove_entry = roots.is_empty();
            }
            if remove_entry {
                index.remove(element);
            }
        }
    }

    fn forget_subtree_elements_in(
        frames: &mut HashMap<GlobalElementId, ViewCacheBuildBoundaryFrame>,
        root: GlobalElementId,
    ) {
        let Some(frame) = frames.get_mut(&root) else {
            return;
        };
        frame.kernel_state_memberships = None;
        frame.layout_query_regions = None;
        frame.authoring_identities = None;
        frame.identity_edges = None;
        frame.elements = None;
        if frame.is_empty() {
            frames.remove(&root);
        }
    }

    fn elements_for_root(&self, root: GlobalElementId) -> Option<&[GlobalElementId]> {
        if let Some(elements) = self
            .next
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
        {
            return Some(elements.as_slice());
        }
        self.rendered
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
            .map(|elements| elements.as_slice())
    }

    fn has_recorded_subtree_membership(&self, root: GlobalElementId) -> bool {
        self.elements_for_root(root).is_some()
    }

    #[cfg(feature = "diagnostics")]
    fn rendered_elements_len(&self, root: GlobalElementId) -> usize {
        self.rendered
            .get(&root)
            .and_then(|frame| frame.elements.as_ref())
            .map(Vec::len)
            .unwrap_or(0)
    }

    #[cfg(feature = "diagnostics")]
    fn state_key_roots_count(&self) -> u64 {
        self.rendered
            .values()
            .filter(|frame| frame.state_accesses.is_some())
            .count()
            .saturating_add(
                self.next
                    .values()
                    .filter(|frame| frame.state_accesses.is_some())
                    .count(),
            ) as u64
    }

    #[cfg(feature = "diagnostics")]
    fn state_key_entries_total(&self) -> u64 {
        Self::count_entries(&self.rendered, |frame| frame.state_accesses.as_ref()).saturating_add(
            Self::count_entries(&self.next, |frame| frame.state_accesses.as_ref()),
        )
    }

    #[cfg(feature = "diagnostics")]
    fn element_roots_count(&self) -> u64 {
        self.rendered
            .values()
            .filter(|frame| frame.elements.is_some())
            .count()
            .saturating_add(
                self.next
                    .values()
                    .filter(|frame| frame.elements.is_some())
                    .count(),
            ) as u64
    }

    #[cfg(feature = "diagnostics")]
    fn element_entries_total(&self) -> u64 {
        Self::count_entries(&self.rendered, |frame| frame.elements.as_ref()).saturating_add(
            Self::count_entries(&self.next, |frame| frame.elements.as_ref()),
        )
    }

    #[cfg(feature = "diagnostics")]
    fn key_mismatch_roots_count(&self) -> u64 {
        self.key_mismatch_roots.len() as u64
    }

    #[cfg(feature = "diagnostics")]
    fn count_entries<T>(
        frames: &HashMap<GlobalElementId, ViewCacheBuildBoundaryFrame>,
        field: impl Fn(&ViewCacheBuildBoundaryFrame) -> Option<&Vec<T>>,
    ) -> u64 {
        frames.values().fold(0u64, |acc, frame| {
            acc.saturating_add(
                field(frame)
                    .map(|entries| entries.len() as u64)
                    .unwrap_or(0),
            )
        })
    }

    fn remove_empty_next(&mut self, root: GlobalElementId) {
        if self
            .next
            .get(&root)
            .is_some_and(ViewCacheBuildBoundaryFrame::is_empty)
        {
            self.next.remove(&root);
        }
    }
}

pub struct ElementRuntime {
    windows: HashMap<AppWindowId, WindowElementState>,
    node_gc_lag_frames: u64,
}

impl Default for ElementRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ElementRuntime {
    pub fn new() -> Self {
        Self {
            windows: HashMap::new(),
            node_gc_lag_frames: 2,
        }
    }

    /// Returns the grace period used to prune node and debug-identity bookkeeping.
    ///
    /// This setting does not extend the lifetime of element state.
    pub fn node_gc_lag_frames(&self) -> u64 {
        self.node_gc_lag_frames
    }

    /// Sets the grace period used to prune node and debug-identity bookkeeping.
    ///
    /// This setting does not extend the lifetime of element state.
    pub fn set_node_gc_lag_frames(&mut self, frames: u64) {
        self.node_gc_lag_frames = frames;
    }

    pub fn set_window_prefers_reduced_motion(
        &mut self,
        window: AppWindowId,
        prefers_reduced_motion: Option<bool>,
    ) {
        self.for_window_mut(window)
            .set_committed_prefers_reduced_motion(prefers_reduced_motion);
    }

    pub fn set_window_color_scheme(&mut self, window: AppWindowId, scheme: Option<ColorScheme>) {
        self.for_window_mut(window)
            .set_committed_color_scheme(scheme);
    }

    pub fn set_window_contrast_preference(
        &mut self,
        window: AppWindowId,
        value: Option<ContrastPreference>,
    ) {
        self.for_window_mut(window)
            .set_committed_contrast_preference(value);
    }

    pub fn set_window_forced_colors_mode(
        &mut self,
        window: AppWindowId,
        value: Option<ForcedColorsMode>,
    ) {
        self.for_window_mut(window)
            .set_committed_forced_colors_mode(value);
    }

    pub fn set_window_primary_pointer_type(
        &mut self,
        window: AppWindowId,
        pointer_type: PointerType,
    ) {
        self.for_window_mut(window)
            .record_committed_primary_pointer_type(pointer_type);
    }

    pub fn set_window_safe_area_insets(&mut self, window: AppWindowId, insets: Option<Edges>) {
        self.for_window_mut(window)
            .record_committed_safe_area_insets(insets);
    }

    pub fn set_window_occlusion_insets(&mut self, window: AppWindowId, insets: Option<Edges>) {
        self.for_window_mut(window)
            .record_committed_occlusion_insets(insets);
    }

    pub fn for_window_mut(&mut self, window: AppWindowId) -> &mut WindowElementState {
        self.windows.entry(window).or_default()
    }

    pub(crate) fn for_window(&self, window: AppWindowId) -> Option<&WindowElementState> {
        self.windows.get(&window)
    }

    pub fn prepare_window_for_frame(&mut self, window: AppWindowId, frame_id: FrameId) {
        let node_gc_lag_frames = self.node_gc_lag_frames;
        self.for_window_mut(window)
            .prepare_for_frame(frame_id, node_gc_lag_frames);
    }

    #[cfg(feature = "diagnostics")]
    pub fn diagnostics_snapshot(
        &self,
        window: AppWindowId,
    ) -> Option<WindowElementDiagnosticsSnapshot> {
        let state = self.windows.get(&window)?;
        Some(state.diagnostics_snapshot())
    }

    #[cfg(feature = "diagnostics")]
    pub fn element_for_node(&self, window: AppWindowId, node: NodeId) -> Option<GlobalElementId> {
        let state = self.windows.get(&window)?;
        state.element_for_node(node)
    }

    #[cfg(feature = "diagnostics")]
    pub fn node_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<NodeId> {
        let state = self.windows.get(&window)?;
        state.node_entry(element).map(|e| e.node)
    }

    #[cfg(feature = "diagnostics")]
    pub fn interaction_bounds_for_node(&self, window: AppWindowId, node: NodeId) -> Option<Rect> {
        let state = self.windows.get(&window)?;
        let element = state.element_for_node(node)?;
        self.interaction_bounds_for_element(window, element)
    }

    #[cfg(feature = "diagnostics")]
    pub fn visual_bounds_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<Rect> {
        let state = self.windows.get(&window)?;
        state.current_visual_bounds(element)
    }

    #[cfg(feature = "diagnostics")]
    pub fn layout_bounds_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<Rect> {
        let state = self.windows.get(&window)?;
        state.current_bounds(element)
    }

    #[cfg(feature = "diagnostics")]
    pub fn effective_opacity_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<f32> {
        let state = self.windows.get(&window)?;
        state.current_effective_opacity(element)
    }

    #[cfg(feature = "diagnostics")]
    pub fn interaction_bounds_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<Rect> {
        self.visual_bounds_for_element(window, element)
            .or_else(|| self.layout_bounds_for_element(window, element))
    }

    #[cfg(any(test, feature = "diagnostics"))]
    pub fn selectable_text_interactive_span_bounds_for_node(
        &self,
        window: AppWindowId,
        node: NodeId,
    ) -> Option<Vec<crate::element::SelectableTextInteractiveSpanBounds>> {
        let state = self.windows.get(&window)?;
        let element = state.element_for_node(node)?;
        self.selectable_text_interactive_span_bounds_for_element(window, element)
    }

    #[cfg(any(test, feature = "diagnostics"))]
    pub fn selectable_text_interactive_span_bounds_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<Vec<crate::element::SelectableTextInteractiveSpanBounds>> {
        let state = self.windows.get(&window)?;
        Some(
            state
                .selectable_text_state(element)?
                .interactive_span_bounds
                .clone(),
        )
    }

    #[cfg(feature = "diagnostics")]
    pub fn debug_path_for_element(
        &self,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<String> {
        let state = self.windows.get(&window)?;
        state.debug_path_for_element(element)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WindowCommandActionAvailabilityDemand {
    AllRegisteredWidgetCommands,
    FilteredWidgetCommands(Vec<CommandId>),
}

impl Default for WindowCommandActionAvailabilityDemand {
    fn default() -> Self {
        Self::FilteredWidgetCommands(Vec::new())
    }
}

impl WindowCommandActionAvailabilityDemand {
    fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::AllRegisteredWidgetCommands | Self::FilteredWidgetCommands(_) => true,
        }
    }

    fn request_commands(&mut self, commands: impl IntoIterator<Item = CommandId>) {
        let Self::FilteredWidgetCommands(existing) = self else {
            return;
        };
        existing.extend(commands);
        existing.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        existing.dedup_by(|a, b| a.as_str() == b.as_str());
    }
}

pub(super) struct LegacyTypedValue {
    value: Option<Box<dyn Any>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResolvedViewCacheMember {
    pub(crate) element: GlobalElementId,
    pub(crate) node: NodeId,
}

impl LegacyTypedValue {
    fn new(value: Box<dyn Any>) -> Self {
        Self { value: Some(value) }
    }

    fn as_any(&self) -> &dyn Any {
        self.value
            .as_deref()
            .expect("legacy typed value is present while retained")
    }

    fn downcast_ref<S: Any>(&self) -> Option<&S> {
        self.as_any().downcast_ref::<S>()
    }

    fn into_inner(mut self) -> Box<dyn Any> {
        self.value
            .take()
            .expect("legacy typed value is present when detached")
    }
}

impl Drop for LegacyTypedValue {
    fn drop(&mut self) {
        let Some(value) = self.value.take() else {
            return;
        };
        let _ = drop_legacy_typed_values_individually(std::iter::once(value));
    }
}

#[derive(Default)]
pub struct WindowElementState {
    pub(super) rendered_state: HashMap<ElementStateKey, LegacyTypedValue>,
    pub(super) next_state: HashMap<ElementStateKey, LegacyTypedValue>,
    selectable_text_state: TwoFrameKernelStateStore<crate::element::SelectableTextState>,
    virtual_list_state: TwoFrameKernelStateStore<crate::virtual_list::VirtualListState>,
    retained_virtual_list_host_state:
        TwoFrameKernelStateStore<crate::windowed_surface_host::RetainedVirtualListHostState>,
    scroll_state: TwoFrameKernelStateStore<crate::scroll::ScrollState>,
    scrollbar_state: TwoFrameKernelStateStore<crate::element::ScrollbarState>,
    view_cache_build_boundaries: ViewCacheBuildBoundaryStore,
    action_route_fallback_roots: ActionRouteFallbackRootStore,
    retained_subtree_boundaries: RetainedSubtreeBoundaryStore,
    raf_notify_roots: HashSet<GlobalElementId>,
    #[cfg(feature = "diagnostics")]
    raf_notify_roots_debug: HashSet<GlobalElementId>,
    pub(super) pending_retained_virtual_list_reconciles:
        HashMap<GlobalElementId, crate::tree::UiDebugRetainedVirtualListReconcileKind>,
    #[cfg(test)]
    retained_virtual_list_dual_seed_fault: Option<GlobalElementId>,
    command_action_availability_demand: Option<WindowCommandActionAvailabilityDemand>,
    retained_virtual_list_keep_alive_roots: HashSet<NodeId>,
    prepared_frame: FrameId,
    #[cfg(any(test, feature = "diagnostics"))]
    strict_ownership: bool,
    pub(super) prev_unkeyed_fingerprints: HashMap<u64, Vec<u64>>,
    pub(super) cur_unkeyed_fingerprints: HashMap<u64, Vec<u64>>,
    pub(super) observed_models_rendered: HashMap<GlobalElementId, Vec<(ModelId, Invalidation)>>,
    pub(super) observed_models_next: HashMap<GlobalElementId, Vec<(ModelId, Invalidation)>>,
    pub(super) observed_globals_rendered:
        HashMap<GlobalElementId, Vec<(LegacyGlobalId, Invalidation)>>,
    pub(super) observed_globals_next: HashMap<GlobalElementId, Vec<(LegacyGlobalId, Invalidation)>>,
    pub(super) observed_deps_rendered: HashSet<GlobalElementId>,
    pub(super) observed_deps_next: HashSet<GlobalElementId>,
    pub(super) observed_layout_queries_rendered:
        HashMap<GlobalElementId, Vec<(GlobalElementId, Invalidation)>>,
    pub(super) observed_layout_queries_next:
        HashMap<GlobalElementId, Vec<(GlobalElementId, Invalidation)>>,
    pub(super) observed_environment_rendered:
        HashMap<GlobalElementId, Vec<(EnvironmentQueryKey, Invalidation)>>,
    pub(super) observed_environment_next:
        HashMap<GlobalElementId, Vec<(EnvironmentQueryKey, Invalidation)>>,
    layout_query_regions: LayoutQueryRegionStore,
    environment_revisions: HashMap<EnvironmentQueryKey, u64>,
    environment_changed_this_frame: HashSet<EnvironmentQueryKey>,
    pub(super) timer_targets: HashMap<TimerToken, TimerTarget>,
    scratch_view_cache_keep_alive_elements: HashSet<GlobalElementId>,
    scratch_view_cache_keep_alive_visited_roots: HashSet<GlobalElementId>,
    scratch_view_cache_keep_alive_stack: Vec<GlobalElementId>,
    transient_events: HashMap<(GlobalElementId, u64), FrameId>,
    authoring_identities_current_frame: HashSet<GlobalElementId>,
    canonical_key_identities: HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    nodes: HashMap<GlobalElementId, NodeEntry>,
    root_bounds: HashMap<GlobalElementId, Rect>,
    element_root_bounds: HashMap<GlobalElementId, ElementRootBounds>,
    prev_bounds: HashMap<GlobalElementId, Rect>,
    cur_bounds: HashMap<GlobalElementId, Rect>,
    prev_visual_bounds: HashMap<GlobalElementId, Rect>,
    cur_visual_bounds: HashMap<GlobalElementId, Rect>,
    prev_effective_opacity: HashMap<GlobalElementId, f32>,
    cur_effective_opacity: HashMap<GlobalElementId, f32>,
    committed_viewport_bounds: Rect,
    committed_scale_factor: f32,
    committed_color_scheme: Option<ColorScheme>,
    committed_prefers_reduced_motion: Option<bool>,
    committed_text_scale_factor: Option<f32>,
    committed_prefers_reduced_transparency: Option<bool>,
    committed_accent_color: Option<Color>,
    committed_contrast_preference: Option<ContrastPreference>,
    committed_forced_colors_mode: Option<ForcedColorsMode>,
    committed_primary_pointer_type: Option<PointerType>,
    committed_safe_area_insets: Option<Edges>,
    committed_occlusion_insets: Option<Edges>,
    pub(super) focused_element: Option<GlobalElementId>,
    pub(super) active_text_selection: Option<ActiveTextSelection>,
    pub(super) hovered_pressable: Option<GlobalElementId>,
    pub(super) hovered_pressable_node: Option<NodeId>,
    pub(super) hovered_pressable_raw: Option<GlobalElementId>,
    pub(super) hovered_pressable_raw_node: Option<NodeId>,
    pub(super) hovered_pressable_raw_below_barrier: Option<GlobalElementId>,
    pub(super) hovered_pressable_raw_below_barrier_node: Option<NodeId>,
    pub(super) pressed_pressable: Option<GlobalElementId>,
    pub(super) pressed_pressable_node: Option<NodeId>,
    pub(super) hovered_hover_region: Option<GlobalElementId>,
    pub(super) hovered_hover_region_node: Option<NodeId>,
    continuous_frames: Arc<AtomicUsize>,
    #[cfg(feature = "diagnostics")]
    continuous_frame_owners: Arc<Mutex<HashMap<GlobalElementId, u32>>>,
    #[cfg(feature = "diagnostics")]
    debug_identity: DebugIdentityRegistry,
    #[cfg(feature = "diagnostics")]
    debug_node_entry_root_overwrites: Vec<NodeEntryRootOverwrite>,
    #[cfg(feature = "diagnostics")]
    identity_warnings: Vec<IdentityDiagnosticsRecord>,
    #[cfg(feature = "diagnostics")]
    overlay_placement: Vec<OverlayPlacementDiagnosticsRecord>,
}

fn drop_legacy_typed_values_individually(values: impl IntoIterator<Item = Box<dyn Any>>) -> bool {
    drop_legacy_typed_values_preserving_primary(values).panicked()
}

pub(crate) fn drop_panic_payload_isolated(payload: Box<dyn Any + Send>) {
    if let Err(secondary) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(payload)))
    {
        std::mem::forget(secondary);
    }
}

pub(crate) struct LegacyTypedStateDropOutcome {
    primary: Option<Box<dyn Any + Send>>,
}

impl LegacyTypedStateDropOutcome {
    fn clean() -> Self {
        Self { primary: None }
    }

    fn panicked(&self) -> bool {
        self.primary.is_some()
    }

    pub(crate) fn resume_primary_if_panicked(mut self) {
        if let Some(primary) = self.primary.take() {
            std::panic::resume_unwind(primary);
        }
    }
}

impl Drop for LegacyTypedStateDropOutcome {
    fn drop(&mut self) {
        if let Some(primary) = self.primary.take() {
            drop_panic_payload_isolated(primary);
        }
    }
}

fn drop_legacy_typed_values_preserving_primary(
    values: impl IntoIterator<Item = Box<dyn Any>>,
) -> LegacyTypedStateDropOutcome {
    let mut primary = None;
    for value in values {
        if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value)))
        {
            if primary.is_none() {
                primary = Some(payload);
            } else {
                drop_panic_payload_isolated(payload);
            }
        }
    }
    LegacyTypedStateDropOutcome { primary }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActiveTextSelection {
    pub root: GlobalElementId,
    pub element: GlobalElementId,
    pub node: NodeId,
}

impl ActiveTextSelection {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            root: _,
            element: _,
            node: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct NodeEntry {
    pub node: NodeId,
    pub last_seen_frame: FrameId,
    pub root: GlobalElementId,
}

impl NodeEntry {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            node,
            last_seen_frame,
            root,
        } = self;
        let _: &NodeId = node;
        let _: &FrameId = last_seen_frame;
        let _: &GlobalElementId = root;
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ElementRootBounds {
    pub root: NodeId,
    pub owner: NodeId,
    pub bounds: Rect,
}

impl ElementRootBounds {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            root,
            owner,
            bounds,
        } = self;
        let _: &NodeId = root;
        let _: &NodeId = owner;
        let _: &Rect = bounds;
        true
    }
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct NodeEntryRootOverwrite {
    pub frame_id: FrameId,
    pub element: GlobalElementId,
    pub old_root: GlobalElementId,
    pub new_root: GlobalElementId,
    pub old_node: NodeId,
    pub new_node: NodeId,
    pub file: StdArc<str>,
    pub line: u32,
    pub column: u32,
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub enum IdentityDiagnosticsRecord {
    DuplicateKeyedListItemKeyHash {
        frame_id: FrameId,
        element: GlobalElementId,
        list_id: u64,
        key_hash: u64,
        first_index: usize,
        second_index: usize,
        file: StdArc<str>,
        line: u32,
        column: u32,
    },
    UnkeyedListOrderChanged {
        frame_id: FrameId,
        element: GlobalElementId,
        list_id: u64,
        previous_len: usize,
        next_len: usize,
        file: StdArc<str>,
        line: u32,
        column: u32,
    },
}

#[cfg(feature = "diagnostics")]
impl IdentityDiagnosticsRecord {
    fn frame_id(&self) -> FrameId {
        match self {
            Self::DuplicateKeyedListItemKeyHash { frame_id, .. }
            | Self::UnkeyedListOrderChanged { frame_id, .. } => *frame_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct LayoutQueryRegionId(u64);

impl From<GlobalElementId> for LayoutQueryRegionId {
    fn from(region: GlobalElementId) -> Self {
        Self(region.0)
    }
}

impl From<LayoutQueryRegionId> for GlobalElementId {
    fn from(region: LayoutQueryRegionId) -> Self {
        Self(region.0)
    }
}

#[derive(Debug, Default)]
struct LayoutQueryRegionRecord {
    name: Option<Arc<str>>,
    revision: u64,
}

impl LayoutQueryRegionRecord {
    fn retained_product_is_code_free(&self) -> bool {
        let Self { name, revision: _ } = self;
        let _: &Option<Arc<str>> = name;
        true
    }
}

/// Concrete cross-frame state for layout-query regions.
///
/// A record survives only when authoring registers it in consecutive frames or a view-cache hit
/// replays the region's explicit membership. This keeps region metadata code-free and prevents a
/// generic element-local typed-state slot from becoming its hidden owner.
#[derive(Default)]
struct LayoutQueryRegionStore {
    rendered: HashMap<LayoutQueryRegionId, LayoutQueryRegionRecord>,
    next: HashMap<LayoutQueryRegionId, LayoutQueryRegionRecord>,
    changed_this_frame: HashSet<LayoutQueryRegionId>,
}

impl LayoutQueryRegionStore {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            rendered,
            next,
            changed_this_frame: _,
        } = self;
        rendered
            .values()
            .chain(next.values())
            .all(LayoutQueryRegionRecord::retained_product_is_code_free)
    }

    fn prepare_for_frame(&mut self) {
        std::mem::swap(&mut self.rendered, &mut self.next);
        self.next.clear();
        self.changed_this_frame.clear();
    }

    fn register(&mut self, region: LayoutQueryRegionId, name: Option<Arc<str>>) {
        let mut record = self
            .next
            .remove(&region)
            .or_else(|| self.rendered.remove(&region))
            .unwrap_or_default();
        record.name = name;
        self.next.insert(region, record);
    }

    fn touch(&mut self, region: LayoutQueryRegionId) -> bool {
        if self.next.contains_key(&region) {
            return true;
        }
        let Some(record) = self.rendered.remove(&region) else {
            return false;
        };
        self.next.insert(region, record);
        true
    }

    fn record_size_change(
        &mut self,
        region: LayoutQueryRegionId,
        previous_bounds: Option<Rect>,
        bounds: Rect,
    ) {
        if self.changed_this_frame.contains(&region) {
            return;
        }
        let Some(record) = self.next.get_mut(&region) else {
            return;
        };

        // Container queries are primarily sensitive to container size. Ignore origin changes to
        // avoid rebuild storms when regions move due to reflow or scrolling.
        const EPS_PX: f32 = 0.5;
        let changed = record.revision == 0
            || match previous_bounds {
                None => true,
                Some(previous) => {
                    (previous.size.width.0 - bounds.size.width.0).abs() > EPS_PX
                        || (previous.size.height.0 - bounds.size.height.0).abs() > EPS_PX
                }
            };

        if changed {
            record.revision = record.revision.saturating_add(1);
            self.changed_this_frame.insert(region);
        }
    }

    fn revision(&self, region: LayoutQueryRegionId) -> u64 {
        self.next
            .get(&region)
            .or_else(|| self.rendered.get(&region))
            .map(|record| record.revision)
            .unwrap_or(0)
    }

    #[cfg(feature = "diagnostics")]
    fn name(&self, region: LayoutQueryRegionId) -> Option<StdArc<str>> {
        self.next
            .get(&region)
            .or_else(|| self.rendered.get(&region))
            .and_then(|record| record.name.clone())
    }

    #[cfg(feature = "diagnostics")]
    fn changed_this_frame(&self, region: LayoutQueryRegionId) -> bool {
        self.changed_this_frame.contains(&region)
    }

    #[cfg(any(test, feature = "diagnostics"))]
    fn current_regions(&self) -> impl Iterator<Item = GlobalElementId> + '_ {
        self.next.keys().copied().map(GlobalElementId::from)
    }
}

impl WindowElementState {
    pub(crate) fn controlled_text_timer_target(&self, token: TimerToken) -> Option<TimerTarget> {
        self.timer_targets.get(&token).copied()
    }

    pub(crate) fn reserve_controlled_text_timers(&mut self, count: usize) -> Result<(), ()> {
        self.timer_targets.try_reserve(count).map_err(|_| ())
    }

    /// Called only after the complete text custody batch has been validated.
    pub(crate) fn move_controlled_text_timer(
        &mut self,
        target: &mut Self,
        token: TimerToken,
        destination: TimerTarget,
    ) {
        self.timer_targets.remove(&token);
        target.timer_targets.insert(token, destination);
    }

    /// Whether this retained state contains only sealed framework/kernel values.
    ///
    /// The concrete stores in this type are code-free by construction. The two legacy maps are
    /// the remaining escape hatch for arbitrary user values, callbacks, vtables, and drop glue;
    /// any entry keeps the enclosing Window product conservatively unattributed.
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        self.retained_product_is_code_free_with_catalog_visits(None)
    }

    /// Full oracle, including all catalog walks, for lifecycle and diagnostic inventories.
    ///
    /// The optional accumulator counts each catalog entry immediately before its predicate runs.
    /// Entries skipped by an earlier failure are not counted. Existing counts are preserved and
    /// increments saturate; this does not count other state, metadata, or detached-row audits.
    pub(crate) fn retained_product_is_code_free_with_catalog_visits(
        &self,
        catalog_visits: Option<&mut u64>,
    ) -> bool {
        self.retained_product_is_code_free_impl(ElementStateCatalogAudit::Full, catalog_visits)
    }

    /// Ordinary-phase audit admitting only the six closed catalog schemas without entry walks.
    ///
    /// Dynamic state and metadata predicates keep their original short-circuit order under the
    /// current shared owner borrow.
    /// The catalog accumulator is unchanged because this route examines no catalog entries. This
    /// is not a full lifecycle inventory, membership proof, or transferable retention authority.
    pub(crate) fn retained_product_is_code_free_for_normal_phase(
        &self,
        catalog_visits: Option<&mut u64>,
    ) -> bool {
        self.retained_product_is_code_free_impl(
            ElementStateCatalogAudit::NormalPhase,
            catalog_visits,
        )
    }

    fn retained_product_is_code_free_impl(
        &self,
        catalog_audit: ElementStateCatalogAudit,
        mut catalog_visits: Option<&mut u64>,
    ) -> bool {
        let Self {
            rendered_state,
            next_state,
            selectable_text_state,
            virtual_list_state,
            retained_virtual_list_host_state,
            scroll_state,
            scrollbar_state,
            view_cache_build_boundaries,
            action_route_fallback_roots,
            retained_subtree_boundaries,
            raf_notify_roots: _,
            #[cfg(feature = "diagnostics")]
                raf_notify_roots_debug: _,
            pending_retained_virtual_list_reconciles: _,
            #[cfg(test)]
                retained_virtual_list_dual_seed_fault: _,
            command_action_availability_demand,
            retained_virtual_list_keep_alive_roots: _,
            prepared_frame: _,
            #[cfg(any(test, feature = "diagnostics"))]
                strict_ownership: _,
            prev_unkeyed_fingerprints: _,
            cur_unkeyed_fingerprints: _,
            observed_models_rendered,
            observed_models_next,
            observed_globals_rendered,
            observed_globals_next,
            observed_deps_rendered: _,
            observed_deps_next: _,
            observed_layout_queries_rendered: _,
            observed_layout_queries_next: _,
            observed_environment_rendered: _,
            observed_environment_next: _,
            layout_query_regions,
            environment_revisions,
            environment_changed_this_frame,
            timer_targets,
            scratch_view_cache_keep_alive_elements: _,
            scratch_view_cache_keep_alive_visited_roots: _,
            scratch_view_cache_keep_alive_stack: _,
            transient_events: _,
            authoring_identities_current_frame: _,
            canonical_key_identities,
            nodes,
            root_bounds: _,
            element_root_bounds,
            prev_bounds: _,
            cur_bounds: _,
            prev_visual_bounds: _,
            cur_visual_bounds: _,
            prev_effective_opacity: _,
            cur_effective_opacity: _,
            committed_viewport_bounds: _,
            committed_scale_factor: _,
            committed_color_scheme: _,
            committed_prefers_reduced_motion: _,
            committed_text_scale_factor: _,
            committed_prefers_reduced_transparency: _,
            committed_accent_color: _,
            committed_contrast_preference: _,
            committed_forced_colors_mode: _,
            committed_primary_pointer_type: _,
            committed_safe_area_insets: _,
            committed_occlusion_insets: _,
            focused_element: _,
            active_text_selection,
            hovered_pressable: _,
            hovered_pressable_node: _,
            hovered_pressable_raw: _,
            hovered_pressable_raw_node: _,
            hovered_pressable_raw_below_barrier: _,
            hovered_pressable_raw_below_barrier_node: _,
            pressed_pressable: _,
            pressed_pressable_node: _,
            hovered_hover_region: _,
            hovered_hover_region_node: _,
            continuous_frames: _,
            #[cfg(feature = "diagnostics")]
                continuous_frame_owners: _,
            #[cfg(feature = "diagnostics")]
                debug_identity: _,
            #[cfg(feature = "diagnostics")]
                debug_node_entry_root_overwrites: _,
            #[cfg(feature = "diagnostics")]
                identity_warnings: _,
            #[cfg(feature = "diagnostics")]
                overlay_placement: _,
        } = self;

        // These exact containers have framework-owned storage and closed payload schemas. The
        // exhaustive, concretely typed TimerTarget, EnvironmentQueryKey, NodeEntry and
        // ElementRootBounds audits above remain the schema boundary even when no entry is visited.
        let _: &HashMap<EnvironmentQueryKey, u64> = environment_revisions;
        let _: &HashSet<EnvironmentQueryKey> = environment_changed_this_frame;
        let _: &HashMap<TimerToken, TimerTarget> = timer_targets;
        let _: &HashMap<GlobalElementId, NodeEntry> = nodes;
        let _: &HashMap<GlobalElementId, ElementRootBounds> = element_root_bounds;
        // CanonicalElementKeyIdentity and ElementKey have private, owned fields exhaustively
        // classified in element_key.rs. Representation changes there must reopen this admission;
        // neither their public fingerprint nor this map establishes exact identity or liveness.
        let _: &HashMap<GlobalElementId, CanonicalElementKeyIdentity> = canonical_key_identities;

        let mut visit_catalog_entry = || {
            if let Some(visits) = catalog_visits.as_deref_mut() {
                *visits = visits.saturating_add(1);
            }
        };

        rendered_state.is_empty()
            && next_state.is_empty()
            && selectable_text_state.retained_product_is_code_free(
                crate::element::SelectableTextState::retained_product_is_code_free,
            )
            && virtual_list_state.retained_product_is_code_free(
                crate::virtual_list::VirtualListState::retained_product_is_code_free,
            )
            && retained_virtual_list_host_state.retained_product_is_code_free(
                crate::windowed_surface_host::RetainedVirtualListHostState::retained_product_is_code_free,
            )
            && scroll_state.retained_product_is_code_free(
                crate::scroll::ScrollState::retained_product_is_code_free,
            )
            && scrollbar_state.retained_product_is_code_free(
                crate::element::ScrollbarState::retained_product_is_code_free,
            )
            && view_cache_build_boundaries.retained_product_is_code_free()
            && action_route_fallback_roots.retained_product_is_code_free()
            && retained_subtree_boundaries.retained_product_is_code_free()
            && command_action_availability_demand.as_ref().is_none_or(
                WindowCommandActionAvailabilityDemand::retained_product_is_code_free,
            )
            && observed_models_rendered.is_empty()
            && observed_models_next.is_empty()
            && observed_globals_rendered.is_empty()
            && observed_globals_next.is_empty()
            && layout_query_regions.retained_product_is_code_free()
            && match catalog_audit {
                ElementStateCatalogAudit::Full => {
                    environment_revisions.keys().all(|key| {
                        visit_catalog_entry();
                        key.retained_product_is_code_free()
                    }) && environment_changed_this_frame.iter().all(|key| {
                        visit_catalog_entry();
                        key.retained_product_is_code_free()
                    }) && timer_targets.values().all(|target| {
                        visit_catalog_entry();
                        target.retained_product_is_code_free()
                    }) && nodes.values().all(|entry| {
                        visit_catalog_entry();
                        entry.retained_product_is_code_free()
                    }) && element_root_bounds.values().all(|bounds| {
                        visit_catalog_entry();
                        bounds.retained_product_is_code_free()
                    })
                }
                ElementStateCatalogAudit::NormalPhase => true,
            }
            && active_text_selection
                .as_ref()
                .is_none_or(ActiveTextSelection::retained_product_is_code_free)
            && match catalog_audit {
                ElementStateCatalogAudit::Full => {
                    canonical_key_identities.values().all(|identity| {
                        visit_catalog_entry();
                        identity.retained_product_is_code_free()
                    })
                }
                ElementStateCatalogAudit::NormalPhase => true,
            }
    }

    pub(crate) fn prepare_detached_for_frame(
        &mut self,
        frame_id: FrameId,
    ) -> LegacyTypedStateDropOutcome {
        self.prepare_for_frame(frame_id, 0)
    }

    pub(crate) fn command_action_availability_demand(
        &self,
    ) -> Option<&WindowCommandActionAvailabilityDemand> {
        self.command_action_availability_demand.as_ref()
    }

    pub(crate) fn request_all_command_action_availability(&mut self) {
        self.command_action_availability_demand =
            Some(WindowCommandActionAvailabilityDemand::AllRegisteredWidgetCommands);
    }

    pub(crate) fn request_command_action_availability_for_commands(
        &mut self,
        commands: impl IntoIterator<Item = CommandId>,
    ) {
        self.command_action_availability_demand
            .get_or_insert_with(WindowCommandActionAvailabilityDemand::default)
            .request_commands(commands);
    }

    pub(crate) fn take_scratch_view_cache_keep_alive_elements(
        &mut self,
    ) -> HashSet<GlobalElementId> {
        std::mem::take(&mut self.scratch_view_cache_keep_alive_elements)
    }

    pub(crate) fn restore_scratch_view_cache_keep_alive_elements(
        &mut self,
        scratch: HashSet<GlobalElementId>,
    ) {
        self.scratch_view_cache_keep_alive_elements = scratch;
    }

    pub(crate) fn take_scratch_view_cache_keep_alive_visited_roots(
        &mut self,
    ) -> HashSet<GlobalElementId> {
        std::mem::take(&mut self.scratch_view_cache_keep_alive_visited_roots)
    }

    pub(crate) fn restore_scratch_view_cache_keep_alive_visited_roots(
        &mut self,
        scratch: HashSet<GlobalElementId>,
    ) {
        self.scratch_view_cache_keep_alive_visited_roots = scratch;
    }

    pub(crate) fn take_scratch_view_cache_keep_alive_stack(&mut self) -> Vec<GlobalElementId> {
        std::mem::take(&mut self.scratch_view_cache_keep_alive_stack)
    }

    pub(crate) fn restore_scratch_view_cache_keep_alive_stack(
        &mut self,
        scratch: Vec<GlobalElementId>,
    ) {
        self.scratch_view_cache_keep_alive_stack = scratch;
    }

    #[cfg(any(test, feature = "diagnostics"))]
    #[allow(dead_code)]
    pub(crate) fn set_strict_ownership(&mut self, strict: bool) {
        self.strict_ownership = strict;
    }

    fn prepare_for_frame(
        &mut self,
        frame_id: FrameId,
        _node_gc_lag_frames: u64,
    ) -> LegacyTypedStateDropOutcome {
        if self.prepared_frame == frame_id {
            return LegacyTypedStateDropOutcome::clean();
        }
        self.prepared_frame = frame_id;

        let legacy_typed_state_drop_panicked = self.advance_element_state_buffers();
        self.selectable_text_state.prepare_for_frame();
        self.virtual_list_state.prepare_for_frame();
        self.retained_virtual_list_host_state.prepare_for_frame();
        self.scroll_state.prepare_for_frame();
        self.scrollbar_state.prepare_for_frame();
        self.layout_query_regions.prepare_for_frame();

        let cutoff = frame_id.0.saturating_sub(1);
        self.transient_events
            .retain(|_, recorded| recorded.0 >= cutoff);
        self.raf_notify_roots.clear();
        #[cfg(feature = "diagnostics")]
        self.raf_notify_roots_debug.clear();
        self.view_cache_build_boundaries.prepare_for_frame();
        self.action_route_fallback_roots.prepare_for_frame();
        self.retained_subtree_boundaries.prepare_for_frame();
        self.command_action_availability_demand = None;
        std::mem::swap(
            &mut self.prev_unkeyed_fingerprints,
            &mut self.cur_unkeyed_fingerprints,
        );
        self.cur_unkeyed_fingerprints.clear();

        std::mem::swap(
            &mut self.observed_models_rendered,
            &mut self.observed_models_next,
        );
        self.observed_models_next.clear();
        std::mem::swap(
            &mut self.observed_globals_rendered,
            &mut self.observed_globals_next,
        );
        self.observed_globals_next.clear();
        std::mem::swap(
            &mut self.observed_deps_rendered,
            &mut self.observed_deps_next,
        );
        self.observed_deps_next.clear();
        std::mem::swap(
            &mut self.observed_layout_queries_rendered,
            &mut self.observed_layout_queries_next,
        );
        self.observed_layout_queries_next.clear();

        std::mem::swap(
            &mut self.observed_environment_rendered,
            &mut self.observed_environment_next,
        );
        self.observed_environment_next.clear();
        self.environment_changed_this_frame.clear();

        // Keep cross-frame geometry queries stable even when layout/paint skips subtrees due to
        // caching:
        // - `prev_*` stores the last committed snapshot (used by cross-frame queries).
        // - `cur_*` stores only the current frame's recorded deltas.
        //
        // Committing deltas at frame boundaries avoids cloning full maps on cache-hit frames.
        if !self.cur_bounds.is_empty() {
            self.prev_bounds.reserve(self.cur_bounds.len());
            self.prev_bounds.extend(self.cur_bounds.drain());
        }
        self.cur_bounds.clear();

        if !self.cur_visual_bounds.is_empty() {
            self.prev_visual_bounds
                .reserve(self.cur_visual_bounds.len());
            self.prev_visual_bounds
                .extend(self.cur_visual_bounds.drain());
        }
        self.cur_visual_bounds.clear();

        if !self.cur_effective_opacity.is_empty() {
            self.prev_effective_opacity
                .reserve(self.cur_effective_opacity.len());
            self.prev_effective_opacity
                .extend(self.cur_effective_opacity.drain());
        }
        self.cur_effective_opacity.clear();

        self.focused_element = None;
        self.authoring_identities_current_frame.clear();

        #[cfg(feature = "diagnostics")]
        {
            let cutoff = frame_id.0.saturating_sub(_node_gc_lag_frames);
            self.debug_identity
                .entries
                .retain(|_, v| v.last_seen_frame.0 >= cutoff);
            self.debug_node_entry_root_overwrites
                .retain(|r| r.frame_id.0 >= cutoff);

            // Keep a small rolling window of placement records so scripted diagnostics can snapshot
            // placement decisions even when scripts are processed earlier in the frame.
            const KEEP_FRAMES: u64 = 120;
            let cutoff = frame_id.0.saturating_sub(KEEP_FRAMES);
            self.identity_warnings.retain(|r| r.frame_id().0 >= cutoff);
            self.overlay_placement.retain(|rec| match rec {
                OverlayPlacementDiagnosticsRecord::AnchoredPanel(r) => r.frame_id.0 >= cutoff,
                OverlayPlacementDiagnosticsRecord::PlacedRect(r) => r.frame_id.0 >= cutoff,
            });
            const MAX_RECORDS: usize = 512;
            if self.overlay_placement.len() > MAX_RECORDS {
                let extra = self.overlay_placement.len() - MAX_RECORDS;
                self.overlay_placement.drain(0..extra);
            }
        }

        legacy_typed_state_drop_panicked
    }

    pub(crate) fn retained_virtual_list_keep_alive_roots(
        &self,
    ) -> impl Iterator<Item = NodeId> + '_ {
        self.retained_virtual_list_keep_alive_roots.iter().copied()
    }

    pub(crate) fn add_retained_virtual_list_keep_alive_root(&mut self, node: NodeId) {
        self.retained_virtual_list_keep_alive_roots.insert(node);
    }

    pub(crate) fn remove_retained_virtual_list_keep_alive_root(&mut self, node: NodeId) {
        self.retained_virtual_list_keep_alive_roots.remove(&node);
    }

    pub(crate) fn retain_retained_virtual_list_keep_alive_roots(
        &mut self,
        mut f: impl FnMut(NodeId) -> bool,
    ) {
        self.retained_virtual_list_keep_alive_roots
            .retain(|node| f(*node));
    }

    pub(crate) fn record_transient_event(&mut self, element: GlobalElementId, key: u64) {
        self.transient_events
            .insert((element, key), self.prepared_frame);
    }

    pub(crate) fn mark_authoring_identity_seen(&mut self, element: GlobalElementId) {
        self.authoring_identities_current_frame.insert(element);
        self.view_cache_build_boundaries
            .record_authoring_identity(element);
        self.view_cache_build_boundaries
            .record_element_membership(element);
        #[cfg(feature = "diagnostics")]
        self.touch_debug_identity_for_element(self.prepared_frame, element);
    }

    pub(crate) fn record_canonical_key_identity(
        &mut self,
        element: GlobalElementId,
        identity: CanonicalElementKeyIdentity,
    ) {
        self.canonical_key_identities.insert(element, identity);
    }

    pub(crate) fn canonical_key_identities(
        &self,
    ) -> &HashMap<GlobalElementId, CanonicalElementKeyIdentity> {
        &self.canonical_key_identities
    }

    pub(crate) fn seed_preserved_authoring_identities(
        &mut self,
        source: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        preserved: &HashSet<GlobalElementId>,
    ) -> Result<(), ()> {
        self.authoring_identities_current_frame
            .try_reserve(preserved.len())
            .map_err(|_| ())?;
        self.canonical_key_identities
            .try_reserve(preserved.len())
            .map_err(|_| ())?;
        for &element in preserved {
            self.mark_authoring_identity_seen(element);
            if let Some(identity) = source.get(&element) {
                match self.canonical_key_identities.entry(element) {
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(identity.clone());
                    }
                    std::collections::hash_map::Entry::Occupied(entry)
                        if entry.get() == identity => {}
                    std::collections::hash_map::Entry::Occupied(_) => return Err(()),
                }
            }
        }
        Ok(())
    }

    pub(crate) fn seed_preserved_virtual_list_state(
        &mut self,
        element: GlobalElementId,
        state: crate::virtual_list::VirtualListState,
    ) -> Result<(), ()> {
        if self.virtual_list_state.contains(element) {
            return Err(());
        }
        self.with_virtual_list_state(element, |candidate| *candidate = state);
        Ok(())
    }

    pub(crate) fn element_identity_is_live_in_current_frame(
        &self,
        element: GlobalElementId,
    ) -> bool {
        self.authoring_identities_current_frame.contains(&element)
            || self
                .node_entry(element)
                .is_some_and(|entry| entry.last_seen_frame == self.prepared_frame)
    }

    #[cfg(test)]
    pub(crate) fn has_current_frame_state(
        &self,
        element: GlobalElementId,
        kind: LegacyGlobalId,
    ) -> bool {
        self.next_state
            .contains_key(&ElementStateKey::new(element, kind))
    }

    #[cfg(test)]
    pub(crate) fn authoring_identity_seen_in_current_frame(
        &self,
        element: GlobalElementId,
    ) -> bool {
        self.authoring_identities_current_frame.contains(&element)
    }

    pub(crate) fn declare_action_route_fallback_root(&mut self, element: GlobalElementId) {
        self.action_route_fallback_roots.declare(element);
    }

    pub(crate) fn admit_declared_action_route_fallback_root(&mut self, element: GlobalElementId) {
        self.action_route_fallback_roots.admit_if_declared(element);
    }

    pub(crate) fn action_route_fallback_roots(&self) -> Vec<GlobalElementId> {
        self.action_route_fallback_roots.roots()
    }

    pub(crate) fn touch_action_route_fallback_root_if_recorded(
        &mut self,
        element: GlobalElementId,
    ) {
        self.action_route_fallback_roots.touch(element);
    }

    pub(crate) fn take_transient_event(&mut self, element: GlobalElementId, key: u64) -> bool {
        self.transient_events.remove(&(element, key)).is_some()
    }

    #[cfg(test)]
    pub(crate) fn legacy_element_state_entry_count_for_tests(&self) -> usize {
        self.rendered_state.len() + self.next_state.len()
    }

    pub(crate) fn take_legacy_typed_values(&mut self) -> Vec<Box<dyn Any>> {
        let mut values = Vec::with_capacity(self.rendered_state.len() + self.next_state.len());
        values.extend(
            std::mem::take(&mut self.rendered_state)
                .into_values()
                .map(LegacyTypedValue::into_inner),
        );
        values.extend(
            std::mem::take(&mut self.next_state)
                .into_values()
                .map(LegacyTypedValue::into_inner),
        );
        values
    }

    pub(crate) fn drop_legacy_typed_values_isolated(&mut self) -> bool {
        drop_legacy_typed_values_individually(self.take_legacy_typed_values())
    }

    fn advance_element_state_buffers(&mut self) -> LegacyTypedStateDropOutcome {
        let stale = std::mem::replace(
            &mut self.rendered_state,
            std::mem::take(&mut self.next_state),
        );
        drop_legacy_typed_values_preserving_primary(
            stale.into_values().map(LegacyTypedValue::into_inner),
        )
    }

    pub(super) fn state_any_ref(
        &self,
        element: GlobalElementId,
        kind: LegacyGlobalId,
    ) -> Option<&dyn Any> {
        let key = ElementStateKey::new(element, kind);
        if let Some(v) = self.next_state.get(&key) {
            return Some(v.as_any());
        }
        if let Some(v) = self.rendered_state.get(&key) {
            return Some(v.as_any());
        }
        None
    }

    pub(crate) fn try_with_current_frame_state<S: Any, R>(
        &self,
        element: GlobalElementId,
        kind: LegacyGlobalId,
        f: impl FnOnce(&S) -> R,
    ) -> Option<R> {
        self.next_state
            .get(&ElementStateKey::new(element, kind))
            .and_then(|value| value.downcast_ref::<S>())
            .map(f)
    }

    pub(crate) fn register_layout_query_region(
        &mut self,
        element: GlobalElementId,
        name: Option<Arc<str>>,
    ) {
        let region = LayoutQueryRegionId::from(element);
        self.layout_query_regions.register(region, name);
    }

    pub(crate) fn layout_query_region_revision(&self, element: GlobalElementId) -> u64 {
        self.layout_query_regions.revision(element.into())
    }

    pub(crate) fn layout_query_deps_fingerprint_rendered(&self, root: GlobalElementId) -> u64 {
        self.layout_query_deps_fingerprint_from_list(
            self.observed_layout_queries_rendered.get(&root),
        )
    }

    pub(crate) fn layout_query_deps_fingerprint_next(&self, root: GlobalElementId) -> u64 {
        self.layout_query_deps_fingerprint_from_list(self.observed_layout_queries_next.get(&root))
    }

    fn layout_query_deps_fingerprint_from_list(
        &self,
        deps: Option<&Vec<(GlobalElementId, Invalidation)>>,
    ) -> u64 {
        let Some(deps) = deps else {
            return 0;
        };
        if deps.is_empty() {
            return 0;
        }

        let mut entries: Vec<(u64, u64, u8)> = deps
            .iter()
            .map(|(region, inv)| {
                (
                    region.0,
                    self.layout_query_region_revision(*region),
                    *inv as u8,
                )
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        stable_hash(&entries)
    }

    pub(crate) fn environment_deps_fingerprint_rendered(&self, root: GlobalElementId) -> u64 {
        self.environment_deps_fingerprint_from_list(self.observed_environment_rendered.get(&root))
    }

    pub(crate) fn environment_deps_fingerprint_next(&self, root: GlobalElementId) -> u64 {
        self.environment_deps_fingerprint_from_list(self.observed_environment_next.get(&root))
    }

    fn environment_revision(&self, key: EnvironmentQueryKey) -> u64 {
        self.environment_revisions.get(&key).copied().unwrap_or(0)
    }

    fn environment_deps_fingerprint_from_list(
        &self,
        deps: Option<&Vec<(EnvironmentQueryKey, Invalidation)>>,
    ) -> u64 {
        let Some(deps) = deps else {
            return 0;
        };
        if deps.is_empty() {
            return 0;
        }

        let key_id = |k: EnvironmentQueryKey| match k {
            EnvironmentQueryKey::ViewportSize => 0u8,
            EnvironmentQueryKey::ScaleFactor => 1u8,
            EnvironmentQueryKey::ColorScheme => 2u8,
            EnvironmentQueryKey::PrefersReducedMotion => 3u8,
            EnvironmentQueryKey::PrimaryPointerType => 4u8,
            EnvironmentQueryKey::SafeAreaInsets => 5u8,
            EnvironmentQueryKey::OcclusionInsets => 6u8,
            EnvironmentQueryKey::PrefersContrast => 7u8,
            EnvironmentQueryKey::ForcedColorsMode => 8u8,
            EnvironmentQueryKey::TextScaleFactor => 9u8,
            EnvironmentQueryKey::PrefersReducedTransparency => 10u8,
            EnvironmentQueryKey::AccentColor => 11u8,
        };

        let mut entries: Vec<(u8, u64, u8)> = deps
            .iter()
            .map(|(key, inv)| (key_id(*key), self.environment_revision(*key), *inv as u8))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        stable_hash(&entries)
    }

    pub(crate) fn with_selectable_text_state<R>(
        &mut self,
        element: GlobalElementId,
        f: impl FnOnce(&mut crate::element::SelectableTextState) -> R,
    ) -> R {
        let membership = KernelStateMembership::SelectableText(element);
        self.record_kernel_state_membership(membership);
        self.selectable_text_state.with_mut(
            element,
            crate::element::SelectableTextState::default,
            f,
        )
    }

    pub(crate) fn with_virtual_list_state<R>(
        &mut self,
        element: GlobalElementId,
        f: impl FnOnce(&mut crate::virtual_list::VirtualListState) -> R,
    ) -> R {
        let membership = KernelStateMembership::VirtualList(element);
        self.record_kernel_state_membership(membership);
        self.virtual_list_state
            .with_mut(element, crate::virtual_list::VirtualListState::default, f)
    }

    pub(crate) fn virtual_list_state(
        &self,
        element: GlobalElementId,
    ) -> Option<&crate::virtual_list::VirtualListState> {
        self.virtual_list_state.get(element)
    }

    pub(crate) fn virtual_list_state_mut(
        &mut self,
        element: GlobalElementId,
    ) -> Option<&mut crate::virtual_list::VirtualListState> {
        self.virtual_list_state.get_mut(element)
    }

    pub(crate) fn with_retained_virtual_list_host_state<R>(
        &mut self,
        element: GlobalElementId,
        f: impl FnOnce(&mut crate::windowed_surface_host::RetainedVirtualListHostState) -> R,
    ) -> R {
        let membership = KernelStateMembership::RetainedVirtualListHost(element);
        self.record_kernel_state_membership(membership);
        self.retained_virtual_list_host_state.with_mut(
            element,
            crate::windowed_surface_host::RetainedVirtualListHostState::default,
            f,
        )
    }

    pub(crate) fn has_retained_virtual_list_host_state(&self, element: GlobalElementId) -> bool {
        self.retained_virtual_list_host_state.contains(element)
    }

    #[cfg(test)]
    pub(crate) fn retained_virtual_list_host_state(
        &self,
        element: GlobalElementId,
    ) -> Option<&crate::windowed_surface_host::RetainedVirtualListHostState> {
        self.retained_virtual_list_host_state.get(element)
    }

    pub(crate) fn with_scroll_state<R>(
        &mut self,
        element: GlobalElementId,
        f: impl FnOnce(&mut crate::scroll::ScrollState) -> R,
    ) -> R {
        let membership = KernelStateMembership::Scroll(element);
        self.record_kernel_state_membership(membership);
        self.scroll_state
            .with_mut(element, crate::scroll::ScrollState::default, f)
    }

    pub(crate) fn scroll_handle(
        &self,
        element: GlobalElementId,
    ) -> Option<&crate::scroll::ScrollHandle> {
        self.scroll_state
            .get(element)
            .map(|state| &state.scroll_handle)
    }

    pub(crate) fn scroll_offset(&self, element: GlobalElementId) -> Option<fret_core::Point> {
        self.scroll_handle(element).map(|handle| handle.offset())
    }

    pub(crate) fn apply_publication_scroll_offset(
        &mut self,
        element: GlobalElementId,
        offset: fret_core::Point,
    ) -> bool {
        let Some(state) = self.scroll_state.get_mut(element) else {
            return false;
        };
        state.scroll_handle.set_offset_internal(offset);
        true
    }

    pub(crate) fn with_scrollbar_state<R>(
        &mut self,
        element: GlobalElementId,
        f: impl FnOnce(&mut crate::element::ScrollbarState) -> R,
    ) -> R {
        let membership = KernelStateMembership::Scrollbar(element);
        self.record_kernel_state_membership(membership);
        self.scrollbar_state
            .with_mut(element, crate::element::ScrollbarState::default, f)
    }

    #[cfg(any(test, feature = "diagnostics"))]
    pub(crate) fn selectable_text_state(
        &self,
        element: GlobalElementId,
    ) -> Option<&crate::element::SelectableTextState> {
        self.selectable_text_state.get(element)
    }

    fn touch_kernel_state(&mut self, membership: KernelStateMembership) -> bool {
        match membership {
            KernelStateMembership::SelectableText(element) => {
                self.selectable_text_state.touch(element)
            }
            KernelStateMembership::VirtualList(element) => self.virtual_list_state.touch(element),
            KernelStateMembership::RetainedVirtualListHost(element) => {
                self.retained_virtual_list_host_state.touch(element)
            }
            KernelStateMembership::Scroll(element) => self.scroll_state.touch(element),
            KernelStateMembership::Scrollbar(element) => self.scrollbar_state.touch(element),
        }
    }

    fn record_kernel_state_membership(&mut self, membership: KernelStateMembership) {
        self.view_cache_build_boundaries
            .record_kernel_state_membership(membership);
        self.retained_subtree_boundaries
            .record_kernel_state_membership(membership);
    }

    fn take_state_box(&mut self, key: &ElementStateKey) -> Option<Box<dyn Any>> {
        if let Some(v) = self.next_state.remove(key) {
            return Some(v.into_inner());
        }
        if let Some(v) = self.rendered_state.remove(key) {
            return Some(v.into_inner());
        }
        None
    }

    fn insert_state_box(&mut self, key: ElementStateKey, value: Box<dyn Any>) {
        self.next_state.insert(key, LegacyTypedValue::new(value));
    }

    #[cfg(test)]
    pub(super) fn insert_test_state_box(
        &mut self,
        element: GlobalElementId,
        kind: LegacyGlobalId,
        value: Box<dyn Any>,
    ) {
        self.insert_state_box(ElementStateKey::new(element, kind), value);
    }

    pub(crate) fn with_state_mut<S: Any, R>(
        &mut self,
        element: GlobalElementId,
        kind: LegacyGlobalId,
        init: impl FnOnce() -> S,
        f: impl FnOnce(&mut S) -> R,
    ) -> R {
        struct StateBoxGuard<'a> {
            window_state: &'a mut WindowElementState,
            key: ElementStateKey,
            value: Option<Box<dyn Any>>,
        }

        impl Drop for StateBoxGuard<'_> {
            fn drop(&mut self) {
                let Some(value) = self.value.take() else {
                    return;
                };
                self.window_state.insert_state_box(self.key, value);
            }
        }

        let key = ElementStateKey::new(element, kind);
        self.record_state_key_access(key);

        let mut init = Some(init);
        let value = self.take_state_box(&key).unwrap_or_else(|| {
            let init = init.take().expect("init is available");
            Box::new(init())
        });
        let mut guard = StateBoxGuard {
            window_state: self,
            key,
            value: Some(value),
        };

        let state = match guard
            .value
            .as_deref_mut()
            .expect("guard has a value")
            .downcast_mut::<S>()
        {
            Some(state) => state,
            None => {
                if crate::strict_runtime::strict_runtime_enabled() {
                    panic!(
                        "element state type mismatch: element={:?}, expected={}",
                        element,
                        std::any::type_name::<S>()
                    );
                }

                #[cfg(debug_assertions)]
                {
                    eprintln!(
                        "element state type mismatch: element={:?}, expected={}; dropping corrupt state and re-initializing",
                        element,
                        std::any::type_name::<S>()
                    );
                }

                let init = init.take().expect("init is available");
                guard.value = Some(Box::new(init()));
                guard
                    .value
                    .as_deref_mut()
                    .expect("guard has a value")
                    .downcast_mut::<S>()
                    .expect("re-initialized state has the expected type")
            }
        };

        f(state)
    }

    pub(crate) fn try_with_state_mut<S: Any, R>(
        &mut self,
        element: GlobalElementId,
        kind: LegacyGlobalId,
        f: impl FnOnce(&mut S) -> R,
    ) -> Option<R> {
        struct StateBoxGuard<'a> {
            window_state: &'a mut WindowElementState,
            key: ElementStateKey,
            value: Option<Box<dyn Any>>,
        }

        impl Drop for StateBoxGuard<'_> {
            fn drop(&mut self) {
                let Some(value) = self.value.take() else {
                    return;
                };
                self.window_state.insert_state_box(self.key, value);
            }
        }

        let key = ElementStateKey::new(element, kind);
        let value = self.take_state_box(&key)?;
        self.record_state_key_access(key);
        let mut guard = StateBoxGuard {
            window_state: self,
            key,
            value: Some(value),
        };

        let state = match guard
            .value
            .as_deref_mut()
            .expect("guard has a value")
            .downcast_mut::<S>()
        {
            Some(state) => state,
            None => {
                if crate::strict_runtime::strict_runtime_enabled() {
                    panic!(
                        "element state type mismatch: element={:?}, expected={}",
                        element,
                        std::any::type_name::<S>()
                    );
                }

                #[cfg(debug_assertions)]
                {
                    eprintln!(
                        "element state type mismatch: element={:?}, expected={}; dropping corrupt state",
                        element,
                        std::any::type_name::<S>()
                    );
                }

                guard.value = None;
                return None;
            }
        };

        Some(f(state))
    }

    pub(crate) fn mark_retained_virtual_list_needs_reconcile(
        &mut self,
        element: GlobalElementId,
        kind: crate::tree::UiDebugRetainedVirtualListReconcileKind,
    ) {
        self.pending_retained_virtual_list_reconciles
            .entry(element)
            .and_modify(|existing| {
                // "Escape" is correctness-critical; if both are scheduled in the same tick, keep the
                // stronger reason so downstream diagnostics/gates remain explainable.
                if *existing == crate::tree::UiDebugRetainedVirtualListReconcileKind::Prefetch
                    && kind == crate::tree::UiDebugRetainedVirtualListReconcileKind::Escape
                {
                    *existing = kind;
                }
            })
            .or_insert(kind);
    }

    pub(crate) fn take_retained_virtual_list_reconciles(
        &mut self,
    ) -> Vec<(
        GlobalElementId,
        crate::tree::UiDebugRetainedVirtualListReconcileKind,
    )> {
        self.pending_retained_virtual_list_reconciles
            .drain()
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn test_schedule_retained_virtual_list_dual_seed_fault(
        &mut self,
        element: GlobalElementId,
    ) {
        assert!(
            self.retained_virtual_list_dual_seed_fault.is_none(),
            "a retained virtual-list dual-seed fault is already scheduled"
        );
        self.retained_virtual_list_dual_seed_fault = Some(element);
    }

    #[cfg(test)]
    pub(crate) fn test_consume_retained_virtual_list_dual_seed_fault(
        &mut self,
        element: GlobalElementId,
    ) -> Option<NodeId> {
        if self.retained_virtual_list_dual_seed_fault != Some(element) {
            return None;
        }
        self.retained_virtual_list_dual_seed_fault = None;
        Some(
            self.nodes
                .remove(&element)
                .unwrap_or_else(|| {
                    panic!(
                        "scheduled retained virtual-list dual-seed fault has no NodeEntry: {element:?}"
                    )
                })
                .node,
        )
    }

    fn record_state_key_access(&mut self, key: ElementStateKey) {
        // Nested view-cache correctness: when entering a child view-cache scope, parent cache
        // roots still need to keep the child's state alive if the parent reuses without
        // re-rendering that subtree.
        self.view_cache_build_boundaries
            .record_state_access(ElementStateAccess {
                key,
                owner: key.element,
                kind: ElementStateAccessKind::ElementIdentity,
            });
    }

    fn record_element_context_state_access(
        &mut self,
        key: ElementStateKey,
        owner: GlobalElementId,
        kind: ElementStateAccessKind,
    ) {
        let access = ElementStateAccess { key, owner, kind };
        self.view_cache_build_boundaries.record_state_access(access);
        self.retained_subtree_boundaries
            .record_state_key_access(access);
    }

    pub(super) fn record_element_identity_state_access(
        &mut self,
        element: GlobalElementId,
        state_kind: LegacyGlobalId,
        owner: GlobalElementId,
    ) {
        self.record_element_context_state_access(
            ElementStateKey::new(element, state_kind),
            owner,
            ElementStateAccessKind::ElementIdentity,
        );
    }

    pub(super) fn record_owner_scoped_slot_state_access(
        &mut self,
        element: GlobalElementId,
        state_kind: LegacyGlobalId,
        owner: GlobalElementId,
    ) {
        self.record_element_context_state_access(
            ElementStateKey::new(element, state_kind),
            owner,
            ElementStateAccessKind::OwnerScopedSlot,
        );
    }

    pub(super) fn record_retained_authoring_identity(
        &mut self,
        identity: GlobalElementId,
        parent: GlobalElementId,
    ) {
        self.view_cache_build_boundaries
            .record_authoring_identity_edge(identity, parent);
        self.retained_subtree_boundaries
            .record_authoring_identity(identity, parent);
    }

    pub(super) fn begin_view_cache_scope(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries.begin_scope(root);
    }

    pub(super) fn end_view_cache_scope(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries.end_scope(root);
    }

    pub(super) fn begin_retained_subtree_scope(&mut self, root: GlobalElementId) {
        self.retained_subtree_boundaries.begin_scope(root);
    }

    pub(super) fn end_retained_subtree_scope(&mut self, root: GlobalElementId) {
        self.retained_subtree_boundaries.end_scope(root);
    }

    pub(super) fn declare_retained_subtree_boundary(
        &mut self,
        element: GlobalElementId,
        boundary: GlobalElementId,
    ) {
        self.retained_subtree_boundaries.declare(element, boundary);
    }

    pub(crate) fn admit_declared_retained_subtree_boundary(&mut self, element: GlobalElementId) {
        self.retained_subtree_boundaries.admit_if_declared(element);
    }

    pub(crate) fn touch_retained_subtree_boundary_if_recorded(
        &mut self,
        element: GlobalElementId,
    ) -> Option<GlobalElementId> {
        self.retained_subtree_boundaries.touch(element)
    }

    pub(crate) fn forget_retained_subtree_boundary(&mut self, element: GlobalElementId) {
        let _ = self.retained_subtree_boundaries.remove(element);
    }

    pub(crate) fn touch_observed_models_for_element_if_recorded(
        &mut self,
        element: GlobalElementId,
    ) {
        if self.observed_models_next.contains_key(&element) {
            return;
        }
        let Some(list) = self.observed_models_rendered.get(&element) else {
            return;
        };
        let list = list.clone();
        self.observed_models_next.insert(element, list);
        self.record_observed_deps_presence(element);
    }

    pub(crate) fn touch_observed_globals_for_element_if_recorded(
        &mut self,
        element: GlobalElementId,
    ) {
        if self.observed_globals_next.contains_key(&element) {
            return;
        }
        let Some(list) = self.observed_globals_rendered.get(&element) else {
            return;
        };
        let list = list.clone();
        self.observed_globals_next.insert(element, list);
        self.record_observed_deps_presence(element);
    }

    pub(super) fn record_observed_deps_presence(&mut self, element: GlobalElementId) {
        self.observed_deps_next.insert(element);
    }

    pub(crate) fn with_observed_deps_for_element<R>(
        &self,
        element: GlobalElementId,
        f: impl FnOnce(&[(ModelId, Invalidation)], &[(LegacyGlobalId, Invalidation)]) -> R,
    ) -> R {
        if !self.observed_deps_next.contains(&element)
            && !self.observed_deps_rendered.contains(&element)
        {
            return f(&[], &[]);
        }

        let models = self
            .observed_models_next
            .get(&element)
            .or_else(|| self.observed_models_rendered.get(&element))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let globals = self
            .observed_globals_next
            .get(&element)
            .or_else(|| self.observed_globals_rendered.get(&element))
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        f(models, globals)
    }

    pub(crate) fn observed_deps_presence_copy_into(&self, out: &mut HashSet<GlobalElementId>) {
        out.clear();
        let required = self
            .observed_deps_rendered
            .len()
            .saturating_add(self.observed_deps_next.len());
        out.reserve(required);
        out.extend(self.observed_deps_rendered.iter().copied());
        out.extend(self.observed_deps_next.iter().copied());
    }

    pub(crate) fn touch_observed_layout_queries_for_element_if_recorded(
        &mut self,
        element: GlobalElementId,
    ) {
        if self.observed_layout_queries_next.contains_key(&element) {
            return;
        }
        let Some(list) = self.observed_layout_queries_rendered.get(&element) else {
            return;
        };
        self.observed_layout_queries_next
            .insert(element, list.clone());
    }

    pub(crate) fn touch_observed_environment_for_element_if_recorded(
        &mut self,
        element: GlobalElementId,
    ) {
        if self.observed_environment_next.contains_key(&element) {
            return;
        }
        let Some(list) = self.observed_environment_rendered.get(&element) else {
            return;
        };
        self.observed_environment_next.insert(element, list.clone());
    }

    pub(crate) fn mark_view_cache_reuse_root(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries.mark_reuse_root(root);
    }

    pub(crate) fn mark_prunable_view_cache_reuse_root(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries
            .mark_prunable_reuse_root(root);
    }

    pub(crate) fn should_reuse_view_cache_root(&self, root: GlobalElementId) -> bool {
        self.view_cache_build_boundaries.should_reuse_root(root)
    }

    pub(crate) fn view_cache_reuse_roots(&self) -> impl Iterator<Item = GlobalElementId> + '_ {
        self.view_cache_build_boundaries.reuse_roots()
    }

    pub(crate) fn current_view_cache_root(&self) -> Option<GlobalElementId> {
        self.view_cache_build_boundaries.current_root()
    }

    pub(crate) fn request_notify_for_animation_frame(&mut self, root: GlobalElementId) {
        self.raf_notify_roots.insert(root);
        #[cfg(feature = "diagnostics")]
        self.raf_notify_roots_debug.insert(root);
    }

    pub(crate) fn take_notify_for_animation_frame(&mut self) -> Vec<GlobalElementId> {
        if self.raf_notify_roots.is_empty() {
            return Vec::new();
        }
        let out: Vec<GlobalElementId> = self.raf_notify_roots.iter().copied().collect();
        self.raf_notify_roots.clear();
        out
    }

    pub(crate) fn view_cache_key_matches_and_touch(
        &mut self,
        root: GlobalElementId,
        key: u64,
    ) -> bool {
        self.view_cache_build_boundaries
            .key_matches_and_touch(root, key)
    }

    pub(crate) fn set_view_cache_key(&mut self, root: GlobalElementId, key: u64) {
        self.view_cache_build_boundaries.set_key(root, key);
    }

    pub(crate) fn touch_view_cache_key_if_recorded(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries.touch_cache_key(root);
    }

    pub(crate) fn record_view_cache_key_mismatch(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries.record_key_mismatch(root);
    }

    pub(crate) fn view_cache_key_mismatch(&self, root: GlobalElementId) -> bool {
        self.view_cache_build_boundaries.key_mismatch(root)
    }

    fn touch_state_key(&mut self, key: ElementStateKey) {
        let Some(value) = self.take_state_box(&key) else {
            return;
        };
        self.insert_state_box(key, value);
    }

    pub(crate) fn touch_paint_cache_replay_state_for_element(&mut self, element: GlobalElementId) {
        for membership in [
            KernelStateMembership::SelectableText(element),
            KernelStateMembership::Scrollbar(element),
        ] {
            if self.touch_kernel_state(membership) {
                self.record_kernel_state_membership(membership);
            }
        }
    }

    fn touch_view_cache_legacy_state_if_recorded(&mut self, root: GlobalElementId) {
        let Some(accesses) = self
            .view_cache_build_boundaries
            .rendered_state_accesses(root)
            .cloned()
        else {
            return;
        };
        for &access in &accesses {
            self.retained_subtree_boundaries
                .record_state_key_access(access);
            self.touch_state_key(access.key);
        }
        self.view_cache_build_boundaries
            .set_next_state_accesses(root, accesses);
    }

    fn inherit_view_cache_kernel_state_if_recorded(&mut self, root: GlobalElementId) {
        let Some(memberships) = self
            .view_cache_build_boundaries
            .inherit_rendered_kernel_state_memberships(root)
        else {
            return;
        };
        for membership in memberships {
            self.retained_subtree_boundaries
                .record_kernel_state_membership(membership);
        }
    }

    fn touch_view_cache_kernel_state_if_recorded(&mut self, root: GlobalElementId) {
        let Some(mut memberships) = self
            .view_cache_build_boundaries
            .next_kernel_state_memberships(root)
            .cloned()
        else {
            return;
        };
        memberships.retain(|membership| self.touch_kernel_state(*membership));
        self.view_cache_build_boundaries
            .set_next_kernel_state_memberships(root, memberships);
    }

    pub(crate) fn inherit_view_cache_state_if_recorded(&mut self, root: GlobalElementId) {
        self.touch_view_cache_legacy_state_if_recorded(root);
        self.inherit_view_cache_kernel_state_if_recorded(root);
    }

    pub(super) fn record_retained_view_cache_authoring_identities_if_recorded(
        &mut self,
        root: GlobalElementId,
    ) {
        let Some(identities) = self
            .view_cache_build_boundaries
            .rendered_authoring_identities(root)
            .cloned()
        else {
            return;
        };
        for identity in identities {
            self.retained_subtree_boundaries
                .record_authoring_identity(identity, root);
        }
    }

    pub(crate) fn touch_view_cache_layout_query_regions_if_recorded(
        &mut self,
        root: GlobalElementId,
    ) {
        let Some(mut regions) = self
            .view_cache_build_boundaries
            .take_rendered_layout_query_regions(root)
        else {
            return;
        };
        regions.retain(|&region| self.layout_query_regions.touch(region));
        self.view_cache_build_boundaries
            .set_next_layout_query_regions(root, regions);
    }

    pub(crate) fn touch_view_cache_authoring_identities_if_recorded(
        &mut self,
        root: GlobalElementId,
    ) {
        let Some(identities) = self
            .view_cache_build_boundaries
            .rendered_authoring_identities(root)
            .cloned()
        else {
            return;
        };
        for &identity in &identities {
            self.authoring_identities_current_frame.insert(identity);
            #[cfg(feature = "diagnostics")]
            self.touch_debug_identity_for_element(self.prepared_frame, identity);
        }
        self.view_cache_build_boundaries
            .set_next_authoring_identities(root, identities);
    }

    #[cfg(test)]
    pub(crate) fn record_view_cache_subtree_elements(
        &mut self,
        root: GlobalElementId,
        elements: Vec<GlobalElementId>,
    ) {
        self.view_cache_build_boundaries
            .record_subtree_elements(root, elements);
    }

    pub(crate) fn record_view_cache_subtree_membership(
        &mut self,
        root: GlobalElementId,
        elements: Vec<GlobalElementId>,
        layout_query_regions: Vec<GlobalElementId>,
    ) {
        let regions = layout_query_regions
            .into_iter()
            .map(LayoutQueryRegionId::from)
            .collect();
        self.view_cache_build_boundaries
            .record_exact_subtree_membership(root, elements, regions);
    }

    pub(crate) fn record_retained_subtree_membership(
        &mut self,
        boundary: GlobalElementId,
        elements: Vec<GlobalElementId>,
        layout_query_regions: Vec<GlobalElementId>,
    ) {
        let regions = layout_query_regions
            .into_iter()
            .map(LayoutQueryRegionId::from)
            .collect();
        self.retained_subtree_boundaries
            .record_exact_subtree_membership(boundary, elements, regions);
    }

    pub(crate) fn replace_view_cache_subtree_membership_from_frame(
        &mut self,
        root: GlobalElementId,
        elements: Vec<GlobalElementId>,
        layout_query_regions: Vec<(GlobalElementId, Option<Arc<str>>)>,
    ) {
        let mut regions = Vec::with_capacity(layout_query_regions.len());
        for (element, name) in layout_query_regions {
            self.layout_query_regions.register(element.into(), name);
            regions.push(element);
        }
        self.record_view_cache_subtree_membership(root, elements, regions);
    }

    pub(super) fn extend_view_cache_layout_query_regions_for_root(
        &self,
        root: GlobalElementId,
        out: &mut Vec<GlobalElementId>,
    ) {
        let Some(regions) = self
            .view_cache_build_boundaries
            .layout_query_regions_for_root(root)
        else {
            return;
        };
        out.extend(regions.iter().copied().map(GlobalElementId::from));
    }

    #[cfg(test)]
    pub(crate) fn view_cache_layout_query_regions_for_root(
        &self,
        root: GlobalElementId,
    ) -> Option<Vec<GlobalElementId>> {
        self.view_cache_build_boundaries
            .layout_query_regions_for_root(root)
            .map(|regions| regions.iter().copied().map(GlobalElementId::from).collect())
    }

    pub(crate) fn forget_view_cache_subtree_elements(&mut self, root: GlobalElementId) {
        self.view_cache_build_boundaries
            .forget_subtree_elements(root);
    }

    fn resolve_view_cache_subtree_elements_if_recorded(
        &mut self,
        root: GlobalElementId,
        frame_id: FrameId,
        root_id: GlobalElementId,
        reject_missing_members: bool,
        mut resolve_live_attached_node: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) -> Option<Vec<ResolvedViewCacheMember>> {
        let Some(elements) = self
            .view_cache_build_boundaries
            .elements_for_root(root)
            .map(<[GlobalElementId]>::to_vec)
        else {
            return None;
        };

        let mut authoritative_nodes: Vec<(GlobalElementId, NodeId, GlobalElementId)> =
            Vec::with_capacity(elements.len());
        let mut authoritative_elements: Vec<GlobalElementId> = Vec::with_capacity(elements.len());
        let mut resolved_members = Vec::with_capacity(elements.len());
        for &element in &elements {
            let seeded_entry = self.nodes.get(&element).copied();
            let Some(node) =
                resolve_live_attached_node(element, seeded_entry.map(|entry| entry.node))
            else {
                if reject_missing_members {
                    self.view_cache_build_boundaries
                        .forget_subtree_elements(root);
                    return None;
                }
                continue;
            };
            let owner_root = seeded_entry.map(|entry| entry.root).unwrap_or(root_id);
            authoritative_elements.push(element);
            authoritative_nodes.push((element, node, owner_root));
            resolved_members.push(ResolvedViewCacheMember { element, node });
        }

        if !authoritative_elements.contains(&root) {
            self.view_cache_build_boundaries
                .forget_subtree_elements(root);
            return None;
        }

        self.view_cache_build_boundaries
            .record_subtree_elements(root, authoritative_elements);

        for (element, node, owner_root) in authoritative_nodes {
            // Touching a retained subtree must not reassign cross-root ownership (ADR 0176).
            // If the element is already owned by a different root, keep the original owner and
            // rely on diagnostics to flag the mismatch rather than "repairing" it implicitly.
            if owner_root == root_id {
                // Fast path: expected owner.
            }
            self.nodes.insert(
                element,
                NodeEntry {
                    node,
                    last_seen_frame: frame_id,
                    root: owner_root,
                },
            );

            #[cfg(feature = "diagnostics")]
            self.touch_debug_identity_for_element(frame_id, element);
        }

        Some(resolved_members)
    }

    #[cfg(test)]
    fn touch_view_cache_subtree_elements_if_recorded(
        &mut self,
        root: GlobalElementId,
        frame_id: FrameId,
        root_id: GlobalElementId,
        resolve_live_attached_node: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) -> bool {
        self.resolve_view_cache_subtree_elements_if_recorded(
            root,
            frame_id,
            root_id,
            false,
            resolve_live_attached_node,
        )
        .is_some()
    }

    pub(crate) fn resolve_view_cache_subtree_and_touch_kernel_state_if_recorded(
        &mut self,
        root: GlobalElementId,
        frame_id: FrameId,
        root_id: GlobalElementId,
        resolve_live_attached_node: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) -> Option<Vec<ResolvedViewCacheMember>> {
        let reject_missing_members = !self
            .view_cache_build_boundaries
            .reuse_root_allows_membership_pruning(root);
        let resolved = self.resolve_view_cache_subtree_elements_if_recorded(
            root,
            frame_id,
            root_id,
            reject_missing_members,
            resolve_live_attached_node,
        );
        if resolved.is_some() {
            self.touch_view_cache_kernel_state_if_recorded(root);
        } else {
            self.view_cache_build_boundaries
                .set_next_kernel_state_memberships(root, HashSet::new());
        }
        resolved
    }

    pub(crate) fn revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
        &mut self,
        root: GlobalElementId,
        frame_id: FrameId,
        root_id: GlobalElementId,
        resolve_live_attached_node: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) -> bool {
        let resolved = self.resolve_view_cache_subtree_elements_if_recorded(
            root,
            frame_id,
            root_id,
            false,
            resolve_live_attached_node,
        );
        if resolved.is_some() {
            self.touch_view_cache_kernel_state_if_recorded(root);
        } else {
            self.view_cache_build_boundaries
                .set_next_kernel_state_memberships(root, HashSet::new());
        }
        resolved.is_some()
    }

    pub(crate) fn touch_retained_subtree_products_if_recorded(
        &mut self,
        boundary: GlobalElementId,
        frame_id: FrameId,
        root_id: GlobalElementId,
        mut resolve_reusable_node: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) -> bool {
        if self.retained_subtree_boundaries.has_next_product(boundary) {
            return true;
        }

        let Some(mut product) = self
            .retained_subtree_boundaries
            .take_rendered_product(boundary)
        else {
            return false;
        };

        let mut authoritative_nodes = Vec::with_capacity(product.elements.len());
        let mut authoritative_elements = Vec::with_capacity(product.elements.len());
        for element in std::mem::take(&mut product.elements) {
            let seeded_entry = self.nodes.get(&element).copied();
            let Some(node) = resolve_reusable_node(element, seeded_entry.map(|entry| entry.node))
            else {
                continue;
            };
            let owner_root = seeded_entry.map(|entry| entry.root).unwrap_or(root_id);
            authoritative_elements.push(element);
            authoritative_nodes.push((element, node, owner_root));
        }
        let accepted: HashSet<GlobalElementId> = authoritative_elements.iter().copied().collect();
        product.retain_products_for_elements(boundary, &accepted);
        product.layout_query_regions.retain(|&region| {
            accepted.contains(&GlobalElementId::from(region))
                && self.layout_query_regions.touch(region)
        });
        product.elements = authoritative_elements;

        for access in product.state_accesses.iter().copied() {
            self.touch_state_key(access.key);
        }
        product
            .kernel_state_memberships
            .retain(|membership| self.touch_kernel_state(*membership));
        for edge in product.identity_edges.iter().copied() {
            self.authoring_identities_current_frame
                .insert(edge.identity);
            #[cfg(feature = "diagnostics")]
            self.touch_debug_identity_for_element(frame_id, edge.identity);
        }
        self.retained_subtree_boundaries
            .set_next_product(boundary, product);

        for (element, node, owner_root) in authoritative_nodes {
            self.nodes.insert(
                element,
                NodeEntry {
                    node,
                    last_seen_frame: frame_id,
                    root: owner_root,
                },
            );
            #[cfg(feature = "diagnostics")]
            self.touch_debug_identity_for_element(frame_id, element);
        }

        true
    }

    pub(crate) fn view_cache_elements_for_root(
        &self,
        root: GlobalElementId,
    ) -> Option<&[GlobalElementId]> {
        self.view_cache_build_boundaries.elements_for_root(root)
    }

    pub(crate) fn view_cache_has_recorded_subtree_membership(&self, root: GlobalElementId) -> bool {
        self.view_cache_build_boundaries
            .has_recorded_subtree_membership(root)
    }

    #[cfg(test)]
    pub(crate) fn retained_subtree_elements_for_boundary(
        &self,
        boundary: GlobalElementId,
    ) -> Option<&[GlobalElementId]> {
        self.retained_subtree_boundaries
            .elements_for_boundary(boundary)
    }

    #[cfg(test)]
    pub(crate) fn retained_subtree_has_state_access(
        &self,
        boundary: GlobalElementId,
        element: GlobalElementId,
        kind: LegacyGlobalId,
    ) -> bool {
        self.retained_subtree_boundaries
            .contains_state_access(boundary, ElementStateKey::new(element, kind))
    }

    pub(crate) fn active_text_selection(&self) -> Option<ActiveTextSelection> {
        self.active_text_selection
    }

    pub(crate) fn set_active_text_selection(&mut self, selection: Option<ActiveTextSelection>) {
        self.active_text_selection = selection;
    }

    pub(crate) fn node_entry(&self, id: GlobalElementId) -> Option<NodeEntry> {
        self.nodes.get(&id).copied()
    }

    pub(crate) fn for_each_observed_model_for_invalidation(
        &self,
        frame_id: FrameId,
        mut f: impl FnMut(GlobalElementId, &Vec<(ModelId, Invalidation)>),
    ) {
        if self.prepared_frame != frame_id {
            for (&element, observations) in &self.observed_models_next {
                f(element, observations);
            }
            return;
        }

        for (&element, observations) in &self.observed_models_rendered {
            if self.observed_models_next.contains_key(&element) {
                continue;
            }
            f(element, observations);
        }
        for (&element, observations) in &self.observed_models_next {
            f(element, observations);
        }
    }

    pub(crate) fn for_each_observed_global_for_invalidation(
        &self,
        frame_id: FrameId,
        mut f: impl FnMut(GlobalElementId, &Vec<(LegacyGlobalId, Invalidation)>),
    ) {
        if self.prepared_frame != frame_id {
            for (&element, observations) in &self.observed_globals_next {
                f(element, observations);
            }
            return;
        }

        for (&element, observations) in &self.observed_globals_rendered {
            if self.observed_globals_next.contains_key(&element) {
                continue;
            }
            f(element, observations);
        }
        for (&element, observations) in &self.observed_globals_next {
            f(element, observations);
        }
    }

    pub(crate) fn element_for_node(&self, node: NodeId) -> Option<GlobalElementId> {
        self.nodes
            .iter()
            .find_map(|(&element, entry)| (entry.node == node).then_some(element))
    }

    #[track_caller]
    pub(crate) fn set_node_entry(&mut self, id: GlobalElementId, entry: NodeEntry) {
        #[cfg(feature = "diagnostics")]
        if let Some(prev) = self.nodes.get(&id)
            && prev.root != entry.root
        {
            let location = std::panic::Location::caller();
            self.debug_node_entry_root_overwrites
                .push(NodeEntryRootOverwrite {
                    frame_id: entry.last_seen_frame,
                    element: id,
                    old_root: prev.root,
                    new_root: entry.root,
                    old_node: prev.node,
                    new_node: entry.node,
                    file: StdArc::<str>::from(location.file()),
                    line: location.line(),
                    column: location.column(),
                });
            const MAX_RECORDS: usize = 256;
            if self.debug_node_entry_root_overwrites.len() > MAX_RECORDS {
                let drain = self.debug_node_entry_root_overwrites.len() - MAX_RECORDS;
                self.debug_node_entry_root_overwrites.drain(0..drain);
            }
        }
        #[cfg(any(test, feature = "diagnostics"))]
        if self.strict_ownership
            && let Some(prev) = self.nodes.get(&id)
        {
            assert_eq!(
                prev.root, entry.root,
                "ownership root overwrite detected for element {id:?}: old_root={:?} new_root={:?} (cross-root reparenting must be explicit; see ADR 0176)",
                prev.root, entry.root
            );
        }
        self.nodes.insert(id, entry);
    }

    pub(crate) fn retain_nodes(&mut self, f: impl FnMut(&GlobalElementId, &mut NodeEntry) -> bool) {
        self.nodes.retain(f);
        self.prev_effective_opacity
            .retain(|element, _| self.nodes.contains_key(element));
        self.cur_effective_opacity
            .retain(|element, _| self.nodes.contains_key(element));
        if let Some(selection) = self.active_text_selection
            && !self.nodes.contains_key(&selection.element)
        {
            self.active_text_selection = None;
        }
    }

    pub(crate) fn clear_stale_interaction_targets_for_frame(&mut self, frame_id: FrameId) {
        let is_live_this_frame = |id: GlobalElementId| {
            self.nodes
                .get(&id)
                .is_some_and(|entry| entry.last_seen_frame == frame_id)
        };

        if let Some(id) = self.hovered_pressable
            && !is_live_this_frame(id)
        {
            self.hovered_pressable = None;
            self.hovered_pressable_node = None;
        }
        if let Some(id) = self.hovered_pressable_raw
            && !is_live_this_frame(id)
        {
            self.hovered_pressable_raw = None;
            self.hovered_pressable_raw_node = None;
        }
        if let Some(id) = self.hovered_pressable_raw_below_barrier
            && !is_live_this_frame(id)
        {
            self.hovered_pressable_raw_below_barrier = None;
            self.hovered_pressable_raw_below_barrier_node = None;
        }
        if let Some(id) = self.pressed_pressable
            && !is_live_this_frame(id)
        {
            self.pressed_pressable = None;
            self.pressed_pressable_node = None;
        }
        if let Some(id) = self.hovered_hover_region
            && !is_live_this_frame(id)
        {
            self.hovered_hover_region = None;
            self.hovered_hover_region_node = None;
        }
    }

    pub(crate) fn clear_pressed_pressable_for_node(&mut self, node: NodeId) {
        if self.pressed_pressable_node == Some(node) {
            self.pressed_pressable = None;
            self.pressed_pressable_node = None;
        }
    }

    pub(crate) fn sync_interaction_target_nodes(
        &mut self,
        mut resolve: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) {
        let hovered_pressable = self.hovered_pressable;
        self.hovered_pressable_node = hovered_pressable.and_then(|element| {
            resolve(
                element,
                self.hovered_pressable_node
                    .or_else(|| self.node_entry(element).map(|entry| entry.node)),
            )
        });

        let hovered_pressable_raw = self.hovered_pressable_raw;
        self.hovered_pressable_raw_node = hovered_pressable_raw.and_then(|element| {
            resolve(
                element,
                self.hovered_pressable_raw_node
                    .or_else(|| self.node_entry(element).map(|entry| entry.node)),
            )
        });

        let hovered_pressable_raw_below_barrier = self.hovered_pressable_raw_below_barrier;
        self.hovered_pressable_raw_below_barrier_node = hovered_pressable_raw_below_barrier
            .and_then(|element| {
                resolve(
                    element,
                    self.hovered_pressable_raw_below_barrier_node
                        .or_else(|| self.node_entry(element).map(|entry| entry.node)),
                )
            });

        let pressed_pressable = self.pressed_pressable;
        self.pressed_pressable_node = pressed_pressable.and_then(|element| {
            resolve(
                element,
                self.pressed_pressable_node
                    .or_else(|| self.node_entry(element).map(|entry| entry.node)),
            )
        });

        let hovered_hover_region = self.hovered_hover_region;
        self.hovered_hover_region_node = hovered_hover_region.and_then(|element| {
            resolve(
                element,
                self.hovered_hover_region_node
                    .or_else(|| self.node_entry(element).map(|entry| entry.node)),
            )
        });
    }

    pub(crate) fn sync_active_text_selection_node(
        &mut self,
        mut resolve: impl FnMut(GlobalElementId, Option<NodeId>) -> Option<NodeId>,
    ) {
        let Some(mut selection) = self.active_text_selection else {
            return;
        };

        let Some(node) = resolve(
            selection.element,
            Some(selection.node)
                .or_else(|| self.node_entry(selection.element).map(|entry| entry.node)),
        ) else {
            self.active_text_selection = None;
            return;
        };

        selection.node = node;
        if let Some(root) = self.node_entry(selection.element).map(|entry| entry.root) {
            selection.root = root;
        }
        self.active_text_selection = Some(selection);
    }

    pub(crate) fn set_root_bounds(&mut self, root: GlobalElementId, bounds: Rect) {
        self.root_bounds.insert(root, bounds);
    }

    pub(crate) fn root_bounds(&self, root: GlobalElementId) -> Option<Rect> {
        self.root_bounds.get(&root).copied()
    }

    pub(crate) fn replace_element_root_bounds(
        &mut self,
        entries: impl IntoIterator<Item = (GlobalElementId, NodeId, NodeId, Rect)>,
    ) {
        self.element_root_bounds.clear();
        self.element_root_bounds.extend(entries.into_iter().map(
            |(element, root, owner, bounds)| {
                (
                    element,
                    ElementRootBounds {
                        root,
                        owner,
                        bounds,
                    },
                )
            },
        ));
    }

    pub(crate) fn element_root_bounds(&self, element: GlobalElementId) -> Option<Rect> {
        self.element_root_bounds
            .get(&element)
            .map(|entry| entry.bounds)
    }

    pub(crate) fn element_root_bounds_copy_into(
        &self,
        out: &mut Vec<(GlobalElementId, NodeId, NodeId, Rect)>,
    ) {
        out.clear();
        if out.capacity() < self.element_root_bounds.len() {
            out.reserve(self.element_root_bounds.len() - out.capacity());
        }
        out.extend(
            self.element_root_bounds
                .iter()
                .map(|(&element, entry)| (element, entry.root, entry.owner, entry.bounds)),
        );
    }

    pub(crate) fn record_bounds(&mut self, element: GlobalElementId, bounds: Rect) {
        self.cur_bounds.insert(element, bounds);
        self.layout_query_regions.record_size_change(
            element.into(),
            self.prev_bounds.get(&element).copied(),
            bounds,
        );
    }

    pub(crate) fn element_nodes_copy_into(&self, out: &mut Vec<(GlobalElementId, NodeId)>) {
        out.clear();
        if out.capacity() < self.nodes.len() {
            out.reserve(self.nodes.len() - out.capacity());
        }
        out.extend(
            self.nodes
                .iter()
                .map(|(&element, entry)| (element, entry.node)),
        );
    }

    pub(crate) fn last_bounds(&self, element: GlobalElementId) -> Option<Rect> {
        self.prev_bounds.get(&element).copied()
    }

    pub(crate) fn current_bounds(&self, element: GlobalElementId) -> Option<Rect> {
        self.cur_bounds
            .get(&element)
            .copied()
            .or_else(|| self.prev_bounds.get(&element).copied())
    }

    pub(crate) fn record_visual_bounds(&mut self, element: GlobalElementId, bounds: Rect) {
        self.cur_visual_bounds.insert(element, bounds);
    }

    pub(crate) fn last_visual_bounds(&self, element: GlobalElementId) -> Option<Rect> {
        self.prev_visual_bounds.get(&element).copied()
    }

    pub(crate) fn current_visual_bounds(&self, element: GlobalElementId) -> Option<Rect> {
        self.cur_visual_bounds
            .get(&element)
            .copied()
            .or_else(|| self.prev_visual_bounds.get(&element).copied())
    }

    pub(crate) fn record_effective_opacity(&mut self, element: GlobalElementId, opacity: f32) {
        let opacity = if opacity.is_finite() { opacity } else { 1.0 };
        self.cur_effective_opacity
            .insert(element, opacity.clamp(0.0, 1.0));
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn current_effective_opacity(&self, element: GlobalElementId) -> Option<f32> {
        self.cur_effective_opacity
            .get(&element)
            .copied()
            .or_else(|| self.prev_effective_opacity.get(&element).copied())
    }

    pub(crate) fn committed_viewport_bounds(&self) -> Rect {
        self.committed_viewport_bounds
    }

    pub(crate) fn committed_scale_factor(&self) -> f32 {
        self.committed_scale_factor
    }

    pub(crate) fn committed_color_scheme(&self) -> Option<ColorScheme> {
        self.committed_color_scheme
    }

    pub(crate) fn committed_prefers_reduced_motion(&self) -> Option<bool> {
        self.committed_prefers_reduced_motion
    }

    pub(crate) fn committed_text_scale_factor(&self) -> Option<f32> {
        self.committed_text_scale_factor
    }

    pub(crate) fn committed_prefers_reduced_transparency(&self) -> Option<bool> {
        self.committed_prefers_reduced_transparency
    }

    pub(crate) fn committed_accent_color(&self) -> Option<Color> {
        self.committed_accent_color
    }

    pub(crate) fn committed_contrast_preference(&self) -> Option<ContrastPreference> {
        self.committed_contrast_preference
    }

    pub(crate) fn committed_forced_colors_mode(&self) -> Option<ForcedColorsMode> {
        self.committed_forced_colors_mode
    }

    pub(crate) fn committed_primary_pointer_type(&self) -> PointerType {
        self.committed_primary_pointer_type
            .unwrap_or(PointerType::Unknown)
    }

    pub(crate) fn committed_safe_area_insets(&self) -> Option<Edges> {
        self.committed_safe_area_insets
    }

    pub(crate) fn committed_occlusion_insets(&self) -> Option<Edges> {
        self.committed_occlusion_insets
    }

    pub(crate) fn occlusion_insets_changed_this_frame(&self) -> bool {
        self.environment_changed_this_frame
            .contains(&EnvironmentQueryKey::OcclusionInsets)
    }

    pub(crate) fn set_committed_prefers_reduced_motion(&mut self, value: Option<bool>) {
        if self.committed_prefers_reduced_motion == value {
            return;
        }
        self.committed_prefers_reduced_motion = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::PrefersReducedMotion)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::PrefersReducedMotion);
    }

    #[allow(dead_code)]
    pub(crate) fn set_committed_text_scale_factor(&mut self, value: Option<f32>) {
        let changed = match (self.committed_text_scale_factor, value) {
            (Some(a), Some(b)) => (a - b).abs() > 0.0001,
            (None, None) => false,
            _ => true,
        };
        if !changed {
            return;
        }

        self.committed_text_scale_factor = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::TextScaleFactor)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::TextScaleFactor);
    }

    #[allow(dead_code)]
    pub(crate) fn set_committed_prefers_reduced_transparency(&mut self, value: Option<bool>) {
        if self.committed_prefers_reduced_transparency == value {
            return;
        }
        self.committed_prefers_reduced_transparency = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::PrefersReducedTransparency)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::PrefersReducedTransparency);
    }

    #[allow(dead_code)]
    pub(crate) fn set_committed_accent_color(&mut self, value: Option<Color>) {
        if self.committed_accent_color == value {
            return;
        }
        self.committed_accent_color = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::AccentColor)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::AccentColor);
    }

    pub(crate) fn set_committed_color_scheme(&mut self, value: Option<ColorScheme>) {
        if self.committed_color_scheme == value {
            return;
        }
        self.committed_color_scheme = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::ColorScheme)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::ColorScheme);
    }

    pub(crate) fn set_committed_contrast_preference(&mut self, value: Option<ContrastPreference>) {
        if self.committed_contrast_preference == value {
            return;
        }
        self.committed_contrast_preference = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::PrefersContrast)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::PrefersContrast);
    }

    pub(crate) fn set_committed_forced_colors_mode(&mut self, value: Option<ForcedColorsMode>) {
        if self.committed_forced_colors_mode == value {
            return;
        }
        self.committed_forced_colors_mode = value;
        self.environment_revisions
            .entry(EnvironmentQueryKey::ForcedColorsMode)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::ForcedColorsMode);
    }

    pub(crate) fn record_committed_primary_pointer_type(&mut self, pointer_type: PointerType) {
        if self.committed_primary_pointer_type == Some(pointer_type) {
            return;
        }
        self.committed_primary_pointer_type = Some(pointer_type);
        self.environment_revisions
            .entry(EnvironmentQueryKey::PrimaryPointerType)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::PrimaryPointerType);
    }

    pub(crate) fn record_committed_safe_area_insets(&mut self, insets: Option<Edges>) {
        if self.committed_safe_area_insets == insets {
            return;
        }
        self.committed_safe_area_insets = insets;
        self.environment_revisions
            .entry(EnvironmentQueryKey::SafeAreaInsets)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::SafeAreaInsets);
    }

    pub(crate) fn record_committed_occlusion_insets(&mut self, insets: Option<Edges>) {
        if self.committed_occlusion_insets == insets {
            return;
        }
        self.committed_occlusion_insets = insets;
        self.environment_revisions
            .entry(EnvironmentQueryKey::OcclusionInsets)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::OcclusionInsets);
    }

    pub(crate) fn record_committed_viewport_bounds(&mut self, bounds: Rect) {
        // Environment-driven responsiveness is typically sensitive to viewport size. Ignore origin
        // changes so panning/multi-monitor movement cannot trigger rebuild storms.
        const EPS_PX: f32 = 0.5;
        let prev = self.committed_viewport_bounds.size;
        let next = bounds.size;
        let changed = (prev.width.0 - next.width.0).abs() > EPS_PX
            || (prev.height.0 - next.height.0).abs() > EPS_PX;

        self.committed_viewport_bounds = bounds;
        if !changed {
            return;
        }

        self.environment_revisions
            .entry(EnvironmentQueryKey::ViewportSize)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::ViewportSize);
    }

    pub(crate) fn record_committed_scale_factor(&mut self, scale_factor: f32) {
        if (self.committed_scale_factor - scale_factor).abs() < 0.0001 {
            return;
        }
        self.committed_scale_factor = scale_factor;
        self.environment_revisions
            .entry(EnvironmentQueryKey::ScaleFactor)
            .and_modify(|v| *v = v.saturating_add(1))
            .or_insert(1);
        self.environment_changed_this_frame
            .insert(EnvironmentQueryKey::ScaleFactor);
    }

    pub(crate) fn wants_continuous_frames(&self) -> bool {
        self.continuous_frames.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn begin_continuous_frames(
        &self,
        owner: Option<GlobalElementId>,
    ) -> ContinuousFrames {
        self.continuous_frames.fetch_add(1, Ordering::Relaxed);
        #[cfg(not(feature = "diagnostics"))]
        let _ = owner;
        #[cfg(feature = "diagnostics")]
        if let Some(owner) = owner {
            let mut owners = self
                .continuous_frame_owners
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            owners
                .entry(owner)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
        }
        ContinuousFrames {
            leases: self.continuous_frames.clone(),
            #[cfg(feature = "diagnostics")]
            owners: owner.map(|owner| (self.continuous_frame_owners.clone(), owner)),
        }
    }

    #[cfg(feature = "diagnostics")]
    fn diagnostics_snapshot(&self) -> WindowElementDiagnosticsSnapshot {
        let invalidation_sort_key = |inv: Invalidation| match inv {
            Invalidation::Layout => 0u8,
            Invalidation::Paint => 1u8,
            Invalidation::HitTest => 2u8,
            Invalidation::HitTestOnly => 3u8,
        };

        let env_key_label = |key: EnvironmentQueryKey| match key {
            EnvironmentQueryKey::ViewportSize => "viewport_size",
            EnvironmentQueryKey::ScaleFactor => "scale_factor",
            EnvironmentQueryKey::ColorScheme => "color_scheme",
            EnvironmentQueryKey::PrefersReducedMotion => "prefers_reduced_motion",
            EnvironmentQueryKey::TextScaleFactor => "text_scale_factor",
            EnvironmentQueryKey::PrefersReducedTransparency => "prefers_reduced_transparency",
            EnvironmentQueryKey::AccentColor => "accent_color",
            EnvironmentQueryKey::PrefersContrast => "prefers_contrast",
            EnvironmentQueryKey::ForcedColorsMode => "forced_colors_mode",
            EnvironmentQueryKey::PrimaryPointerType => "primary_pointer_type",
            EnvironmentQueryKey::SafeAreaInsets => "safe_area_insets",
            EnvironmentQueryKey::OcclusionInsets => "occlusion_insets",
        };

        let bounds_for = |element: Option<GlobalElementId>| {
            element.and_then(|id| {
                self.prev_bounds
                    .get(&id)
                    .copied()
                    .or_else(|| self.cur_bounds.get(&id).copied())
            })
        };
        let visual_bounds_for = |element: Option<GlobalElementId>| {
            element.and_then(|id| {
                self.prev_visual_bounds
                    .get(&id)
                    .copied()
                    .or_else(|| self.cur_visual_bounds.get(&id).copied())
                    .or_else(|| {
                        self.prev_bounds
                            .get(&id)
                            .copied()
                            .or_else(|| self.cur_bounds.get(&id).copied())
                    })
            })
        };
        let node_for = |element: Option<GlobalElementId>| {
            element.and_then(|id| self.node_entry(id).map(|e| e.node))
        };

        let layout_query_region_name_for = |element: GlobalElementId| -> Option<StdArc<str>> {
            self.layout_query_regions.name(element.into())
        };

        let mut layout_query_regions: Vec<LayoutQueryRegionDiagnosticsSnapshot> = self
            .layout_query_regions
            .current_regions()
            .filter(|element| {
                self.nodes
                    .get(element)
                    .is_some_and(|entry| entry.last_seen_frame == self.prepared_frame)
            })
            .map(|element| {
                let committed_bounds = self.prev_bounds.get(&element).copied();
                let current_bounds = self.cur_bounds.get(&element).copied().or(committed_bounds);
                LayoutQueryRegionDiagnosticsSnapshot {
                    region: element,
                    name: layout_query_region_name_for(element),
                    revision: self.layout_query_region_revision(element),
                    changed_this_frame: self
                        .layout_query_regions
                        .changed_this_frame(element.into()),
                    committed_bounds,
                    current_bounds,
                }
            })
            .collect();
        layout_query_regions.sort_by_key(|r| r.region.0);

        let mut observed_layout_queries: Vec<ElementObservedLayoutQueriesDiagnosticsSnapshot> =
            self.observed_layout_queries_next
                .iter()
                .map(|(element, list)| {
                    let deps_fingerprint = self.layout_query_deps_fingerprint_from_list(Some(list));
                    let mut regions: Vec<ObservedLayoutQueryRegionDiagnosticsSnapshot> = list
                        .iter()
                        .map(
                            |(region, inv)| ObservedLayoutQueryRegionDiagnosticsSnapshot {
                                region: *region,
                                invalidation: *inv,
                                region_revision: self.layout_query_region_revision(*region),
                                region_changed_this_frame: self
                                    .layout_query_regions
                                    .changed_this_frame((*region).into()),
                                region_name: layout_query_region_name_for(*region),
                                region_committed_bounds: self.prev_bounds.get(region).copied(),
                            },
                        )
                        .collect();
                    regions.sort_by(|a, b| {
                        a.region.0.cmp(&b.region.0).then_with(|| {
                            let key = |inv: Invalidation| match inv {
                                Invalidation::Layout => 0u8,
                                Invalidation::Paint => 1u8,
                                Invalidation::HitTest => 2u8,
                                Invalidation::HitTestOnly => 3u8,
                            };
                            key(a.invalidation).cmp(&key(b.invalidation))
                        })
                    });

                    ElementObservedLayoutQueriesDiagnosticsSnapshot {
                        element: *element,
                        deps_fingerprint,
                        regions,
                    }
                })
                .collect();
        observed_layout_queries.sort_by_key(|e| e.element.0);

        let mut observed_environment: Vec<ElementObservedEnvironmentDiagnosticsSnapshot> = self
            .observed_environment_next
            .iter()
            .map(|(element, list)| {
                let deps_fingerprint = self.environment_deps_fingerprint_from_list(Some(list));
                let mut keys: Vec<ObservedEnvironmentKeyDiagnosticsSnapshot> = list
                    .iter()
                    .map(|(key, inv)| ObservedEnvironmentKeyDiagnosticsSnapshot {
                        key: StdArc::<str>::from(env_key_label(*key)),
                        invalidation: *inv,
                        key_revision: self.environment_revision(*key),
                        key_changed_this_frame: self.environment_changed_this_frame.contains(key),
                    })
                    .collect();
                keys.sort_by(|a, b| {
                    a.key.as_ref().cmp(b.key.as_ref()).then_with(|| {
                        invalidation_sort_key(a.invalidation)
                            .cmp(&invalidation_sort_key(b.invalidation))
                    })
                });

                ElementObservedEnvironmentDiagnosticsSnapshot {
                    element: *element,
                    deps_fingerprint,
                    keys,
                }
            })
            .collect();
        observed_environment.sort_by_key(|e| e.element.0);

        let environment = EnvironmentQueryDiagnosticsSnapshot {
            viewport_bounds: self.committed_viewport_bounds,
            scale_factor: self.committed_scale_factor,
            color_scheme: self.committed_color_scheme,
            prefers_reduced_motion: self.committed_prefers_reduced_motion,
            text_scale_factor: self.committed_text_scale_factor,
            prefers_reduced_transparency: self.committed_prefers_reduced_transparency,
            accent_color: self.committed_accent_color,
            contrast_preference: self.committed_contrast_preference,
            forced_colors_mode: self.committed_forced_colors_mode,
            primary_pointer_type: self.committed_primary_pointer_type(),
            safe_area_insets: self.committed_safe_area_insets,
            occlusion_insets: self.committed_occlusion_insets,
        };

        let mut view_cache_reuse_roots: Vec<GlobalElementId> =
            self.view_cache_reuse_roots().collect();
        view_cache_reuse_roots.sort_by_key(|id| id.0);

        let view_cache_reuse_root_element_counts: Vec<(GlobalElementId, u32)> =
            view_cache_reuse_roots
                .iter()
                .map(|root| {
                    let count = self
                        .view_cache_build_boundaries
                        .rendered_elements_len(*root);
                    (*root, count.min(u32::MAX as usize) as u32)
                })
                .collect();

        const ELEMENT_SAMPLE: usize = 16;
        let view_cache_reuse_root_element_samples: Vec<ViewCacheReuseRootElementsSample> =
            view_cache_reuse_roots
                .iter()
                .map(|&root| {
                    let elements = self.view_cache_elements_for_root(root).unwrap_or(&[]);
                    let elements_len = elements.len().min(u32::MAX as usize) as u32;
                    let elements_head: Vec<GlobalElementId> =
                        elements.iter().take(ELEMENT_SAMPLE).copied().collect();
                    let elements_tail: Vec<GlobalElementId> = if elements.len() > ELEMENT_SAMPLE {
                        elements
                            .iter()
                            .skip(elements.len().saturating_sub(ELEMENT_SAMPLE))
                            .copied()
                            .collect()
                    } else {
                        Vec::new()
                    };

                    ViewCacheReuseRootElementsSample {
                        root,
                        node: self.node_entry(root).map(|e| e.node),
                        elements_len,
                        elements_head,
                        elements_tail,
                    }
                })
                .collect();

        let mut continuous_frame_leases: Vec<ContinuousFrameLeaseDiagnosticsSnapshot> = {
            let owners = self
                .continuous_frame_owners
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            owners
                .iter()
                .map(
                    |(&element, &count)| ContinuousFrameLeaseDiagnosticsSnapshot {
                        element,
                        count,
                        debug_path: self.debug_path_for_element(element),
                    },
                )
                .collect()
        };
        continuous_frame_leases.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.element.0.cmp(&b.element.0))
        });

        let mut animation_frame_request_roots: Vec<AnimationFrameRequestRootDiagnosticsSnapshot> =
            self.raf_notify_roots_debug
                .iter()
                .copied()
                .map(|element| AnimationFrameRequestRootDiagnosticsSnapshot {
                    element,
                    debug_path: self.debug_path_for_element(element),
                })
                .collect();
        animation_frame_request_roots.sort_by_key(|entry| entry.element.0);

        let rendered_state_entries =
            self.rendered_state
                .len()
                .saturating_add(self.selectable_text_state.rendered_len())
                .saturating_add(self.virtual_list_state.rendered_len())
                .saturating_add(self.scroll_state.rendered_len())
                .saturating_add(self.scrollbar_state.rendered_len()) as u64;
        let next_state_entries =
            self.next_state
                .len()
                .saturating_add(self.selectable_text_state.next_len())
                .saturating_add(self.virtual_list_state.next_len())
                .saturating_add(self.scroll_state.next_len())
                .saturating_add(self.scrollbar_state.next_len()) as u64;
        let state_entries_total = rendered_state_entries.saturating_add(next_state_entries);
        let nodes_count = self.nodes.len() as u64;
        let bounds_entries_total = (self.root_bounds.len() as u64)
            .saturating_add(self.prev_bounds.len() as u64)
            .saturating_add(self.cur_bounds.len() as u64)
            .saturating_add(self.prev_visual_bounds.len() as u64)
            .saturating_add(self.cur_visual_bounds.len() as u64);
        let timer_targets_count = self.timer_targets.len() as u64;
        let transient_events_count = self.transient_events.len() as u64;
        let view_cache_state_key_roots_count =
            self.view_cache_build_boundaries.state_key_roots_count();
        let view_cache_state_key_entries_total =
            self.view_cache_build_boundaries.state_key_entries_total();
        let view_cache_element_roots_count = self.view_cache_build_boundaries.element_roots_count();
        let view_cache_element_entries_total =
            self.view_cache_build_boundaries.element_entries_total();
        let view_cache_key_mismatch_roots_count =
            self.view_cache_build_boundaries.key_mismatch_roots_count();
        const KEEP_ALIVE_ROOT_SAMPLE: usize = 16;
        let mut retained_keep_alive_roots: Vec<NodeId> = self
            .retained_virtual_list_keep_alive_roots
            .iter()
            .copied()
            .collect();
        retained_keep_alive_roots.sort_by_key(|n| n.data().as_ffi());
        let retained_keep_alive_roots_len =
            retained_keep_alive_roots.len().min(u32::MAX as usize) as u32;
        let retained_keep_alive_roots_head: Vec<NodeId> = retained_keep_alive_roots
            .iter()
            .take(KEEP_ALIVE_ROOT_SAMPLE)
            .copied()
            .collect();
        let retained_keep_alive_roots_tail: Vec<NodeId> =
            if retained_keep_alive_roots.len() > KEEP_ALIVE_ROOT_SAMPLE {
                retained_keep_alive_roots
                    .iter()
                    .skip(
                        retained_keep_alive_roots
                            .len()
                            .saturating_sub(KEEP_ALIVE_ROOT_SAMPLE),
                    )
                    .copied()
                    .collect()
            } else {
                Vec::new()
            };

        WindowElementDiagnosticsSnapshot {
            focused_element: self.focused_element,
            focused_element_node: node_for(self.focused_element),
            focused_element_bounds: bounds_for(self.focused_element),
            focused_element_visual_bounds: visual_bounds_for(self.focused_element),
            active_text_selection: self
                .active_text_selection
                .map(|sel| (sel.root, sel.element)),
            hovered_pressable: self.hovered_pressable,
            hovered_pressable_node: self.hovered_pressable_node,
            hovered_pressable_bounds: bounds_for(self.hovered_pressable),
            hovered_pressable_visual_bounds: visual_bounds_for(self.hovered_pressable),
            pressed_pressable: self.pressed_pressable,
            pressed_pressable_node: self.pressed_pressable_node,
            pressed_pressable_bounds: bounds_for(self.pressed_pressable),
            pressed_pressable_visual_bounds: visual_bounds_for(self.pressed_pressable),
            hovered_hover_region: self.hovered_hover_region,
            wants_continuous_frames: self.wants_continuous_frames(),
            continuous_frame_leases,
            animation_frame_request_roots,
            observed_models: self
                .observed_models_next
                .iter()
                .map(|(element, list)| {
                    (
                        *element,
                        list.iter()
                            .map(|(model, inv)| (model.data().as_ffi(), *inv))
                            .collect(),
                    )
                })
                .collect(),
            observed_globals: self
                .observed_globals_next
                .iter()
                .map(|(element, list)| {
                    (
                        *element,
                        list.iter()
                            .map(|(global, inv)| (format!("{global:?}"), *inv))
                            .collect(),
                    )
                })
                .collect(),
            observed_layout_queries,
            layout_query_regions,
            environment,
            observed_environment,
            view_cache_reuse_roots,
            view_cache_reuse_root_element_counts,
            view_cache_reuse_root_element_samples,
            rendered_state_entries,
            next_state_entries,
            state_entries_total,
            nodes_count,
            bounds_entries_total,
            timer_targets_count,
            transient_events_count,
            view_cache_state_key_roots_count,
            view_cache_state_key_entries_total,
            view_cache_element_roots_count,
            view_cache_element_entries_total,
            view_cache_key_mismatch_roots_count,
            retained_keep_alive_roots_len,
            retained_keep_alive_roots_head,
            retained_keep_alive_roots_tail,
            node_entry_root_overwrites: self.debug_node_entry_root_overwrites.clone(),
            identity_warnings: self.identity_warnings.clone(),
            overlay_placement: self.overlay_placement.clone(),
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn record_identity_warning(&mut self, record: IdentityDiagnosticsRecord) {
        self.identity_warnings.push(record);

        const MAX_RECORDS: usize = 512;
        if self.identity_warnings.len() > MAX_RECORDS {
            let extra = self.identity_warnings.len() - MAX_RECORDS;
            self.identity_warnings.drain(0..extra);
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn record_overlay_placement_anchored_panel(
        &mut self,
        frame_id: FrameId,
        overlay_root_name: Option<StdArc<str>>,
        anchor_element: Option<GlobalElementId>,
        content_element: Option<GlobalElementId>,
        trace: AnchoredPanelLayoutTrace,
    ) {
        let name = overlay_root_name.clone();
        let next = OverlayPlacementDiagnosticsRecord::AnchoredPanel(
            OverlayAnchoredPanelPlacementDiagnosticsRecord {
                frame_id,
                overlay_root_name,
                anchor_element,
                content_element,
                trace,
            },
        );

        if let Some(existing) = self
            .overlay_placement
            .iter_mut()
            .rev()
            .find(|rec| match rec {
                OverlayPlacementDiagnosticsRecord::AnchoredPanel(r) => {
                    r.overlay_root_name == name
                        && r.anchor_element == anchor_element
                        && r.content_element == content_element
                }
                _ => false,
            })
        {
            *existing = next;
            return;
        }

        self.overlay_placement.push(next);
    }

    #[cfg(feature = "diagnostics")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_overlay_placement_placed_rect(
        &mut self,
        frame_id: FrameId,
        overlay_root_name: Option<StdArc<str>>,
        anchor_element: Option<GlobalElementId>,
        content_element: Option<GlobalElementId>,
        outer: Rect,
        anchor: Rect,
        placed: Rect,
        side: Option<Side>,
    ) {
        let name = overlay_root_name.clone();
        let next =
            OverlayPlacementDiagnosticsRecord::PlacedRect(OverlayPlacedRectDiagnosticsRecord {
                frame_id,
                overlay_root_name,
                anchor_element,
                content_element,
                outer,
                anchor,
                placed,
                side,
            });

        if let Some(existing) = self
            .overlay_placement
            .iter_mut()
            .rev()
            .find(|rec| match rec {
                OverlayPlacementDiagnosticsRecord::PlacedRect(r) => {
                    r.overlay_root_name == name
                        && r.anchor_element == anchor_element
                        && r.content_element == content_element
                }
                _ => false,
            })
        {
            *existing = next;
            return;
        }

        self.overlay_placement.push(next);
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn record_debug_root(
        &mut self,
        frame_id: FrameId,
        root: GlobalElementId,
        name: &str,
    ) {
        self.debug_identity.entries.insert(
            root,
            DebugIdentityEntry {
                parent: None,
                segment: DebugIdentitySegment::Root {
                    name: StdArc::<str>::from(name),
                },
                last_seen_frame: frame_id,
            },
        );
    }

    #[cfg(feature = "diagnostics")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_debug_child(
        &mut self,
        frame_id: FrameId,
        parent: GlobalElementId,
        child: GlobalElementId,
        file: &'static str,
        line: u32,
        column: u32,
        key_hash: Option<u64>,
        name: Option<&str>,
        slot: u64,
    ) {
        self.debug_identity.entries.insert(
            child,
            DebugIdentityEntry {
                parent: Some(parent),
                segment: DebugIdentitySegment::Child {
                    file: StdArc::<str>::from(file),
                    line,
                    column,
                    key_hash,
                    name: name.map(StdArc::<str>::from),
                    slot,
                },
                last_seen_frame: frame_id,
            },
        );
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn touch_debug_identity_for_element(
        &mut self,
        frame_id: FrameId,
        element: GlobalElementId,
    ) {
        // Keep debug paths stable across view-cache reuse frames.
        //
        // During cache-hit frames we may only "touch" a subset of elements for GC bookkeeping.
        // If we only bump the leaf entry, ancestor identity segments can be pruned (based on
        // `node_gc_lag_frames`), causing `debug_path_for_element()` to fail even though the
        // element is still alive in the UI tree.
        //
        // Touch the full ancestor chain, but stop early if we've already touched this chain on
        // the current frame.
        let mut cur = element;
        let mut guard = 0usize;
        while guard < 256 {
            guard += 1;
            let Some(entry) = self.debug_identity.entries.get_mut(&cur) else {
                break;
            };
            if entry.last_seen_frame == frame_id {
                break;
            }
            entry.last_seen_frame = frame_id;
            let Some(parent) = entry.parent else {
                break;
            };
            cur = parent;
        }
    }

    #[cfg(feature = "diagnostics")]
    pub(crate) fn debug_path_for_element(&self, element: GlobalElementId) -> Option<String> {
        let mut segments: Vec<String> = Vec::new();
        let mut cur = element;
        let mut guard = 0usize;
        while guard < 256 {
            guard += 1;
            let entry = self.debug_identity.entries.get(&cur)?;
            segments.push(entry.segment.format());
            if let Some(parent) = entry.parent {
                cur = parent;
                continue;
            }
            break;
        }
        segments.reverse();
        Some(format!("{} ({:#x})", segments.join("."), element.0))
    }
}

#[must_use]
pub struct ContinuousFrames {
    leases: Arc<AtomicUsize>,
    #[cfg(feature = "diagnostics")]
    owners: Option<(Arc<Mutex<HashMap<GlobalElementId, u32>>>, GlobalElementId)>,
}

impl Drop for ContinuousFrames {
    fn drop(&mut self) {
        let _ = self
            .leases
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_sub(1));
        #[cfg(feature = "diagnostics")]
        if let Some((owners, owner)) = self.owners.as_ref() {
            let mut owners = owners.lock().unwrap_or_else(|err| err.into_inner());
            if let Some(count) = owners.get_mut(owner) {
                if *count <= 1 {
                    owners.remove(owner);
                } else {
                    *count -= 1;
                }
            }
        }
    }
}

#[cfg(feature = "diagnostics")]
#[derive(Default)]
struct DebugIdentityRegistry {
    entries: HashMap<GlobalElementId, DebugIdentityEntry>,
}

#[cfg(feature = "diagnostics")]
struct DebugIdentityEntry {
    parent: Option<GlobalElementId>,
    segment: DebugIdentitySegment,
    last_seen_frame: FrameId,
}

#[cfg(feature = "diagnostics")]
enum DebugIdentitySegment {
    Root {
        name: StdArc<str>,
    },
    Child {
        file: StdArc<str>,
        line: u32,
        column: u32,
        key_hash: Option<u64>,
        name: Option<StdArc<str>>,
        slot: u64,
    },
}

#[cfg(feature = "diagnostics")]
impl DebugIdentitySegment {
    fn format(&self) -> String {
        match self {
            DebugIdentitySegment::Root { name } => format!("root[{name}]"),
            DebugIdentitySegment::Child {
                file,
                line,
                column,
                key_hash,
                name,
                slot,
            } => {
                if let Some(name) = name.as_deref() {
                    format!("{file}:{line}:{column}[name={name}]")
                } else if let Some(k) = key_hash {
                    format!("{file}:{line}:{column}[key={k:#x}]")
                } else {
                    format!("{file}:{line}:{column}[slot={slot}]")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{Point, Px, Size};
    use fret_runtime::Application;
    use slotmap::KeyData;

    fn state_kind<S: Any>(app: &mut Application) -> LegacyGlobalId {
        app.legacy_element_state_kind_id::<S>()
    }

    #[test]
    fn element_runtime_default_preserves_the_node_gc_grace_period() {
        let runtime = ElementRuntime::default();

        assert_eq!(runtime.node_gc_lag_frames(), 2);
        assert_eq!(
            runtime.node_gc_lag_frames(),
            ElementRuntime::new().node_gc_lag_frames()
        );
    }

    #[test]
    fn primary_pointer_type_defaults_to_unknown_until_observed() {
        let mut state = WindowElementState::default();
        assert_eq!(state.committed_primary_pointer_type(), PointerType::Unknown);

        state.record_committed_primary_pointer_type(PointerType::Touch);
        assert_eq!(state.committed_primary_pointer_type(), PointerType::Touch);
    }

    #[test]
    fn legacy_typed_values_detach_both_frame_buffers_for_isolated_teardown() {
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let first_kind = state_kind::<u32>(&mut app);
        let second_kind = state_kind::<u64>(&mut app);
        state.insert_state_box(
            ElementStateKey::new(GlobalElementId(1), first_kind),
            Box::new(1_u32),
        );
        state.advance_element_state_buffers();
        state.insert_state_box(
            ElementStateKey::new(GlobalElementId(2), second_kind),
            Box::new(2_u64),
        );

        let values = state.take_legacy_typed_values();

        assert_eq!(values.len(), 2);
        assert_eq!(state.legacy_element_state_entry_count_for_tests(), 0);
    }

    #[test]
    fn ordinary_window_state_drop_isolates_every_legacy_typed_value() {
        struct DropProbe {
            drops: Arc<AtomicUsize>,
            panics: bool,
        }

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.drops.fetch_add(1, Ordering::SeqCst);
                if self.panics {
                    panic!("isolated legacy element-state destructor panic");
                }
            }
        }

        let drops = Arc::new(AtomicUsize::new(0));
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let kind = state_kind::<DropProbe>(&mut app);
        state.insert_state_box(
            ElementStateKey::new(GlobalElementId(1), kind),
            Box::new(DropProbe {
                drops: drops.clone(),
                panics: true,
            }),
        );
        state.insert_state_box(
            ElementStateKey::new(GlobalElementId(2), kind),
            Box::new(DropProbe {
                drops: drops.clone(),
                panics: false,
            }),
        );
        state.advance_element_state_buffers();
        state.insert_state_box(
            ElementStateKey::new(GlobalElementId(3), kind),
            Box::new(DropProbe {
                drops: drops.clone(),
                panics: true,
            }),
        );

        drop(state);

        assert_eq!(drops.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn frame_advance_isolates_stale_legacy_typed_value_drops() {
        struct DropProbe {
            drops: Arc<AtomicUsize>,
            panics: bool,
        }

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.drops.fetch_add(1, Ordering::SeqCst);
                if self.panics {
                    panic!("isolated stale element-state destructor panic");
                }
            }
        }

        let drops = Arc::new(AtomicUsize::new(0));
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let kind = state_kind::<DropProbe>(&mut app);
        for (element, panics) in [(GlobalElementId(1), true), (GlobalElementId(2), false)] {
            state.insert_state_box(
                ElementStateKey::new(element, kind),
                Box::new(DropProbe {
                    drops: drops.clone(),
                    panics,
                }),
            );
        }
        assert!(!state.advance_element_state_buffers().panicked());

        assert!(state.advance_element_state_buffers().panicked());

        assert_eq!(drops.load(Ordering::SeqCst), 2);
        assert_eq!(state.legacy_element_state_entry_count_for_tests(), 0);
    }

    #[test]
    fn transient_events_survive_one_frame_and_clear_on_read() {
        let mut state = WindowElementState::default();
        let element = GlobalElementId(123);
        let key = 0xDEAD_BEEF;

        state.prepare_for_frame(FrameId(1), 0);
        state.record_transient_event(element, key);

        // A transient event should be observable in the next prepared frame, since input can
        // arrive between frames.
        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.take_transient_event(element, key));
        assert!(!state.take_transient_event(element, key));
    }

    #[test]
    fn transient_events_prune_after_two_frames_if_not_consumed() {
        let mut state = WindowElementState::default();
        let element = GlobalElementId(123);
        let key = 0xDEAD_BEEF;

        state.prepare_for_frame(FrameId(10), 0);
        state.record_transient_event(element, key);

        // Kept for one additional frame to allow delivery on the next render.
        state.prepare_for_frame(FrameId(11), 0);
        assert!(state.take_transient_event(element, key));

        // If we record and never consume, it should not survive beyond the next-next frame.
        state.record_transient_event(element, key);
        state.prepare_for_frame(FrameId(12), 0);
        assert!(state.take_transient_event(element, key));

        state.record_transient_event(element, key);
        state.prepare_for_frame(FrameId(13), 0);
        state.prepare_for_frame(FrameId(14), 0);
        assert!(!state.take_transient_event(element, key));
    }

    #[test]
    fn observed_deps_presence_tracks_rendered_and_touched_observations() {
        let mut state = WindowElementState::default();
        let mut app = fret_runtime::Application::new();
        let global = app.legacy_global_id::<u32>();
        let element = GlobalElementId(123);

        state.prepare_for_frame(FrameId(1), 0);
        state
            .observed_globals_next
            .insert(element, vec![(global, Invalidation::Paint)]);
        state.record_observed_deps_presence(element);

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.observed_deps_rendered.contains(&element));
        assert!(!state.observed_deps_next.contains(&element));

        state.touch_observed_globals_for_element_if_recorded(element);
        assert!(state.observed_deps_next.contains(&element));

        state.prepare_for_frame(FrameId(3), 0);
        assert!(state.observed_deps_rendered.contains(&element));
        assert!(state.observed_globals_rendered.contains_key(&element));
    }

    #[test]
    fn observed_deps_presence_snapshot_includes_rendered_and_next_elements() {
        let mut state = WindowElementState::default();
        let rendered = GlobalElementId(123);
        let next = GlobalElementId(456);

        state.prepare_for_frame(FrameId(1), 0);
        state.record_observed_deps_presence(rendered);
        state.prepare_for_frame(FrameId(2), 0);
        state.record_observed_deps_presence(next);

        let mut snapshot = HashSet::new();
        state.observed_deps_presence_copy_into(&mut snapshot);
        assert!(snapshot.contains(&rendered));
        assert!(snapshot.contains(&next));
        assert_eq!(snapshot.len(), 2);
    }

    #[test]
    fn layout_query_region_lifecycle_is_typed_and_does_not_resurrect() {
        let mut state = WindowElementState::default();
        let region = GlobalElementId(123);
        let bounds = Rect::new(
            fret_core::Point::new(fret_core::Px(0.0), fret_core::Px(0.0)),
            fret_core::Size::new(fret_core::Px(80.0), fret_core::Px(20.0)),
        );

        state.prepare_for_frame(FrameId(1), 0);
        state.register_layout_query_region(region, Some(Arc::from("panel")));
        state.record_bounds(region, bounds);

        assert_eq!(state.layout_query_region_revision(region), 1);
        assert!(state.rendered_state.is_empty());
        assert!(state.next_state.is_empty());
        #[cfg(feature = "diagnostics")]
        assert_eq!(
            state.layout_query_regions.name(region.into()).as_deref(),
            Some("panel")
        );

        state.prepare_for_frame(FrameId(2), 0);
        assert_eq!(state.layout_query_region_revision(region), 1);
        assert_eq!(state.layout_query_regions.current_regions().count(), 0);

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(state.layout_query_region_revision(region), 0);

        state.register_layout_query_region(region, Some(Arc::from("panel-recreated")));
        state.record_bounds(region, bounds);
        assert_eq!(
            state.layout_query_region_revision(region),
            1,
            "a recreated region starts a new concrete lifecycle even when old bounds remain"
        );
    }

    #[test]
    fn nested_view_cache_replays_exact_layout_query_region_membership() {
        let mut state = WindowElementState::default();
        let outer = GlobalElementId(1);
        let inner = GlobalElementId(2);
        let region = GlobalElementId(3);

        state.prepare_for_frame(FrameId(1), 0);
        state.register_layout_query_region(region, Some(Arc::from("cached-region")));
        state.record_view_cache_subtree_membership(inner, vec![inner, region], vec![region]);
        state.record_view_cache_subtree_membership(outer, vec![outer, inner, region], vec![region]);

        for root in [outer, inner] {
            assert_eq!(
                state
                    .view_cache_build_boundaries
                    .next
                    .get(&root)
                    .and_then(|frame| frame.layout_query_regions.as_deref()),
                Some(&[LayoutQueryRegionId::from(region)][..])
            );
        }
        assert!(state.rendered_state.is_empty());
        assert!(state.next_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        state.touch_view_cache_layout_query_regions_if_recorded(inner);
        state.touch_view_cache_layout_query_regions_if_recorded(inner);
        let mut replayed_inner_regions = Vec::new();
        state.extend_view_cache_layout_query_regions_for_root(inner, &mut replayed_inner_regions);
        state.record_view_cache_subtree_membership(
            outer,
            vec![outer, inner, region],
            replayed_inner_regions,
        );
        assert_eq!(
            state
                .view_cache_build_boundaries
                .next
                .get(&outer)
                .and_then(|frame| frame.layout_query_regions.as_deref()),
            Some(&[LayoutQueryRegionId::from(region)][..]),
            "replaying one inner root twice in a frame must not duplicate ancestor membership"
        );
        assert_eq!(state.layout_query_regions.current_regions().count(), 1);
        assert_eq!(state.layout_query_region_revision(region), 0);
        for root in [outer, inner] {
            assert_eq!(
                state
                    .view_cache_build_boundaries
                    .next
                    .get(&root)
                    .and_then(|frame| frame.layout_query_regions.as_deref()),
                Some(&[LayoutQueryRegionId::from(region)][..]),
                "an inner cache hit must join the active outer rebuild membership"
            );
        }

        state.prepare_for_frame(FrameId(3), 0);
        state.touch_view_cache_layout_query_regions_if_recorded(outer);
        assert_eq!(state.layout_query_regions.current_regions().count(), 1);
        #[cfg(feature = "diagnostics")]
        assert_eq!(
            state.layout_query_regions.name(region.into()).as_deref(),
            Some("cached-region")
        );

        state.prepare_for_frame(FrameId(4), 0);
        state.layout_query_regions.rendered.clear();
        state.touch_view_cache_layout_query_regions_if_recorded(outer);
        assert_eq!(state.layout_query_regions.current_regions().count(), 0);
        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&outer)
                .and_then(|frame| frame.layout_query_regions.as_ref())
                .is_none(),
            "stale cache membership must not resurrect a missing typed record"
        );
    }

    #[test]
    #[should_panic(expected = "ownership root overwrite detected")]
    fn strict_ownership_panics_on_root_overwrite() {
        let mut state = WindowElementState::default();
        state.set_strict_ownership(true);

        let element = GlobalElementId(123);
        state.set_node_entry(
            element,
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root: GlobalElementId(1),
            },
        );
        state.set_node_entry(
            element,
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root: GlobalElementId(2),
            },
        );
    }

    #[cfg(feature = "diagnostics")]
    #[test]
    fn diagnostics_snapshot_records_owned_source_for_non_strict_root_overwrite() {
        let window = AppWindowId::default();
        let element = GlobalElementId(123);
        let old_root = GlobalElementId(1);
        let new_root = GlobalElementId(2);
        let old_node = NodeId::from(KeyData::from_ffi(11));
        let new_node = NodeId::from(KeyData::from_ffi(22));
        let mut runtime = ElementRuntime::new();

        runtime.prepare_window_for_frame(window, FrameId(7));
        {
            let state = runtime.for_window_mut(window);
            state.set_strict_ownership(false);
            state.set_node_entry(
                element,
                NodeEntry {
                    node: old_node,
                    last_seen_frame: FrameId(7),
                    root: old_root,
                },
            );
        }

        runtime.prepare_window_for_frame(window, FrameId(8));
        runtime.for_window_mut(window).set_node_entry(
            element,
            NodeEntry {
                node: new_node,
                last_seen_frame: FrameId(8),
                root: new_root,
            },
        );

        let snapshot = runtime
            .diagnostics_snapshot(window)
            .expect("window diagnostics snapshot");
        let [overwrite] = snapshot.node_entry_root_overwrites.as_slice() else {
            panic!("expected exactly one root-overwrite diagnostic record");
        };
        assert_eq!(overwrite.frame_id, FrameId(8));
        assert_eq!(overwrite.element, element);
        assert_eq!(overwrite.old_root, old_root);
        assert_eq!(overwrite.new_root, new_root);
        assert_eq!(overwrite.old_node, old_node);
        assert_eq!(overwrite.new_node, new_node);

        let owned_source_file: StdArc<str> = StdArc::clone(&overwrite.file);
        drop(snapshot);
        drop(runtime);
        assert_eq!(owned_source_file.as_ref(), file!());
    }

    #[test]
    fn selectable_text_span_bounds_can_be_read_by_element() {
        let window = AppWindowId::default();
        let element = GlobalElementId(123);
        let node = NodeId::default();
        let expected = crate::element::SelectableTextInteractiveSpanBounds {
            range: 1..4,
            tag: std::sync::Arc::<str>::from("link"),
            bounds_local: Rect::new(
                Point::new(Px(10.0), Px(20.0)),
                Size::new(Px(30.0), Px(12.0)),
            ),
        };

        let mut runtime = ElementRuntime::new();
        runtime.prepare_window_for_frame(window, FrameId(1));
        {
            let state = runtime.for_window_mut(window);
            state.set_node_entry(
                element,
                NodeEntry {
                    node,
                    last_seen_frame: FrameId(1),
                    root: GlobalElementId(1),
                },
            );
            state.with_selectable_text_state(element, |span_state| {
                span_state.interactive_span_bounds = vec![expected.clone()];
            });
            assert!(state.rendered_state.is_empty());
            assert!(state.next_state.is_empty());
        }

        assert_eq!(
            runtime.selectable_text_interactive_span_bounds_for_node(window, node),
            Some(vec![expected.clone()])
        );
        assert_eq!(
            runtime.selectable_text_interactive_span_bounds_for_element(window, element),
            Some(vec![expected])
        );
    }

    #[test]
    fn scroll_state_drops_after_one_unaccessed_frame_and_does_not_resurrect() {
        let mut state = WindowElementState::default();
        let element = GlobalElementId(122);

        state.prepare_for_frame(FrameId(1), 0);
        state.with_scroll_state(element, |scroll| {
            scroll.pending_extent_probe = true;
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scroll_state(element, |scroll| {
            assert!(
                !scroll.pending_extent_probe,
                "a recreated scroll state must not recover a dropped generation"
            );
        });
    }

    #[test]
    fn scroll_state_view_cache_membership_replays_without_generic_state_access() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        state.with_scroll_state(element, |scroll| {
            scroll.pending_extent_probe = true;
        });
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&cache_root)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::Scroll(element))
                })
        );
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        assert!(
            state.revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                cache_root,
                FrameId(2),
                cache_root,
                |candidate, _| {
                    matches!(candidate, root if root == cache_root || root == element)
                        .then_some(NodeId::default())
                },
            )
        );

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scroll_state(element, |scroll| {
            assert!(
                scroll.pending_extent_probe,
                "accepted cached membership must retain the concrete scroll state"
            );
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());
    }

    #[test]
    fn scroll_probe_state_replays_through_one_sealed_scroll_membership() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(10);
        let element = GlobalElementId(11);
        let frame = FrameId(1);
        let key = crate::scroll::ScrollProbeCacheKey::from_available(
            crate::layout_constraints::LayoutSize::new(
                crate::layout_constraints::AvailableSpace::Definite(Px(20.0)),
                crate::layout_constraints::AvailableSpace::Definite(Px(30.0)),
            ),
        );
        let measured = Size::new(Px(120.0), Px(240.0));

        state.prepare_for_frame(frame, 0);
        state.begin_view_cache_scope(cache_root);
        state.with_scroll_state(element, |scroll| {
            scroll.cache_measure_probe(frame, key, measured);
            assert_eq!(scroll.measure_probe(frame, key), Some(measured));

            scroll.commit_layout_probe(Some((frame, key)), measured);
            assert_eq!(scroll.layout_probe(frame, key), Some(measured));

            let deferral = scroll.probe_deferral_mut();
            deferral.kind = crate::scroll::ScrollProbeDeferralKind::Invalidation;
            deferral.stable_frames = 2;
            deferral.pending_invalidation_probe = true;
        });
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&cache_root)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::Scroll(element))
                })
        );
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        assert!(
            state.revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                cache_root,
                FrameId(2),
                cache_root,
                |candidate, _| {
                    matches!(candidate, root if root == cache_root || root == element)
                        .then_some(NodeId::default())
                },
            )
        );

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scroll_state(element, |scroll| {
            assert_eq!(scroll.measure_probe(FrameId(3), key), None);
            assert_eq!(scroll.layout_probe(FrameId(3), key), None);
            assert_eq!(scroll.last_layout_probe(FrameId(3)), Some(measured));

            let deferral = scroll.probe_deferral();
            assert_eq!(
                deferral.kind,
                crate::scroll::ScrollProbeDeferralKind::Invalidation
            );
            assert_eq!(deferral.stable_frames, 2);
            assert!(deferral.pending_invalidation_probe);
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());
    }

    #[test]
    fn scroll_state_retained_membership_preserves_only_accepted_state() {
        let mut state = WindowElementState::default();
        let boundary = GlobalElementId(1);
        let accepted = GlobalElementId(2);
        let discarded = GlobalElementId(3);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_retained_subtree_scope(boundary);
        for element in [accepted, discarded] {
            state.with_scroll_state(element, |scroll| {
                scroll.pending_extent_probe = true;
            });
        }
        state.record_retained_subtree_membership(boundary, vec![accepted], Vec::new());
        state.end_retained_subtree_scope(boundary);

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.touch_retained_subtree_products_if_recorded(
            boundary,
            FrameId(2),
            boundary,
            |element, _| {
                matches!(element, candidate if candidate == boundary || candidate == accepted)
                    .then_some(NodeId::default())
            },
        ));

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scroll_state(accepted, |scroll| {
            assert!(
                scroll.pending_extent_probe,
                "accepted retained membership must preserve scroll state"
            );
        });
        state.with_scroll_state(discarded, |scroll| {
            assert!(
                !scroll.pending_extent_probe,
                "discarded retained membership must not resurrect scroll state"
            );
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());
    }

    #[test]
    fn scrollbar_state_drops_after_one_unaccessed_frame_and_does_not_resurrect() {
        let mut state = WindowElementState::default();
        let element = GlobalElementId(132);

        state.prepare_for_frame(FrameId(1), 0);
        state.with_scrollbar_state(element, |scrollbar| {
            scrollbar.hovered = true;
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scrollbar_state(element, |scrollbar| {
            assert!(
                !scrollbar.hovered,
                "a recreated scrollbar state must not recover a dropped generation"
            );
        });
    }

    #[test]
    fn scrollbar_state_view_cache_membership_replays_without_generic_state_access() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        state.with_scrollbar_state(element, |scrollbar| {
            scrollbar.hovered = true;
        });
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&cache_root)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::Scrollbar(element))
                })
        );
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        assert!(
            state.revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                cache_root,
                FrameId(2),
                cache_root,
                |candidate, _| {
                    matches!(candidate, root if root == cache_root || root == element)
                        .then_some(NodeId::default())
                },
            )
        );

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scrollbar_state(element, |scrollbar| {
            assert!(
                scrollbar.hovered,
                "accepted cached membership must retain the concrete scrollbar state"
            );
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());
    }

    #[test]
    fn scrollbar_state_retained_membership_preserves_only_accepted_state() {
        let mut state = WindowElementState::default();
        let boundary = GlobalElementId(1);
        let accepted = GlobalElementId(2);
        let discarded = GlobalElementId(3);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_retained_subtree_scope(boundary);
        for element in [accepted, discarded] {
            state.with_scrollbar_state(element, |scrollbar| {
                scrollbar.hovered = true;
            });
        }
        state.record_retained_subtree_membership(boundary, vec![accepted], Vec::new());
        state.end_retained_subtree_scope(boundary);

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.touch_retained_subtree_products_if_recorded(
            boundary,
            FrameId(2),
            boundary,
            |element, _| {
                matches!(element, candidate if candidate == boundary || candidate == accepted)
                    .then_some(NodeId::default())
            },
        ));

        state.prepare_for_frame(FrameId(3), 0);
        state.with_scrollbar_state(accepted, |scrollbar| {
            assert!(
                scrollbar.hovered,
                "accepted retained membership must preserve scrollbar state"
            );
        });
        state.with_scrollbar_state(discarded, |scrollbar| {
            assert!(
                !scrollbar.hovered,
                "discarded retained membership must not resurrect scrollbar state"
            );
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());
    }

    #[test]
    fn selectable_text_state_drops_after_one_unaccessed_frame_and_does_not_resurrect() {
        let mut state = WindowElementState::default();
        let element = GlobalElementId(123);
        let tag = Arc::<str>::from("retained-tag");

        state.prepare_for_frame(FrameId(1), 0);
        state.with_selectable_text_state(element, |selection| {
            selection.interactive_span_bounds =
                vec![crate::element::SelectableTextInteractiveSpanBounds {
                    range: 0..1,
                    tag: Arc::clone(&tag),
                    bounds_local: Rect::default(),
                }];
        });
        assert_eq!(Arc::strong_count(&tag), 2);

        state.prepare_for_frame(FrameId(2), 0);
        assert_eq!(Arc::strong_count(&tag), 2);

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(Arc::strong_count(&tag), 1);

        state.with_selectable_text_state(element, |selection| {
            assert!(
                selection.interactive_span_bounds.is_empty(),
                "a recreated concrete state must not recover a dropped generation"
            );
        });
    }

    #[test]
    fn virtual_list_state_is_sealed_and_drops_after_one_unaccessed_frame() {
        let mut state = WindowElementState::default();
        let element = GlobalElementId(123);

        state.prepare_for_frame(FrameId(1), 0);
        state.with_virtual_list_state(element, |virtual_list| {
            virtual_list.metrics.ensure_with_mode(
                crate::element::VirtualListMeasureMode::Fixed,
                41,
                fret_core::Px(10.0),
                fret_core::Px(0.0),
                fret_core::Px(0.0),
            );
        });
        assert!(state.rendered_state.is_empty());
        assert!(state.next_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        state.with_virtual_list_state(element, |virtual_list| {
            assert_eq!(virtual_list.metrics.count(), 41);
        });
        assert!(state.rendered_state.is_empty());
        assert!(state.next_state.is_empty());

        state.prepare_for_frame(FrameId(3), 0);
        state.prepare_for_frame(FrameId(4), 0);
        state.with_virtual_list_state(element, |virtual_list| {
            assert_eq!(virtual_list.metrics.count(), 0);
        });
    }

    #[test]
    fn retained_virtual_list_host_state_is_sealed_and_cache_replayable() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);
        let key = 7;

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        state.with_retained_virtual_list_host_state(element, |host| {
            host.by_key.insert(key, NodeId::default());
            host.order.push_back(key);
        });
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);

        assert!(state.has_retained_virtual_list_host_state(element));
        assert!(state.rendered_state.is_empty());
        assert!(state.next_state.is_empty());

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        state.touch_view_cache_kernel_state_if_recorded(cache_root);
        state.with_retained_virtual_list_host_state(element, |host| {
            assert_eq!(host.by_key.get(&key), Some(&NodeId::default()));
            assert_eq!(host.order.front(), Some(&key));
        });

        assert!(state.rendered_state.is_empty());
        assert!(state.next_state.is_empty());

        state.prepare_for_frame(FrameId(3), 0);
        state.prepare_for_frame(FrameId(4), 0);
        assert!(!state.has_retained_virtual_list_host_state(element));
    }

    #[test]
    fn selectable_text_membership_preserves_only_accepted_cached_and_retained_state() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let accepted = GlobalElementId(2);
        let discarded = GlobalElementId(3);
        let retained_boundary = GlobalElementId(4);
        let accepted_tag = Arc::<str>::from("accepted");
        let discarded_tag = Arc::<str>::from("discarded");

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        for (element, tag) in [
            (accepted, Arc::clone(&accepted_tag)),
            (discarded, Arc::clone(&discarded_tag)),
        ] {
            state.with_selectable_text_state(element, |selection| {
                selection.interactive_span_bounds =
                    vec![crate::element::SelectableTextInteractiveSpanBounds {
                        range: 0..1,
                        tag,
                        bounds_local: Rect::default(),
                    }];
            });
        }
        state.record_view_cache_subtree_membership(cache_root, vec![accepted], Vec::new());
        state.end_view_cache_scope(cache_root);

        state.prepare_for_frame(FrameId(2), 0);
        state.begin_retained_subtree_scope(retained_boundary);
        state.inherit_view_cache_state_if_recorded(cache_root);
        state.record_retained_subtree_membership(
            retained_boundary,
            vec![cache_root, accepted],
            Vec::new(),
        );
        state.end_retained_subtree_scope(retained_boundary);
        state.touch_view_cache_kernel_state_if_recorded(cache_root);

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(Arc::strong_count(&discarded_tag), 1);
        assert_eq!(Arc::strong_count(&accepted_tag), 2);
        assert!(state.touch_retained_subtree_products_if_recorded(
            retained_boundary,
            FrameId(3),
            retained_boundary,
            |element, _| {
                matches!(element, e if e == cache_root || e == accepted)
                    .then_some(NodeId::default())
            },
        ));

        state.prepare_for_frame(FrameId(4), 0);
        assert_eq!(Arc::strong_count(&accepted_tag), 2);
    }

    #[test]
    fn selectable_text_cache_hit_revalidation_releases_rejected_membership() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let rejected = GlobalElementId(2);
        let tag = Arc::<str>::from("rejected-on-cache-hit");

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        state.with_selectable_text_state(rejected, |selection| {
            selection.interactive_span_bounds =
                vec![crate::element::SelectableTextInteractiveSpanBounds {
                    range: 0..1,
                    tag: Arc::clone(&tag),
                    bounds_local: Rect::default(),
                }];
        });
        state.record_view_cache_subtree_membership(cache_root, vec![rejected], Vec::new());
        state.end_view_cache_scope(cache_root);

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        assert!(
            state.revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                cache_root,
                FrameId(2),
                cache_root,
                |element, _| (element == cache_root).then_some(NodeId::default()),
            )
        );

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(
            Arc::strong_count(&tag),
            1,
            "resolver-rejected state must not receive cache-hit liveness"
        );
    }

    #[test]
    fn selectable_text_cache_hit_without_rendered_topology_does_not_promote_state() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);
        let tag = Arc::<str>::from("missing-topology");

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        state.with_selectable_text_state(element, |selection| {
            selection.interactive_span_bounds =
                vec![crate::element::SelectableTextInteractiveSpanBounds {
                    range: 0..1,
                    tag: Arc::clone(&tag),
                    bounds_local: Rect::default(),
                }];
        });
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        state
            .view_cache_build_boundaries
            .rendered
            .get_mut(&cache_root)
            .expect("rendered cache product")
            .elements = None;
        assert!(
            !state.revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                cache_root,
                FrameId(2),
                cache_root,
                |_, _| Some(NodeId::default()),
            )
        );

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(
            Arc::strong_count(&tag),
            1,
            "kernel state without authoritative topology must not be promoted"
        );
    }

    #[test]
    fn forgetting_view_cache_topology_clears_selectable_membership() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        state.with_selectable_text_state(element, |_| {});
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        state.forget_view_cache_subtree_elements(cache_root);

        for frame in [
            state.view_cache_build_boundaries.rendered.get(&cache_root),
            state.view_cache_build_boundaries.next.get(&cache_root),
        ] {
            assert!(
                frame.is_none_or(|frame| frame.kernel_state_memberships.is_none()),
                "membership must not outlive forgotten authoritative topology"
            );
        }
    }

    #[test]
    fn selectable_text_rebind_prefers_current_root_when_previous_root_is_absent() {
        let mut state = WindowElementState::default();
        let previous_root = GlobalElementId(1);
        let current_root = GlobalElementId(2);
        let element = GlobalElementId(3);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(previous_root);
        state.with_selectable_text_state(element, |_| {});
        state.record_view_cache_subtree_membership(previous_root, vec![element], Vec::new());
        state.end_view_cache_scope(previous_root);

        state.prepare_for_frame(FrameId(2), 0);
        state.begin_view_cache_scope(current_root);
        state.record_view_cache_subtree_membership(current_root, vec![element], Vec::new());
        state.end_view_cache_scope(current_root);

        state.with_selectable_text_state(element, |_| {});

        let previous_memberships = state
            .view_cache_build_boundaries
            .next
            .get(&previous_root)
            .and_then(|frame| frame.kernel_state_memberships.as_ref());
        assert!(
            previous_memberships.is_none_or(HashSet::is_empty),
            "the rendered reverse index must not overwrite current-frame ownership"
        );
        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&current_root)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::SelectableText(element))
                })
        );
    }

    #[test]
    fn cache_inheritance_cannot_shadow_complete_retained_product_replay() {
        let mut state = WindowElementState::default();
        let retained_element = GlobalElementId(1);
        let retained_boundary = GlobalElementId(2);
        let cache_root = GlobalElementId(3);
        let tag = Arc::<str>::from("complete-retained-product");

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_retained_subtree_scope(retained_boundary);
        state.begin_view_cache_scope(cache_root);
        state.with_selectable_text_state(retained_element, |selection| {
            selection.interactive_span_bounds =
                vec![crate::element::SelectableTextInteractiveSpanBounds {
                    range: 0..1,
                    tag: Arc::clone(&tag),
                    bounds_local: Rect::default(),
                }];
        });
        state.record_view_cache_subtree_membership(cache_root, vec![retained_element], Vec::new());
        state.end_view_cache_scope(cache_root);
        state.record_retained_subtree_membership(
            retained_boundary,
            vec![retained_element, cache_root],
            Vec::new(),
        );
        state.end_retained_subtree_scope(retained_boundary);
        state.declare_retained_subtree_boundary(retained_element, retained_boundary);
        state.admit_declared_retained_subtree_boundary(retained_element);

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(cache_root);
        assert!(
            !state
                .retained_subtree_boundaries
                .has_next_product(retained_boundary),
            "cache inheritance must not manufacture a partial retained product"
        );
        assert_eq!(
            state.touch_retained_subtree_boundary_if_recorded(retained_element),
            Some(retained_boundary)
        );
        assert!(state.touch_retained_subtree_products_if_recorded(
            retained_boundary,
            FrameId(2),
            retained_boundary,
            |element, _| {
                matches!(element, e if e == retained_element || e == cache_root)
                    .then_some(NodeId::default())
            },
        ));
        assert_eq!(
            state.retained_subtree_elements_for_boundary(retained_boundary),
            Some([retained_element, cache_root].as_slice())
        );

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(Arc::strong_count(&tag), 2);
    }

    #[test]
    fn selectable_text_paint_cache_touch_joins_current_cache_membership() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);

        state.prepare_for_frame(FrameId(1), 0);
        state.with_selectable_text_state(element, |_| {});

        state.prepare_for_frame(FrameId(2), 0);
        state.begin_view_cache_scope(cache_root);
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);
        state.touch_paint_cache_replay_state_for_element(element);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&cache_root)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::SelectableText(element))
                })
        );
    }

    #[test]
    fn scrollbar_state_paint_cache_replay_preserves_drag_and_joins_current_cache_membership() {
        let mut state = WindowElementState::default();
        let cache_root = GlobalElementId(1);
        let element = GlobalElementId(2);

        state.prepare_for_frame(FrameId(1), 0);
        state.with_scrollbar_state(element, |scrollbar| {
            scrollbar.dragging_thumb = true;
            scrollbar.hovered = true;
        });

        state.prepare_for_frame(FrameId(2), 0);
        state.begin_view_cache_scope(cache_root);
        state.record_view_cache_subtree_membership(cache_root, vec![element], Vec::new());
        state.end_view_cache_scope(cache_root);
        state.touch_paint_cache_replay_state_for_element(element);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&cache_root)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::Scrollbar(element))
                })
        );

        state.prepare_for_frame(FrameId(3), 0);
        state.touch_paint_cache_replay_state_for_element(element);
        state.prepare_for_frame(FrameId(4), 0);
        state.with_scrollbar_state(element, |scrollbar| {
            assert!(
                scrollbar.dragging_thumb,
                "paint-cache replay must preserve an active scrollbar drag"
            );
            assert!(
                scrollbar.hovered,
                "paint-cache replay must preserve the scrollbar hover state"
            );
        });
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.is_empty());
    }

    #[test]
    fn selectable_text_nested_cache_hit_joins_rebuilt_ancestor_membership() {
        let mut state = WindowElementState::default();
        let outer = GlobalElementId(1);
        let inner = GlobalElementId(2);
        let element = GlobalElementId(3);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(inner);
        state.with_selectable_text_state(element, |_| {});
        state.record_view_cache_subtree_membership(inner, vec![element], Vec::new());
        state.end_view_cache_scope(inner);

        state.prepare_for_frame(FrameId(2), 0);
        state.begin_view_cache_scope(outer);
        state.inherit_view_cache_state_if_recorded(inner);
        state.record_view_cache_subtree_membership(outer, vec![inner, element], Vec::new());
        state.end_view_cache_scope(outer);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&outer)
                .and_then(|frame| frame.kernel_state_memberships.as_ref())
                .is_some_and(|memberships| {
                    memberships.len() == 1
                        && memberships.contains(&KernelStateMembership::SelectableText(element))
                })
        );
    }

    #[test]
    fn view_cache_build_boundary_store_advances_rendered_next_and_clears_frame_local_flags() {
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let child = GlobalElementId(2);
        let state_key = ElementStateKey::new(child, state_kind::<u32>(&mut app));
        let cache_key = 0xCAFE_BABE;

        state.prepare_for_frame(FrameId(1), 0);
        state.set_node_entry(
            root,
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root,
            },
        );
        state.set_node_entry(
            child,
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root,
            },
        );
        state.begin_view_cache_scope(root);
        state.record_state_key_access(state_key);
        state.mark_authoring_identity_seen(child);
        state.end_view_cache_scope(root);
        state.set_view_cache_key(root, cache_key);
        state.record_view_cache_key_mismatch(root);
        state.mark_view_cache_reuse_root(root);

        assert!(state.view_cache_key_mismatch(root));
        assert!(state.should_reuse_view_cache_root(root));

        state.prepare_for_frame(FrameId(2), 0);

        assert!(state.view_cache_key_matches_and_touch(root, cache_key));
        assert!(!state.view_cache_key_mismatch(root));
        assert!(!state.should_reuse_view_cache_root(root));

        assert_eq!(
            state
                .view_cache_elements_for_root(root)
                .expect("recorded elements should advance to rendered storage"),
            &[root, child]
        );
        state.inherit_view_cache_state_if_recorded(root);
        state.touch_view_cache_authoring_identities_if_recorded(root);
        assert!(state.touch_view_cache_subtree_elements_if_recorded(
            root,
            FrameId(2),
            root,
            |_, seeded| seeded,
        ));
        assert!(
            state.authoring_identities_current_frame.contains(&child),
            "recorded authoring identities should be restored on cache-hit frames"
        );

        state.prepare_for_frame(FrameId(3), 0);
        assert!(
            state.view_cache_key_matches_and_touch(root, cache_key),
            "cache key should be preserved after a cache-hit touch frame"
        );
        assert_eq!(
            state
                .view_cache_elements_for_root(root)
                .expect("touched elements should survive another frame"),
            &[root, child]
        );
    }

    #[test]
    fn try_with_state_mut_only_records_existing_state_keys_for_view_cache() {
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let child = GlobalElementId(2);
        let kind = state_kind::<u32>(&mut app);
        let state_key = ElementStateKey::new(child, kind);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(root);
        assert_eq!(
            state.try_with_state_mut::<u32, _>(child, kind, |_| ()),
            None
        );
        state.end_view_cache_scope(root);

        assert!(
            state
                .view_cache_build_boundaries
                .next
                .get(&root)
                .and_then(|frame| frame.state_accesses.as_ref())
                .is_none(),
            "missing optional state must not leave empty hook keys in the view-cache access set"
        );

        state.begin_view_cache_scope(root);
        state.with_state_mut(
            child,
            kind,
            || 7u32,
            |value| {
                assert_eq!(*value, 7);
            },
        );
        assert_eq!(
            state.try_with_state_mut::<u32, _>(child, kind, |value| *value),
            Some(7)
        );
        state.end_view_cache_scope(root);

        assert_eq!(
            state
                .view_cache_build_boundaries
                .next
                .get(&root)
                .and_then(|frame| frame.state_accesses.as_ref())
                .map(|accesses| accesses.iter().map(|access| access.key).collect::<Vec<_>>()),
            Some(vec![state_key])
        );
    }

    #[test]
    fn current_frame_state_query_does_not_promote_rendered_state() {
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let element = GlobalElementId(1);
        let kind = state_kind::<u32>(&mut app);
        let key = ElementStateKey::new(element, kind);

        state.prepare_for_frame(FrameId(1), 2);
        state.with_state_mut(element, kind, || 7_u32, |_| {});
        state.prepare_for_frame(FrameId(2), 2);

        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.contains_key(&key));
        assert_eq!(
            state.try_with_current_frame_state::<u32, _>(element, kind, |value| *value),
            None
        );
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.contains_key(&key));
    }

    #[test]
    fn view_cache_product_rejects_discarded_state_and_preserves_provenance_on_retained_replay() {
        struct DropProbe(Arc<AtomicUsize>);

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let state_kind = state_kind::<DropProbe>(&mut app);
        let cache_root = GlobalElementId(1);
        let accepted = GlobalElementId(2);
        let discarded = GlobalElementId(3);
        let accepted_slot = GlobalElementId(4);
        let discarded_slot = GlobalElementId(5);
        let retained_boundary = GlobalElementId(6);
        let accepted_drops = Arc::new(AtomicUsize::new(0));
        let discarded_drops = Arc::new(AtomicUsize::new(0));

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(cache_root);
        for (element, owner, kind, drops) in [
            (
                cache_root,
                cache_root,
                ElementStateAccessKind::ElementIdentity,
                Arc::clone(&accepted_drops),
            ),
            (
                accepted,
                cache_root,
                ElementStateAccessKind::ElementIdentity,
                Arc::clone(&accepted_drops),
            ),
            (
                accepted_slot,
                accepted,
                ElementStateAccessKind::OwnerScopedSlot,
                Arc::clone(&accepted_drops),
            ),
            (
                discarded,
                cache_root,
                ElementStateAccessKind::ElementIdentity,
                Arc::clone(&discarded_drops),
            ),
            (
                discarded_slot,
                discarded,
                ElementStateAccessKind::OwnerScopedSlot,
                Arc::clone(&discarded_drops),
            ),
        ] {
            state.record_element_context_state_access(
                ElementStateKey::new(element, state_kind),
                owner,
                kind,
            );
            state.with_state_mut(element, state_kind, || DropProbe(drops), |_| {});
        }
        state.record_view_cache_subtree_membership(cache_root, vec![accepted], Vec::new());
        state.end_view_cache_scope(cache_root);

        let cached_accesses = state
            .view_cache_build_boundaries
            .next
            .get(&cache_root)
            .and_then(|frame| frame.state_accesses.as_ref())
            .expect("accepted view-cache state product");
        assert_eq!(
            cached_accesses
                .iter()
                .map(|access| access.key.element)
                .collect::<Vec<_>>(),
            vec![cache_root, accepted, accepted_slot]
        );

        state.prepare_for_frame(FrameId(2), 0);
        state.begin_retained_subtree_scope(retained_boundary);
        state.inherit_view_cache_state_if_recorded(cache_root);
        state.record_retained_subtree_membership(
            retained_boundary,
            vec![cache_root, accepted],
            Vec::new(),
        );
        state.end_retained_subtree_scope(retained_boundary);

        let retained_accesses = &state
            .retained_subtree_boundaries
            .next_products
            .get(&retained_boundary)
            .expect("view-cache product transferred into retained scope")
            .state_accesses;
        assert_eq!(
            retained_accesses
                .iter()
                .map(|access| access.key.element)
                .collect::<Vec<_>>(),
            vec![cache_root, accepted, accepted_slot]
        );

        state.prepare_for_frame(FrameId(3), 0);
        assert_eq!(discarded_drops.load(Ordering::SeqCst), 2);
        assert_eq!(accepted_drops.load(Ordering::SeqCst), 0);
        assert!(state.touch_retained_subtree_products_if_recorded(
            retained_boundary,
            FrameId(3),
            retained_boundary,
            |element, _| {
                matches!(element, e if e == cache_root || e == accepted)
                    .then_some(NodeId::default())
            },
        ));
        state.prepare_for_frame(FrameId(4), 0);
        assert_eq!(accepted_drops.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn retained_subtree_product_rejects_state_from_discarded_authoring_branches() {
        struct DropProbe(Arc<AtomicUsize>);

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let state_kind = state_kind::<DropProbe>(&mut app);
        let boundary = GlobalElementId(1);
        let accepted = GlobalElementId(2);
        let discarded = GlobalElementId(3);
        let accepted_slot = GlobalElementId(4);
        let discarded_slot = GlobalElementId(5);
        let accepted_drops = Arc::new(AtomicUsize::new(0));
        let discarded_drops = Arc::new(AtomicUsize::new(0));

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_retained_subtree_scope(boundary);
        // `accepted` and `discarded` model public `AnyElement::new` identities without
        // ElementContext-generated parent edges. Only exact mounted membership may retain them.
        for (element, owner, kind, drops) in [
            (
                boundary,
                boundary,
                ElementStateAccessKind::ElementIdentity,
                Arc::clone(&accepted_drops),
            ),
            (
                accepted,
                boundary,
                ElementStateAccessKind::ElementIdentity,
                Arc::clone(&accepted_drops),
            ),
            (
                accepted_slot,
                accepted,
                ElementStateAccessKind::OwnerScopedSlot,
                Arc::clone(&accepted_drops),
            ),
            (
                discarded,
                boundary,
                ElementStateAccessKind::ElementIdentity,
                Arc::clone(&discarded_drops),
            ),
            (
                discarded_slot,
                discarded,
                ElementStateAccessKind::OwnerScopedSlot,
                Arc::clone(&discarded_drops),
            ),
        ] {
            state
                .retained_subtree_boundaries
                .record_state_key_access(ElementStateAccess {
                    key: ElementStateKey::new(element, state_kind),
                    owner,
                    kind,
                });
            state.with_state_mut(element, state_kind, || DropProbe(drops), |_| {});
        }

        state.record_retained_subtree_membership(boundary, vec![accepted], Vec::new());
        state.end_retained_subtree_scope(boundary);

        let product = state
            .retained_subtree_boundaries
            .next_products
            .get(&boundary)
            .expect("accepted retained product");
        assert_eq!(
            product
                .state_accesses
                .iter()
                .map(|access| access.key.element)
                .collect::<Vec<_>>(),
            vec![boundary, accepted, accepted_slot]
        );
        assert_eq!(
            product
                .identity_edges
                .iter()
                .map(|edge| edge.identity)
                .collect::<Vec<_>>(),
            vec![boundary]
        );

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.touch_retained_subtree_products_if_recorded(
            boundary,
            FrameId(2),
            boundary,
            |element, _| (element == accepted).then_some(NodeId::default()),
        ));
        state.prepare_for_frame(FrameId(3), 0);

        assert_eq!(discarded_drops.load(Ordering::SeqCst), 2);
        assert_eq!(accepted_drops.load(Ordering::SeqCst), 0);
        assert!(
            state
                .rendered_state
                .contains_key(&ElementStateKey::new(accepted, state_kind))
        );
        assert!(
            state
                .rendered_state
                .contains_key(&ElementStateKey::new(accepted_slot, state_kind))
        );
    }

    #[test]
    fn retained_subtree_product_releases_state_when_no_element_replays() {
        struct DropProbe(Arc<AtomicUsize>);

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let state_kind = state_kind::<DropProbe>(&mut app);
        let boundary = GlobalElementId(1);
        let element = GlobalElementId(2);
        let drops = Arc::new(AtomicUsize::new(0));

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_retained_subtree_scope(boundary);
        for key in [boundary, element] {
            state
                .retained_subtree_boundaries
                .record_state_key_access(ElementStateAccess {
                    key: ElementStateKey::new(key, state_kind),
                    owner: boundary,
                    kind: ElementStateAccessKind::ElementIdentity,
                });
            state.with_state_mut(key, state_kind, || DropProbe(Arc::clone(&drops)), |_| {});
        }
        state.record_retained_subtree_membership(boundary, vec![element], Vec::new());
        state.end_retained_subtree_scope(boundary);

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.touch_retained_subtree_products_if_recorded(
            boundary,
            FrameId(2),
            boundary,
            |_, _| None,
        ));
        state.prepare_for_frame(FrameId(3), 0);

        assert_eq!(drops.load(Ordering::SeqCst), 2);
        assert!(
            !state
                .rendered_state
                .contains_key(&ElementStateKey::new(boundary, state_kind))
        );
        assert!(
            !state
                .rendered_state
                .contains_key(&ElementStateKey::new(element, state_kind))
        );
    }

    #[test]
    fn view_cache_exact_state_access_replay_keeps_accessibility_hooks_current() {
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let child = GlobalElementId(2);
        let hook_kind = state_kind::<crate::action::AccessibilityActionHooks>(&mut app);
        let hook_key = ElementStateKey::new(child, hook_kind);

        state.prepare_for_frame(FrameId(1), 2);
        state.set_node_entry(
            root,
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root,
            },
        );
        state.set_node_entry(
            child,
            NodeEntry {
                node: NodeId::default(),
                last_seen_frame: FrameId(1),
                root,
            },
        );
        state.begin_view_cache_scope(root);
        state.mark_authoring_identity_seen(child);
        state.with_state_mut(
            child,
            hook_kind,
            crate::action::AccessibilityActionHooks::default,
            |hooks| hooks.on_increment = Some(std::sync::Arc::new(|_| {})),
        );
        state.end_view_cache_scope(root);

        state.prepare_for_frame(FrameId(2), 2);
        assert!(state.next_state.is_empty());
        assert!(state.rendered_state.contains_key(&hook_key));

        state.inherit_view_cache_state_if_recorded(root);
        assert!(state.next_state.contains_key(&hook_key));
        assert_eq!(
            state.try_with_current_frame_state::<crate::action::AccessibilityActionHooks, _>(
                child,
                hook_kind,
                |hooks| hooks.on_increment.is_some(),
            ),
            Some(true)
        );
    }

    #[test]
    fn prebuilt_view_cache_membership_adopts_exact_state_accesses() {
        let mut app = Application::new();
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let accepted = GlobalElementId(2);
        let discarded = GlobalElementId(3);
        let state_kind = state_kind::<u32>(&mut app);

        state.prepare_for_frame(FrameId(1), 0);
        state.with_state_mut(accepted, state_kind, || 11_u32, |_| {});
        state.with_state_mut(discarded, state_kind, || 22_u32, |_| {});

        state.begin_view_cache_scope(root);
        state.record_view_cache_subtree_membership(root, vec![accepted], Vec::new());
        state.end_view_cache_scope(root);

        let accesses = state
            .view_cache_build_boundaries
            .next
            .get(&root)
            .and_then(|frame| frame.state_accesses.as_ref())
            .expect("prebuilt state access product");
        assert_eq!(
            accesses
                .iter()
                .map(|access| access.key.element)
                .collect::<Vec<_>>(),
            vec![accepted]
        );

        state.prepare_for_frame(FrameId(2), 0);
        state.inherit_view_cache_state_if_recorded(root);
        assert!(state.state_any_ref(accepted, state_kind).is_some());

        state.prepare_for_frame(FrameId(3), 0);
        assert!(state.state_any_ref(accepted, state_kind).is_some());
        assert!(state.state_any_ref(discarded, state_kind).is_none());
    }

    #[test]
    fn view_cache_build_boundary_store_rebinds_global_membership_to_current_nodes() {
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let child = GlobalElementId(2);
        let root_node_previous = NodeId::from(KeyData::from_ffi(11));
        let child_node_previous = NodeId::from(KeyData::from_ffi(12));
        let root_node_current = NodeId::from(KeyData::from_ffi(21));
        let child_node_current = NodeId::from(KeyData::from_ffi(22));

        state.prepare_for_frame(FrameId(1), 0);
        state.set_node_entry(
            root,
            NodeEntry {
                node: root_node_previous,
                last_seen_frame: FrameId(1),
                root,
            },
        );
        state.set_node_entry(
            child,
            NodeEntry {
                node: child_node_previous,
                last_seen_frame: FrameId(1),
                root,
            },
        );
        state.begin_view_cache_scope(root);
        state.mark_authoring_identity_seen(child);
        state.end_view_cache_scope(root);

        state.prepare_for_frame(FrameId(2), 0);
        assert!(state.touch_view_cache_subtree_elements_if_recorded(
            root,
            FrameId(2),
            root,
            |element, seeded| {
                assert!(
                    seeded == Some(root_node_previous) || seeded == Some(child_node_previous),
                    "build-boundary store should seed revalidation from the previous node entry"
                );
                match element {
                    id if id == root => Some(root_node_current),
                    id if id == child => Some(child_node_current),
                    _ => None,
                }
            },
        ));

        assert_eq!(
            state.node_entry(root).map(|entry| entry.node),
            Some(root_node_current)
        );
        assert_eq!(
            state.node_entry(child).map(|entry| entry.node),
            Some(child_node_current)
        );
        assert_eq!(
            state
                .view_cache_elements_for_root(root)
                .expect("global membership remains keyed by the view-cache root"),
            &[root, child]
        );
    }

    #[test]
    fn exact_view_cache_membership_rejects_a_missing_descendant_without_pruning() {
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let child = GlobalElementId(2);
        let root_node = NodeId::from(KeyData::from_ffi(21));

        state.prepare_for_frame(FrameId(1), 0);
        state.record_view_cache_subtree_elements(root, vec![root, child]);
        state.prepare_for_frame(FrameId(2), 0);

        let resolved = state.resolve_view_cache_subtree_and_touch_kernel_state_if_recorded(
            root,
            FrameId(2),
            root,
            |element, _| (element == root).then_some(root_node),
        );

        assert_eq!(resolved, None);
        assert!(state.node_entry(root).is_none());
        assert!(!state.authoring_identity_seen_in_current_frame(root));
        assert!(!state.view_cache_has_recorded_subtree_membership(root));
    }

    #[test]
    fn view_cache_build_boundary_store_records_element_membership_from_scope_identities() {
        let mut state = WindowElementState::default();
        let root = GlobalElementId(1);
        let child_root = GlobalElementId(2);
        let leaf = GlobalElementId(3);

        state.prepare_for_frame(FrameId(1), 0);
        state.begin_view_cache_scope(root);
        state.mark_authoring_identity_seen(child_root);
        state.begin_view_cache_scope(child_root);
        state.mark_authoring_identity_seen(leaf);
        state.end_view_cache_scope(child_root);
        state.end_view_cache_scope(root);

        assert_eq!(
            state
                .view_cache_elements_for_root(root)
                .expect("parent cache root should record build-time element membership"),
            &[root, child_root, leaf]
        );
        assert_eq!(
            state
                .view_cache_elements_for_root(child_root)
                .expect("nested cache root should record its own membership"),
            &[child_root, leaf]
        );
    }

    #[test]
    fn primary_pointer_type_is_unknown_until_committed() {
        let state = WindowElementState::default();
        assert_eq!(state.committed_primary_pointer_type(), PointerType::Unknown);
    }

    #[test]
    fn primary_pointer_type_revision_increments_on_change() {
        let mut state = WindowElementState::default();
        state.prepare_for_frame(FrameId(1), 0);

        assert!(state.environment_revisions.is_empty());
        state.record_committed_primary_pointer_type(PointerType::Mouse);
        assert!(
            state
                .environment_changed_this_frame
                .contains(&EnvironmentQueryKey::PrimaryPointerType)
        );
        let first_revision = state
            .environment_revisions
            .get(&EnvironmentQueryKey::PrimaryPointerType)
            .copied()
            .unwrap();

        // Same value should not bump the revision.
        state.record_committed_primary_pointer_type(PointerType::Mouse);
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::PrimaryPointerType)
                .copied()
                .unwrap(),
            first_revision
        );

        state.record_committed_primary_pointer_type(PointerType::Touch);
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::PrimaryPointerType)
                .copied()
                .unwrap(),
            first_revision + 1
        );
    }

    #[test]
    fn color_scheme_revision_increments_on_change() {
        let mut state = WindowElementState::default();
        state.prepare_for_frame(FrameId(1), 0);

        assert!(state.environment_revisions.is_empty());
        state.set_committed_color_scheme(Some(ColorScheme::Light));
        assert!(
            state
                .environment_changed_this_frame
                .contains(&EnvironmentQueryKey::ColorScheme)
        );
        let first_revision = state
            .environment_revisions
            .get(&EnvironmentQueryKey::ColorScheme)
            .copied()
            .unwrap();

        // Same value should not bump the revision.
        state.set_committed_color_scheme(Some(ColorScheme::Light));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::ColorScheme)
                .copied()
                .unwrap(),
            first_revision
        );

        state.set_committed_color_scheme(Some(ColorScheme::Dark));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::ColorScheme)
                .copied()
                .unwrap(),
            first_revision + 1
        );
    }

    #[test]
    fn prefers_contrast_revision_increments_on_change() {
        let mut state = WindowElementState::default();
        state.prepare_for_frame(FrameId(1), 0);

        assert!(state.environment_revisions.is_empty());
        state.set_committed_contrast_preference(Some(ContrastPreference::NoPreference));
        assert!(
            state
                .environment_changed_this_frame
                .contains(&EnvironmentQueryKey::PrefersContrast)
        );
        let first_revision = state
            .environment_revisions
            .get(&EnvironmentQueryKey::PrefersContrast)
            .copied()
            .unwrap();

        // Same value should not bump the revision.
        state.set_committed_contrast_preference(Some(ContrastPreference::NoPreference));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::PrefersContrast)
                .copied()
                .unwrap(),
            first_revision
        );

        state.set_committed_contrast_preference(Some(ContrastPreference::More));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::PrefersContrast)
                .copied()
                .unwrap(),
            first_revision + 1
        );
    }

    #[test]
    fn forced_colors_mode_revision_increments_on_change() {
        let mut state = WindowElementState::default();
        state.prepare_for_frame(FrameId(1), 0);

        assert!(state.environment_revisions.is_empty());
        state.set_committed_forced_colors_mode(Some(ForcedColorsMode::None));
        assert!(
            state
                .environment_changed_this_frame
                .contains(&EnvironmentQueryKey::ForcedColorsMode)
        );
        let first_revision = state
            .environment_revisions
            .get(&EnvironmentQueryKey::ForcedColorsMode)
            .copied()
            .unwrap();

        // Same value should not bump the revision.
        state.set_committed_forced_colors_mode(Some(ForcedColorsMode::None));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::ForcedColorsMode)
                .copied()
                .unwrap(),
            first_revision
        );

        state.set_committed_forced_colors_mode(Some(ForcedColorsMode::Active));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::ForcedColorsMode)
                .copied()
                .unwrap(),
            first_revision + 1
        );
    }

    #[test]
    fn safe_area_insets_is_none_until_committed() {
        let state = WindowElementState::default();
        assert_eq!(state.committed_safe_area_insets(), None);
    }

    #[test]
    fn safe_area_insets_revision_increments_on_change() {
        let mut state = WindowElementState::default();
        state.prepare_for_frame(FrameId(1), 0);

        assert!(state.environment_revisions.is_empty());
        state.record_committed_safe_area_insets(Some(Edges::all(fret_core::Px(4.0))));
        assert!(
            state
                .environment_changed_this_frame
                .contains(&EnvironmentQueryKey::SafeAreaInsets)
        );
        let first_revision = state
            .environment_revisions
            .get(&EnvironmentQueryKey::SafeAreaInsets)
            .copied()
            .unwrap();

        // Same value should not bump the revision.
        state.record_committed_safe_area_insets(Some(Edges::all(fret_core::Px(4.0))));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::SafeAreaInsets)
                .copied()
                .unwrap(),
            first_revision
        );

        state.record_committed_safe_area_insets(None);
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::SafeAreaInsets)
                .copied()
                .unwrap(),
            first_revision + 1
        );
    }

    #[test]
    fn occlusion_insets_is_none_until_committed() {
        let state = WindowElementState::default();
        assert_eq!(state.committed_occlusion_insets(), None);
    }

    #[test]
    fn occlusion_insets_revision_increments_on_change() {
        let mut state = WindowElementState::default();
        state.prepare_for_frame(FrameId(1), 0);

        assert!(state.environment_revisions.is_empty());
        state.record_committed_occlusion_insets(Some(Edges::all(fret_core::Px(16.0))));
        assert!(
            state
                .environment_changed_this_frame
                .contains(&EnvironmentQueryKey::OcclusionInsets)
        );
        let first_revision = state
            .environment_revisions
            .get(&EnvironmentQueryKey::OcclusionInsets)
            .copied()
            .unwrap();

        // Same value should not bump the revision.
        state.record_committed_occlusion_insets(Some(Edges::all(fret_core::Px(16.0))));
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::OcclusionInsets)
                .copied()
                .unwrap(),
            first_revision
        );

        state.record_committed_occlusion_insets(None);
        assert_eq!(
            state
                .environment_revisions
                .get(&EnvironmentQueryKey::OcclusionInsets)
                .copied()
                .unwrap(),
            first_revision + 1
        );
    }
}
