use super::{
    ElementInstance, FrameElementRecord, FrameElementRecordStore, WindowFrame, WindowFrameData,
};
use crate::publication::WindowUiConstructionWork;
use fret_core::{FrameId, NodeId};
use slotmap::SecondaryMap;
use std::collections::{HashMap, HashSet, TryReserveError};
use std::sync::Arc;

impl WindowFrame {
    /// Projects one complete dirty subtree into the source frame's physical coordinates.
    ///
    /// This is frame-directory validation, never independent publication authority. The caller
    /// authenticates the exact source/dirty trees, actual installed kernels, Window, current head,
    /// placement occurrence and owner, and keeps the complete retained-product census. NodeIds
    /// alone carry no tree provenance. The scratch root is only a synthetic Window scaffold;
    /// its record, children and stamp never replace the source root's data.
    ///
    /// Only already-shared descriptions on closed shared paths may change. Clean owned records
    /// are explicitly cloned and counted. All child slices retain their source Arc, including
    /// mapped nodes whose ordered topology is proven equal after rekeying. Constructing the
    /// complete record/child/stamp directories still performs O(Window) metadata work.
    /// Multiple publications may share one Application FrameId; revision advances each time.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn project_fixed_topology_replacement(
        &self,
        source_root: NodeId,
        dirty: &WindowFrame,
        dirty_root: NodeId,
        pairs: &[(NodeId, NodeId)],
        frame_id: FrameId,
        mut construction: Option<&mut WindowUiConstructionWork>,
    ) -> Result<Option<WindowFrame>, TryReserveError> {
        let Some(revision) = self.revision.checked_add(1) else {
            return Ok(None);
        };
        if pairs.is_empty()
            || frame_id.0 < self.frame_id.0
            || dirty.instances.len().checked_sub(1) != Some(pairs.len())
        {
            return Ok(None);
        }
        let (Some(source_environment), Some(dirty_environment)) =
            (self.environment.as_ref(), dirty.environment.as_ref())
        else {
            return Ok(None);
        };
        if source_environment.scope() != dirty_environment.scope()
            || source_environment.cache_key() != dirty_environment.cache_key()
        {
            return Ok(None);
        }

        // Audit whole retained blocks before dereferencing a handle. A block can retain records
        // that no current directory entry addresses; checking only mapped records would miss them.
        if !self.retained_product_is_code_free(None) || !dirty.retained_product_is_code_free(None) {
            return Ok(None);
        }
        let (Some(source_scaffold), Some(dirty_scaffold)) = (
            self.instances.get(source_root),
            dirty.instances.get(dirty_root),
        ) else {
            return Ok(None);
        };
        if source_scaffold.element != dirty_scaffold.element
            || self.instances.is_shared(source_root)
            || dirty.instances.is_shared(dirty_root)
            || !is_synthetic_window_root(source_scaffold)
            || !is_synthetic_window_root(dirty_scaffold)
            || !has_closed_frame_directory(self, source_root)?
            || !has_closed_frame_directory(dirty, dirty_root)?
        {
            return Ok(None);
        }
        let Some(dirty_root_children) = dirty.children.get(dirty_root) else {
            return Ok(None);
        };
        if dirty_root_children.len() != 1 {
            return Ok(None);
        }

        let mut source_to_dirty = HashMap::new();
        let mut dirty_to_source = HashMap::new();
        source_to_dirty.try_reserve(pairs.len())?;
        dirty_to_source.try_reserve(pairs.len())?;
        for &(source_node, dirty_node) in pairs {
            if source_node == source_root
                || dirty_node == dirty_root
                || source_to_dirty.insert(source_node, dirty_node).is_some()
                || dirty_to_source.insert(dirty_node, source_node).is_some()
            {
                return Ok(None);
            }
            let (Some(source_record), Some(dirty_record)) = (
                self.instances.get(source_node),
                dirty.instances.get(dirty_node),
            ) else {
                return Ok(None);
            };
            if source_record.element != dirty_record.element
                || source_record.instance.kernel_kind() != dirty_record.instance.kernel_kind()
                || !self.instances.is_shared(source_node)
                || !dirty.instances.is_shared(dirty_node)
                || !source_record.supports_shared_description()
                || !dirty_record.supports_shared_description()
            {
                return Ok(None);
            }
        }
        // Every non-root scratch record participates exactly once, including orphan payloads.
        if dirty
            .instances
            .iter()
            .any(|(node, _)| node != dirty_root && !dirty_to_source.contains_key(&node))
        {
            return Ok(None);
        }
        for &(source_node, dirty_node) in pairs {
            let (Some(source_children), Some(dirty_children)) = (
                self.children.get(source_node),
                dirty.children.get(dirty_node),
            ) else {
                return Ok(None);
            };
            if source_children.len() != dirty_children.len()
                || !source_children.iter().zip(dirty_children.iter()).all(
                    |(source_child, dirty_child)| {
                        source_to_dirty.get(source_child) == Some(dirty_child)
                    },
                )
            {
                return Ok(None);
            }
        }

        let mut target = WindowFrame::from_staging(WindowFrameData {
            frame_id,
            revision,
            environment: Some(source_environment.clone()),
            instances: FrameElementRecordStore::default(),
            children: SecondaryMap::new(),
            accessibility_hook_stamps: SecondaryMap::new(),
        });
        let data = target.staging_mut();
        data.instances.try_reserve_like(&self.instances)?;
        data.children.try_set_capacity(self.children.capacity())?;
        data.accessibility_hook_stamps
            .try_set_capacity(self.accessibility_hook_stamps.capacity())?;
        for (source_node, _) in self.instances.iter() {
            let (input, input_node) = source_to_dirty
                .get(&source_node)
                .map_or((self, source_node), |&dirty_node| (dirty, dirty_node));
            let Some(record) = input.instances.pin(input_node) else {
                return Ok(None);
            };
            if !record.is_shared()
                && let Some(work) = construction.as_deref_mut()
            {
                work.preserved_record_clones = work.preserved_record_clones.saturating_add(1);
            }
            let replaced = data.instances.insert(source_node, record);
            if let Some(work) = construction.as_deref_mut() {
                work.record_frame_record_write(replaced.is_some());
            }
            if let Some(stamp) = input.accessibility_hook_stamps.get(input_node) {
                data.accessibility_hook_stamps.insert(source_node, *stamp);
            }
        }
        for (node, children) in &self.children {
            data.children.insert(node, Arc::clone(children));
        }
        Ok(Some(target))
    }
}

pub(super) fn is_synthetic_window_root(record: &FrameElementRecord) -> bool {
    let mut expected = crate::element::StackProps::default();
    expected.layout.size.width = crate::element::Length::Fill;
    expected.layout.size.height = crate::element::Length::Fill;
    matches!(&record.instance, ElementInstance::Stack(props) if *props == expected)
        && record.inherited_foreground.is_none()
        && record.inherited_text_style.is_none()
        && record.semantics_decoration.is_none()
        && record.key_context.is_none()
        && record.layout_direction == fret_core::LayoutDirection::default()
}

/// Checks only the frame product, including explicit empty leaf directories and unique parents.
/// Real tree reachability and actual kernel correspondence remain the publication owner's work.
fn has_closed_frame_directory(frame: &WindowFrame, root: NodeId) -> Result<bool, TryReserveError> {
    if frame.children.len() != frame.instances.len()
        || frame
            .accessibility_hook_stamps
            .iter()
            .any(|(node, _)| frame.instances.get(node).is_none())
    {
        return Ok(false);
    }
    let mut seen = HashSet::new();
    let mut pending = Vec::new();
    seen.try_reserve(frame.instances.len())?;
    pending.try_reserve_exact(frame.instances.len())?;
    seen.insert(root);
    pending.push((root, true));
    while let Some((node, parent_shared_path)) = pending.pop() {
        let (Some(record), Some(children)) = (frame.instances.get(node), frame.children.get(node))
        else {
            return Ok(false);
        };
        if frame.instances.node_for_element(record.element) != Some(node)
            || (node != root && frame.accessibility_hook_stamps.get(node).is_none())
        {
            return Ok(false);
        }
        let shared_path = node == root
            || (parent_shared_path
                && frame.instances.is_shared(node)
                && record.supports_shared_description());
        if frame.instances.is_shared(node) && !shared_path {
            return Ok(false);
        }
        for &child in children.iter() {
            if frame.instances.get(child).is_none() || !seen.insert(child) {
                return Ok(false);
            }
            pending.push((child, shared_path));
        }
    }
    Ok(seen.len() == frame.instances.len())
}

#[cfg(test)]
mod tests {
    use super::super::shared_descriptions::PlacementDescriptions;
    use super::super::{AccessibilityHookStamp, FrameRecordHandle};
    use super::*;
    use crate::element::{ContainerProps, SpacerProps, StackProps, TextProps};
    use crate::elements::GlobalElementId;
    use crate::environment::PublishedEnvironment;
    use crate::interaction_snapshot::ViewPlacementElementIndex;
    use fret_runtime::Application;
    use fret_runtime::resource::ScopeKey;
    use slotmap::SlotMap;

    struct ProjectionFixture {
        app: Application,
        source: WindowFrame,
        dirty: WindowFrame,
        source_root: NodeId,
        dirty_root: NodeId,
        parent: NodeId,
        clean: NodeId,
        owned: NodeId,
        stale_source: NodeId,
        pairs: [(NodeId, NodeId); 3],
        dirty_nodes: SlotMap<NodeId, ()>,
    }

    fn record(element: u64, instance: ElementInstance) -> FrameElementRecord {
        FrameElementRecord {
            element: GlobalElementId(element),
            instance,
            inherited_foreground: None,
            inherited_text_style: None,
            semantics_decoration: None,
            key_context: None,
            layout_direction: fret_core::LayoutDirection::default(),
        }
    }

    fn synthetic_root() -> FrameElementRecord {
        let mut props = StackProps::default();
        props.layout.size.width = crate::element::Length::Fill;
        props.layout.size.height = crate::element::Length::Fill;
        record(1, ElementInstance::Stack(props))
    }

    fn fixture() -> ProjectionFixture {
        // Allocate a real occurrence ID through the existing Runtime test authority helper.
        // The returned frames own only code-free IDs and data, with no publication authority.
        let mut app = Application::new();
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x27_f4a0_0001),
                "frame projection",
                None,
            )
            .unwrap();
        let entity = app.new_entity(()).unwrap();
        let draft = app.begin_window_publication(&authority, scope).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let environment = PublishedEnvironment::capture(&app, scope).unwrap();

        let mut source_nodes = SlotMap::<NodeId, ()>::with_key();
        let source_root = source_nodes.insert(());
        let parent = source_nodes.insert(());
        let stale_source = source_nodes.insert(());
        source_nodes.remove(stale_source);
        let branch = source_nodes.insert(());
        let first = source_nodes.insert(());
        let second = source_nodes.insert(());
        let clean = source_nodes.insert(());
        let owned = source_nodes.insert(());
        let mut source = WindowFrame::from_staging(WindowFrameData {
            frame_id: FrameId(10),
            revision: 20,
            environment: Some(environment.clone()),
            ..WindowFrameData::default()
        });
        for (node, data) in [
            (source_root, synthetic_root()),
            (
                parent,
                record(2, ElementInstance::Container(ContainerProps::default())),
            ),
            (
                branch,
                record(3, ElementInstance::Stack(StackProps::default())),
            ),
            (
                first,
                record(4, ElementInstance::Text(TextProps::new("old first"))),
            ),
            (
                second,
                record(5, ElementInstance::Text(TextProps::new("old second"))),
            ),
            (
                clean,
                record(6, ElementInstance::Text(TextProps::new("clean"))),
            ),
            (
                owned,
                record(7, ElementInstance::Spacer(SpacerProps::default())),
            ),
        ] {
            source.staging_mut().instances.insert(node, data);
            source.staging_mut().children.insert(node, Arc::from([]));
            source
                .staging_mut()
                .accessibility_hook_stamps
                .insert(node, AccessibilityHookStamp::default());
        }
        source
            .staging_mut()
            .children
            .insert(source_root, Arc::from([parent, owned]));
        source
            .staging_mut()
            .children
            .insert(parent, Arc::from([branch, clean]));
        source
            .staging_mut()
            .children
            .insert(branch, Arc::from([first, second]));
        source.staging_mut().accessibility_hook_stamps.insert(
            source_root,
            AccessibilityHookStamp {
                increment: true,
                ..AccessibilityHookStamp::default()
            },
        );
        source.staging_mut().accessibility_hook_stamps.insert(
            clean,
            AccessibilityHookStamp {
                invoke: true,
                ..AccessibilityHookStamp::default()
            },
        );

        let mut dirty_nodes = SlotMap::<NodeId, ()>::with_key();
        for _ in 0..16 {
            dirty_nodes.insert(());
        }
        let dirty_root = dirty_nodes.insert(());
        let dirty_branch = dirty_nodes.insert(());
        let dirty_first = dirty_nodes.insert(());
        let dirty_second = dirty_nodes.insert(());
        let mut dirty = WindowFrame::from_staging(WindowFrameData {
            frame_id: FrameId(11),
            revision: 4,
            environment: Some(environment),
            ..WindowFrameData::default()
        });
        for (node, data) in [
            (dirty_root, synthetic_root()),
            (
                dirty_branch,
                record(3, ElementInstance::Stack(StackProps::default())),
            ),
            (
                dirty_first,
                record(4, ElementInstance::Text(TextProps::new("new first"))),
            ),
            (
                dirty_second,
                record(5, ElementInstance::Text(TextProps::new("new second"))),
            ),
        ] {
            dirty.staging_mut().instances.insert(node, data);
            dirty.staging_mut().children.insert(node, Arc::from([]));
            dirty
                .staging_mut()
                .accessibility_hook_stamps
                .insert(node, AccessibilityHookStamp::default());
        }
        dirty
            .staging_mut()
            .children
            .insert(dirty_root, Arc::from([dirty_branch]));
        dirty
            .staging_mut()
            .children
            .insert(dirty_branch, Arc::from([dirty_first, dirty_second]));
        dirty.staging_mut().accessibility_hook_stamps.insert(
            dirty_root,
            AccessibilityHookStamp {
                decrement: true,
                ..AccessibilityHookStamp::default()
            },
        );
        dirty.staging_mut().accessibility_hook_stamps.insert(
            dirty_first,
            AccessibilityHookStamp {
                set_text_selection: true,
                ..AccessibilityHookStamp::default()
            },
        );

        let membership = ViewPlacementElementIndex::from_observations(
            (2..=7)
                .map(|id| (GlobalElementId(id), Some(placement)))
                .collect(),
        );
        for (frame, root) in [(&mut source, source_root), (&mut dirty, dirty_root)] {
            let admitted = frame
                .instances
                .iter()
                .filter_map(|(node, data)| {
                    (node != root && data.supports_shared_description()).then_some(node)
                })
                .collect();
            frame
                .staging_mut()
                .instances
                .seal_placement_descriptions(&membership, &admitted)
                .unwrap();
        }
        drop(draft);
        drop(entity);
        drop(authority);
        ProjectionFixture {
            app,
            source,
            dirty,
            source_root,
            dirty_root,
            parent,
            clean,
            owned,
            stale_source,
            pairs: [
                (branch, dirty_branch),
                (first, dirty_first),
                (second, dirty_second),
            ],
            dirty_nodes,
        }
    }

    // Test-only mutation constructs a fresh immutable description, preserving the old block.
    fn replace_shared(
        frame: &mut WindowFrame,
        node: NodeId,
        change: impl FnOnce(&mut FrameElementRecord),
    ) {
        let FrameRecordHandle::Shared { block, index } = frame.instances.pin(node).unwrap() else {
            panic!("the fixture record must be shared");
        };
        let mut data = block.records[index].clone();
        change(&mut data);
        frame.staging_mut().instances.insert(
            node,
            FrameRecordHandle::Shared {
                block: Arc::new(PlacementDescriptions {
                    placement: block.placement,
                    records: vec![data],
                }),
                index: 0,
            },
        );
    }

    fn assert_rejected(fixture: &ProjectionFixture, pairs: &[(NodeId, NodeId)], reason: &str) {
        let mut work = WindowUiConstructionWork::default();
        let result = fixture
            .source
            .project_fixed_topology_replacement(
                fixture.source_root,
                &fixture.dirty,
                fixture.dirty_root,
                pairs,
                FrameId(11),
                Some(&mut work),
            )
            .unwrap();
        assert!(result.is_none(), "{reason}");
        assert_eq!(work, WindowUiConstructionWork::default(), "{reason}");
    }

    #[test]
    fn projects_dirty_payloads_into_source_coordinates_without_mutating_inputs() {
        let fixture = fixture();
        let source_pins: Vec<_> = fixture
            .source
            .instances
            .iter()
            .map(|(node, _)| (node, fixture.source.instances.pin(node).unwrap()))
            .collect();
        let dirty_pins: Vec<_> = fixture
            .dirty
            .instances
            .iter()
            .map(|(node, _)| (node, fixture.dirty.instances.pin(node).unwrap()))
            .collect();
        let source_children: Vec<_> = fixture
            .source
            .children
            .iter()
            .map(|(node, children)| (node, Arc::clone(children)))
            .collect();
        let dirty_children: Vec<_> = fixture
            .dirty
            .children
            .iter()
            .map(|(node, children)| (node, Arc::clone(children)))
            .collect();
        let source_stamps: Vec<_> = fixture
            .source
            .accessibility_hook_stamps
            .iter()
            .map(|(node, stamp)| (node, *stamp))
            .collect();
        let dirty_stamps: Vec<_> = fixture
            .dirty
            .accessibility_hook_stamps
            .iter()
            .map(|(node, stamp)| (node, *stamp))
            .collect();
        let pairs = [fixture.pairs[2], fixture.pairs[0], fixture.pairs[1]];
        let mut work = WindowUiConstructionWork::default();
        let target = fixture
            .source
            .project_fixed_topology_replacement(
                fixture.source_root,
                &fixture.dirty,
                fixture.dirty_root,
                &pairs,
                FrameId(11),
                Some(&mut work),
            )
            .unwrap()
            .unwrap();

        assert_eq!(fixture.source.frame_id, FrameId(10));
        assert_eq!(fixture.source.revision, 20);
        assert_eq!(fixture.dirty.frame_id, FrameId(11));
        assert_eq!(fixture.dirty.revision, 4);
        assert_eq!(target.frame_id, FrameId(11));
        assert_eq!(target.revision, 21);
        assert_eq!(target.instances.len(), fixture.source.instances.len());
        assert_eq!(
            target.environment.as_ref().unwrap().cache_key(),
            fixture.source.environment.as_ref().unwrap().cache_key()
        );
        assert_eq!(
            target.environment.as_ref().unwrap().scope(),
            fixture.source.environment.as_ref().unwrap().scope()
        );
        assert!(std::ptr::eq(
            target.environment.as_ref().unwrap().theme(),
            fixture.source.environment.as_ref().unwrap().theme()
        ));
        for (node, before) in &source_pins {
            let after = fixture.source.instances.pin(*node).unwrap();
            assert_eq!(after.element, before.element);
            assert_eq!(
                fixture.source.instances.node_for_element(before.element),
                Some(*node)
            );
            assert_eq!(
                target.instances.node_for_element(before.element),
                Some(*node)
            );
            if before.is_shared() {
                assert!(before.same_shared_description(&after));
                if !fixture.pairs.iter().any(|(source, _)| source == node) {
                    assert!(before.same_shared_description(&target.instances.pin(*node).unwrap()));
                }
            }
        }
        for (node, before) in &dirty_pins {
            let after = fixture.dirty.instances.pin(*node).unwrap();
            assert_eq!(after.element, before.element);
            assert_eq!(
                fixture.dirty.instances.node_for_element(before.element),
                Some(*node)
            );
            if before.is_shared() {
                assert!(before.same_shared_description(&after));
            }
            assert!(target.instances.get(*node).is_none());
        }
        for &(source, dirty) in &fixture.pairs {
            let target_pin = target.instances.pin(source).unwrap();
            assert!(
                target_pin.same_shared_description(&fixture.dirty.instances.pin(dirty).unwrap())
            );
            assert!(
                !target_pin.same_shared_description(&fixture.source.instances.pin(source).unwrap())
            );
            assert_eq!(
                target.accessibility_hook_stamps.get(source),
                fixture.dirty.accessibility_hook_stamps.get(dirty)
            );
        }
        assert!(matches!(
            &target.instances.get(fixture.pairs[1].0).unwrap().instance,
            ElementInstance::Text(props) if props.text.as_ref() == "new first"
        ));
        assert!(matches!(
            &fixture.source.instances.get(fixture.pairs[1].0).unwrap().instance,
            ElementInstance::Text(props) if props.text.as_ref() == "old first"
        ));
        assert_eq!(
            target.accessibility_hook_stamps.get(fixture.clean),
            fixture.source.accessibility_hook_stamps.get(fixture.clean)
        );
        assert_eq!(
            target.accessibility_hook_stamps.get(fixture.source_root),
            fixture
                .source
                .accessibility_hook_stamps
                .get(fixture.source_root)
        );
        assert_ne!(
            target.accessibility_hook_stamps.get(fixture.source_root),
            fixture
                .dirty
                .accessibility_hook_stamps
                .get(fixture.dirty_root)
        );
        for (node, children) in &source_children {
            assert!(Arc::ptr_eq(
                children,
                fixture.source.children.get(*node).unwrap()
            ));
            assert!(Arc::ptr_eq(children, target.children.get(*node).unwrap()));
        }
        for (node, children) in &dirty_children {
            assert!(Arc::ptr_eq(
                children,
                fixture.dirty.children.get(*node).unwrap()
            ));
        }
        assert_eq!(
            source_stamps,
            fixture
                .source
                .accessibility_hook_stamps
                .iter()
                .map(|(node, stamp)| (node, *stamp))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            dirty_stamps,
            fixture
                .dirty
                .accessibility_hook_stamps
                .iter()
                .map(|(node, stamp)| (node, *stamp))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            work,
            WindowUiConstructionWork {
                frame_record_writes: u64::try_from(fixture.source.instances.len()).unwrap(),
                preserved_record_clones: 2,
                ..WindowUiConstructionWork::default()
            }
        );
        assert!(target.retained_product_is_code_free(None));
    }

    #[test]
    fn rejects_nonbijective_identity_and_incomplete_record_coverage() {
        let fixture = fixture();
        let mut pairs = fixture.pairs.to_vec();
        pairs.push(fixture.pairs[0]);
        assert_rejected(&fixture, &pairs, "duplicate source/dirty pair");
        let mut pairs = fixture.pairs;
        pairs[1].0 = pairs[0].0;
        assert_rejected(&fixture, &pairs, "duplicate source coordinate");
        let mut pairs = fixture.pairs;
        pairs[1].1 = pairs[0].1;
        assert_rejected(&fixture, &pairs, "duplicate dirty coordinate");
        assert_rejected(
            &fixture,
            &fixture.pairs[..2],
            "missing dirty record coverage",
        );
        let mut pairs = fixture.pairs;
        pairs[0].0 = fixture.source_root;
        assert_rejected(&fixture, &pairs, "the source scaffold cannot be mapped");
        let mut pairs = fixture.pairs;
        pairs[0].1 = fixture.dirty_root;
        assert_rejected(&fixture, &pairs, "the scratch scaffold cannot be mapped");

        let cases: &[(&str, fn(&mut ProjectionFixture))] = &[
            ("wrong supported kernel kind", |f| {
                replace_shared(&mut f.dirty, f.pairs[1].1, |data| {
                    data.instance = ElementInstance::Stack(StackProps::default());
                });
            }),
            ("wrong element identity", |f| {
                replace_shared(&mut f.dirty, f.pairs[1].1, |data| {
                    data.element = GlobalElementId(80);
                });
            }),
            ("ambiguous source reverse index", |f| {
                replace_shared(&mut f.source, f.clean, |data| {
                    data.element = GlobalElementId(4)
                });
            }),
            ("ambiguous dirty reverse index", |f| {
                replace_shared(&mut f.dirty, f.pairs[1].1, |data| {
                    data.element = GlobalElementId(5);
                });
            }),
            ("missing source record", |f| {
                f.source.staging_mut().instances.remove(f.pairs[1].0);
            }),
            ("missing dirty record", |f| {
                f.dirty.staging_mut().instances.remove(f.pairs[1].1);
            }),
            ("extra unmapped dirty payload", |f| {
                let node = f.dirty_nodes.insert(());
                f.dirty.staging_mut().instances.insert(
                    node,
                    record(80, ElementInstance::Text(TextProps::new("extra"))),
                );
                f.dirty.staging_mut().children.insert(node, Arc::from([]));
                f.dirty
                    .staging_mut()
                    .accessibility_hook_stamps
                    .insert(node, AccessibilityHookStamp::default());
            }),
        ];
        for &(reason, mutate) in cases {
            let mut fixture = self::fixture();
            mutate(&mut fixture);
            assert_rejected(&fixture, &fixture.pairs, reason);
        }
    }

    #[test]
    fn rejects_open_reordered_or_multiply_parented_frame_directories() {
        let cases: &[(&str, fn(&mut ProjectionFixture))] = &[
            ("missing explicit source leaf directory", |f| {
                f.source.staging_mut().children.remove(f.pairs[1].0);
            }),
            ("missing explicit dirty leaf directory", |f| {
                f.dirty.staging_mut().children.remove(f.pairs[1].1);
            }),
            ("different child order", |f| {
                f.dirty
                    .staging_mut()
                    .children
                    .insert(f.pairs[0].1, Arc::from([f.pairs[2].1, f.pairs[1].1]));
            }),
            ("unmapped source descendant", |f| {
                f.source
                    .staging_mut()
                    .children
                    .insert(f.parent, Arc::from([f.pairs[0].0]));
                f.source.staging_mut().children.insert(
                    f.pairs[0].0,
                    Arc::from([f.pairs[1].0, f.pairs[2].0, f.clean]),
                );
            }),
            ("multiple scratch subtree roots", |f| {
                f.dirty
                    .staging_mut()
                    .children
                    .insert(f.dirty_root, Arc::from([f.pairs[0].1, f.pairs[2].1]));
                f.dirty
                    .staging_mut()
                    .children
                    .insert(f.pairs[0].1, Arc::from([f.pairs[1].1]));
            }),
            ("source leaf references a missing record", |f| {
                f.source
                    .staging_mut()
                    .children
                    .insert(f.clean, Arc::from([f.dirty_root]));
            }),
            ("source cycle", |f| {
                f.source
                    .staging_mut()
                    .children
                    .insert(f.pairs[1].0, Arc::from([f.source_root]));
            }),
            ("multiple source parents", |f| {
                f.source
                    .staging_mut()
                    .children
                    .insert(f.owned, Arc::from([f.pairs[1].0]));
            }),
            ("missing new dirty accessibility stamp", |f| {
                f.dirty
                    .staging_mut()
                    .accessibility_hook_stamps
                    .remove(f.pairs[1].1);
            }),
            ("missing clean accessibility stamp", |f| {
                f.source
                    .staging_mut()
                    .accessibility_hook_stamps
                    .remove(f.clean);
            }),
            ("stamp outside the source record directory", |f| {
                f.source
                    .staging_mut()
                    .accessibility_hook_stamps
                    .insert(f.dirty_root, AccessibilityHookStamp::default());
            }),
        ];
        for &(reason, mutate) in cases {
            let mut fixture = fixture();
            mutate(&mut fixture);
            assert_rejected(&fixture, &fixture.pairs, reason);
        }
    }

    #[test]
    fn requires_exact_synthetic_roots_captured_environment_and_closed_shared_paths() {
        let cases: &[(&str, fn(&mut ProjectionFixture), bool)] = &[
            (
                "different synthetic root identity",
                |f| {
                    f.dirty
                        .staging_mut()
                        .instances
                        .insert(f.dirty_root, record(90, synthetic_root().instance));
                },
                false,
            ),
            (
                "a default Stack is not the synthetic root",
                |f| {
                    f.source.staging_mut().instances.insert(
                        f.source_root,
                        record(1, ElementInstance::Stack(StackProps::default())),
                    );
                },
                false,
            ),
            (
                "source root inherited context",
                |f| {
                    let mut data = synthetic_root();
                    data.key_context = Some(Arc::from("unexpected root context"));
                    f.source.staging_mut().instances.insert(f.source_root, data);
                },
                false,
            ),
            (
                "dirty root inherited context",
                |f| {
                    let mut data = synthetic_root();
                    data.inherited_text_style = Some(fret_core::TextStyleRefinement::default());
                    f.dirty.staging_mut().instances.insert(f.dirty_root, data);
                },
                false,
            ),
            (
                "uncaptured source environment",
                |f| {
                    f.source.staging_mut().environment = None;
                },
                false,
            ),
            (
                "uncaptured scratch environment",
                |f| {
                    f.dirty.staging_mut().environment = None;
                },
                false,
            ),
            (
                "different capture despite equal default values",
                |f| {
                    let app = Application::new();
                    f.dirty.staging_mut().environment =
                        Some(PublishedEnvironment::capture(&app, app.app_scope()).unwrap());
                },
                false,
            ),
            (
                "different environment cache key at the same scope",
                |f| {
                    let scope = f.source.environment.as_ref().unwrap().scope();
                    f.app
                        .provide_resource(
                            scope,
                            crate::environment::TEXT_FONT_STACK,
                            fret_runtime::TextFontStackKey(27),
                        )
                        .unwrap();
                    let environment = PublishedEnvironment::capture(&f.app, scope).unwrap();
                    assert_eq!(environment.scope(), scope);
                    assert_ne!(
                        environment.cache_key(),
                        f.source.environment.as_ref().unwrap().cache_key()
                    );
                    f.dirty.staging_mut().environment = Some(environment);
                },
                false,
            ),
            (
                "an owned ancestor breaks the shared path",
                |f| {
                    let data = f.source.instances.get(f.parent).unwrap().clone();
                    f.source.staging_mut().instances.insert(f.parent, data);
                },
                false,
            ),
            (
                "an owned dirty description is outside this slice",
                |f| {
                    let data = f.dirty.instances.get(f.pairs[1].1).unwrap().clone();
                    f.dirty.staging_mut().instances.insert(f.pairs[1].1, data);
                },
                false,
            ),
            (
                "revision exhaustion",
                |f| {
                    f.source.staging_mut().revision = u64::MAX;
                },
                false,
            ),
            (
                "target frame is earlier",
                |f| {
                    f.source.staging_mut().frame_id = FrameId(12);
                },
                false,
            ),
            (
                "another publication in the same Application frame",
                |f| {
                    f.source.staging_mut().frame_id = FrameId(11);
                },
                true,
            ),
        ];
        for &(reason, mutate, accepted) in cases {
            let mut fixture = fixture();
            mutate(&mut fixture);
            if accepted {
                let target = fixture
                    .source
                    .project_fixed_topology_replacement(
                        fixture.source_root,
                        &fixture.dirty,
                        fixture.dirty_root,
                        &fixture.pairs,
                        FrameId(11),
                        None,
                    )
                    .unwrap()
                    .unwrap_or_else(|| panic!("{reason}"));
                assert_eq!(target.frame_id, fixture.source.frame_id, "{reason}");
                assert_eq!(target.revision, fixture.source.revision + 1, "{reason}");
            } else {
                assert_rejected(&fixture, &fixture.pairs, reason);
            }
        }
    }

    #[test]
    fn rejects_stale_source_generations_and_audits_unaddressed_shared_block_records() {
        let mut fixture = fixture();
        assert_ne!(fixture.stale_source, fixture.pairs[0].0);
        assert!(fixture.source.instances.get(fixture.stale_source).is_none());
        let mut pairs = fixture.pairs;
        pairs[0].0 = fixture.stale_source;
        assert_rejected(
            &fixture,
            &pairs,
            "a recycled source slot needs its current generation",
        );
        let mut pairs = fixture.pairs;
        pairs[0].0 = pairs[0].1;
        assert_rejected(
            &fixture,
            &pairs,
            "scratch coordinates cannot stand in for source coordinates",
        );

        let FrameRecordHandle::Shared { block, index } =
            fixture.source.instances.pin(fixture.clean).unwrap()
        else {
            panic!("the clean fixture record must be shared");
        };
        let addressed = block.records[index].clone();
        fixture.source.staging_mut().instances.insert(
            fixture.clean,
            FrameRecordHandle::Shared {
                block: Arc::new(PlacementDescriptions {
                    placement: block.placement,
                    records: vec![
                        addressed,
                        record(99, ElementInstance::Spacer(SpacerProps::default())),
                    ],
                }),
                index: 0,
            },
        );
        assert!(
            fixture
                .source
                .instances
                .get(fixture.clean)
                .unwrap()
                .supports_shared_description()
        );
        assert!(!fixture.source.retained_product_is_code_free(None));
        assert_rejected(
            &fixture,
            &fixture.pairs,
            "an unaddressed unsupported retained record still fails the whole-block audit",
        );

        // Exact frame generations are checked here. Matching NodeId bits from another tree
        // still require the caller's real tree/head/kernel/occurrence authorization.
    }
}
