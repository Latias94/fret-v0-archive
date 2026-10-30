use super::node_storage::ElementKernelStorage;
use super::*;
use crate::declarative::ElementRecord;
use std::collections::TryReserveError;

#[derive(PartialEq, Eq)]
struct KernelStamp {
    binding: StableNodeHandle,
    parent: Option<StableNodeHandle>,
    address: usize,
}

impl KernelStamp {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            binding,
            parent,
            address,
        } = self;
        let _: &usize = address;
        binding.retained_product_is_code_free()
            && parent
                .as_ref()
                .is_none_or(StableNodeHandle::retained_product_is_code_free)
    }

    fn capture(tree: &UiTree, node: NodeId, expected: ElementRecord) -> Option<Self> {
        let entry = tree.nodes.get(node)?;
        let Some(NodeKernel::Element(ElementKernelStorage::Installed(kernel))) =
            entry.kernel.as_ref()
        else {
            return None;
        };
        if entry.element != Some(expected.element())
            || kernel.record() != expected
            || !kernel.can_transfer_shared_description_kernel()
            || !entry.retained_product_is_code_free()
            || entry.children_write_policy != ChildrenWritePolicy::Standard
        {
            return None;
        }
        let parent = match entry.parent {
            Some(parent) => Some(tree.stable_node_handle_for_node(parent)?),
            None => None,
        };
        Some(Self {
            binding: tree.stable_node_handle_for_node(node)?,
            parent,
            address: std::ptr::from_ref(&**kernel) as usize,
        })
    }
}

struct PreparedPair {
    source: KernelStamp,
    dirty: KernelStamp,
    expected: ElementRecord,
    target_inherited_text_style_fingerprint: Option<u64>,
    children: Vec<(NodeId, NodeId)>,
}

/// Local storage validation, never independent publication or execution authority.
///
/// The caller authenticates the exact trees, Window, head, occurrence, frame, environment and
/// complete retained census. Pairs form a child-closed forest; external boundary parents may
/// differ between trees. Prepare borrows only. It neither executes nor allocates any kernel.
#[must_use]
pub(crate) struct PreparedFixedTopologyPatch {
    source_epoch: LiveTopologyEpoch,
    dirty_epoch: LiveTopologyEpoch,
    pairs: Vec<PreparedPair>,
}

/// Unique custody of displaced kernels, separate from code-retention destruction proof.
///
/// Drop has no service authority. The caller retains this fragment through installation,
/// invalidation and cleanup faults, and supplies the same renderer namespace for disposal.
#[must_use]
pub(crate) struct RetiredKernelFragment {
    kernels: Vec<NodeKernel>,
    cleanup_started: bool,
}

impl PreparedFixedTopologyPatch {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            source_epoch,
            dirty_epoch,
            pairs,
        } = self;
        source_epoch.retained_product_is_code_free()
            && dirty_epoch.retained_product_is_code_free()
            && pairs.iter().all(|pair| {
                let PreparedPair {
                    source,
                    dirty,
                    expected,
                    target_inherited_text_style_fingerprint,
                    children,
                } = pair;
                let _: &Option<u64> = target_inherited_text_style_fingerprint;
                let _: &[(NodeId, NodeId)] = children;
                source.retained_product_is_code_free()
                    && dirty.retained_product_is_code_free()
                    && expected.retained_product_is_code_free()
            })
    }

    pub(crate) fn prepare(
        source: &UiTree,
        dirty_scratch: &UiTree,
        pairs: &[(NodeId, NodeId, ElementRecord)],
    ) -> Result<Option<(Self, RetiredKernelFragment)>, TryReserveError> {
        if pairs.is_empty() {
            return Ok(None);
        }
        let mut source_indices = HashMap::new();
        let mut dirty_indices = HashMap::new();
        source_indices.try_reserve(pairs.len())?;
        dirty_indices.try_reserve(pairs.len())?;
        let mut prepared = Vec::new();
        prepared.try_reserve_exact(pairs.len())?;
        for (index, &(source_node, dirty_node, expected)) in pairs.iter().enumerate() {
            if source_indices.insert(source_node, index).is_some()
                || dirty_indices.insert(dirty_node, index).is_some()
            {
                return Ok(None);
            }
            let (Some(source_stamp), Some(dirty_stamp)) = (
                KernelStamp::capture(source, source_node, expected),
                KernelStamp::capture(dirty_scratch, dirty_node, expected),
            ) else {
                return Ok(None);
            };
            let source_children = &source.nodes[source_node].children;
            let dirty_children = &dirty_scratch.nodes[dirty_node].children;
            if source_children.len() != dirty_children.len() {
                return Ok(None);
            }
            let mut children = Vec::new();
            children.try_reserve_exact(source_children.len())?;
            children.extend(
                source_children
                    .iter()
                    .copied()
                    .zip(dirty_children.iter().copied()),
            );
            prepared.push(PreparedPair {
                source: source_stamp,
                dirty: dirty_stamp,
                expected,
                target_inherited_text_style_fingerprint: dirty_scratch.nodes[dirty_node]
                    .inherited_text_style_fingerprint,
                children,
            });
        }

        // Check ordered child mapping, single parents and acyclicity in O(pairs + edges).
        let mut indegree = Vec::new();
        indegree.try_reserve_exact(pairs.len())?;
        indegree.resize(pairs.len(), 0_u8);
        for pair in &prepared {
            for &(source_child, dirty_child) in &pair.children {
                let (Some(&index), Some(&dirty_index)) = (
                    source_indices.get(&source_child),
                    dirty_indices.get(&dirty_child),
                ) else {
                    return Ok(None);
                };
                let child = &prepared[index];
                if index != dirty_index
                    || child.source.parent.map(StableNodeHandle::node)
                        != Some(pair.source.binding.node())
                    || child.dirty.parent.map(StableNodeHandle::node)
                        != Some(pair.dirty.binding.node())
                    || indegree[index] != 0
                {
                    return Ok(None);
                }
                indegree[index] = 1;
            }
        }
        let mut roots = Vec::new();
        roots.try_reserve_exact(pairs.len())?;
        for (index, pair) in prepared.iter().enumerate() {
            let source_parent = pair
                .source
                .parent
                .and_then(|parent| source_indices.get(&parent.node()).copied());
            let dirty_parent = pair
                .dirty
                .parent
                .and_then(|parent| dirty_indices.get(&parent.node()).copied());
            if source_parent != dirty_parent || source_parent.is_some() != (indegree[index] == 1) {
                return Ok(None);
            }
            if indegree[index] == 0 {
                roots.push(index);
            }
        }
        let mut visited = 0;
        while let Some(index) = roots.pop() {
            visited += 1;
            for &(child, _) in &prepared[index].children {
                roots.push(source_indices[&child]);
            }
        }
        if visited != pairs.len() {
            return Ok(None);
        }
        let mut kernels = Vec::new();
        kernels.try_reserve_exact(pairs.len())?;
        Ok(Some((
            Self {
                source_epoch: source.live_topology_epoch(),
                dirty_epoch: dirty_scratch.live_topology_epoch(),
                pairs: prepared,
            },
            RetiredKernelFragment {
                kernels,
                cleanup_started: false,
            },
        )))
    }

    pub(crate) fn matches(&self, source: &UiTree, dirty_scratch: &UiTree) -> bool {
        self.source_epoch == source.live_topology_epoch()
            && self.dirty_epoch == dirty_scratch.live_topology_epoch()
            && self.pairs.iter().all(|pair| {
                KernelStamp::capture(source, pair.source.binding.node(), pair.expected).as_ref()
                    == Some(&pair.source)
                    && KernelStamp::capture(dirty_scratch, pair.dirty.binding.node(), pair.expected)
                        .as_ref()
                        == Some(&pair.dirty)
                    && dirty_scratch.nodes[pair.dirty.binding.node()]
                        .inherited_text_style_fingerprint
                        == pair.target_inherited_text_style_fingerprint
                    && source.nodes[pair.source.binding.node()]
                        .children
                        .iter()
                        .copied()
                        .eq(pair.children.iter().map(|&(node, _)| node))
                    && dirty_scratch.nodes[pair.dirty.binding.node()]
                        .children
                        .iter()
                        .copied()
                        .eq(pair.children.iter().map(|&(_, node)| node))
            })
    }

    /// Consume only after the head swap, before any new-product phase or retired cleanup.
    ///
    /// The caller owns `retired` before the first move, including if invalidation unwinds.
    /// No release, kernel drop, topology change or Taffy operation occurs here. Existing
    /// invalidation may allocate; its faults require caller-owned forward recovery.
    ///
    /// Installs the prepared target inherited-style fingerprint and clears dirty passthrough;
    /// old clip/foreground projections must not bypass the new kernel. Remaining frame/mount
    /// metadata and the interaction reset belong to the caller's explicit plan. Geometry
    /// consumers wait for ordinary layout. Clean ancestor invalidation is necessary propagation.
    pub(crate) fn apply_after_head_swap(
        self,
        source: &mut UiTree,
        dirty_scratch: &mut UiTree,
        retired: &mut RetiredKernelFragment,
    ) -> Result<(), ()> {
        if retired.cleanup_started
            || !retired.kernels.is_empty()
            || retired.kernels.capacity() < self.pairs.len()
            || !self.matches(source, dirty_scratch)
        {
            return Err(());
        }
        // All fallible validation precedes this loop; pushes use the prepared capacity.
        for pair in &self.pairs {
            let replacement = dirty_scratch.nodes[pair.dirty.binding.node()]
                .kernel
                .take()
                .expect("a validated dirty kernel remains installed");
            let previous = source.nodes[pair.source.binding.node()]
                .kernel
                .replace(replacement)
                .expect("a validated source kernel remains installed");
            retired.kernels.push(previous);
        }
        for pair in &self.pairs {
            let node = pair.source.binding.node();
            let entry = &mut source.nodes[node];
            entry.inherited_text_style_fingerprint = pair.target_inherited_text_style_fingerprint;
            entry.measure_cache = None;
            entry.text_wrap_none_measure_cache = None;
            entry.text_wrapped_measure_cache = None;
            entry.measured_size = Size::default();
            entry.paint_geometry_fingerprint = 0;
            entry.bounds_written_paint_pass = 0;
            entry.paint_passthrough = None;
            entry.prepaint_hit_test = None;
            // HitTest includes layout and paint, updating ancestor counts/frontiers as well.
            source.invalidate(node, Invalidation::HitTest);
        }
        let nodes = &source.nodes;
        source.measure_cache_this_frame.retain(|key, _| {
            nodes
                .get(key.node)
                .is_some_and(|node| !node.invalidation.layout)
        });
        source.invalidate_dispatch_snapshot_cache();
        Ok(())
    }
}

impl RetiredKernelFragment {
    /// Moves every displaced kernel into the exact retired tree's existing cleanup owner.
    /// The old tree has already lent its entire physical core to the replacement.
    pub(crate) fn move_into_retired_tree(&mut self, tree: &mut UiTree) -> Result<(), ()> {
        if self.cleanup_started || !tree.deferred_cleanup.is_empty() || !tree.nodes.is_empty() {
            return Err(());
        }
        std::mem::swap(&mut tree.deferred_cleanup, &mut self.kernels);
        Ok(())
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            kernels,
            cleanup_started: _,
        } = self;
        kernels
            .iter()
            .all(NodeKernel::retained_product_is_code_free)
    }

    /// Release once through the exact old owner's services; namespace authentication is caller-owned.
    ///
    /// Latch before calling any service. A panic has ambiguous external disposition and must be
    /// caught by the caller's first-fault/reporter guard; this fragment rejects every retry.
    /// Successful resource cleanup does not itself accept retirement or destroy retained code.
    #[cfg(test)]
    pub(crate) fn cleanup_same_namespace(
        &mut self,
        services: &mut dyn UiServices,
    ) -> Result<(), ()> {
        if self.cleanup_started {
            return Err(());
        }
        self.cleanup_started = true;
        for kernel in &mut self.kernels {
            kernel.cleanup_resources(services);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declarative::KernelElementKind;
    use crate::tree::node_storage::{NodeMeasureCache, NodeMeasureCacheKey};
    use fret_core::{TextBlobId, TextMetrics};

    #[derive(Default)]
    struct TextServices {
        live: SlotMap<TextBlobId, ()>,
        released: Vec<TextBlobId>,
        panic_after_release: bool,
    }

    impl fret_core::TextService for TextServices {
        fn prepare(
            &mut self,
            _: &fret_core::TextInput,
            _: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            panic!("fixed topology preparation must not prepare text")
        }

        fn release(&mut self, blob: TextBlobId) {
            assert!(
                self.live.remove(blob).is_some(),
                "duplicate or foreign release"
            );
            self.released.push(blob);
            assert!(
                !self.panic_after_release,
                "release completed before service panic"
            );
        }
    }

    impl fret_core::PathService for TextServices {
        fn prepare(
            &mut self,
            _: &[fret_core::PathCommand],
            _: fret_core::PathStyle,
            _: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            panic!("fixed topology preparation must not prepare paths")
        }
        fn release(&mut self, _: fret_core::PathId) {
            panic!("unexpected path release")
        }
    }

    impl fret_core::SvgService for TextServices {
        fn register_svg(&mut self, _: &[u8]) -> fret_core::SvgId {
            panic!("unexpected SVG registration")
        }
        fn unregister_svg(&mut self, _: fret_core::SvgId) -> bool {
            panic!("unexpected SVG release")
        }
    }

    impl fret_core::MaterialService for TextServices {
        fn register_material(
            &mut self,
            _: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            panic!("unexpected material registration")
        }
        fn unregister_material(&mut self, _: fret_core::MaterialId) -> bool {
            panic!("unexpected material release")
        }
    }

    fn record(id: u64, kind: KernelElementKind) -> ElementRecord {
        ElementRecord::new(GlobalElementId(id), kind)
    }

    fn warm(tree: &mut UiTree, node: NodeId, services: &mut TextServices) -> [TextBlobId; 3] {
        let blobs = [
            services.live.insert(()),
            services.live.insert(()),
            services.live.insert(()),
        ];
        match tree.nodes[node].kernel.as_mut().unwrap() {
            NodeKernel::Element(ElementKernelStorage::Installed(kernel)) => {
                kernel.test_seed_shared_description_text_resources(blobs);
            }
            _ => panic!("expected an installed Text kernel"),
        }
        blobs
    }

    fn fixture() -> (UiTree, UiTree, [NodeId; 4], [NodeId; 2]) {
        let mut source = UiTree::default();
        let root = source.create_element_node(record(1, KernelElementKind::Stack));
        let branch = source.create_element_node(record(2, KernelElementKind::Container));
        let text = source.create_element_node(record(3, KernelElementKind::Text));
        let clean = source.create_element_node(record(4, KernelElementKind::Text));
        source.set_children(branch, vec![text]);
        source.set_children(root, vec![branch, clean]);
        source.set_root(root);
        let nodes = [root, branch, text, clean];
        for node in nodes {
            let prev = source.nodes[node].invalidation;
            source.test_clear_node_invalidations(node);
            source.update_invalidation_counters(prev, source.nodes[node].invalidation);
        }
        source.layout_engine.begin_frame(FrameId(7));
        for node in nodes {
            source
                .layout_engine
                .request_layout_node(node)
                .expect("fixture must create a real Taffy layout node");
        }
        source.layout_engine.set_children(root, &[branch, clean]);
        source.layout_engine.set_children(branch, &[text]);
        let mut dirty = UiTree::default();
        let dirty_branch = dirty.create_element_node(record(2, KernelElementKind::Container));
        let dirty_text = dirty.create_element_node(record(3, KernelElementKind::Text));
        dirty.set_children(dirty_branch, vec![dirty_text]);
        dirty.set_root(dirty_branch);
        (source, dirty, nodes, [dirty_branch, dirty_text])
    }

    fn pairs(source: [NodeId; 4], dirty: [NodeId; 2]) -> [(NodeId, NodeId, ElementRecord); 2] {
        [
            (source[1], dirty[0], record(2, KernelElementKind::Container)),
            (source[2], dirty[1], record(3, KernelElementKind::Text)),
        ]
    }

    fn cache_measurement(tree: &mut UiTree, node: NodeId) -> MeasureStackKey {
        let key = NodeMeasureCacheKey {
            known_w_bits: None,
            known_h_bits: None,
            avail_w: (0, 100.0_f32.to_bits()),
            avail_h: (0, 50.0_f32.to_bits()),
            scale_bits: 1.0_f32.to_bits(),
            text_style_present: false,
            text_style_fingerprint: 0,
        };
        let stack_key = MeasureStackKey {
            node,
            known_w_bits: key.known_w_bits,
            known_h_bits: key.known_h_bits,
            avail_w: key.avail_w,
            avail_h: key.avail_h,
            scale_bits: key.scale_bits,
            text_style_present: key.text_style_present,
            text_style_fingerprint: key.text_style_fingerprint,
        };
        let size = Size::new(Px(32.0), Px(16.0));
        tree.nodes[node].measure_cache = Some(NodeMeasureCache { key, size });
        tree.measure_cache_this_frame.insert(stack_key, size);
        stack_key
    }

    #[test]
    fn prepare_and_abort_preserve_source_box_caches_topology_and_resources() {
        let (mut source, dirty, nodes, scratch) = fixture();
        let mut services = TextServices::default();
        let blobs = warm(&mut source, nodes[2], &mut services);
        let size = Size::new(Px(32.0), Px(16.0));
        source.nodes[nodes[2]].measured_size = size;
        let key = cache_measurement(&mut source, nodes[2]);
        let bounds = Rect::new(Point::new(Px(10.0), Px(20.0)), size);
        source.nodes[nodes[2]].bounds = bounds;
        source.set_node_inherited_text_style_fingerprint(nodes[2], Some(101));
        source.set_node_text_wrap_none_measure_cache(nodes[2], 27, size);
        let addresses = nodes.map(|node| source.installed_element_kernel_address(node));
        let epoch = source.live_topology_epoch();
        let layout_ids = nodes.map(|node| source.layout_engine.layout_id_for_node(node));
        let counters = source.test_invalidation_counters();
        let (plan, retired) =
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &pairs(nodes, scratch))
                .unwrap()
                .unwrap();
        assert!(plan.matches(&source, &dirty));
        assert!(plan.retained_product_is_code_free());
        assert!(retired.retained_product_is_code_free());
        drop(plan);
        drop(retired);
        drop(dirty);
        assert_eq!(
            nodes.map(|node| source.installed_element_kernel_address(node)),
            addresses
        );
        assert_eq!(source.nodes[nodes[2]].measured_size, size);
        assert_eq!(source.nodes[nodes[2]].bounds, bounds);
        assert_eq!(
            source.nodes[nodes[2]].inherited_text_style_fingerprint,
            Some(101)
        );
        assert_eq!(source.nodes[nodes[2]].measure_cache.unwrap().size, size);
        assert_eq!(source.measure_cache_this_frame.get(&key), Some(&size));
        assert_eq!(
            source.node_text_wrap_none_measure_cache(nodes[2]),
            Some((27, size))
        );
        assert_eq!(source.nodes[nodes[0]].children, vec![nodes[1], nodes[3]]);
        assert_eq!(source.nodes[nodes[1]].children, vec![nodes[2]]);
        assert_eq!(source.live_topology_epoch(), epoch);
        assert_eq!(
            nodes.map(|node| source.layout_engine.layout_id_for_node(node)),
            layout_ids
        );
        assert_eq!(source.test_invalidation_counters(), counters);
        assert!(blobs.iter().all(|blob| services.live.contains_key(*blob)));
        assert!(services.released.is_empty());
        source.cleanup_all_resources(&mut services);
        assert_eq!(services.released.len(), 3);
    }

    #[test]
    fn apply_keeps_clean_identity_and_moves_old_warm_resources_only_into_fragment() {
        let (mut source, mut dirty, nodes, scratch) = fixture();
        let mut services = TextServices::default();
        let old_blobs = warm(&mut source, nodes[2], &mut services);
        let clean_blobs = warm(&mut source, nodes[3], &mut services);
        let old = source.installed_element_kernel_address(nodes[2]);
        let clean = source.installed_element_kernel_address(nodes[3]);
        let clean_handle = source.stable_node_handle_for_node(nodes[3]).unwrap();
        let replacement = scratch.map(|node| dirty.installed_element_kernel_address(node));
        let epoch = source.live_topology_epoch();
        let layout_ids = nodes.map(|node| source.layout_engine.layout_id_for_node(node));
        let dirty_key = cache_measurement(&mut source, nodes[2]);
        let ancestor_key = cache_measurement(&mut source, nodes[0]);
        let clean_key = cache_measurement(&mut source, nodes[3]);
        source.set_node_inherited_text_style_fingerprint(nodes[1], Some(303));
        source.set_node_inherited_text_style_fingerprint(nodes[2], Some(101));
        dirty.set_node_inherited_text_style_fingerprint(scratch[1], Some(202));
        let old_passthrough = NodePaintPassthrough {
            paint_children: false,
            clip: true,
            clip_corner_radii: None,
            foreground: None,
        };
        source.set_node_paint_passthrough(nodes[1], Some(old_passthrough));
        source.set_node_paint_passthrough(nodes[3], Some(old_passthrough));
        source.set_node_text_wrap_none_measure_cache(nodes[2], 29, Size::default());
        let (plan, mut retired) =
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &pairs(nodes, scratch))
                .unwrap()
                .unwrap();
        plan.apply_after_head_swap(&mut source, &mut dirty, &mut retired)
            .unwrap();
        assert_eq!(
            source.installed_element_kernel_address(nodes[2]),
            replacement[1]
        );
        assert_eq!(
            source.installed_element_kernel_address(nodes[1]),
            replacement[0]
        );
        assert_ne!(source.installed_element_kernel_address(nodes[2]), old);
        assert_eq!(source.installed_element_kernel_address(nodes[3]), clean);
        assert!(clean_handle.is_current(&source));
        assert_eq!(source.nodes[nodes[1]].paint_passthrough, None);
        assert_eq!(
            source.nodes[nodes[3]].paint_passthrough,
            Some(old_passthrough)
        );
        assert_eq!(
            source.nodes[nodes[1]].inherited_text_style_fingerprint,
            None
        );
        assert_eq!(
            source.nodes[nodes[2]].inherited_text_style_fingerprint,
            Some(202)
        );
        assert_eq!(source.node_text_wrap_none_measure_cache(nodes[2]), None);
        assert!(source.nodes[nodes[2]].measure_cache.is_none());
        assert!(!source.measure_cache_this_frame.contains_key(&dirty_key));
        assert!(!source.measure_cache_this_frame.contains_key(&ancestor_key));
        assert!(source.measure_cache_this_frame.contains_key(&clean_key));
        assert!(source.nodes[nodes[3]].measure_cache.is_some());
        assert!(
            scratch
                .iter()
                .all(|node| dirty.nodes[*node].kernel.is_none())
        );
        assert_eq!(source.live_topology_epoch(), epoch);
        assert_eq!(
            nodes.map(|node| source.layout_engine.layout_id_for_node(node)),
            layout_ids
        );
        assert_eq!(source.nodes[nodes[0]].children, vec![nodes[1], nodes[3]]);
        assert_eq!(source.nodes[nodes[1]].children, vec![nodes[2]]);
        assert_eq!(
            source.nodes[nodes[3]].invalidation,
            InvalidationFlags::default()
        );
        assert_eq!(source.test_invalidation_counters(), (3, 3, 3));
        assert_eq!(source.invalidated_hit_test_nodes, 3);
        assert_eq!(source.node_subtree_layout_dirty_count(nodes[0]), 3);
        assert_eq!(source.node_subtree_layout_dirty_count(nodes[1]), 2);
        assert!(retired.retained_product_is_code_free());
        match &retired.kernels[1] {
            NodeKernel::Element(ElementKernelStorage::Installed(kernel)) => {
                assert_eq!(Some(std::ptr::from_ref(&**kernel) as usize), old);
            }
            _ => panic!("the fragment must retain the exact old installed kernel"),
        }
        assert!(services.released.is_empty());
        dirty.cleanup_all_resources(&mut services);
        source.cleanup_all_resources(&mut services);
        assert!(
            old_blobs
                .iter()
                .all(|blob| services.live.contains_key(*blob))
        );
        assert!(
            clean_blobs
                .iter()
                .all(|blob| !services.live.contains_key(*blob))
        );
        retired.cleanup_same_namespace(&mut services).unwrap();
        assert!(services.live.is_empty());
        assert_eq!(services.released.len(), 6);
        assert_eq!(retired.cleanup_same_namespace(&mut services), Err(()));
        assert_eq!(services.released.len(), 6);
    }

    #[test]
    fn stale_binding_kernel_or_topology_rejects_whole_batch_before_any_move() {
        for case in 0..8 {
            let (mut source, mut dirty, nodes, scratch) = fixture();
            let (plan, mut retired) =
                PreparedFixedTopologyPatch::prepare(&source, &dirty, &pairs(nodes, scratch))
                    .unwrap()
                    .unwrap();
            match case {
                0 => {
                    source.set_node_element(nodes[2], None);
                    source.set_node_element(nodes[2], Some(GlobalElementId(3)));
                }
                1 => {
                    dirty.set_node_element(scratch[1], None);
                    dirty.set_node_element(scratch[1], Some(GlobalElementId(3)));
                }
                2 => source.nodes[nodes[2]].children.push(nodes[3]),
                3 => dirty.nodes[scratch[1]].children.push(scratch[0]),
                4 => dirty
                    .set_node_element_record(scratch[1], record(3, KernelElementKind::Container)),
                5 => dirty.nodes[scratch[1]].kernel = None,
                6 => source.set_children(nodes[0], vec![nodes[3], nodes[1]]),
                _ => {
                    source.nodes[nodes[2]].kernel =
                        Some(NodeKernel::element(record(3, KernelElementKind::Text)));
                }
            }
            let before = nodes.map(|node| source.installed_element_kernel_address(node));
            let dirty_before = scratch.map(|node| dirty.installed_element_kernel_address(node));
            assert!(!plan.matches(&source, &dirty), "case {case}");
            assert_eq!(
                plan.apply_after_head_swap(&mut source, &mut dirty, &mut retired),
                Err(())
            );
            assert_eq!(
                nodes.map(|node| source.installed_element_kernel_address(node)),
                before
            );
            assert_eq!(
                scratch.map(|node| dirty.installed_element_kernel_address(node)),
                dirty_before
            );
            assert!(retired.kernels.is_empty());
        }
    }

    #[test]
    fn prepare_rejects_duplicate_missing_and_wrong_ordered_child_mapping() {
        let (mut source, mut dirty, nodes, scratch) = fixture();
        let exact = pairs(nodes, scratch);
        for invalid in [
            vec![],
            vec![exact[0]],
            vec![exact[0], exact[0]],
            vec![exact[0], (nodes[2], scratch[0], exact[1].2)],
            vec![
                exact[0],
                (nodes[2], scratch[1], record(3, KernelElementKind::Stack)),
            ],
        ] {
            assert!(
                PreparedFixedTopologyPatch::prepare(&source, &dirty, &invalid)
                    .unwrap()
                    .is_none()
            );
        }
        let second = source.create_element_node(record(5, KernelElementKind::Text));
        let dirty_second = dirty.create_element_node(record(5, KernelElementKind::Text));
        source.set_children(nodes[1], vec![nodes[2], second]);
        dirty.set_children(scratch[0], vec![dirty_second, scratch[1]]);
        let mut exact = exact.to_vec();
        exact.push((second, dirty_second, record(5, KernelElementKind::Text)));
        assert!(
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &exact)
                .unwrap()
                .is_none()
        );
        dirty.set_children(scratch[0], vec![scratch[1], dirty_second]);
        assert!(
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &exact)
                .unwrap()
                .is_some()
        );
        // Corrupt a cycle without advancing epochs: closed child mapping alone is insufficient.
        source.nodes[nodes[2]].children = vec![nodes[1]];
        source.nodes[nodes[1]].parent = Some(nodes[2]);
        dirty.nodes[scratch[1]].children = vec![scratch[0]];
        dirty.nodes[scratch[0]].parent = Some(scratch[1]);
        assert!(
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &exact)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn eligibility_checks_actual_installed_state_and_accepts_equal_cross_tree_ids() {
        struct Behavior;
        impl TestNodeBehavior for Behavior {}
        for kind in [
            KernelElementKind::Container,
            KernelElementKind::Flex,
            KernelElementKind::Stack,
            KernelElementKind::Text,
            KernelElementKind::Pressable,
            KernelElementKind::ManagedSurface,
        ] {
            let expected = record(9, kind);
            let mut source = UiTree::default();
            let mut dirty = UiTree::default();
            let source_node = source.create_element_node(expected);
            let dirty_node = dirty.create_element_node(expected);
            assert_eq!(source_node, dirty_node);
            let pair = [(source_node, dirty_node, expected)];
            let admitted = PreparedFixedTopologyPatch::prepare(&source, &dirty, &pair).unwrap();
            assert_eq!(
                admitted.is_some(),
                kind != KernelElementKind::ManagedSurface
            );
            drop(admitted);
            source.nodes[source_node].kernel = Some(NodeKernel::pending_element(expected));
            assert!(
                PreparedFixedTopologyPatch::prepare(&source, &dirty, &pair)
                    .unwrap()
                    .is_none()
            );
            source.nodes[source_node].kernel = Some(NodeKernel::element(expected));
            dirty.nodes[dirty_node].kernel = Some(NodeKernel::test_behavior(Behavior));
            assert!(
                PreparedFixedTopologyPatch::prepare(&source, &dirty, &pair)
                    .unwrap()
                    .is_none()
            );
        }
        let (mut source, mut dirty, nodes, scratch) = fixture();
        let mut services = TextServices::default();
        warm(&mut source, nodes[2], &mut services);
        let changed = record(3, KernelElementKind::Container);
        source.set_node_element_record(nodes[2], changed);
        dirty.set_node_element_record(scratch[1], changed);
        let mut pair = pairs(nodes, scratch);
        pair[1].2 = changed;
        assert!(
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &pair)
                .unwrap()
                .is_none()
        );
        source.cleanup_all_resources(&mut services);
        assert!(services.live.is_empty());
    }

    #[test]
    fn fragment_cleanup_panic_retains_custody_and_cannot_retry_an_ambiguous_release() {
        let (mut source, mut dirty, nodes, scratch) = fixture();
        let mut services = TextServices::default();
        let blobs = warm(&mut source, nodes[2], &mut services);
        let (plan, mut retired) =
            PreparedFixedTopologyPatch::prepare(&source, &dirty, &pairs(nodes, scratch))
                .unwrap()
                .unwrap();
        plan.apply_after_head_swap(&mut source, &mut dirty, &mut retired)
            .unwrap();
        services.panic_after_release = true;
        let fault = catch_unwind(AssertUnwindSafe(|| {
            retired.cleanup_same_namespace(&mut services)
        }));
        assert!(fault.is_err());
        assert_eq!(services.released.len(), 1);
        assert_eq!(services.live.len(), 2);
        assert!(blobs.iter().any(|blob| !services.live.contains_key(*blob)));
        assert_eq!(retired.kernels.len(), 2);
        assert!(retired.retained_product_is_code_free());
        assert_eq!(retired.cleanup_same_namespace(&mut services), Err(()));
        assert_eq!(services.released.len(), 1);
        assert_eq!(services.live.len(), 2);
        source.cleanup_all_resources(&mut services);
        dirty.cleanup_all_resources(&mut services);
        assert_eq!(services.released.len(), 1);
    }
}
