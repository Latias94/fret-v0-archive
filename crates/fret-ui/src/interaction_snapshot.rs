use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use fret_core::AppWindowId;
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

/// Immutable, code-free interaction projection for one exact current publication.
pub(crate) struct InteractionSnapshot {
    source_window: AppWindowId,
    source_scope: ScopeId,
    source_publication: WindowPublicationId,
    focus: Option<StableInteractionTarget>,
}

impl InteractionSnapshot {
    pub(crate) fn capture(
        source_window: AppWindowId,
        source_scope: ScopeId,
        source_publication: WindowPublicationId,
        focus: Option<(GlobalElementId, KernelElementKind)>,
        targets: &InteractionTargetCatalog,
    ) -> Self {
        let focus = focus.and_then(|(element, kind)| {
            Some(StableInteractionTarget {
                provenance: targets.transferable_provenance(element)?,
                element,
                kind,
            })
        });

        Self {
            source_window,
            source_scope,
            source_publication,
            focus,
        }
    }

    pub(crate) const fn source_publication(&self) -> WindowPublicationId {
        self.source_publication
    }

    pub(crate) fn focus_for_candidate(
        &self,
        target_window: AppWindowId,
        target_scope: ScopeId,
        target_publication: WindowPublicationId,
    ) -> Option<StableInteractionTarget> {
        (self.source_window == target_window
            && self.source_scope == target_scope
            && self.source_publication != target_publication)
            .then(|| self.focus.clone())
            .flatten()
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
