use super::*;

/// Temporary exact topology/focus coordinates. Never retained as normal-phase audit authority.
pub(crate) struct PreparedControlledTextTopology {
    epoch: LiveTopologyEpoch,
    focus: Option<NodeId>,
    layers: Vec<(UiLayerId, Option<ControlledTextLayer>)>,
    roots: Vec<(NodeId, UiLayerId)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ControlledTextLayer {
    root: NodeId,
    visible: bool,
    hit_testable: bool,
    blocks_underlay_focus: bool,
}

impl ControlledTextLayer {
    fn from_layer(layer: &layers::UiLayer) -> Self {
        Self {
            root: layer.root,
            visible: layer.visible,
            hit_testable: layer.hit_testable,
            blocks_underlay_focus: layer.blocks_underlay_focus,
        }
    }
}

impl PreparedControlledTextTopology {
    pub(crate) fn is_current(&self, tree: &UiTree) -> bool {
        tree.live_topology_epoch() == self.epoch
            && tree.focus == self.focus
            && tree.layer_order.len() == self.layers.len()
            && tree.root_to_layer.len() == self.roots.len()
            && tree
                .layer_order
                .iter()
                .zip(&self.layers)
                .all(|(actual, (expected, layer))| {
                    actual == expected
                        && tree
                            .layers
                            .get(*actual)
                            .map(ControlledTextLayer::from_layer)
                            == *layer
                })
            && self
                .roots
                .iter()
                .all(|(root, layer)| tree.root_to_layer.get(root) == Some(layer))
    }
}

impl UiTree {
    pub(crate) fn prepare_controlled_text_topology(
        &self,
    ) -> Result<PreparedControlledTextTopology, ()> {
        let mut layers = Vec::new();
        layers
            .try_reserve_exact(self.layer_order.len())
            .map_err(|_| ())?;
        layers.extend(
            self.layer_order
                .iter()
                .map(|&id| (id, self.layers.get(id).map(ControlledTextLayer::from_layer))),
        );
        let mut roots = Vec::new();
        roots
            .try_reserve_exact(self.root_to_layer.len())
            .map_err(|_| ())?;
        roots.extend(
            self.root_to_layer
                .iter()
                .map(|(&root, &layer)| (root, layer)),
        );
        Ok(PreparedControlledTextTopology {
            epoch: self.live_topology_epoch(),
            focus: self.focus,
            layers,
            roots,
        })
    }
    /// Run after the final solve, when parent transforms and accepted node bounds are available.
    pub(crate) fn prepare_controlled_text_geometry_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn fret_core::UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        scale_factor: f32,
    ) {
        let nodes: Vec<_> = self
            .nodes
            .keys()
            .filter(|&node| {
                self.controlled_text_state(node).is_some()
                    && self.node_is_attached_to_layer_tree(node)
            })
            .collect();
        if nodes.is_empty() {
            return;
        }
        for node in nodes {
            let transform = self.controlled_text_visual_transform(node);
            self.with_node_kernel_mut(node, |kernel, tree| {
                let Some(bounds) = tree.node_bounds(node) else {
                    return;
                };
                let children = tree.children(node);
                let mut observe_model = |_, _| {};
                let mut observe_global = |_, _| {};
                let mut cx = crate::widget::LayoutCx {
                    app,
                    node,
                    phase: phase.reborrow(),
                    window: tree.window,
                    focus: tree.focus,
                    children: &children,
                    bounds,
                    available: bounds.size,
                    pass_kind: crate::layout_pass::LayoutPassKind::Final,
                    overflow_ctx: crate::layout::overflow::LayoutOverflowContext::default(),
                    scale_factor,
                    services,
                    observe_model: &mut observe_model,
                    observe_global: &mut observe_global,
                    tree,
                };
                kernel.prepare_controlled_text_geometry(&mut cx, |rect| {
                    super::util::rect_aabb_transformed(rect, transform)
                });
            });
        }
        self.publish_window_runtime_snapshots_in_phase(app, phase);
        if let Some(window) = self.window {
            let snapshot = self
                .focused_platform_text_input_snapshot_in_phase(app, phase)
                .unwrap_or_default();
            app.with_global_mut(
                fret_runtime::WindowTextInputSnapshotService::default,
                |service, _| {
                    service.set_snapshot(window, snapshot);
                },
            );
        }
    }
    pub(crate) fn stage_controlled_text(&mut self, node: NodeId) -> bool {
        self.nodes
            .get_mut(node)
            .and_then(|node| node.kernel.as_mut())
            .is_some_and(NodeKernel::stage_controlled_text)
    }
    pub(in crate::tree) fn controlled_text_visual_transform(&self, node: NodeId) -> Transform2D {
        let mut chain = Vec::new();
        let mut current = Some(node);
        while let Some(ancestor) = current {
            chain.push(ancestor);
            current = self.live_parent_in_layer_forest(ancestor);
        }
        let mut transform = Transform2D::IDENTITY;
        for ancestor in chain.into_iter().rev() {
            if let Some(local) = self.node_render_transform(ancestor) {
                transform = transform.compose(local);
            }
            if ancestor != node
                && let Some(children) = self.node_children_render_transform(ancestor)
            {
                transform = transform.compose(children);
            }
        }
        transform
    }

    pub(crate) fn restore_controlled_text_focus(&mut self, node: NodeId, composing: bool) {
        self.set_focus_unchecked(Some(node), "authenticated controlled text continuation");
        self.ime_composing = composing;
    }
    pub(crate) fn controlled_text_window_matches(&self, window: AppWindowId) -> bool {
        self.window == Some(window)
    }
    pub(crate) fn controlled_text_layout_scale(&self) -> Option<f32> {
        self.last_layout_scale_factor
    }
    pub(crate) fn controlled_text_state(
        &self,
        node: NodeId,
    ) -> Option<&crate::text_input::ControlledTextInput> {
        self.nodes
            .get(node)?
            .kernel
            .as_ref()?
            .controlled_text_state()
    }
    pub(crate) fn take_controlled_text(
        &mut self,
        node: NodeId,
    ) -> Option<Box<crate::text_input::ControlledTextInput>> {
        self.nodes
            .get_mut(node)?
            .kernel
            .as_mut()?
            .take_controlled_text()
    }
    pub(crate) fn install_controlled_text(
        &mut self,
        node: NodeId,
        input: Box<crate::text_input::ControlledTextInput>,
    ) -> Result<(), Box<crate::text_input::ControlledTextInput>> {
        let Some(kernel) = self
            .nodes
            .get_mut(node)
            .and_then(|node| node.kernel.as_mut())
        else {
            return Err(input);
        };
        kernel.install_controlled_text(input)
    }
    pub(crate) fn continue_controlled_text(
        &mut self,
        node: NodeId,
        props: crate::element::TextInputProps,
        binding: Option<crate::authoring::UiHandlerBinding>,
        releases: Vec<fret_core::TextBlobId>,
    ) -> Result<(), ()> {
        self.nodes
            .get_mut(node)
            .and_then(|node| node.kernel.as_mut())
            .ok_or(())?
            .continue_controlled_text(props, binding, releases)
    }
    pub(crate) fn text_edit_handler_for_element(
        &self,
        element: GlobalElementId,
    ) -> Option<crate::authoring::UiHandlerBinding> {
        self.text_edit_handlers.get(&element).copied()
    }
}
