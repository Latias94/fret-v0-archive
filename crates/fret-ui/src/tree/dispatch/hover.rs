use super::*;
use std::collections::HashMap;

impl UiTree {
    fn secondary_hit_test_for_roots(
        &mut self,
        roots: &[NodeId],
        position: Point,
    ) -> Option<NodeId> {
        if roots.is_empty() {
            return None;
        }

        self.begin_suspended_hit_test_path_cache_query();
        let hit = self.hit_test_layers_cached(roots, position);
        self.end_suspended_hit_test_path_cache_query();
        hit
    }

    fn hit_test_below_pointer_occlusion_layer(
        &mut self,
        barrier_root: Option<NodeId>,
        occlusion_layer: UiLayerId,
        position: Point,
    ) -> Option<NodeId> {
        let mut roots: Vec<NodeId> = Vec::new();
        let mut reached_occlusion = false;
        let mut hit_barrier = false;

        for &layer_id in self.layer_order.iter().rev() {
            let Some(layer) = self.layers.get(layer_id) else {
                continue;
            };
            if !layer.visible {
                continue;
            }
            if barrier_root.is_some() && hit_barrier {
                break;
            }

            if !reached_occlusion {
                if layer_id == occlusion_layer {
                    reached_occlusion = true;
                }
                if barrier_root == Some(layer.root) {
                    hit_barrier = true;
                }
                continue;
            }

            if barrier_root == Some(layer.root) {
                hit_barrier = true;
                continue;
            }

            if layer.hit_testable {
                roots.push(layer.root);
            }
        }

        self.secondary_hit_test_for_roots(roots.as_slice(), position)
    }

    fn snapshot_parent_or_child_edge(
        &self,
        snapshot: Option<&UiDispatchSnapshot>,
        node: NodeId,
    ) -> Option<NodeId> {
        match snapshot {
            Some(snapshot) => {
                if snapshot.pre.get(node).is_none() {
                    debug_assert!(
                        false,
                        "dispatch/hover: node missing from snapshot (node={node:?}, frame_id={:?}, window={:?})",
                        snapshot.frame_id, snapshot.window
                    );
                    return None;
                }
                snapshot.parent.get(node).copied().flatten()
            }
            None => self.live_parent_in_layer_forest(node),
        }
    }

    pub(super) fn run_pressable_hover_hook(
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        element: crate::elements::GlobalElementId,
        node: NodeId,
        is_hovered: bool,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
    ) {
        let hook = phase
            .try_with_element_state::<crate::action::PressableHoverActionHooks, _>(
                app,
                window,
                element,
                |hooks| hooks.on_hover_change.clone(),
            )
            .flatten();

        let Some(hook) = hook else {
            return;
        };

        let source_test_id = phase
            .frame_record_for_node(app, window, node)
            .and_then(|record| {
                crate::declarative::frame::effective_test_id_for_record(&record)
                    .map(std::sync::Arc::from)
            });
        let mut action_cx = crate::action::ActionCx::new_in_phase(
            app,
            phase.reborrow(),
            window,
            element,
            source_test_id,
            None,
            None,
        );
        hook(&mut action_cx, is_hovered);
    }

    pub(super) fn pressable_target_for_hit(
        &self,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        hit: Option<NodeId>,
        snapshot: Option<&UiDispatchSnapshot>,
        phase: &crate::window_phase::WindowUiPhase<'_>,
    ) -> Option<(crate::elements::GlobalElementId, NodeId)> {
        let mut node = hit;
        while let Some(id) = node {
            if let Some(record) = phase.frame_record_for_node(app, window, id)
                && matches!(&record.instance, declarative::ElementInstance::Pressable(_))
            {
                return Some((record.element, id));
            }
            node = self.snapshot_parent_or_child_edge(snapshot, id);
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn update_hover_state_from_hit(
        &mut self,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        barrier_root: Option<NodeId>,
        position: Option<Point>,
        hit_for_hover: Option<NodeId>,
        hit_for_hover_region: Option<NodeId>,
        hit_for_raw_below_barrier: Option<NodeId>,
        raw_below_pointer_occlusion_layer: Option<UiLayerId>,
        snapshot: Option<&UiDispatchSnapshot>,
        invalidation_visited: &mut HashMap<NodeId, u8>,
        needs_redraw: &mut bool,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
    ) {
        let hovered_pressable =
            self.pressable_target_for_hit(app, window, hit_for_hover, snapshot, phase);

        let (prev_element, prev_node, next_element, next_node) =
            crate::elements::update_hovered_pressable_with_node_in_phase(
                phase,
                app,
                window,
                hovered_pressable,
            );
        if prev_node.is_some() || next_node.is_some() {
            *needs_redraw = true;
            self.debug_record_hover_edge_pressable();
            if let Some(node) = prev_node {
                self.mark_view_cache_roots_needs_rerender_from_snapshot(
                    node,
                    snapshot,
                    UiDebugInvalidationSource::Hover,
                    UiDebugInvalidationDetail::PressableHoverEdge,
                );
            }
            if let Some(node) = next_node {
                self.mark_view_cache_roots_needs_rerender_from_snapshot(
                    node,
                    snapshot,
                    UiDebugInvalidationSource::Hover,
                    UiDebugInvalidationDetail::PressableHoverEdge,
                );
            }
            if let Some(node) = prev_node {
                self.mark_invalidation_dedup_with_source(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                );
            }
            if let Some(node) = next_node {
                self.mark_invalidation_dedup_with_source(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                );
            }
        }

        if let Some(window) = self.window {
            for (element, node) in [(prev_element, prev_node), (next_element, next_node)] {
                let (Some(element), Some(node)) = (element, node) else {
                    continue;
                };
                let Some(bounds) = self.node_bounds(node) else {
                    continue;
                };
                phase.with_window_state(app, window, |state| {
                    state.record_bounds(element, bounds);
                });
            }
        }

        if let (Some(element), Some(node)) = (prev_element, prev_node) {
            Self::run_pressable_hover_hook(app, window, element, node, false, phase);
        }
        if let (Some(element), Some(node)) = (next_element, next_node) {
            Self::run_pressable_hover_hook(app, window, element, node, true, phase);
        }

        // Raw hover is pressable-targeted hover derived directly from hit testing, regardless of
        // component-local interactivity policy (e.g. disabled scopes).
        let hovered_pressable_raw =
            self.pressable_target_for_hit(app, window, hit_for_hover, snapshot, phase);
        let (prev_raw_element, prev_raw_node, next_raw_element, next_raw_node) =
            crate::elements::update_hovered_pressable_raw_with_node_in_phase(
                phase,
                app,
                window,
                hovered_pressable_raw,
            );
        if prev_raw_node.is_some() || next_raw_node.is_some() {
            *needs_redraw = true;
            if let Some(node) = prev_raw_node {
                self.mark_invalidation_dedup_with_source(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                );
            }
            if let Some(node) = next_raw_node {
                self.mark_invalidation_dedup_with_source(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                );
            }
        }

        if let Some(window) = self.window {
            for (element, node) in [
                (prev_raw_element, prev_raw_node),
                (next_raw_element, next_raw_node),
            ] {
                let (Some(element), Some(node)) = (element, node) else {
                    continue;
                };
                let Some(bounds) = self.node_bounds(node) else {
                    continue;
                };
                phase.with_window_state(app, window, |state| {
                    state.record_bounds(element, bounds);
                });
            }
        }

        let hovered_pressable_raw_below_barrier = if hit_for_raw_below_barrier.is_some() {
            self.pressable_target_for_hit(app, window, hit_for_raw_below_barrier, snapshot, phase)
        } else if let (Some(occlusion_layer), Some(position)) =
            (raw_below_pointer_occlusion_layer, position)
        {
            let hit = self.hit_test_below_pointer_occlusion_layer(
                barrier_root,
                occlusion_layer,
                position,
            );
            self.pressable_target_for_hit(app, window, hit, snapshot, phase)
        } else if let (Some(barrier_root), Some(position)) = (barrier_root, position) {
            let mut roots: Vec<NodeId> = Vec::new();
            let mut hit_barrier = false;
            for &layer_id in self.layer_order.iter().rev() {
                let Some(layer) = self.layers.get(layer_id) else {
                    continue;
                };
                if !layer.visible {
                    continue;
                }

                if !hit_barrier {
                    if layer.root == barrier_root {
                        hit_barrier = true;
                    }
                    continue;
                }

                if layer.hit_testable {
                    roots.push(layer.root);
                }
            }

            if roots.is_empty() {
                None
            } else {
                let hit = self.secondary_hit_test_for_roots(roots.as_slice(), position);
                if hit.is_none() {
                    None
                } else {
                    let snapshot = self.cached_dispatch_snapshot_for_layer_roots(
                        app.frame_id(),
                        roots.as_slice(),
                        Some(barrier_root),
                    );
                    self.pressable_target_for_hit(app, window, hit, Some(&snapshot), phase)
                }
            }
        } else {
            None
        };

        let (prev_below_element, prev_below_node, next_below_element, next_below_node) =
            crate::elements::update_hovered_pressable_raw_below_barrier_with_node_in_phase(
                phase,
                app,
                window,
                hovered_pressable_raw_below_barrier,
            );
        if prev_below_node.is_some() || next_below_node.is_some() {
            *needs_redraw = true;
            if let Some(node) = prev_below_node {
                self.mark_invalidation_dedup_with_source(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                );
            }
            if let Some(node) = next_below_node {
                self.mark_invalidation_dedup_with_source(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                );
            }
        }

        if let Some(window) = self.window {
            for (element, node) in [
                (prev_below_element, prev_below_node),
                (next_below_element, next_below_node),
            ] {
                let (Some(element), Some(node)) = (element, node) else {
                    continue;
                };
                let Some(bounds) = self.node_bounds(node) else {
                    continue;
                };
                phase.with_window_state(app, window, |state| {
                    state.record_bounds(element, bounds);
                });
            }
        }

        let hovered_hover_region: Option<(crate::elements::GlobalElementId, NodeId)> = {
            let mut node = hit_for_hover_region;
            let mut hovered = None;
            while let Some(id) = node {
                if let Some(record) = phase.frame_record_for_node(app, window, id)
                    && matches!(
                        &record.instance,
                        declarative::ElementInstance::HoverRegion(_)
                    )
                {
                    hovered = Some((record.element, id));
                    break;
                }
                node = self.snapshot_parent_or_child_edge(snapshot, id);
            }
            hovered
        };

        let (_prev_element, prev_node, _next_element, next_node) =
            crate::elements::update_hovered_hover_region_with_node_in_phase(
                phase,
                app,
                window,
                hovered_hover_region,
            );
        if prev_node.is_some() || next_node.is_some() {
            *needs_redraw = true;
            self.debug_record_hover_edge_hover_region();
            if let Some(node) = prev_node {
                self.mark_view_cache_roots_needs_rerender_from_snapshot(
                    node,
                    snapshot,
                    UiDebugInvalidationSource::Hover,
                    UiDebugInvalidationDetail::HoverRegionEdge,
                );
            }
            if let Some(node) = next_node {
                self.mark_view_cache_roots_needs_rerender_from_snapshot(
                    node,
                    snapshot,
                    UiDebugInvalidationSource::Hover,
                    UiDebugInvalidationDetail::HoverRegionEdge,
                );
            }
            if let Some(node) = prev_node {
                self.mark_invalidation_dedup_with_detail(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                    UiDebugInvalidationDetail::HoverRegionEdge,
                );
            }
            if let Some(node) = next_node {
                self.mark_invalidation_dedup_with_detail(
                    node,
                    Invalidation::Paint,
                    invalidation_visited,
                    UiDebugInvalidationSource::Hover,
                    UiDebugInvalidationDetail::HoverRegionEdge,
                );
            }
        }
    }
}
