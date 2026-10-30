//! Private custody plans for unchanged shared descriptions in a partial publication.

use super::*;
use crate::declarative::ElementRecord;
use crate::declarative::frame::FrameRecordHandle;
use crate::tree::PreparedKernelTransfer;

#[cfg(test)]
std::thread_local! {
    static REJECT_HANDOFF_APPLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) struct RejectedKernelHandoffForTest;

#[cfg(test)]
impl Drop for RejectedKernelHandoffForTest {
    fn drop(&mut self) {
        REJECT_HANDOFF_APPLY.set(false);
    }
}

#[cfg(test)]
pub(super) fn reject_kernel_handoff_for_test() -> RejectedKernelHandoffForTest {
    assert!(!REJECT_HANDOFF_APPLY.replace(true));
    RejectedKernelHandoffForTest
}

/// Temporary source coordinates, kept outside the immutable data block.
pub(super) struct SharedKernelSource {
    pub(super) node: NodeId,
    pub(super) record: FrameRecordHandle,
}

/// A plan borrows no executable authority and never mutates the current product during prepare.
pub(super) struct PreparedSharedKernelHandoff {
    source: WindowPublicationId,
    target: WindowPublicationId,
    window: AppWindowId,
    scope: fret_runtime::resource::ScopeId,
    kernels: Vec<PreparedKernelTransfer>,
}

impl PreparedSharedKernelHandoff {
    pub(super) fn prepare(
        source: &WindowUiPublication,
        target: &DetachedWindowUiPublication,
        sources: Vec<SharedKernelSource>,
        preserved: &HashSet<ViewPlacementId>,
    ) -> Result<Self, AuthoringError> {
        let mismatch = || WindowPublicationError::PlacementPlanMismatch {
            publication: target.id,
        };
        if source.id == target.id
            || source.platform_window != target.platform_window
            || source.window_scope != target.window_scope
        {
            return Err(mismatch().into());
        }
        if !sources.is_empty()
            && source
                .candidate
                .frame
                .environment
                .as_ref()
                .is_none_or(|environment| {
                    target
                        .candidate
                        .frame
                        .environment
                        .as_ref()
                        .map(PublishedEnvironment::cache_key)
                        != Some(environment.cache_key())
                })
        {
            return Err(mismatch().into());
        }
        let mut kernels = Vec::new();
        let mut source_nodes = HashSet::new();
        let mut target_nodes = HashSet::new();
        kernels
            .try_reserve_exact(sources.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        source_nodes
            .try_reserve(sources.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        target_nodes
            .try_reserve(sources.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let source_attached = source
            .candidate
            .tree
            .attached_nodes_for_kernel_handoff()
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let target_attached = target
            .candidate
            .tree
            .attached_nodes_for_kernel_handoff()
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for SharedKernelSource {
            node: source_node,
            record,
        } in sources
        {
            let element = record.element;
            let placement = source
                .candidate
                .view_placement_elements
                .placement_for_element(element)
                .ok_or_else(mismatch)?;
            let target_node = target
                .candidate
                .frame
                .instances
                .node_for_element(element)
                .ok_or_else(mismatch)?;
            let source_seed = source
                .placement_authoring_seeds
                .get(&placement)
                .ok_or_else(mismatch)?;
            let target_seed = target
                .placement_authoring_seeds
                .get(&placement)
                .ok_or_else(mismatch)?;
            if !record.is_shared()
                || !preserved.contains(&placement)
                || source_seed.binding != target_seed.binding
                || source.placements.get(&source_seed.element) != Some(&source_seed.binding)
                || target.placements.get(&target_seed.element) != Some(&source_seed.binding)
                || source.candidate.frame.instances.node_for_element(element) != Some(source_node)
                || !source_attached.contains(&source_node)
                || !target_attached.contains(&target_node)
                || !target
                    .candidate
                    .view_placement_elements
                    .contains(placement, element)
                || !source
                    .candidate
                    .frame
                    .instances
                    .pin(source_node)
                    .is_some_and(|actual| actual.same_shared_description(&record))
                || !target
                    .candidate
                    .frame
                    .instances
                    .pin(target_node)
                    .is_some_and(|actual| actual.same_shared_description(&record))
                || !source_nodes.insert(source_node)
                || !target_nodes.insert(target_node)
            {
                return Err(mismatch().into());
            }
            // Sharing admission excludes VirtualList descendants, so these targets cannot overlap
            // the independent row-archive handoff. The actual source kernel remains revalidated.
            let expected = ElementRecord::new(element, record.instance.kernel_kind());
            let kernel = source
                .candidate
                .tree
                .prepare_one_kernel_transfer(
                    source_node,
                    &target.candidate.tree,
                    target_node,
                    expected,
                )
                .ok_or_else(mismatch)?;
            kernels.push(kernel);
        }
        // This additional whole-tree pass establishes that no unplanned Pending can become head.
        // It is preparation work, not a replacement for any retained-field inventory.
        if target
            .candidate
            .tree
            .pending_element_kernel_nodes()
            .any(|node| !target_nodes.contains(&node))
        {
            return Err(mismatch().into());
        }
        Ok(Self {
            source: source.id,
            target: target.id,
            window: source.platform_window,
            scope: source.window_scope,
            kernels,
        })
    }

    pub(super) fn apply(
        self,
        source: &mut WindowUiPublication,
        target: &mut WindowUiPublication,
    ) -> Result<(), ()> {
        #[cfg(test)]
        if REJECT_HANDOFF_APPLY.get() {
            return Err(());
        }
        if source.id != self.source
            || target.id != self.target
            || source.platform_window != self.window
            || target.platform_window != self.window
            || source.window_scope != self.scope
            || target.window_scope != self.scope
        {
            return Err(());
        }
        // Validate the complete batch before its first move. Exclusive owner borrows prevent
        // mutation between this check and installation; apply performs no user code or allocation.
        if self
            .kernels
            .iter()
            .any(|kernel| !kernel.matches(&source.candidate.tree, &target.candidate.tree))
        {
            return Err(());
        }
        for kernel in self.kernels {
            kernel.apply(&mut source.candidate.tree, &mut target.candidate.tree)?;
        }
        Ok(())
    }
}
