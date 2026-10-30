use super::*;

impl UiTree {
    pub(super) fn dismiss_topmost_overlay_on_escape(
        &mut self,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        base_root: NodeId,
        barrier_root: Option<NodeId>,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
    ) -> bool {
        let layers: Vec<UiLayerId> = self.visible_layers_in_paint_order().collect();
        for layer_id in layers.into_iter().rev() {
            let Some(layer) = self.layers.get(layer_id) else {
                continue;
            };
            if layer.root == base_root {
                continue;
            }

            let Some(root_element) = self.nodes.get(layer.root).and_then(|n| n.element) else {
                continue;
            };
            let binding = if layer.wants_escape_dismiss {
                self.overlay_dismiss_handler_for_node(layer.root)
            } else {
                None
            };
            if let Some(binding) = binding {
                if let Err(error) = binding.invoke_overlay_dismiss_in_phase(
                    app,
                    phase.reborrow(),
                    window,
                    root_element,
                    crate::authoring::OverlayDismissReason::Escape,
                    None,
                ) {
                    phase.reject_dispatch(error);
                }
                return true;
            }
            let hook = phase
                .try_with_element_state::<crate::action::LayerInteractionActionHooks, _>(
                    app,
                    window,
                    root_element,
                    |hooks| hooks.on_request.clone(),
                )
                .flatten();
            let Some(hook) = hook else {
                if barrier_root == Some(layer.root) {
                    break;
                }
                continue;
            };

            let source_test_id = phase
                .frame_record_for_node(app, window, layer.root)
                .and_then(|record| {
                    crate::declarative::frame::effective_test_id_for_record(&record)
                        .map(std::sync::Arc::from)
                });
            let mut req = crate::action::LayerInteractionRequestCx::new(
                crate::action::LayerInteractionReason::Escape,
            );
            let mut action_cx = crate::action::ActionCx::new_in_phase(
                app,
                phase.reborrow(),
                window,
                root_element,
                source_test_id,
                None,
                None,
            );
            hook(&mut action_cx, &mut req);
            return true;
        }

        false
    }
}
