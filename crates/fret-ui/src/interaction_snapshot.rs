use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fret_core::AppWindowId;
use fret_runtime::entity::EntityId;
use fret_runtime::resource::ScopeId;
use fret_runtime::window_publication::{ViewPlacementId, WindowPublicationId};

use crate::GlobalElementId;
use crate::declarative::KernelElementKind;

/// Code-free ownership coordinate for one interaction target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum InteractionPlacement {
    WindowRoot,
    View(ViewPlacementId),
}

impl InteractionPlacement {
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
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct InteractionIdentityPath(Arc<[InteractionIdentitySegment]>);

impl InteractionIdentityPath {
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StableInteractionTarget {
    pub(crate) provenance: InteractionTargetProvenance,
    pub(crate) element: GlobalElementId,
    pub(crate) kind: KernelElementKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewPlacementOccurrence {
    element: GlobalElementId,
    entity: EntityId,
    placement: ViewPlacementId,
}

impl StableInteractionTarget {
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
}

impl InteractionSnapshot {
    pub(crate) fn capture(
        source_window: AppWindowId,
        source_scope: ScopeId,
        source_publication: WindowPublicationId,
        ime_preedit: ImePreeditDisposition,
        focus: Option<(GlobalElementId, KernelElementKind)>,
        targets: &InteractionTargetCatalog,
        view_placements: impl IntoIterator<Item = (GlobalElementId, EntityId, ViewPlacementId)>,
    ) -> Self {
        let focus = focus.and_then(|(element, kind)| {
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

        Self {
            source_window,
            source_scope,
            source_publication,
            ime_preedit,
            view_placements: Arc::from(view_placements),
            focus,
        }
    }

    pub(crate) const fn source_publication(&self) -> WindowPublicationId {
        self.source_publication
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
        let target = (self.source_window == target_window
            && self.source_scope == target_scope
            && self.source_publication != target_publication)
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
