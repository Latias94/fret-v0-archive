use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fret_core::{AppWindowId, Point};
use fret_runtime::entity::EntityId;
use fret_runtime::resource::ScopeId;
use fret_runtime::window_publication::{ViewPlacementId, WindowPublicationId};

use crate::GlobalElementId;
use crate::declarative::KernelElementKind;
use crate::element::ScrollAxis;
use crate::element_key::ElementKey;

/// Code-free ownership coordinate for one interaction target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum InteractionPlacement {
    WindowRoot,
    View(ViewPlacementId),
}

/// Exact code-free element membership for ordinary View placements.
///
/// The index is built while authoring identities are lowered, before the detached tree is
/// mounted. Publication handoff can therefore validate one placement-owned product through point
/// lookups instead of scanning retained topology or trusting coordinates carried by the product
/// itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ViewPlacementElementIndex {
    by_element: HashMap<GlobalElementId, ViewPlacementId>,
    by_placement: HashMap<ViewPlacementId, Arc<[GlobalElementId]>>,
}

impl ViewPlacementElementIndex {
    pub(crate) fn placement_for_element(
        &self,
        element: GlobalElementId,
    ) -> Option<ViewPlacementId> {
        self.by_element.get(&element).copied()
    }

    pub(crate) fn from_observations(
        observations: HashMap<GlobalElementId, Option<ViewPlacementId>>,
    ) -> Self {
        let mut by_element = HashMap::with_capacity(observations.len());
        let mut members: HashMap<ViewPlacementId, Vec<GlobalElementId>> = HashMap::new();
        for (element, placement) in observations {
            let Some(placement) = placement else {
                continue;
            };
            by_element.insert(element, placement);
            members.entry(placement).or_default().push(element);
        }
        let by_placement = members
            .into_iter()
            .map(|(placement, mut elements)| {
                elements.sort_unstable_by_key(|element| element.0);
                (placement, Arc::from(elements))
            })
            .collect();
        Self {
            by_element,
            by_placement,
        }
    }

    pub(crate) fn contains(&self, placement: ViewPlacementId, element: GlobalElementId) -> bool {
        self.by_element.get(&element) == Some(&placement)
    }

    pub(crate) fn members(&self, placement: ViewPlacementId) -> Option<&[GlobalElementId]> {
        self.by_placement.get(&placement).map(AsRef::as_ref)
    }

    pub(crate) fn preserving_placements(
        &self,
        excluded: &HashSet<ViewPlacementId>,
    ) -> Result<Self, ()> {
        let mut by_element = HashMap::new();
        by_element
            .try_reserve(self.by_element.len())
            .map_err(|_| ())?;
        let mut by_placement = HashMap::new();
        by_placement
            .try_reserve(self.by_placement.len())
            .map_err(|_| ())?;
        for (&placement, elements) in &self.by_placement {
            if excluded.contains(&placement) {
                continue;
            }
            by_placement.insert(placement, Arc::clone(elements));
            for &element in elements.iter() {
                if by_element.insert(element, placement).is_some() {
                    return Err(());
                }
            }
        }
        Ok(Self {
            by_element,
            by_placement,
        })
    }

    pub(crate) fn extend_exact(&mut self, other: Self) -> Result<(), ()> {
        self.by_element
            .try_reserve(other.by_element.len())
            .map_err(|_| ())?;
        self.by_placement
            .try_reserve(other.by_placement.len())
            .map_err(|_| ())?;
        if other
            .by_element
            .keys()
            .any(|element| self.by_element.contains_key(element))
            || other
                .by_placement
                .keys()
                .any(|placement| self.by_placement.contains_key(placement))
        {
            return Err(());
        }
        self.by_element.extend(other.by_element);
        self.by_placement.extend(other.by_placement);
        Ok(())
    }

    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        other
            .by_element
            .keys()
            .any(|element| self.by_element.contains_key(element))
            || other
                .by_placement
                .keys()
                .any(|placement| self.by_placement.contains_key(placement))
    }

    /// Removes one repeated placement-boundary observation from `other` after exact comparison.
    ///
    /// A placement-local render starts at the enclosing authoring context, so its logical root
    /// identity is observed once by the preserved parent and once by the fresh child render. The
    /// complete publication owns only the preserved copy; every other overlap remains invalid.
    pub(crate) fn discard_exact_duplicate_from(
        &self,
        other: &mut Self,
        element: GlobalElementId,
    ) -> Result<bool, ()> {
        let current = self.by_element.get(&element).copied();
        let fresh = other.by_element.get(&element).copied();
        if current != fresh {
            return Ok(false);
        }
        let Some(placement) = fresh else {
            return Ok(true);
        };
        let exact_membership = self
            .by_placement
            .get(&placement)
            .is_some_and(|elements| elements.contains(&element))
            && other
                .by_placement
                .get(&placement)
                .is_some_and(|elements| elements.contains(&element));
        if !exact_membership {
            return Ok(false);
        }

        let elements = other.by_placement.get(&placement).ok_or(())?;
        let mut remaining = Vec::new();
        remaining
            .try_reserve_exact(elements.len().saturating_sub(1))
            .map_err(|_| ())?;
        remaining.extend(
            elements
                .iter()
                .copied()
                .filter(|candidate| *candidate != element),
        );

        other.by_element.remove(&element);
        other.by_placement.remove(&placement);
        if !remaining.is_empty() {
            other.by_placement.insert(placement, Arc::from(remaining));
        }
        Ok(true)
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            by_element,
            by_placement,
        } = self;
        by_element.iter().all(|(element, placement)| {
            let _ = (element, placement);
            true
        }) && by_placement.iter().all(|(placement, elements)| {
            let _ = placement;
            elements.iter().all(|element| {
                let _ = element;
                true
            })
        })
    }
}

impl InteractionPlacement {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::WindowRoot => true,
            Self::View(_) => true,
        }
    }

    fn remap_view_placements<F>(self, remap: &F) -> Option<Self>
    where
        F: Fn(ViewPlacementId) -> Option<ViewPlacementId>,
    {
        match self {
            Self::WindowRoot => Some(Self::WindowRoot),
            Self::View(placement) => Some(Self::View(remap(placement)?)),
        }
    }
}

/// One exact, code-free segment in a transferable authoring identity path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum InteractionIdentitySegment {
    WindowRoot(Arc<str>),
    ViewPlacement(ViewPlacementId),
    Framework(Arc<str>),
    NamedRoot(Arc<str>),
    PositionalCallsite {
        file: Arc<str>,
        line: u32,
        column: u32,
        slot: u64,
    },
    NamedCallsite {
        file: Arc<str>,
        line: u32,
        column: u32,
        name: Arc<str>,
    },
    CanonicalKey {
        file: Arc<str>,
        line: u32,
        column: u32,
        key: ElementKey,
    },
}

impl InteractionIdentitySegment {
    fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::WindowRoot(root) | Self::Framework(root) | Self::NamedRoot(root) => {
                let _: &Arc<str> = root;
                true
            }
            Self::ViewPlacement(_) => true,
            Self::PositionalCallsite {
                file,
                line: _,
                column: _,
                slot: _,
            } => {
                let _: &Arc<str> = file;
                true
            }
            Self::NamedCallsite {
                file,
                line: _,
                column: _,
                name,
            } => {
                let _: &Arc<str> = file;
                let _: &Arc<str> = name;
                true
            }
            Self::CanonicalKey {
                file,
                line: _,
                column: _,
                key,
            } => {
                let _: &Arc<str> = file;
                key.retained_product_is_code_free()
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct InteractionIdentityPath(Arc<[InteractionIdentitySegment]>);

impl InteractionIdentityPath {
    fn retained_product_is_code_free(&self) -> bool {
        let Self(segments) = self;
        segments
            .iter()
            .all(InteractionIdentitySegment::retained_product_is_code_free)
    }

    fn root(segment: InteractionIdentitySegment) -> Self {
        Self(Arc::from([segment]))
    }

    fn pushed(&self, segment: InteractionIdentitySegment) -> Self {
        let mut segments = Vec::with_capacity(self.0.len().saturating_add(1));
        segments.extend(self.0.iter().cloned());
        segments.push(segment);
        Self(Arc::from(segments))
    }

    fn remap_view_placements<F>(&self, remap: &F) -> Option<Self>
    where
        F: Fn(ViewPlacementId) -> Option<ViewPlacementId>,
    {
        let mut segments = Vec::with_capacity(self.0.len());
        for segment in self.0.iter() {
            segments.push(match segment {
                InteractionIdentitySegment::ViewPlacement(placement) => {
                    InteractionIdentitySegment::ViewPlacement(remap(*placement)?)
                }
                other => other.clone(),
            });
        }
        Some(Self(Arc::from(segments)))
    }
}

/// The closed identity fact that permits one target to cross a publication boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum InteractionIdentityStability {
    WindowRoot,
    ViewPlacement,
    StableName,
}

impl InteractionIdentityStability {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::WindowRoot | Self::ViewPlacement | Self::StableName => true,
        }
    }
}

/// Identity state carried while lowering one authoring path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InteractionIdentityLineage {
    Unstable,
    Transferable {
        stability: InteractionIdentityStability,
        path: InteractionIdentityPath,
    },
    Poisoned,
}

impl InteractionIdentityLineage {
    pub(crate) fn window_root(root_name: &str) -> Self {
        Self::Transferable {
            stability: InteractionIdentityStability::WindowRoot,
            path: InteractionIdentityPath::root(InteractionIdentitySegment::WindowRoot(Arc::from(
                root_name,
            ))),
        }
    }

    pub(crate) fn view_placement(&self, placement: ViewPlacementId) -> Self {
        match self {
            Self::Unstable => Self::Unstable,
            Self::Transferable { path, .. } => Self::Transferable {
                stability: InteractionIdentityStability::ViewPlacement,
                path: path.pushed(InteractionIdentitySegment::ViewPlacement(placement)),
            },
            Self::Poisoned => Self::Poisoned,
        }
    }

    pub(crate) fn inherit(&self, segment: InteractionIdentitySegment) -> Self {
        match self {
            Self::Unstable => Self::Unstable,
            Self::Transferable { stability, path } => Self::Transferable {
                stability: *stability,
                path: path.pushed(segment),
            },
            Self::Poisoned => Self::Poisoned,
        }
    }

    pub(crate) fn stable_name(&self, segment: InteractionIdentitySegment) -> Self {
        match self {
            Self::Unstable => Self::Unstable,
            Self::Transferable { path, .. } => Self::Transferable {
                stability: InteractionIdentityStability::StableName,
                path: path.pushed(segment),
            },
            Self::Poisoned => Self::Poisoned,
        }
    }

    pub(crate) const fn poison(&self) -> Self {
        Self::Poisoned
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Unstable | Self::Poisoned => true,
            Self::Transferable { stability, path } => {
                stability.retained_product_is_code_free() && path.retained_product_is_code_free()
            }
        }
    }

    fn provenance(&self, placement: InteractionPlacement) -> Option<InteractionTargetProvenance> {
        let Self::Transferable { stability, path } = self else {
            return None;
        };
        Some(InteractionTargetProvenance {
            placement,
            stability: *stability,
            path: path.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct InteractionTargetProvenance {
    placement: InteractionPlacement,
    stability: InteractionIdentityStability,
    path: InteractionIdentityPath,
}

impl InteractionTargetProvenance {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            placement,
            stability,
            path,
        } = self;
        placement.retained_product_is_code_free()
            && stability.retained_product_is_code_free()
            && path.retained_product_is_code_free()
    }

    fn remap_view_placements<F>(self, remap: &F) -> Option<Self>
    where
        F: Fn(ViewPlacementId) -> Option<ViewPlacementId>,
    {
        Some(Self {
            placement: self.placement.remap_view_placements(remap)?,
            stability: self.stability,
            path: self.path.remap_view_placements(remap)?,
        })
    }
}

/// Exhaustive lowering-time catalog for targets that may cross an ordinary republication.
///
/// An identity seen through an unstable, unkeyed, or conflicting exact path is permanently
/// rejected for the candidate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InteractionTargetCatalog {
    transferable: HashMap<GlobalElementId, InteractionTargetProvenance>,
    rejected: HashSet<GlobalElementId>,
}

impl InteractionTargetCatalog {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            transferable,
            rejected: _,
        } = self;
        transferable
            .values()
            .all(InteractionTargetProvenance::retained_product_is_code_free)
    }

    pub(crate) fn record(
        &mut self,
        element: GlobalElementId,
        placement: InteractionPlacement,
        lineage: &InteractionIdentityLineage,
    ) {
        let Some(candidate) = lineage.provenance(placement) else {
            self.transferable.remove(&element);
            self.rejected.insert(element);
            return;
        };
        if self.rejected.contains(&element) {
            return;
        }

        if self.transferable.insert(element, candidate).is_some() {
            self.transferable.remove(&element);
            self.rejected.insert(element);
        }
    }

    pub(crate) fn transferable_provenance(
        &self,
        element: GlobalElementId,
    ) -> Option<InteractionTargetProvenance> {
        self.transferable.get(&element).cloned()
    }

    pub(crate) fn contains_exact_authoring_context(
        &self,
        element: GlobalElementId,
        placement: InteractionPlacement,
        lineage: &InteractionIdentityLineage,
    ) -> bool {
        match lineage.provenance(placement) {
            Some(provenance) => {
                !self.rejected.contains(&element)
                    && self.transferable.get(&element) == Some(&provenance)
            }
            None => self.rejected.contains(&element) && !self.transferable.contains_key(&element),
        }
    }

    pub(crate) fn excluding_elements(
        &self,
        excluded: &HashSet<GlobalElementId>,
    ) -> Result<Self, ()> {
        let mut transferable = HashMap::new();
        transferable
            .try_reserve(self.transferable.len())
            .map_err(|_| ())?;
        let mut rejected = HashSet::new();
        rejected.try_reserve(self.rejected.len()).map_err(|_| ())?;
        for (&element, provenance) in &self.transferable {
            if !excluded.contains(&element) {
                transferable.insert(element, provenance.clone());
            }
        }
        for &element in &self.rejected {
            if !excluded.contains(&element) && !self.transferable.contains_key(&element) {
                rejected.insert(element);
            }
        }
        Ok(Self {
            transferable,
            rejected,
        })
    }

    pub(crate) fn extend_exact(&mut self, other: Self) -> Result<(), ()> {
        self.transferable
            .try_reserve(other.transferable.len())
            .map_err(|_| ())?;
        self.rejected
            .try_reserve(other.rejected.len())
            .map_err(|_| ())?;
        if other.transferable.keys().any(|element| {
            self.transferable.contains_key(element) || self.rejected.contains(element)
        }) || other.rejected.iter().any(|element| {
            self.transferable.contains_key(element) || self.rejected.contains(element)
        }) {
            return Err(());
        }
        self.transferable.extend(other.transferable);
        self.rejected.extend(other.rejected);
        Ok(())
    }

    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        other.transferable.keys().any(|element| {
            self.transferable.contains_key(element) || self.rejected.contains(element)
        }) || other.rejected.iter().any(|element| {
            self.transferable.contains_key(element) || self.rejected.contains(element)
        })
    }

    /// Removes one repeated placement-boundary provenance from `other` after exact comparison.
    pub(crate) fn discard_exact_duplicate_from(
        &self,
        other: &mut Self,
        element: GlobalElementId,
    ) -> bool {
        let exact = match (
            self.transferable.get(&element),
            other.transferable.get(&element),
            self.rejected.contains(&element),
            other.rejected.contains(&element),
        ) {
            (Some(current), Some(fresh), false, false) => current == fresh,
            (None, None, true, true) | (None, None, false, false) => true,
            _ => false,
        };
        if !exact {
            return false;
        }
        other.transferable.remove(&element);
        other.rejected.remove(&element);
        true
    }

    #[cfg(test)]
    pub(crate) fn target_is_within_canonical_key(
        &self,
        element: GlobalElementId,
        expected: &ElementKey,
    ) -> bool {
        self.transferable.get(&element).is_some_and(|provenance| {
            provenance.path.0.iter().any(|segment| {
                matches!(
                    segment,
                    InteractionIdentitySegment::CanonicalKey { key, .. } if key == expected
                )
            })
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StableInteractionTarget {
    pub(crate) provenance: InteractionTargetProvenance,
    pub(crate) element: GlobalElementId,
    pub(crate) kind: KernelElementKind,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StableScrollTarget {
    pub(crate) target: StableInteractionTarget,
    pub(crate) axis: ScrollAxis,
    offset: FiniteScrollOffset,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct FiniteScrollOffset(Point);

impl FiniteScrollOffset {
    fn new(offset: Point) -> Option<Self> {
        (offset.x.0.is_finite() && offset.y.0.is_finite() && offset.x.0 >= 0.0 && offset.y.0 >= 0.0)
            .then_some(Self(offset))
    }

    const fn get(self) -> Point {
        self.0
    }

    const fn retained_product_is_code_free(&self) -> bool {
        let Self(_offset) = self;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewPlacementOccurrence {
    element: GlobalElementId,
    entity: EntityId,
    placement: ViewPlacementId,
}

impl ViewPlacementOccurrence {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            element: _,
            entity: _,
            placement: _,
        } = self;
        true
    }
}

impl StableInteractionTarget {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            provenance,
            element: _,
            kind,
        } = self;
        provenance.retained_product_is_code_free() && kind.retained_product_is_code_free()
    }

    fn remap_view_placements<F>(self, remap: &F) -> Option<Self>
    where
        F: Fn(ViewPlacementId) -> Option<ViewPlacementId>,
    {
        Some(Self {
            provenance: self.provenance.remap_view_placements(remap)?,
            element: self.element,
            kind: self.kind,
        })
    }
}

/// Closed, code-free disposition of the platform-owned IME preedit transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImePreeditDisposition {
    Idle,
    Active,
}

impl ImePreeditDisposition {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Idle | Self::Active => true,
        }
    }

    pub(crate) const fn from_active(active: bool) -> Self {
        if active { Self::Active } else { Self::Idle }
    }

    pub(crate) const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Immutable, code-free interaction projection for one exact current publication.
pub(crate) struct InteractionSnapshot {
    source_window: AppWindowId,
    source_scope: ScopeId,
    source_publication: WindowPublicationId,
    ime_preedit: ImePreeditDisposition,
    view_placements: Arc<[ViewPlacementOccurrence]>,
    focus: Option<StableInteractionTarget>,
    focus_fallback: Option<StableInteractionTarget>,
    focus_fallback_to_active_layer: bool,
    scroll: Arc<[StableScrollTarget]>,
}

impl InteractionSnapshot {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            source_window: _,
            source_scope: _,
            source_publication: _,
            ime_preedit,
            view_placements,
            focus,
            focus_fallback,
            focus_fallback_to_active_layer: _,
            scroll,
        } = self;
        ime_preedit.retained_product_is_code_free()
            && view_placements
                .iter()
                .all(ViewPlacementOccurrence::retained_product_is_code_free)
            && focus
                .as_ref()
                .is_none_or(StableInteractionTarget::retained_product_is_code_free)
            && focus_fallback
                .as_ref()
                .is_none_or(StableInteractionTarget::retained_product_is_code_free)
            && scroll
                .iter()
                .all(StableScrollTarget::retained_product_is_code_free)
    }

    pub(crate) fn capture(
        source_window: AppWindowId,
        source_scope: ScopeId,
        source_publication: WindowPublicationId,
        ime_preedit: ImePreeditDisposition,
        focus: Option<(GlobalElementId, KernelElementKind)>,
        focus_fallback: Option<(GlobalElementId, KernelElementKind)>,
        focus_fallback_to_active_layer: bool,
        targets: &InteractionTargetCatalog,
        view_placements: impl IntoIterator<Item = (GlobalElementId, EntityId, ViewPlacementId)>,
        scroll: impl IntoIterator<Item = (StableInteractionTarget, ScrollAxis, Point)>,
    ) -> Self {
        let focus = focus.and_then(|(element, kind)| {
            Some(StableInteractionTarget {
                provenance: targets.transferable_provenance(element)?,
                element,
                kind,
            })
        });
        let focus_fallback = focus_fallback.and_then(|(element, kind)| {
            Some(StableInteractionTarget {
                provenance: targets.transferable_provenance(element)?,
                element,
                kind,
            })
        });
        let mut view_placements = view_placements
            .into_iter()
            .map(|(element, entity, placement)| ViewPlacementOccurrence {
                element,
                entity,
                placement,
            })
            .collect::<Vec<_>>();
        view_placements.sort_unstable_by_key(|occurrence| occurrence.element.0);
        let mut scroll_by_element = HashMap::new();
        let mut rejected_scroll_elements = HashSet::new();
        for (target, axis, offset) in scroll {
            let element = target.element;
            if rejected_scroll_elements.contains(&element) {
                continue;
            }
            let Some(offset) = FiniteScrollOffset::new(offset) else {
                scroll_by_element.remove(&element);
                rejected_scroll_elements.insert(element);
                continue;
            };
            let scroll_target = StableScrollTarget {
                target,
                axis,
                offset,
            };
            if scroll_by_element.insert(element, scroll_target).is_some() {
                scroll_by_element.remove(&element);
                rejected_scroll_elements.insert(element);
            }
        }
        let mut scroll = scroll_by_element.into_values().collect::<Vec<_>>();
        scroll.sort_unstable_by_key(|target| target.target.element.0);

        Self {
            source_window,
            source_scope,
            source_publication,
            ime_preedit,
            view_placements: Arc::from(view_placements),
            focus,
            focus_fallback,
            focus_fallback_to_active_layer,
            scroll: Arc::from(scroll),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) const fn source_publication(&self) -> WindowPublicationId {
        self.source_publication
    }

    pub(crate) fn source_coordinate_matches(
        &self,
        source_window: AppWindowId,
        source_scope: ScopeId,
        source_publication: WindowPublicationId,
    ) -> bool {
        self.source_window == source_window
            && self.source_scope == source_scope
            && self.source_publication == source_publication
    }

    #[cfg(test)]
    pub(crate) fn replace_source_publication_for_test(
        &mut self,
        source_publication: WindowPublicationId,
    ) {
        self.source_publication = source_publication;
    }

    pub(crate) const fn ime_preedit_disposition(&self) -> ImePreeditDisposition {
        self.ime_preedit
    }

    pub(crate) fn focus_for_candidate(
        &self,
        target_window: AppWindowId,
        target_scope: ScopeId,
        target_publication: WindowPublicationId,
        candidate_view_placements: impl IntoIterator<
            Item = (GlobalElementId, EntityId, ViewPlacementId),
        >,
    ) -> Option<StableInteractionTarget> {
        let target = self
            .candidate_coordinate_matches(target_window, target_scope, target_publication)
            .then(|| self.focus.clone())
            .flatten()?;
        let candidate_view_placements = candidate_view_placements
            .into_iter()
            .map(|(element, entity, placement)| ViewPlacementOccurrence {
                element,
                entity,
                placement,
            })
            .collect::<Vec<_>>();
        target.remap_view_placements(&|source| {
            self.replacement_view_placement(source, &candidate_view_placements)
        })
    }

    pub(crate) fn focus_fallback_for_candidate(
        &self,
        target_window: AppWindowId,
        target_scope: ScopeId,
        target_publication: WindowPublicationId,
        candidate_view_placements: impl IntoIterator<
            Item = (GlobalElementId, EntityId, ViewPlacementId),
        >,
    ) -> Option<StableInteractionTarget> {
        let target = self
            .candidate_coordinate_matches(target_window, target_scope, target_publication)
            .then(|| self.focus_fallback.clone())
            .flatten()?;
        let candidate_view_placements = candidate_view_placements
            .into_iter()
            .map(|(element, entity, placement)| ViewPlacementOccurrence {
                element,
                entity,
                placement,
            })
            .collect::<Vec<_>>();
        target.remap_view_placements(&|source| {
            self.replacement_view_placement(source, &candidate_view_placements)
        })
    }

    pub(crate) const fn should_fallback_focus_to_active_layer(&self) -> bool {
        self.focus_fallback_to_active_layer
    }

    pub(crate) fn scroll_for_candidate(
        &self,
        target_window: AppWindowId,
        target_scope: ScopeId,
        target_publication: WindowPublicationId,
        candidate_view_placements: impl IntoIterator<
            Item = (GlobalElementId, EntityId, ViewPlacementId),
        >,
    ) -> Vec<StableScrollTarget> {
        if !self.candidate_coordinate_matches(target_window, target_scope, target_publication) {
            return Vec::new();
        }
        let candidate_view_placements = candidate_view_placements
            .into_iter()
            .map(|(element, entity, placement)| ViewPlacementOccurrence {
                element,
                entity,
                placement,
            })
            .collect::<Vec<_>>();
        self.scroll
            .iter()
            .filter_map(|scroll| {
                Some(StableScrollTarget {
                    target: scroll.target.clone().remap_view_placements(&|source| {
                        self.replacement_view_placement(source, &candidate_view_placements)
                    })?,
                    axis: scroll.axis,
                    offset: scroll.offset,
                })
            })
            .collect()
    }

    fn candidate_coordinate_matches(
        &self,
        target_window: AppWindowId,
        target_scope: ScopeId,
        target_publication: WindowPublicationId,
    ) -> bool {
        self.source_window == target_window
            && self.source_scope == target_scope
            && self.source_publication != target_publication
    }

    fn replacement_view_placement(
        &self,
        source: ViewPlacementId,
        candidate_view_placements: &[ViewPlacementOccurrence],
    ) -> Option<ViewPlacementId> {
        let mut source_occurrence = None;
        for occurrence in self.view_placements.iter().copied() {
            if occurrence.placement != source {
                continue;
            }
            if source_occurrence.replace(occurrence).is_some() {
                return None;
            }
        }
        let source_occurrence = source_occurrence?;

        let mut replacement_occurrence = None;
        for occurrence in candidate_view_placements.iter().copied() {
            if occurrence.element != source_occurrence.element
                || occurrence.entity != source_occurrence.entity
            {
                continue;
            }
            if replacement_occurrence.replace(occurrence).is_some() {
                return None;
            }
        }
        let replacement_occurrence = replacement_occurrence?;
        if candidate_view_placements
            .iter()
            .filter(|occurrence| occurrence.placement == replacement_occurrence.placement)
            .count()
            != 1
        {
            return None;
        }
        Some(replacement_occurrence.placement)
    }
}

impl StableScrollTarget {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            target,
            axis,
            offset,
        } = self;
        target.retained_product_is_code_free()
            && axis.retained_product_is_code_free()
            && offset.retained_product_is_code_free()
    }

    pub(crate) const fn offset(&self) -> Point {
        self.offset.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transferable_lineage() -> InteractionIdentityLineage {
        InteractionIdentityLineage::window_root("test-root").stable_name(
            InteractionIdentitySegment::NamedCallsite {
                file: Arc::from("tests.rs"),
                line: 1,
                column: 2,
                name: Arc::from("target"),
            },
        )
    }

    #[test]
    fn duplicate_or_unstable_registration_permanently_rejects_the_identity() {
        let element = GlobalElementId(7);
        let placement = InteractionPlacement::WindowRoot;
        let mut targets = InteractionTargetCatalog::default();
        targets.record(element, placement, &transferable_lineage());
        assert!(targets.transferable_provenance(element).is_some());

        targets.record(element, placement, &transferable_lineage());
        assert_eq!(targets.transferable_provenance(element), None);

        let element = GlobalElementId(8);
        targets.record(element, placement, &transferable_lineage());
        targets.record(element, placement, &InteractionIdentityLineage::Poisoned);
        targets.record(element, placement, &transferable_lineage());

        assert_eq!(targets.transferable_provenance(element), None);
    }

    #[test]
    fn focus_only_patch_excludes_text_targets_until_selection_and_ime_are_closed() {
        let target = crate::declarative::frame::ElementInstance::TextInputRegion(
            crate::element::TextInputRegionProps::default(),
        );
        assert!(!target.allows_focus_only_interaction_patch_target());
    }

    #[test]
    fn ime_preedit_disposition_is_closed_and_payload_free() {
        assert_eq!(
            ImePreeditDisposition::from_active(false),
            ImePreeditDisposition::Idle
        );
        assert_eq!(
            ImePreeditDisposition::from_active(true),
            ImePreeditDisposition::Active
        );
        assert!(!ImePreeditDisposition::Idle.is_active());
        assert!(ImePreeditDisposition::Active.is_active());
    }

    #[test]
    fn snapshot_inventory_and_source_coordinate_are_exact() {
        let mut app = fret_runtime::Application::new();
        let scope = app
            .create_window_scope(
                fret_runtime::resource::ScopeKey::from_u128(0x3444_4f10),
                "interaction snapshot source",
                None,
            )
            .unwrap();
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
        let source = app
            .begin_window_publication(&authority, scope)
            .unwrap()
            .id();
        let stale = app
            .begin_window_publication(&authority, scope)
            .unwrap()
            .id();
        let window = AppWindowId::default();
        let snapshot = InteractionSnapshot::capture(
            window,
            scope,
            source,
            ImePreeditDisposition::Idle,
            None,
            None,
            false,
            &InteractionTargetCatalog::default(),
            [],
            [],
        );

        assert!(snapshot.retained_product_is_code_free());
        assert!(snapshot.source_coordinate_matches(window, scope, source));
        assert!(!snapshot.source_coordinate_matches(window, scope, stale));

        app.close_window_scope(scope).unwrap();
        drop(authority);
    }

    #[test]
    fn scroll_snapshot_rejects_non_finite_offsets() {
        assert_eq!(
            FiniteScrollOffset::new(Point::default()),
            Some(FiniteScrollOffset(Point::default()))
        );
        assert_eq!(
            FiniteScrollOffset::new(Point::new(fret_core::Px(f32::INFINITY), fret_core::Px(0.0),)),
            None
        );
        assert_eq!(
            FiniteScrollOffset::new(Point::new(fret_core::Px(0.0), fret_core::Px(f32::NAN))),
            None
        );
        assert_eq!(
            FiniteScrollOffset::new(Point::new(fret_core::Px(-1.0), fret_core::Px(0.0))),
            None
        );
    }

    #[test]
    fn traversal_and_layer_hook_gates_do_not_create_programmatic_focus_barriers() {
        let traversal = crate::declarative::frame::ElementInstance::FocusTraversalGate(
            crate::element::FocusTraversalGateProps {
                traverse: false,
                ..Default::default()
            },
        );
        let layer_hook = crate::declarative::frame::ElementInstance::LayerInteractionRoot(
            crate::declarative::frame::LayerInteractionRootProps {
                enabled: false,
                ..Default::default()
            },
        );

        assert!(traversal.allows_interaction_patch_descendant());
        assert!(layer_hook.allows_interaction_patch_descendant());
    }
}
