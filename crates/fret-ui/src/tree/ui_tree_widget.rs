use super::*;

impl UiTree {
    pub(crate) fn capture_handler_bindings_excluding_elements(
        &self,
        excluded: &HashSet<GlobalElementId>,
    ) -> Result<
        (
            Vec<(GlobalElementId, crate::authoring::UiHandlerBinding)>,
            Vec<(GlobalElementId, crate::authoring::UiHandlerBinding)>,
            Vec<(GlobalElementId, crate::authoring::UiHandlerBinding)>,
        ),
        crate::authoring::AuthoringError,
    > {
        let mut activation = Vec::new();
        activation
            .try_reserve_exact(self.activation_handlers.len())
            .map_err(|_| crate::authoring::AuthoringError::PublicationCapacity)?;
        activation.extend(
            self.activation_handlers
                .iter()
                .filter_map(|(&element, &binding)| {
                    (!excluded.contains(&element)).then_some((element, binding))
                }),
        );

        let mut overlay_dismiss = Vec::new();
        overlay_dismiss
            .try_reserve_exact(self.overlay_dismiss_handlers.len())
            .map_err(|_| crate::authoring::AuthoringError::PublicationCapacity)?;
        overlay_dismiss.extend(self.overlay_dismiss_handlers.iter().filter_map(
            |(&element, &binding)| (!excluded.contains(&element)).then_some((element, binding)),
        ));
        let mut text_edit = Vec::new();
        text_edit
            .try_reserve_exact(self.text_edit_handlers.len())
            .map_err(|_| crate::authoring::AuthoringError::PublicationCapacity)?;
        text_edit.extend(
            self.text_edit_handlers
                .iter()
                .filter_map(|(&element, &binding)| {
                    (!excluded.contains(&element)).then_some((element, binding))
                }),
        );
        Ok((activation, overlay_dismiss, text_edit))
    }

    pub(crate) fn install_rebound_handler_bindings(
        &mut self,
        publication: fret_runtime::window_publication::WindowPublicationId,
        activation: Vec<(GlobalElementId, crate::authoring::UiHandlerBinding)>,
        overlay_dismiss: Vec<(GlobalElementId, crate::authoring::UiHandlerBinding)>,
        text_edit: Vec<(GlobalElementId, crate::authoring::UiHandlerBinding)>,
        replacements: &[fret_runtime::window_publication::WindowHandlerBindingReplacement],
    ) -> Result<(), crate::authoring::AuthoringError> {
        use crate::authoring::AuthoringError;

        let mut replacements_by_previous = HashMap::new();
        replacements_by_previous
            .try_reserve(replacements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for replacement in replacements.iter().copied() {
            if replacement.replacement().publication_id() != publication
                || replacements_by_previous
                    .insert(replacement.previous(), replacement)
                    .is_some()
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        self.activation_handlers
            .try_reserve(activation.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        self.overlay_dismiss_handlers
            .try_reserve(overlay_dismiss.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        self.text_edit_handlers
            .try_reserve(text_edit.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        for (element, mut binding) in activation {
            let previous = binding.runtime_binding();
            let Some(replacement) = replacements_by_previous.remove(&previous) else {
                return Err(AuthoringError::HandlerBindingMismatch);
            };
            if binding.target() != element
                || !binding.rebind_runtime(replacement)
                || !self.bind_activation_handler(element, binding)
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        for (element, mut binding) in overlay_dismiss {
            let previous = binding.runtime_binding();
            let Some(replacement) = replacements_by_previous.remove(&previous) else {
                return Err(AuthoringError::HandlerBindingMismatch);
            };
            if binding.target() != element
                || !binding.rebind_runtime(replacement)
                || !self.bind_overlay_dismiss_handler(element, binding)
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        for (element, mut binding) in text_edit {
            let previous = binding.runtime_binding();
            let Some(replacement) = replacements_by_previous.remove(&previous) else {
                return Err(AuthoringError::HandlerBindingMismatch);
            };
            if binding.target() != element
                || !binding.rebind_runtime(replacement)
                || !self.bind_text_edit_handler(element, binding)
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        if !replacements_by_previous.is_empty() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        Ok(())
    }

    pub(crate) fn seal_handler_bindings(
        &mut self,
        advertisements: Vec<crate::authoring::UiHandlerAdvertisement>,
        bindings: &[fret_runtime::window_publication::PreparedWindowHandlerBinding],
    ) -> Result<(), crate::authoring::AuthoringError> {
        use crate::authoring::{
            ACTIVATE_HANDLER_KIND, AuthoringError, OVERLAY_DISMISS_HANDLER_KIND,
            TEXT_EDIT_HANDLER_KIND, UiHandlerBinding, UiHandlerKind,
        };

        if advertisements.len() != bindings.len() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        self.try_reserve_activation_handlers(advertisements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        self.overlay_dismiss_handlers
            .try_reserve(advertisements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        self.text_edit_handlers
            .try_reserve(advertisements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut bindings_by_site = HashMap::with_capacity(bindings.len());
        for prepared in bindings.iter().copied() {
            if bindings_by_site
                .insert(prepared.site_id(), prepared)
                .is_some()
            {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        for advertisement in advertisements {
            let Some(prepared) = bindings_by_site.remove(&advertisement.site) else {
                return Err(AuthoringError::HandlerBindingMismatch);
            };
            let expected_kind = match advertisement.kind {
                UiHandlerKind::Activate => ACTIVATE_HANDLER_KIND,
                UiHandlerKind::OverlayDismiss => OVERLAY_DISMISS_HANDLER_KIND,
                UiHandlerKind::TextEdit => TEXT_EDIT_HANDLER_KIND,
            };
            if prepared.binding().kind() != expected_kind {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
            let bound = match advertisement.kind {
                UiHandlerKind::Activate => self.bind_activation_handler(
                    advertisement.element,
                    UiHandlerBinding::from_prepared(prepared, advertisement.element),
                ),
                UiHandlerKind::OverlayDismiss => self.bind_overlay_dismiss_handler(
                    advertisement.element,
                    UiHandlerBinding::from_prepared(prepared, advertisement.element),
                ),
                UiHandlerKind::TextEdit => self.bind_text_edit_handler(
                    advertisement.element,
                    UiHandlerBinding::from_prepared(prepared, advertisement.element),
                ),
            };
            if !bound {
                return Err(AuthoringError::HandlerBindingMismatch);
            }
        }
        if !bindings_by_site.is_empty() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        Ok(())
    }

    pub(crate) fn bind_text_edit_handler(
        &mut self,
        element: GlobalElementId,
        binding: crate::authoring::UiHandlerBinding,
    ) -> bool {
        let Some(node) = self.resolve_live_attached_node_for_element_seeded(element, None) else {
            return false;
        };
        if self.node_element_record(node).map(|record| record.kind())
            != Some(crate::declarative::KernelElementKind::TextInput)
        {
            return false;
        }
        let Some(kernel) = self
            .nodes
            .get_mut(node)
            .and_then(|node| node.kernel.as_mut())
        else {
            return false;
        };
        if !kernel.bind_text_edit_handler(binding) {
            return false;
        }
        self.text_edit_handlers.insert(element, binding).is_none()
    }

    pub(crate) fn try_reserve_activation_handlers(
        &mut self,
        additional: usize,
    ) -> Result<(), std::collections::TryReserveError> {
        self.activation_handlers.try_reserve(additional)
    }

    pub(crate) fn bind_activation_handler(
        &mut self,
        element: GlobalElementId,
        binding: crate::authoring::UiHandlerBinding,
    ) -> bool {
        let Some(node) = self.resolve_live_attached_node_for_element_seeded(element, None) else {
            return false;
        };
        if self.node_element_record(node).map(|record| record.kind())
            != Some(crate::declarative::KernelElementKind::Pressable)
        {
            return false;
        }
        self.activation_handlers.insert(element, binding).is_none()
    }

    pub(crate) fn activation_handler_for_node(
        &self,
        node: NodeId,
    ) -> Option<crate::authoring::UiHandlerBinding> {
        let element = self.node_element(node)?;
        self.activation_handlers.get(&element).copied()
    }

    pub(crate) fn event_handler_for_node(
        &self,
        node: NodeId,
    ) -> Option<crate::authoring::UiHandlerBinding> {
        let element = self.node_element(node)?;
        self.activation_handlers
            .get(&element)
            .or_else(|| self.text_edit_handlers.get(&element))
            .copied()
    }

    pub(crate) fn bind_overlay_dismiss_handler(
        &mut self,
        element: GlobalElementId,
        binding: crate::authoring::UiHandlerBinding,
    ) -> bool {
        let Some(node) = self.resolve_live_attached_node_for_element_seeded(element, None) else {
            return false;
        };
        if self.node_element_record(node).map(|record| record.kind())
            != Some(crate::declarative::KernelElementKind::LayerInteractionRoot)
        {
            return false;
        }
        self.overlay_dismiss_handlers
            .insert(element, binding)
            .is_none()
    }

    pub(crate) fn overlay_dismiss_handler_for_node(
        &self,
        node: NodeId,
    ) -> Option<crate::authoring::UiHandlerBinding> {
        if self.overlay_dismiss_handlers.is_empty() {
            return None;
        }
        let element = self.node_element(node)?;
        self.overlay_dismiss_handlers.get(&element).copied()
    }

    /// Releases resources owned by every node and deferred kernel before whole-tree disposal.
    ///
    /// This does not execute phases or follow topology: detached nodes and separate layer roots
    /// are owners too. Moved-out kernels and Pending candidates own no resources. The publication
    /// owner must quarantine this tree on panic; an ambiguous service release must not be retried.
    pub(crate) fn cleanup_all_resources(&mut self, services: &mut dyn UiServices) {
        for (_, node) in self.nodes.iter_mut() {
            if let Some(kernel) = node.kernel.as_mut() {
                kernel.cleanup_resources(services);
            }
        }
        for kernel in &mut self.deferred_cleanup {
            kernel.cleanup_resources(services);
        }
        // Retain the resource-free kernels until the separate code-retention destruction step.
    }

    pub fn cleanup_subtree(&mut self, services: &mut dyn UiServices, root: NodeId) {
        // Avoid recursion: deep trees can overflow the stack during cleanup.
        let mut stack: Vec<NodeId> = vec![root];
        while let Some(node) = stack.pop() {
            let Some(n) = self.nodes.get(node) else {
                continue;
            };
            let children = n.children.clone();
            for child in children {
                stack.push(child);
            }

            self.cleanup_node_resources(services, node);
        }
    }

    pub(crate) fn set_node_text_boundary_mode_override(
        &mut self,
        node: NodeId,
        mode: Option<fret_runtime::TextBoundaryMode>,
    ) {
        if let Some(n) = self.nodes.get_mut(node) {
            n.text_boundary_mode_override = mode;
        }
    }

    pub(in crate::tree) fn focus_text_boundary_mode_override(
        &self,
    ) -> Option<fret_runtime::TextBoundaryMode> {
        let focus = self.focus?;
        self.nodes
            .get(focus)
            .and_then(|n| n.text_boundary_mode_override)
    }

    pub(in crate::tree) fn cleanup_node_resources(
        &mut self,
        services: &mut dyn UiServices,
        node: NodeId,
    ) {
        let kernel = self.nodes.get_mut(node).and_then(|n| n.kernel.take());
        if let Some(mut kernel) = kernel {
            kernel.cleanup_resources(services);
            if let Some(n) = self.nodes.get_mut(node) {
                n.kernel = Some(kernel);
            } else {
                self.deferred_cleanup.push(kernel);
            }
        }
    }

    #[track_caller]
    pub(in crate::tree) fn with_node_kernel_mut<R: Default>(
        &mut self,
        node: NodeId,
        f: impl FnOnce(&mut NodeKernel, &mut Self) -> R,
    ) -> R {
        fn warn_node_kernel_access_failure_once(node: NodeId, reason: &'static str) {
            static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

            let caller = Location::caller();
            let key = format!(
                "{reason}:{node:?}:{}:{}:{}",
                caller.file(),
                caller.line(),
                caller.column()
            );

            let seen = SEEN.get_or_init(|| Mutex::new(HashSet::new()));
            let first = match seen.lock() {
                Ok(mut guard) => guard.insert(key),
                Err(_) => true,
            };

            if first {
                tracing::error!(
                    ?node,
                    reason,
                    file = caller.file(),
                    line = caller.line(),
                    column = caller.column(),
                    "UiTree node kernel access failed; returning default"
                );
            }
        }

        let Some(n) = self.nodes.get_mut(node) else {
            if crate::strict_runtime::strict_runtime_enabled() {
                let caller = Location::caller();
                panic!(
                    "UiTree::with_node_kernel_mut: node missing: {node:?} at {}:{}:{}",
                    caller.file(),
                    caller.line(),
                    caller.column()
                );
            }

            warn_node_kernel_access_failure_once(node, "node_missing");
            return R::default();
        };

        let Some(kernel) = n.kernel.take() else {
            if crate::strict_runtime::strict_runtime_enabled() {
                let caller = Location::caller();
                panic!(
                    "UiTree::with_node_kernel_mut: kernel missing (re-entrant borrow?): {node:?} at {}:{}:{}",
                    caller.file(),
                    caller.line(),
                    caller.column()
                );
            }

            warn_node_kernel_access_failure_once(node, "kernel_missing");
            return R::default();
        };
        let mut kernel = kernel;
        let result = catch_unwind(AssertUnwindSafe(|| f(&mut kernel, self)));

        if let Some(n) = self.nodes.get_mut(node) {
            n.kernel = Some(kernel);
        } else {
            self.deferred_cleanup.push(kernel);
        }

        match result {
            Ok(result) => result,
            Err(payload) => resume_unwind(payload),
        }
    }

    pub(crate) fn sync_interactivity_gate_kernel(
        &mut self,
        node: NodeId,
        present: bool,
        interactive: bool,
    ) {
        self.set_layout_dirty_children_suppressed(node, !present);

        if self
            .nodes
            .get(node)
            .and_then(|n| n.kernel.as_ref())
            .is_none()
        {
            return;
        }
        #[cfg(debug_assertions)]
        if crate::runtime_config::ui_runtime_config().debug_interactivity_gate_sync {
            eprintln!(
                "sync_interactivity_gate_kernel: node={node:?} present={present} interactive={interactive}"
            );
        }
        self.with_node_kernel_mut(node, |w, _ui| {
            w.sync_interactivity_gate(present, interactive);
        });
    }

    pub(crate) fn sync_hit_test_gate_kernel(&mut self, node: NodeId, hit_test: bool) {
        if self
            .nodes
            .get(node)
            .and_then(|n| n.kernel.as_ref())
            .is_none()
        {
            return;
        }
        #[cfg(debug_assertions)]
        if crate::runtime_config::ui_runtime_config().debug_hit_test_gate_sync {
            eprintln!("sync_hit_test_gate_kernel: node={node:?} hit_test={hit_test}");
        }
        self.with_node_kernel_mut(node, |w, _ui| {
            w.sync_hit_test_gate(hit_test);
        });
    }

    pub(crate) fn sync_focus_traversal_gate_kernel(&mut self, node: NodeId, traverse: bool) {
        if self
            .nodes
            .get(node)
            .and_then(|n| n.kernel.as_ref())
            .is_none()
        {
            return;
        }
        #[cfg(debug_assertions)]
        if crate::runtime_config::ui_runtime_config().debug_focus_traversal_gate_sync {
            eprintln!("sync_focus_traversal_gate_kernel: node={node:?} traverse={traverse}");
        }
        self.with_node_kernel_mut(node, |w, _ui| {
            w.sync_focus_traversal_gate(traverse);
        });
    }

    pub(in crate::tree) fn node_render_transform(&self, node: NodeId) -> Option<Transform2D> {
        let n = self.nodes.get(node)?;
        let w = n.kernel.as_ref()?;
        let t = w.render_transform(n.bounds)?;
        t.inverse().is_some().then_some(t)
    }

    pub(crate) fn node_children_render_transform(&self, node: NodeId) -> Option<Transform2D> {
        let n = self.nodes.get(node)?;
        let w = n.kernel.as_ref()?;
        let t = w.children_render_transform(n.bounds)?;
        t.inverse().is_some().then_some(t)
    }

    pub(in crate::tree) fn apply_vector(t: Transform2D, v: Point) -> Point {
        Point::new(Px(t.a * v.x.0 + t.c * v.y.0), Px(t.b * v.x.0 + t.d * v.y.0))
    }

    pub(crate) fn map_window_point_to_node_layout_space(
        &self,
        target: NodeId,
        window_pos: Point,
    ) -> Option<Point> {
        self.map_window_point_and_vector_to_node_layout_space(target, window_pos, None)
            .map(|(p, _)| p)
    }

    pub(crate) fn map_window_vector_to_node_layout_space(
        &self,
        target: NodeId,
        window_vec: Point,
    ) -> Option<Point> {
        self.map_window_point_and_vector_to_node_layout_space(
            target,
            Point::new(Px(0.0), Px(0.0)),
            Some(window_vec),
        )
        .map(|(_, v)| v.unwrap_or(window_vec))
    }

    fn map_window_point_and_vector_to_node_layout_space(
        &self,
        target: NodeId,
        mut mapped_pos: Point,
        mut mapped_vec: Option<Point>,
    ) -> Option<(Point, Option<Point>)> {
        // Build the chain from target -> root, then walk root -> target.
        let mut chain: Vec<NodeId> = Vec::new();
        let mut cur = Some(target);
        while let Some(id) = cur {
            chain.push(id);
            cur = self.live_parent_in_layer_forest(id);
        }
        if chain.is_empty() {
            return None;
        }
        chain.reverse();

        for (idx, &node) in chain.iter().enumerate() {
            let is_target = idx == chain.len().saturating_sub(1);

            let prepaint = self
                .nodes
                .get(node)
                .and_then(|n| {
                    (!self.inspection_active && !n.invalidation.hit_test)
                        .then_some(n.prepaint_hit_test)
                })
                .flatten();

            if let Some(inv) = prepaint
                .and_then(|p| p.render_transform_inv)
                .or_else(|| self.node_render_transform(node).and_then(|t| t.inverse()))
            {
                mapped_pos = inv.apply_point(mapped_pos);
                if let Some(v) = mapped_vec {
                    mapped_vec = Some(Self::apply_vector(inv, v));
                }
            }

            if is_target {
                break;
            }

            let prepaint = self
                .nodes
                .get(node)
                .and_then(|n| {
                    (!self.inspection_active && !n.invalidation.hit_test)
                        .then_some(n.prepaint_hit_test)
                })
                .flatten();
            if let Some(inv) = prepaint
                .and_then(|p| p.children_render_transform_inv)
                .or_else(|| {
                    self.node_children_render_transform(node)
                        .and_then(|t| t.inverse())
                })
            {
                mapped_pos = inv.apply_point(mapped_pos);
                if let Some(v) = mapped_vec {
                    mapped_vec = Some(Self::apply_vector(inv, v));
                }
            }
        }

        Some((mapped_pos, mapped_vec))
    }

    pub(in crate::tree) fn point_in_rounded_rect(
        bounds: Rect,
        radii: Corners,
        position: Point,
    ) -> bool {
        if !bounds.contains(position) {
            return false;
        }

        let w = bounds.size.width.0.max(0.0);
        let h = bounds.size.height.0.max(0.0);
        let limit = 0.5 * w.min(h);

        let tl = Px(radii.top_left.0.max(0.0).min(limit));
        let tr = Px(radii.top_right.0.max(0.0).min(limit));
        let br = Px(radii.bottom_right.0.max(0.0).min(limit));
        let bl = Px(radii.bottom_left.0.max(0.0).min(limit));

        let left = bounds.origin.x.0;
        let top = bounds.origin.y.0;
        let right = left + w;
        let bottom = top + h;

        let x = position.x.0;
        let y = position.y.0;

        // Top-left corner
        if tl.0 > 0.0 && x < left + tl.0 && y < top + tl.0 {
            let cx = left + tl.0;
            let cy = top + tl.0;
            let dx = x - cx;
            let dy = y - cy;
            return dx * dx + dy * dy <= tl.0 * tl.0;
        }

        // Top-right corner
        if tr.0 > 0.0 && x > right - tr.0 && y < top + tr.0 {
            let cx = right - tr.0;
            let cy = top + tr.0;
            let dx = x - cx;
            let dy = y - cy;
            return dx * dx + dy * dy <= tr.0 * tr.0;
        }

        // Bottom-right corner
        if br.0 > 0.0 && x > right - br.0 && y > bottom - br.0 {
            let cx = right - br.0;
            let cy = bottom - br.0;
            let dx = x - cx;
            let dy = y - cy;
            return dx * dx + dy * dy <= br.0 * br.0;
        }

        // Bottom-left corner
        if bl.0 > 0.0 && x < left + bl.0 && y > bottom - bl.0 {
            let cx = left + bl.0;
            let cy = bottom - bl.0;
            let dx = x - cx;
            let dy = y - cy;
            return dx * dx + dy * dy <= bl.0 * bl.0;
        }

        true
    }
}
