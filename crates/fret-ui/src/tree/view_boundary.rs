use super::*;
use slotmap::{Key, SlotMap};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Stable producer-defined identity for one fragment inside a boundary scene product.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoundarySceneFragmentId(u64);

impl BoundarySceneFragmentId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// One indexed, code-free scene chunk retained by a view boundary.
#[derive(Debug, Clone)]
pub struct BoundarySceneFragmentEntry {
    id: BoundarySceneFragmentId,
    chunk: fret_core::scene::SceneChunk,
    local_bounds: [f32; 4],
    scene_origin: [f32; 2],
}

impl BoundarySceneFragmentEntry {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            id: _,
            chunk,
            local_bounds: _,
            scene_origin: _,
        } = self;

        // SceneChunk is a renderer-neutral, data-only product owned by fret-core. Keep the type
        // explicit at this owner boundary so a future executable replacement cannot be implicit.
        let _: &fret_core::scene::SceneChunk = chunk;
        true
    }
}

impl BoundarySceneFragmentEntry {
    pub fn new(
        id: BoundarySceneFragmentId,
        chunk: fret_core::SceneChunk,
        local_bounds: Rect,
        scene_origin: Point,
    ) -> Self {
        Self {
            id,
            chunk,
            local_bounds: [
                local_bounds.origin.x.0,
                local_bounds.origin.y.0,
                local_bounds.size.width.0,
                local_bounds.size.height.0,
            ],
            scene_origin: [scene_origin.x.0, scene_origin.y.0],
        }
    }

    pub fn id(&self) -> BoundarySceneFragmentId {
        self.id
    }

    pub fn chunk(&self) -> &fret_core::SceneChunk {
        &self.chunk
    }

    pub fn local_bounds(&self) -> Rect {
        Rect::new(
            Point::new(Px(self.local_bounds[0]), Px(self.local_bounds[1])),
            Size::new(Px(self.local_bounds[2]), Px(self.local_bounds[3])),
        )
    }

    pub fn scene_origin(&self) -> Point {
        Point::new(Px(self.scene_origin[0]), Px(self.scene_origin[1]))
    }

    pub fn replay_translated_into(&self, scene: &mut fret_core::Scene, delta: Point) {
        self.chunk.replay_translated_into(scene, delta);
    }

    pub fn fingerprint(&self) -> u64 {
        self.manifest_entry().fingerprint()
    }

    fn manifest_entry(&self) -> fret_core::SceneChunkManifestEntry {
        fret_core::SceneChunkManifestEntry::new(
            self.chunk.clone(),
            self.local_bounds(),
            self.scene_origin(),
        )
    }
}

/// Why a retained boundary fragment could not be replayed by its producer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundarySceneFragmentRejectReason {
    SourceUnavailable,
    SourceMismatch,
    LocalBoundsMismatch,
    SceneOriginMismatch,
}

impl BoundarySceneFragmentRejectReason {
    const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::SourceUnavailable
            | Self::SourceMismatch
            | Self::LocalBoundsMismatch
            | Self::SceneOriginMismatch => true,
        }
    }
}

impl BoundarySceneFragmentRejectReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SourceUnavailable => "source_unavailable",
            Self::SourceMismatch => "source_mismatch",
            Self::LocalBoundsMismatch => "local_bounds_mismatch",
            Self::SceneOriginMismatch => "scene_origin_mismatch",
        }
    }
}

/// Structural validation failure while sealing a boundary scene product.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundarySceneFragmentProductError {
    DuplicateId {
        id: BoundarySceneFragmentId,
    },
    EmptyChunk {
        id: BoundarySceneFragmentId,
    },
    PlannedEntryCountTooSmall {
        planned_entry_count: usize,
        chunk_count: usize,
    },
}

/// A sealed, code-free scene product retained by one view boundary.
///
/// Producer-specific phase state never enters this product. The index is built once during
/// prepaint so paint can resolve stable fragment IDs without scanning or downcasting. This is a
/// boundary-local replay product, never proof of complete Window-frame coverage and never an
/// authoritative renderer input.
#[derive(Debug, Clone)]
pub struct BoundarySceneFragmentProduct {
    planned_entry_count: usize,
    entries: Vec<BoundarySceneFragmentEntry>,
    by_id: HashMap<BoundarySceneFragmentId, usize>,
}

impl BoundarySceneFragmentProduct {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            planned_entry_count: _,
            entries,
            by_id,
        } = self;
        let _: &HashMap<BoundarySceneFragmentId, usize> = by_id;
        entries
            .iter()
            .all(BoundarySceneFragmentEntry::retained_product_is_code_free)
    }
}

impl BoundarySceneFragmentProduct {
    pub fn try_new(
        planned_entry_count: usize,
        entries: impl IntoIterator<Item = BoundarySceneFragmentEntry>,
    ) -> Result<Self, BoundarySceneFragmentProductError> {
        let entries = entries.into_iter().collect::<Vec<_>>();
        if planned_entry_count < entries.len() {
            return Err(
                BoundarySceneFragmentProductError::PlannedEntryCountTooSmall {
                    planned_entry_count,
                    chunk_count: entries.len(),
                },
            );
        }
        let mut by_id = HashMap::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if entry.chunk().is_empty() {
                return Err(BoundarySceneFragmentProductError::EmptyChunk { id: entry.id() });
            }
            if by_id.insert(entry.id(), index).is_some() {
                return Err(BoundarySceneFragmentProductError::DuplicateId { id: entry.id() });
            }
        }
        Ok(Self {
            planned_entry_count,
            entries,
            by_id,
        })
    }

    /// Return the producer's planned fragment count, including entries with no reusable chunk.
    pub fn planned_entry_count(&self) -> usize {
        self.planned_entry_count
    }

    /// Return the number of reusable chunks carried by this product.
    pub fn chunk_count(&self) -> usize {
        self.entries.len()
    }

    /// Resolve one reusable chunk without scanning the retained product.
    pub fn entry(&self, id: BoundarySceneFragmentId) -> Option<&BoundarySceneFragmentEntry> {
        self.by_id
            .get(&id)
            .and_then(|index| self.entries.get(*index))
    }

    /// Return an order-sensitive diagnostic fingerprint for the complete local product.
    pub fn fingerprint(&self) -> u64 {
        let mut fingerprint = mix_u64(0x6ab4_6a1f_97c8_e213, self.planned_entry_count as u64);
        fingerprint = mix_u64(fingerprint, self.entries.len() as u64);
        for entry in &self.entries {
            fingerprint = mix_u64(fingerprint, entry.id().get());
            fingerprint = mix_u64(fingerprint, entry.fingerprint());
        }
        fingerprint
    }
}

fn mix_u64(mut state: u64, value: u64) -> u64 {
    state ^= value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    state = state.rotate_left(7);
    state.wrapping_mul(0xD6E8_FEB8_6659_FD93)
}

slotmap::new_key_type! {
    pub(crate) struct BoundaryId;
}

const GENERATED_VIEW_ID_BASE: u64 = 1 << 63;
const GENERATED_VIEW_ID_MAX_ORDINAL: u64 = GENERATED_VIEW_ID_BASE - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum ViewBoundaryKey {
    Element(GlobalElementId),
    RuntimeNode(NodeId),
}

impl ViewBoundaryKey {
    pub(super) const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Element(_) | Self::RuntimeNode(_) => true,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub(super) struct DirtyViewFrontier {
    views: HashSet<ViewId>,
}

impl DirtyViewFrontier {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self { views } = self;
        let _: &HashSet<ViewId> = views;
        true
    }
}

impl DirtyViewFrontier {
    pub(super) fn mark_view(&mut self, view: ViewId) -> bool {
        self.views.insert(view)
    }

    pub(super) fn clear_view(&mut self, view: ViewId) -> bool {
        self.views.remove(&view)
    }

    #[cfg(test)]
    pub(super) fn contains_view(&self, view: ViewId) -> bool {
        self.views.contains(&view)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.views.is_empty()
    }

    pub(super) fn len(&self) -> usize {
        self.views.len()
    }

    pub(super) fn iter_views(&self) -> impl Iterator<Item = ViewId> + '_ {
        self.views.iter().copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewBoundaryKind {
    Node,
    ViewCacheRoot,
}

impl ViewBoundaryKind {
    pub(super) const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::Node | Self::ViewCacheRoot => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BoundaryParentLayoutDependency {
    ParentDependent,
    ContainedWhenBoundsKnown,
}

impl BoundaryParentLayoutDependency {
    pub(super) const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::ParentDependent | Self::ContainedWhenBoundsKnown => true,
        }
    }
}

impl BoundaryParentLayoutDependency {
    fn as_debug_str(self) -> &'static str {
        match self {
            Self::ParentDependent => "parent_dependent",
            Self::ContainedWhenBoundsKnown => "contained_when_bounds_known",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BoundaryLayoutDependencies {
    pub(super) parent: BoundaryParentLayoutDependency,
    pub(super) layout_definite: bool,
}

impl BoundaryLayoutDependencies {
    pub(super) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            parent,
            layout_definite: _,
        } = self;
        parent.retained_product_is_code_free()
    }
}

impl BoundaryLayoutDependencies {
    fn from_view_cache_flags(flags: ViewCacheFlags) -> Self {
        let parent = if flags.layout_contained_when_bounds_known() {
            BoundaryParentLayoutDependency::ContainedWhenBoundsKnown
        } else {
            BoundaryParentLayoutDependency::ParentDependent
        };
        Self {
            parent,
            layout_definite: flags.layout_definite,
        }
    }

    pub(super) fn allows_contained_relayout(self) -> bool {
        self.parent == BoundaryParentLayoutDependency::ContainedWhenBoundsKnown
            && self.layout_definite
    }
}

pub(super) struct ViewBoundaryState {
    pub(super) id: BoundaryId,
    pub(super) key: ViewBoundaryKey,
    pub(super) view: ViewId,
    pub(super) live_node: Option<NodeId>,
    pub(super) parent: Option<BoundaryId>,
    pub(super) kind: ViewBoundaryKind,
    pub(super) layout_dependencies: BoundaryLayoutDependencies,
    pub(super) frame_products: BoundaryFrameProducts,
}

impl ViewBoundaryState {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            id: _,
            key,
            view: _,
            live_node: _,
            parent: _,
            kind,
            layout_dependencies,
            frame_products,
        } = self;
        key.retained_product_is_code_free()
            && kind.retained_product_is_code_free()
            && layout_dependencies.retained_product_is_code_free()
            && frame_products.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::tree) struct DirtyBoundaryLayoutCandidate {
    boundary: BoundaryId,
    root: NodeId,
}

impl DirtyBoundaryLayoutCandidate {
    pub(in crate::tree) fn boundary(self) -> BoundaryId {
        self.boundary
    }

    pub(in crate::tree) fn root(self) -> NodeId {
        self.root
    }
}

pub(super) struct ViewBoundaryStore {
    entries: SlotMap<BoundaryId, ViewBoundaryState>,
    by_live_node: slotmap::SecondaryMap<NodeId, BoundaryId>,
    by_key: HashMap<ViewBoundaryKey, BoundaryId>,
    by_view: HashMap<ViewId, BoundaryId>,
    next_view_ordinal: u64,
}

impl ViewBoundaryStore {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            entries,
            by_live_node,
            by_key,
            by_view,
            next_view_ordinal: _,
        } = self;
        let _: &slotmap::SecondaryMap<NodeId, BoundaryId> = by_live_node;
        let _: &HashMap<ViewBoundaryKey, BoundaryId> = by_key;
        let _: &HashMap<ViewId, BoundaryId> = by_view;
        entries
            .values()
            .all(ViewBoundaryState::retained_product_is_code_free)
    }
}

impl Default for ViewBoundaryStore {
    fn default() -> Self {
        Self {
            entries: SlotMap::default(),
            by_live_node: slotmap::SecondaryMap::default(),
            by_key: HashMap::default(),
            by_view: HashMap::default(),
            next_view_ordinal: 1,
        }
    }
}

impl ViewBoundaryStore {
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn boundary_id_for_live_node(&self, node: NodeId) -> Option<BoundaryId> {
        self.by_live_node.get(node).copied()
    }

    pub(super) fn boundary_id_for_view(&self, view: ViewId) -> Option<BoundaryId> {
        self.by_view.get(&view).copied()
    }

    pub(super) fn boundary_id_for_key(&self, key: ViewBoundaryKey) -> Option<BoundaryId> {
        self.by_key.get(&key).copied()
    }

    pub(super) fn live_node_for_boundary(&self, id: BoundaryId) -> Option<NodeId> {
        self.entries.get(id).and_then(|state| {
            debug_assert_eq!(state.id, id);
            state.live_node
        })
    }

    pub(super) fn live_node_for_view(&self, view: ViewId) -> Option<NodeId> {
        let id = self.boundary_id_for_view(view)?;
        self.live_node_for_boundary(id)
    }

    pub(super) fn view_for_live_node(&self, node: NodeId) -> Option<ViewId> {
        let id = self.boundary_id_for_live_node(node)?;
        self.entries.get(id).map(|state| state.view)
    }

    pub(super) fn view_for_key(&self, key: ViewBoundaryKey) -> Option<ViewId> {
        let id = self.boundary_id_for_key(key)?;
        self.entries.get(id).map(|state| state.view)
    }

    pub(super) fn contains_live_node(&self, node: NodeId) -> bool {
        self.boundary_id_for_live_node(node).is_some()
    }

    pub(super) fn get_live(&self, node: NodeId) -> Option<&ViewBoundaryState> {
        let id = self.boundary_id_for_live_node(node)?;
        let state = self.entries.get(id)?;
        debug_assert_eq!(state.id, id);
        Some(state)
    }

    pub(super) fn get_live_mut(&mut self, node: NodeId) -> Option<&mut ViewBoundaryState> {
        let id = self.boundary_id_for_live_node(node)?;
        let state = self.entries.get_mut(id)?;
        debug_assert_eq!(state.id, id);
        Some(state)
    }

    pub(super) fn ensure_live(
        &mut self,
        node: NodeId,
        key: ViewBoundaryKey,
        parent: Option<BoundaryId>,
        flags: ViewCacheFlags,
        topology_epoch: LiveTopologyEpoch,
    ) -> Option<&mut ViewBoundaryState> {
        let id = self.ensure_boundary_for_key(key, parent, flags, topology_epoch);
        if let Some(old_id) = self.boundary_id_for_live_node(node)
            && old_id != id
        {
            self.detach_boundary_node(old_id, node);
        }

        if let Some(old_node) = self.entries.get(id)?.live_node
            && old_node != node
        {
            self.by_live_node.remove(old_node);
        }
        self.by_live_node.insert(node, id);
        let state = self.entries.get_mut(id)?;
        state.refresh_runtime(Some(node), parent, flags, topology_epoch);
        self.entries.get_mut(id)
    }

    pub(super) fn detach_live_node(&mut self, node: NodeId) -> Option<BoundaryId> {
        let id = self.by_live_node.remove(node)?;
        self.detach_boundary_node(id, node);
        Some(id)
    }

    pub(super) fn remove_live_node(&mut self, node: NodeId) -> Option<ViewBoundaryState> {
        let id = self.by_live_node.remove(node)?;
        let state = self.entries.remove(id)?;
        self.by_key.remove(&state.key);
        self.by_view.remove(&state.view);
        Some(state)
    }

    pub(super) fn remove_node(
        &mut self,
        node: NodeId,
        key: ViewBoundaryKey,
    ) -> Option<ViewBoundaryState> {
        let id = self
            .boundary_id_for_live_node(node)
            .or_else(|| self.boundary_id_for_key(key))?;
        if self
            .entries
            .get(id)
            .and_then(|state| state.live_node)
            .is_some_and(|live_node| live_node != node)
        {
            return None;
        }
        self.by_live_node.remove(node);
        let state = self.entries.remove(id)?;
        self.by_key.remove(&state.key);
        self.by_view.remove(&state.view);
        Some(state)
    }

    pub(super) fn iter_live(&self) -> impl Iterator<Item = (NodeId, &ViewBoundaryState)> + '_ {
        self.entries
            .iter()
            .filter_map(|(_, state)| state.live_node.map(|node| (node, state)))
    }

    pub(super) fn iter_live_mut(
        &mut self,
    ) -> impl Iterator<Item = (NodeId, &mut ViewBoundaryState)> + '_ {
        self.entries
            .iter_mut()
            .filter_map(|(_, state)| state.live_node.map(|node| (node, state)))
    }

    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut ViewBoundaryState> + '_ {
        self.entries.iter_mut().map(|(_, state)| state)
    }

    fn ensure_boundary_for_key(
        &mut self,
        key: ViewBoundaryKey,
        parent: Option<BoundaryId>,
        flags: ViewCacheFlags,
        topology_epoch: LiveTopologyEpoch,
    ) -> BoundaryId {
        if let Some(id) = self.boundary_id_for_key(key) {
            return id;
        }

        let view = self.allocate_view_id();
        let id = self.entries.insert_with_key(|id| {
            ViewBoundaryState::new_runtime(id, key, view, None, parent, flags, topology_epoch)
        });
        self.by_key.insert(key, id);
        self.by_view.insert(view, id);
        id
    }

    fn allocate_view_id(&mut self) -> ViewId {
        assert!(
            self.next_view_ordinal <= GENERATED_VIEW_ID_MAX_ORDINAL,
            "exhausted generated ViewId ordinals"
        );
        let ordinal = self.next_view_ordinal;
        self.next_view_ordinal = self
            .next_view_ordinal
            .checked_add(1)
            .expect("generated ViewId ordinal overflow");
        ViewId::from_raw(GENERATED_VIEW_ID_BASE | ordinal)
    }

    fn detach_boundary_node(&mut self, id: BoundaryId, node: NodeId) {
        if let Some(state) = self.entries.get_mut(id)
            && state.live_node == Some(node)
        {
            state.live_node = None;
            state.parent = None;
        }
    }
}

#[derive(Default)]
pub(super) struct BoundaryFrameProducts {
    pub(super) topology_epoch: LiveTopologyEpoch,
    pub(super) dirty: BoundaryDirtyState,
    pub(super) prepaint: BoundaryPrepaintState,
    pub(super) hit_test_bounds: bounds_tree::BoundaryHitTestBoundsState,
    pub(super) semantics: BoundarySemanticsState,
    pub(super) interaction_cache: BoundaryInteractionCacheState,
    pub(super) scene_fragment: BoundarySceneFragmentState,
    pub(super) paint_cache: BoundaryPaintCacheState,
}

impl BoundaryFrameProducts {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            topology_epoch: _,
            dirty,
            prepaint,
            hit_test_bounds,
            semantics,
            interaction_cache,
            scene_fragment,
            paint_cache,
        } = self;

        dirty.retained_product_is_code_free()
            && prepaint.retained_product_is_code_free()
            && hit_test_bounds.retained_product_is_code_free()
            && semantics.retained_product_is_code_free()
            && interaction_cache.retained_product_is_code_free()
            && scene_fragment.retained_product_is_code_free()
            && paint_cache.retained_product_is_code_free()
    }
}

impl BoundaryFrameProducts {
    fn clear_topology_dependent_products(&mut self) {
        self.prepaint.clear();
        self.hit_test_bounds.clear();
        self.semantics.clear();
        self.interaction_cache.clear();
        self.scene_fragment.clear();
        self.paint_cache.clear();
    }
}

impl ViewBoundaryState {
    fn new_runtime(
        id: BoundaryId,
        key: ViewBoundaryKey,
        view: ViewId,
        live_node: Option<NodeId>,
        parent: Option<BoundaryId>,
        flags: ViewCacheFlags,
        topology_epoch: LiveTopologyEpoch,
    ) -> Self {
        Self {
            id,
            key,
            view,
            live_node,
            parent,
            kind: if flags.enabled {
                ViewBoundaryKind::ViewCacheRoot
            } else {
                ViewBoundaryKind::Node
            },
            layout_dependencies: BoundaryLayoutDependencies::from_view_cache_flags(flags),
            frame_products: BoundaryFrameProducts {
                topology_epoch,
                ..Default::default()
            },
        }
    }

    fn refresh_runtime(
        &mut self,
        live_node: Option<NodeId>,
        parent: Option<BoundaryId>,
        flags: ViewCacheFlags,
        topology_epoch: LiveTopologyEpoch,
    ) {
        let next_kind = if flags.enabled {
            ViewBoundaryKind::ViewCacheRoot
        } else {
            ViewBoundaryKind::Node
        };
        let next_layout_dependencies = BoundaryLayoutDependencies::from_view_cache_flags(flags);
        let topology_sensitive_binding_changed = self.live_node != live_node
            || self.parent != parent
            || self.kind != next_kind
            || self.layout_dependencies != next_layout_dependencies;
        if topology_sensitive_binding_changed {
            self.frame_products.clear_topology_dependent_products();
        }
        self.live_node = live_node;
        self.parent = parent;
        self.kind = next_kind;
        self.layout_dependencies = next_layout_dependencies;
        self.frame_products.topology_epoch = topology_epoch;
    }
}

#[derive(Default)]
pub(in crate::tree) struct BoundaryPaintCacheState {
    entry: Option<PaintCacheEntry>,
}

impl BoundaryPaintCacheState {
    pub(in crate::tree) fn retained_product_is_code_free(&self) -> bool {
        let Self { entry } = self;
        match entry {
            Some(entry) => entry.retained_product_is_code_free(),
            None => true,
        }
    }
}

#[derive(Default)]
pub(in crate::tree) struct BoundaryInteractionCacheState {
    entry: Option<prepaint::InteractionCacheEntry>,
}

impl BoundaryInteractionCacheState {
    pub(in crate::tree) fn retained_product_is_code_free(&self) -> bool {
        let Self { entry } = self;
        match entry {
            Some(entry) => entry.retained_product_is_code_free(),
            None => true,
        }
    }
}

#[derive(Default)]
pub(in crate::tree) struct BoundarySemanticsState {
    snapshot: Option<Arc<SemanticsSnapshot>>,
    range: Option<(usize, usize)>,
}

impl BoundarySemanticsState {
    pub(in crate::tree) fn retained_product_is_code_free(&self) -> bool {
        let Self { snapshot, range: _ } = self;
        // SemanticsSnapshot is a fret-core data product; executable semantics hooks are kept in
        // the transient tree state and never enter this retained boundary cache.
        let _: &Option<Arc<SemanticsSnapshot>> = snapshot;
        true
    }
}

#[derive(Default)]
pub(in crate::tree) struct PaintCacheEntryState {
    entry: Option<PaintCacheEntry>,
}

impl PaintCacheEntryState {
    pub(in crate::tree) fn retained_product_is_code_free(&self) -> bool {
        let Self { entry } = self;
        match entry {
            Some(entry) => entry.retained_product_is_code_free(),
            None => true,
        }
    }
}

impl BoundaryInteractionCacheState {
    pub(super) fn entry(&self) -> Option<prepaint::InteractionCacheEntry> {
        self.entry
    }

    pub(super) fn set_entry(&mut self, entry: prepaint::InteractionCacheEntry) {
        self.entry = Some(entry);
    }

    pub(super) fn clear(&mut self) {
        self.entry = None;
    }

    pub(super) fn has_entry(&self) -> bool {
        self.entry.is_some()
    }
}

impl BoundaryPaintCacheState {
    pub(super) fn entry(&self) -> Option<PaintCacheEntry> {
        self.entry
    }

    pub(super) fn set_entry(&mut self, entry: PaintCacheEntry) {
        self.entry = Some(entry);
    }

    pub(super) fn clear(&mut self) {
        self.entry = None;
    }

    pub(super) fn translate_origin(&mut self, delta: Point) {
        if let Some(entry) = &mut self.entry {
            entry.origin = Point::new(entry.origin.x + delta.x, entry.origin.y + delta.y);
        }
    }

    pub(super) fn has_entry(&self) -> bool {
        self.entry.is_some()
    }
}

impl BoundarySemanticsState {
    pub(super) fn set_subtree(
        &mut self,
        snapshot: Arc<SemanticsSnapshot>,
        start: usize,
        end: usize,
    ) {
        if start >= end || end > snapshot.nodes.len() {
            self.clear();
            return;
        }
        self.snapshot = Some(snapshot);
        self.range = Some((start, end));
    }

    pub(super) fn clear(&mut self) {
        self.snapshot = None;
        self.range = None;
    }

    pub(super) fn reuse_subtree(
        &self,
        parent: Option<NodeId>,
        bounds: Rect,
        nodes: &mut Vec<SemanticsNode>,
    ) -> bool {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return false;
        };
        let Some((start, end)) = self.range else {
            return false;
        };
        let Some(range) = snapshot.nodes.get(start..end) else {
            return false;
        };
        let Some(previous_root) = range.first() else {
            return false;
        };
        if previous_root.parent != parent {
            return false;
        }

        if previous_root.bounds == bounds {
            nodes.extend(range.iter().cloned());
            return true;
        }

        if previous_root.bounds.size == bounds.size {
            let dx = bounds.origin.x - previous_root.bounds.origin.x;
            let dy = bounds.origin.y - previous_root.bounds.origin.y;
            nodes.extend(range.iter().cloned().map(|mut reused| {
                reused.bounds.origin =
                    Point::new(reused.bounds.origin.x + dx, reused.bounds.origin.y + dy);
                reused
            }));
            return true;
        }

        false
    }

    pub(super) fn has_subtree(&self) -> bool {
        self.snapshot.is_some() && self.range.is_some()
    }
}

impl PaintCacheEntryState {
    pub(super) fn entry(&self) -> Option<PaintCacheEntry> {
        self.entry
    }

    pub(super) fn set_entry(&mut self, entry: PaintCacheEntry) {
        self.entry = Some(entry);
    }

    pub(super) fn take_entry(&mut self) -> Option<PaintCacheEntry> {
        self.entry.take()
    }

    pub(super) fn translate_origin(&mut self, delta: Point) {
        if let Some(entry) = &mut self.entry {
            entry.origin = Point::new(entry.origin.x + delta.x, entry.origin.y + delta.y);
        }
    }

    #[cfg(test)]
    pub(super) fn has_entry(&self) -> bool {
        self.entry.is_some()
    }
}

#[derive(Default)]
pub(super) struct BoundaryDirtyState {
    reason: Option<(UiDebugInvalidationSource, UiDebugInvalidationDetail)>,
}

impl BoundaryDirtyState {
    pub(super) const fn retained_product_is_code_free(&self) -> bool {
        let Self { reason: _ } = self;
        true
    }
}

impl BoundaryDirtyState {
    pub(super) fn mark(
        &mut self,
        source: UiDebugInvalidationSource,
        detail: UiDebugInvalidationDetail,
    ) {
        self.reason = Some((source, detail));
    }

    pub(super) fn clear(&mut self) {
        self.reason = None;
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.reason.is_some()
    }

    pub(super) fn reason(&self) -> Option<(UiDebugInvalidationSource, UiDebugInvalidationDetail)> {
        self.reason
    }
}

#[derive(Default)]
pub(super) struct BoundaryPrepaintState {
    key: Option<crate::tree::paint_cache::PaintCacheKey>,
    virtual_list_window: Option<crate::tree::prepaint::VirtualListPrepaintWindowOutput>,
}

impl BoundaryPrepaintState {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            key,
            virtual_list_window,
        } = self;
        match key {
            Some(key) => {
                key.retained_product_is_code_free()
                    && match virtual_list_window {
                        Some(window) => window.retained_product_is_code_free(),
                        None => true,
                    }
            }
            None => true,
        }
    }
}

impl BoundaryPrepaintState {
    pub(super) fn clear(&mut self) {
        self.key = None;
        self.virtual_list_window = None;
    }

    pub(super) fn begin_outputs(&mut self, key: PaintCacheKey) {
        if self.key != Some(key) {
            self.key = Some(key);
            self.virtual_list_window = None;
        }
    }

    pub(super) fn set_virtual_list_window(
        &mut self,
        value: prepaint::VirtualListPrepaintWindowOutput,
    ) {
        self.virtual_list_window = Some(value);
    }

    pub(super) fn clear_virtual_list_window(&mut self) {
        self.virtual_list_window = None;
    }

    pub(super) fn virtual_list_window(&self) -> Option<&prepaint::VirtualListPrepaintWindowOutput> {
        self.virtual_list_window.as_ref()
    }
}

#[derive(Default)]
pub(super) struct BoundarySceneFragmentState {
    key: Option<crate::tree::paint_cache::PaintCacheKey>,
    product: Option<BoundarySceneFragmentProduct>,
    used_entries: usize,
    rejected_entries: usize,
    last_reject_reason: Option<BoundarySceneFragmentRejectReason>,
}

impl BoundarySceneFragmentState {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            key,
            product,
            used_entries: _,
            rejected_entries: _,
            last_reject_reason,
        } = self;
        match key {
            Some(key) if !key.retained_product_is_code_free() => false,
            _ => match product {
                Some(product) if !product.retained_product_is_code_free() => false,
                _ => match last_reject_reason {
                    Some(reason) => reason.retained_product_is_code_free(),
                    None => true,
                },
            },
        }
    }
}

impl BoundarySceneFragmentState {
    pub(super) fn clear(&mut self) {
        self.key = None;
        self.product = None;
        self.used_entries = 0;
        self.rejected_entries = 0;
        self.last_reject_reason = None;
    }

    pub(super) fn begin_fragment(&mut self, key: PaintCacheKey) {
        if self.key != Some(key) {
            self.key = Some(key);
            self.product = None;
            self.used_entries = 0;
            self.rejected_entries = 0;
            self.last_reject_reason = None;
        }
    }

    pub(super) fn publish_product(&mut self, product: BoundarySceneFragmentProduct) {
        self.product = Some(product);
    }

    pub(super) fn clear_product(&mut self) {
        self.product = None;
    }

    pub(super) fn slot_count(&self) -> usize {
        usize::from(self.product.is_some())
    }

    pub(super) fn entry_count(&self) -> usize {
        self.product
            .as_ref()
            .map_or(0, BoundarySceneFragmentProduct::planned_entry_count)
    }

    pub(super) fn chunk_count(&self) -> usize {
        self.product
            .as_ref()
            .map_or(0, BoundarySceneFragmentProduct::chunk_count)
    }

    pub(super) fn fingerprint(&self) -> u64 {
        self.product
            .as_ref()
            .map_or(0, BoundarySceneFragmentProduct::fingerprint)
    }

    pub(super) fn entry(&self, id: BoundarySceneFragmentId) -> Option<&BoundarySceneFragmentEntry> {
        self.product.as_ref()?.entry(id)
    }

    pub(super) fn record_used_entries(&mut self, count: usize) {
        self.used_entries = self.used_entries.saturating_add(count);
    }

    pub(super) fn record_rejected_entries(
        &mut self,
        count: usize,
        reason: BoundarySceneFragmentRejectReason,
    ) {
        self.rejected_entries = self.rejected_entries.saturating_add(count);
        self.last_reject_reason = Some(reason);
    }

    pub(super) fn used_entries(&self) -> usize {
        self.used_entries
    }

    pub(super) fn rejected_entries(&self) -> usize {
        self.rejected_entries
    }

    pub(super) fn last_reject_reason(&self) -> Option<BoundarySceneFragmentRejectReason> {
        self.last_reject_reason
    }
}

impl UiTree {
    fn view_boundary_key_for_node(&self, node: NodeId) -> Option<ViewBoundaryKey> {
        let entry = self.nodes.get(node)?;
        Some(match entry.element {
            Some(element) => ViewBoundaryKey::Element(element),
            None => ViewBoundaryKey::RuntimeNode(node),
        })
    }

    pub(in crate::tree) fn ensure_view_boundary_state(
        &mut self,
        node: NodeId,
    ) -> Option<&mut ViewBoundaryState> {
        let flags = self.nodes.get(node)?.view_cache;
        let key = self.view_boundary_key_for_node(node)?;
        let parent_node = self.nearest_parent_view_boundary_node(node);
        let parent = if let Some(parent_node) = parent_node {
            if self
                .view_boundaries
                .boundary_id_for_live_node(parent_node)
                .is_none()
            {
                let _ = self.ensure_view_boundary_state(parent_node);
            }
            self.view_boundaries.boundary_id_for_live_node(parent_node)
        } else {
            None
        };

        let topology_epoch = self.live_topology_epoch();
        let state = self
            .view_boundaries
            .ensure_live(node, key, parent, flags, topology_epoch)?;
        if let Some(entry) = self
            .retained_paint_cache_entries
            .remove(node)
            .and_then(|mut state| state.take_entry())
        {
            state.frame_products.paint_cache.set_entry(entry);
        }
        Some(state)
    }

    pub(in crate::tree) fn sync_view_boundary_state_for_node(&mut self, node: NodeId) {
        if self.nodes.get(node).is_none() {
            self.view_boundaries.remove_live_node(node);
            self.retained_paint_cache_entries.remove(node);
            return;
        }

        let should_be_runtime_boundary = self
            .nodes
            .get(node)
            .is_some_and(|n| n.view_cache.enabled || n.widget_prepaint_enabled);

        if self.view_boundaries.contains_live_node(node) || should_be_runtime_boundary {
            let _ = self.ensure_view_boundary_state(node);
        }
    }

    pub(in crate::tree) fn detach_view_boundary_state_for_subtree(&mut self, root: NodeId) {
        self.scratch_node_stack.clear();
        self.scratch_node_stack.push(root);
        while let Some(node) = self.scratch_node_stack.pop() {
            if node != root && self.root_to_layer.contains_key(&node) {
                continue;
            }
            if let Some(view) = self.view_boundaries.view_for_live_node(node) {
                self.dirty_view_frontier.clear_view(view);
            }
            self.view_boundaries.detach_live_node(node);
            if let Some(entry) = self.nodes.get(node) {
                self.scratch_node_stack
                    .extend(entry.children.iter().copied());
            }
        }
        self.debug_refresh_dirty_frontier_max();
    }

    pub(in crate::tree) fn sync_live_view_boundary_state_for_subtree(&mut self, root: NodeId) {
        self.scratch_node_stack.clear();
        self.scratch_node_stack.push(root);
        while let Some(node) = self.scratch_node_stack.pop() {
            if node != root && self.root_to_layer.contains_key(&node) {
                continue;
            }
            self.sync_view_boundary_state_for_node(node);
            if let Some(entry) = self.nodes.get(node) {
                self.scratch_node_stack
                    .extend(entry.children.iter().copied());
            }
        }
    }

    pub(in crate::tree) fn remove_view_boundary_state(
        &mut self,
        node: NodeId,
    ) -> Option<BoundaryId> {
        let key = self.view_boundary_key_for_node(node);
        let view = self
            .view_boundaries
            .view_for_live_node(node)
            .or_else(|| key.and_then(|key| self.view_boundaries.view_for_key(key)));
        let removed = if let Some(key) = key {
            self.view_boundaries
                .remove_node(node, key)
                .map(|state| state.id)
        } else {
            self.view_boundaries
                .remove_live_node(node)
                .map(|state| state.id)
        };
        self.retained_paint_cache_entries.remove(node);
        if let Some(view) = view {
            self.dirty_view_frontier.clear_view(view);
        }
        removed
    }

    pub(in crate::tree) fn paint_cache_entry_for_node(
        &self,
        node: NodeId,
    ) -> Option<PaintCacheEntry> {
        self.view_boundaries
            .get_live(node)
            .and_then(|state| state.frame_products.paint_cache.entry())
            .or_else(|| {
                self.retained_paint_cache_entries
                    .get(node)
                    .and_then(PaintCacheEntryState::entry)
            })
    }

    pub(in crate::tree) fn set_paint_cache_entry_for_node(
        &mut self,
        node: NodeId,
        entry: PaintCacheEntry,
    ) {
        if self.nodes.get(node).is_none() {
            return;
        }
        if let Some(boundary) = self.view_boundaries.get_live_mut(node) {
            boundary.frame_products.paint_cache.set_entry(entry);
            return;
        }
        if !self.retained_paint_cache_entries.contains_key(node) {
            self.retained_paint_cache_entries
                .insert(node, PaintCacheEntryState::default());
        }
        if let Some(state) = self.retained_paint_cache_entries.get_mut(node) {
            state.set_entry(entry);
        }
    }

    pub(in crate::tree) fn clear_paint_cache_entry_for_node(&mut self, node: NodeId) {
        if let Some(boundary) = self.view_boundaries.get_live_mut(node) {
            boundary.frame_products.paint_cache.clear();
        } else {
            self.retained_paint_cache_entries.remove(node);
        }
    }

    pub(in crate::tree) fn translate_paint_cache_entry_origin(
        &mut self,
        node: NodeId,
        delta: Point,
    ) {
        if let Some(boundary) = self.view_boundaries.get_live_mut(node) {
            boundary.frame_products.paint_cache.translate_origin(delta);
        } else if let Some(state) = self.retained_paint_cache_entries.get_mut(node) {
            state.translate_origin(delta);
        }
    }

    pub(in crate::tree) fn interaction_cache_entry_for_boundary(
        &self,
        node: NodeId,
    ) -> Option<prepaint::InteractionCacheEntry> {
        self.view_boundaries
            .get_live(node)
            .and_then(|state| state.frame_products.interaction_cache.entry())
    }

    pub(in crate::tree) fn set_interaction_cache_entry_for_boundary(
        &mut self,
        node: NodeId,
        entry: prepaint::InteractionCacheEntry,
    ) {
        let Some(boundary) = self.ensure_view_boundary_state(node) else {
            return;
        };
        boundary.frame_products.interaction_cache.set_entry(entry);
    }

    pub(in crate::tree) fn mark_boundary_layout_dirty(
        &mut self,
        node: NodeId,
        source: UiDebugInvalidationSource,
        detail: UiDebugInvalidationDetail,
    ) {
        let Some(boundary) = self.ensure_view_boundary_state(node) else {
            return;
        };
        let view = boundary.view;
        boundary.frame_products.dirty.mark(source, detail);
        self.dirty_view_frontier.mark_view(view);
        self.debug_refresh_dirty_frontier_max();
    }

    pub(in crate::tree) fn clear_boundary_layout_dirty(&mut self, node: NodeId) {
        let mut view = None;
        if let Some(boundary) = self.view_boundaries.get_live_mut(node) {
            view = Some(boundary.view);
            boundary.frame_products.dirty.clear();
        }
        if let Some(view) = view.or_else(|| self.view_boundaries.view_for_live_node(node)) {
            self.dirty_view_frontier.clear_view(view);
        }
        self.debug_refresh_dirty_frontier_max();
    }

    pub(in crate::tree) fn dirty_boundary_layout_candidates(
        &self,
    ) -> Vec<DirtyBoundaryLayoutCandidate> {
        self.dirty_view_frontier
            .iter_views()
            .filter_map(|view| {
                let boundary = self.view_boundaries.boundary_id_for_view(view)?;
                let root = self.view_boundaries.live_node_for_boundary(boundary)?;
                Some(DirtyBoundaryLayoutCandidate { boundary, root })
            })
            .collect()
    }

    #[cfg(test)]
    pub(in crate::tree) fn boundary_layout_dirty(&self, node: NodeId) -> bool {
        self.view_boundaries
            .get_live(node)
            .is_some_and(|state| state.frame_products.dirty.is_dirty())
    }

    pub(in crate::tree) fn boundary_layout_dirty_reason(
        &self,
        node: NodeId,
    ) -> Option<(UiDebugInvalidationSource, UiDebugInvalidationDetail)> {
        self.view_boundaries
            .get_live(node)
            .and_then(|state| state.frame_products.dirty.reason())
    }

    fn nearest_parent_view_boundary_node(&self, node: NodeId) -> Option<NodeId> {
        let mut current = self.live_parent_in_layer_forest(node);
        while let Some(id) = current {
            if self.view_boundaries.contains_live_node(id)
                || self
                    .nodes
                    .get(id)
                    .is_some_and(|n| n.view_cache.enabled || n.widget_prepaint_enabled)
            {
                return Some(id);
            }
            current = self.live_parent_in_layer_forest(id);
        }
        None
    }

    pub fn debug_boundary_prepaint_owner_for_node(&self, node: NodeId) -> &'static str {
        if self.view_boundaries.contains_live_node(node) {
            "view_boundary_prepaint_state"
        } else {
            "none"
        }
    }

    pub(in crate::tree) fn boundary_allows_contained_relayout(&self, node: NodeId) -> bool {
        self.view_boundaries.get_live(node).is_some_and(|state| {
            debug_assert_eq!(state.live_node, Some(node));
            state.layout_dependencies.allows_contained_relayout()
        })
    }

    pub(in crate::tree) fn debug_boundary_layout_dependency_for_node(
        &self,
        node: NodeId,
    ) -> Option<&'static str> {
        self.view_boundaries
            .get_live(node)
            .map(|state| state.layout_dependencies.parent.as_debug_str())
    }

    pub fn debug_boundary_stats(&self) -> Vec<UiDebugBoundaryStats> {
        if !self.debug_enabled {
            return Vec::new();
        }

        let mut out: Vec<UiDebugBoundaryStats> = self
            .view_boundaries
            .iter_live()
            .map(|(node, state)| UiDebugBoundaryStats {
                id: node,
                parent: state
                    .parent
                    .and_then(|id| self.view_boundaries.live_node_for_boundary(id)),
                element: self.nodes.get(node).and_then(|n| n.element),
                topology_epoch: state.frame_products.topology_epoch.as_u64(),
                kind: match state.kind {
                    ViewBoundaryKind::Node => "node",
                    ViewBoundaryKind::ViewCacheRoot => "view_cache_root",
                },
                source: match state.kind {
                    ViewBoundaryKind::Node => "runtime",
                    ViewBoundaryKind::ViewCacheRoot => "view_cache",
                },
                prepaint_owner: "view_boundary_prepaint_state",
                hit_test_bounds_owner: if state.frame_products.hit_test_bounds.has_frame_product() {
                    "view_boundary_hit_test_bounds_state"
                } else {
                    "none"
                },
                semantics_subtree_owner: if state.frame_products.semantics.has_subtree() {
                    "view_boundary_semantics_state"
                } else {
                    "none"
                },
                interaction_cache_owner: if state.frame_products.interaction_cache.has_entry() {
                    "view_boundary_interaction_cache_state"
                } else {
                    "none"
                },
                paint_cache_owner: if state.frame_products.paint_cache.has_entry() {
                    "view_boundary_paint_cache_state"
                } else {
                    "none"
                },
                scene_fragment_owner: if state.frame_products.scene_fragment.slot_count() > 0 {
                    "view_boundary_scene_fragment_state"
                } else {
                    "none"
                },
                scene_fragment_slots: state.frame_products.scene_fragment.slot_count(),
                scene_fragment_entries: state.frame_products.scene_fragment.entry_count(),
                scene_fragment_chunks: state.frame_products.scene_fragment.chunk_count(),
                scene_fragment_fingerprint: state.frame_products.scene_fragment.fingerprint(),
                scene_fragment_used_entries: state.frame_products.scene_fragment.used_entries(),
                scene_fragment_rejected_entries: state
                    .frame_products
                    .scene_fragment
                    .rejected_entries(),
                scene_fragment_reject_reason: state
                    .frame_products
                    .scene_fragment
                    .last_reject_reason()
                    .map(BoundarySceneFragmentRejectReason::as_str),
                layout_dependency: state.layout_dependencies.parent.as_debug_str(),
                layout_definite: state.layout_dependencies.layout_definite,
                layout_dirty: state.frame_products.dirty.is_dirty(),
                layout_dirty_source: state
                    .frame_products
                    .dirty
                    .reason()
                    .map(|(source, _)| source),
                layout_dirty_detail: state
                    .frame_products
                    .dirty
                    .reason()
                    .map(|(_, detail)| detail),
            })
            .collect();
        out.sort_by_key(|stats| stats.id.data().as_ffi());
        out
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_exists(&self, node: NodeId) -> bool {
        self.view_boundaries.contains_live_node(node)
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_parent(&self, node: NodeId) -> Option<NodeId> {
        self.view_boundaries
            .get_live(node)
            .and_then(|state| state.parent)
            .and_then(|id| self.view_boundaries.live_node_for_boundary(id))
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_topology_epoch(
        &self,
        node: NodeId,
    ) -> Option<LiveTopologyEpoch> {
        self.view_boundaries
            .get_live(node)
            .map(|state| state.frame_products.topology_epoch)
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_virtual_list_window(
        &self,
        node: NodeId,
    ) -> Option<&prepaint::VirtualListPrepaintWindowOutput> {
        self.view_boundaries
            .get_live(node)?
            .frame_products
            .prepaint
            .virtual_list_window()
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_allows_contained_relayout(&self, node: NodeId) -> bool {
        self.view_boundaries
            .get_live(node)
            .is_some_and(|state| state.layout_dependencies.allows_contained_relayout())
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_layout_dirty(&self, node: NodeId) -> bool {
        self.boundary_layout_dirty(node)
    }

    #[cfg(test)]
    pub(crate) fn test_dirty_view_frontier_empty(&self) -> bool {
        self.dirty_view_frontier.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn test_dirty_view_frontier_len(&self) -> usize {
        self.dirty_view_frontier.len()
    }

    #[cfg(test)]
    pub(crate) fn test_view_id_for_boundary_node(&self, node: NodeId) -> Option<ViewId> {
        self.view_boundaries.view_for_live_node(node)
    }

    #[cfg(test)]
    pub(in crate::tree) fn test_observation_subscriber_for_boundary_node(
        &self,
        node: NodeId,
    ) -> Option<ObservationSubscriber> {
        self.view_boundaries
            .boundary_id_for_live_node(node)
            .map(ObservationSubscriber::boundary)
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_paint_cache_has_entry(&self, node: NodeId) -> bool {
        self.view_boundaries
            .get_live(node)
            .is_some_and(|state| state.frame_products.paint_cache.has_entry())
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_interaction_cache_has_entry(&self, node: NodeId) -> bool {
        self.view_boundaries
            .get_live(node)
            .is_some_and(|state| state.frame_products.interaction_cache.has_entry())
    }

    #[cfg(test)]
    pub(crate) fn test_view_boundary_semantics_has_subtree(&self, node: NodeId) -> bool {
        self.view_boundaries
            .get_live(node)
            .is_some_and(|state| state.frame_products.semantics.has_subtree())
    }

    #[cfg(test)]
    pub(crate) fn test_paint_cache_entry_for_node_has_entry(&self, node: NodeId) -> bool {
        self.paint_cache_entry_for_node(node).is_some()
    }

    #[cfg(test)]
    pub(crate) fn test_retained_paint_cache_entry_store_has_entry(&self, node: NodeId) -> bool {
        self.retained_paint_cache_entries
            .get(node)
            .is_some_and(PaintCacheEntryState::has_entry)
    }

    #[cfg(test)]
    pub(crate) fn test_retained_paint_recording_ops_len(&self) -> usize {
        self.window_paint_replay.retained_recording_ops_len()
    }
}

#[cfg(test)]
mod dirty_view_frontier_tests {
    use super::*;

    #[test]
    fn dirty_view_frontier_coalesces_views_without_node_bridge() {
        let first = ViewId::from_raw(101);
        let second = ViewId::from_raw(202);
        let mut frontier = DirtyViewFrontier::default();

        assert!(frontier.mark_view(first));
        assert!(!frontier.mark_view(first));
        assert!(frontier.mark_view(second));

        assert_eq!(frontier.len(), 2);
        assert!(frontier.contains_view(first));
        let mut views: Vec<ViewId> = frontier.iter_views().collect();
        views.sort_by_key(|view| view.as_raw());
        assert_eq!(views, vec![first, second]);

        assert!(frontier.clear_view(first));
        assert!(!frontier.clear_view(first));
        assert_eq!(frontier.len(), 1);
    }
}

#[cfg(test)]
mod view_boundary_store_tests {
    use super::*;

    fn node(id: u64) -> NodeId {
        NodeId::from(slotmap::KeyData::from_ffi(id))
    }

    #[test]
    fn view_boundary_store_rebinds_element_view_without_treating_node_as_boundary_identity() {
        let first = node(1);
        let second = node(2);
        let key = ViewBoundaryKey::Element(GlobalElementId(10_001));
        let mut store = ViewBoundaryStore::default();
        let flags = ViewCacheFlags {
            enabled: true,
            layout_definite: true,
            ..Default::default()
        };

        let first_boundary = store
            .ensure_live(first, key, None, flags, LiveTopologyEpoch::default())
            .expect("first live boundary")
            .id;
        let view = store.view_for_live_node(first).expect("first live view");
        assert_ne!(view.as_raw(), first.data().as_ffi());
        assert_eq!(store.boundary_id_for_live_node(first), Some(first_boundary));
        assert_eq!(store.live_node_for_view(view), Some(first));

        assert_eq!(store.detach_live_node(first), Some(first_boundary));
        assert_eq!(store.live_node_for_view(view), None);
        assert_eq!(store.boundary_id_for_view(view), Some(first_boundary));

        let second_boundary = store
            .ensure_live(second, key, None, flags, LiveTopologyEpoch::default())
            .expect("rebound live boundary")
            .id;
        assert_eq!(second_boundary, first_boundary);
        assert_eq!(store.boundary_id_for_live_node(first), None);
        assert_eq!(
            store.boundary_id_for_live_node(second),
            Some(first_boundary)
        );
        assert_eq!(store.live_node_for_view(view), Some(second));
    }

    #[test]
    fn view_boundary_store_rebinding_same_node_to_new_element_allocates_new_view() {
        let node = node(1);
        let first_key = ViewBoundaryKey::Element(GlobalElementId(10_001));
        let second_key = ViewBoundaryKey::Element(GlobalElementId(10_002));
        let mut store = ViewBoundaryStore::default();
        let flags = ViewCacheFlags {
            enabled: true,
            layout_definite: true,
            ..Default::default()
        };

        let first_boundary = store
            .ensure_live(node, first_key, None, flags, LiveTopologyEpoch::default())
            .expect("first boundary")
            .id;
        let first_view = store.view_for_live_node(node).expect("first view");

        let second_boundary = store
            .ensure_live(node, second_key, None, flags, LiveTopologyEpoch::default())
            .expect("second boundary")
            .id;
        let second_view = store.view_for_live_node(node).expect("second view");

        assert_ne!(second_boundary, first_boundary);
        assert_ne!(second_view, first_view);
        assert_eq!(store.live_node_for_view(first_view), None);
        assert_eq!(store.live_node_for_view(second_view), Some(node));
    }
}

#[cfg(test)]
mod boundary_frame_products_tests {
    use super::*;
    use fret_core::{DrawOrder, Edges};

    fn node(id: u64) -> NodeId {
        NodeId::from(slotmap::KeyData::from_ffi(id))
    }

    fn paint_cache_key() -> PaintCacheKey {
        PaintCacheKey::new(
            Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
            1,
            1.0,
            crate::environment::EnvironmentCacheKey::legacy(1, 0),
            crate::tree::paint_style::PaintStyleState::default(),
            None,
            Transform2D::IDENTITY,
        )
    }

    #[test]
    fn boundary_frame_products_own_boundary_dirty_prepaint_interaction_scene_and_paint_cache_state()
    {
        let mut state = ViewBoundaryState::new_runtime(
            BoundaryId::null(),
            ViewBoundaryKey::RuntimeNode(node(1)),
            ViewId::from_raw(10_001),
            Some(node(1)),
            None,
            ViewCacheFlags {
                enabled: true,
                layout_definite: true,
                ..Default::default()
            },
            LiveTopologyEpoch::default(),
        );
        let key = paint_cache_key();

        state.frame_products.dirty.mark(
            UiDebugInvalidationSource::Notify,
            UiDebugInvalidationDetail::NotifyCall,
        );
        assert_eq!(
            state.frame_products.dirty.reason(),
            Some((
                UiDebugInvalidationSource::Notify,
                UiDebugInvalidationDetail::NotifyCall,
            ))
        );

        state.frame_products.prepaint.begin_outputs(key);
        state.frame_products.prepaint.set_virtual_list_window(
            prepaint::VirtualListPrepaintWindowOutput {
                element: GlobalElementId(42),
                binding: None,
                axis: fret_core::Axis::Vertical,
                len: 3,
                items_revision: 1,
                measure_mode: crate::element::VirtualListMeasureMode::Fixed,
                render_extent_revision: 0,
                extent_revision: 0,
                overscan: 1,
                estimate_row_height: Px(10.0),
                gap: Px(0.0),
                scroll_margin: Px(0.0),
                visible_range: None,
                rendered_range: None,
                window_range: None,
                membership_covers_requested_range: false,
                viewport: Px(30.0),
                offset: Px(0.0),
                #[cfg(test)]
                window_shift_kind: UiDebugVirtualListWindowShiftKind::None,
            },
        );
        assert_eq!(
            state
                .frame_products
                .prepaint
                .virtual_list_window()
                .map(|output| output.element),
            Some(GlobalElementId(42))
        );

        state
            .frame_products
            .hit_test_bounds
            .reuse_for_frame(FrameId(1));
        assert!(state.frame_products.hit_test_bounds.has_frame_product());

        state
            .frame_products
            .interaction_cache
            .set_entry(prepaint::InteractionCacheEntry {
                generation: 1,
                key,
                origin: Point::default(),
                start: 0,
                end: 2,
            });
        assert!(state.frame_products.interaction_cache.has_entry());

        let snapshot = Arc::new(SemanticsSnapshot {
            nodes: vec![
                SemanticsNode {
                    id: node(1),
                    parent: None,
                    role: SemanticsRole::Generic,
                    bounds: Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
                    flags: Default::default(),
                    test_id: None,
                    active_descendant: None,
                    pos_in_set: None,
                    set_size: None,
                    label: Some("boundary".to_string()),
                    value: None,
                    extra: Default::default(),
                    text_selection: None,
                    text_composition: None,
                    actions: Default::default(),
                    labelled_by: Vec::new(),
                    described_by: Vec::new(),
                    controls: Vec::new(),
                    inline_spans: Vec::new(),
                },
                SemanticsNode {
                    id: node(2),
                    parent: Some(node(1)),
                    role: SemanticsRole::Generic,
                    bounds: Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
                    flags: Default::default(),
                    test_id: None,
                    active_descendant: None,
                    pos_in_set: None,
                    set_size: None,
                    label: Some("child".to_string()),
                    value: None,
                    extra: Default::default(),
                    text_selection: None,
                    text_composition: None,
                    actions: Default::default(),
                    labelled_by: Vec::new(),
                    described_by: Vec::new(),
                    controls: Vec::new(),
                    inline_spans: Vec::new(),
                },
            ],
            ..Default::default()
        });
        state
            .frame_products
            .semantics
            .set_subtree(Arc::clone(&snapshot), 0, 2);
        assert!(state.frame_products.semantics.has_subtree());
        let mut reused = Vec::new();
        assert!(state.frame_products.semantics.reuse_subtree(
            None,
            Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
            &mut reused
        ));
        assert_eq!(reused.len(), 2);
        assert_eq!(reused[1].label.as_deref(), Some("child"));

        state.frame_products.scene_fragment.begin_fragment(key);
        let chunk = fret_core::SceneChunk::from_ops(Arc::from([SceneOp::Quad {
            order: DrawOrder(0),
            rect: Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
            background: Color::TRANSPARENT.into(),
            border: Edges::all(Px(0.0)),
            border_paint: Color::TRANSPARENT.into(),
            corner_radii: Corners::all(Px(0.0)),
        }]));
        let product = BoundarySceneFragmentProduct::try_new(
            3,
            [BoundarySceneFragmentEntry::new(
                BoundarySceneFragmentId::new(7),
                chunk.clone(),
                Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
                Point::default(),
            )],
        )
        .expect("unique fragment id");
        let expected_fingerprint = product.fingerprint();
        state.frame_products.scene_fragment.publish_product(product);
        state.frame_products.scene_fragment.record_used_entries(2);
        state
            .frame_products
            .scene_fragment
            .record_rejected_entries(1, BoundarySceneFragmentRejectReason::SourceMismatch);
        assert_eq!(state.frame_products.scene_fragment.slot_count(), 1);
        assert_eq!(state.frame_products.scene_fragment.entry_count(), 3);
        assert_eq!(state.frame_products.scene_fragment.chunk_count(), 1);
        assert_eq!(
            state.frame_products.scene_fragment.fingerprint(),
            expected_fingerprint
        );
        let entry = state
            .frame_products
            .scene_fragment
            .entry(BoundarySceneFragmentId::new(7))
            .expect("published fragment should remain directly addressable");
        assert_eq!(
            entry.fingerprint(),
            fret_core::SceneChunkManifestEntry::new(
                chunk,
                Rect::new(Point::default(), Size::new(Px(10.0), Px(10.0))),
                Point::default(),
            )
            .fingerprint()
        );
        assert_eq!(state.frame_products.scene_fragment.used_entries(), 2);
        assert_eq!(state.frame_products.scene_fragment.rejected_entries(), 1);
        assert_eq!(
            state.frame_products.scene_fragment.last_reject_reason(),
            Some(BoundarySceneFragmentRejectReason::SourceMismatch)
        );

        state.frame_products.paint_cache.set_entry(PaintCacheEntry {
            generation: 1,
            key,
            origin: Point::default(),
            start: 0,
            end: 1,
            text_blob_start: 0,
            text_blob_end: 0,
        });
        assert!(state.frame_products.paint_cache.has_entry());
        assert!(state.frame_products.retained_product_is_code_free());
    }
}
