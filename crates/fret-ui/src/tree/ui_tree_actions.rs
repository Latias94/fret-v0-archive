use super::*;

impl UiTree {
    /// Invokes non-event policy with a concrete action capability context.
    #[doc(hidden)]
    pub fn invoke_action<R>(
        &mut self,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        target: GlobalElementId,
        invoke: impl FnOnce(&mut crate::action::ActionCx<'_>) -> R,
    ) -> R {
        let (source_node, source_test_id) = self.action_invocation_source(app, window, target);
        let mut notify_requested = false;
        let mut notify_location = None;
        let result = {
            let mut action_cx = crate::action::ActionCx::new(
                app,
                window,
                target,
                source_test_id,
                Some(&mut notify_requested),
                Some(&mut notify_location),
            );
            invoke(&mut action_cx)
        };
        self.finish_action_invocation(app, source_node, notify_requested, notify_location);
        result
    }

    /// Invokes non-event focus policy with a concrete focus capability context.
    #[doc(hidden)]
    pub fn invoke_focus_action<R>(
        &mut self,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        target: GlobalElementId,
        invoke: impl FnOnce(&mut crate::action::FocusActionCx<'_>) -> R,
    ) -> R {
        let (source_node, source_test_id) = self.action_invocation_source(app, window, target);
        let mut notify_requested = false;
        let mut notify_location = None;
        let mut requested_focus_target = None;
        let result = {
            let mut action_cx = crate::action::FocusActionCx::new(
                app,
                window,
                target,
                source_test_id,
                Some(&mut notify_requested),
                Some(&mut notify_location),
                &mut requested_focus_target,
                None,
            );
            invoke(&mut action_cx)
        };
        self.finish_action_invocation(app, source_node, notify_requested, notify_location);
        if let Some(target) = requested_focus_target {
            self.request_focus_element(app, target);
        }
        result
    }

    fn action_invocation_source(
        &mut self,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        target: GlobalElementId,
    ) -> (Option<NodeId>, Option<Arc<str>>) {
        let source_node = self.live_attached_node_for_element(app, target);
        let source_test_id = source_node
            .and_then(|node| {
                crate::declarative::frame::with_frame_element_record_for_node(
                    app,
                    window,
                    node,
                    |record| {
                        crate::declarative::frame::effective_test_id_arc_for_record(record).cloned()
                    },
                )
            })
            .flatten();
        (source_node, source_test_id)
    }

    fn finish_action_invocation(
        &mut self,
        app: &mut fret_runtime::Application,
        source_node: Option<NodeId>,
        notify_requested: bool,
        notify_location: Option<crate::widget::UiSourceLocation>,
    ) {
        if !notify_requested {
            return;
        }
        if let Some(source_node) = source_node {
            self.debug_record_notify_request(app.frame_id(), source_node, notify_location);
        }
        self.request_redraw_coalesced(app);
    }
}
