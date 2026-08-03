use super::ElementKernelState;
use crate::declarative::prelude::*;

pub(super) fn handle_roving_flex(
    this: &mut ElementKernelState,
    cx: &mut EventCx<'_>,
    window: AppWindowId,
    props: crate::element::RovingFlexProps,
    event: &Event,
) {
    if !props.roving.enabled {
        return;
    }

    fn is_roving_item_instance(instance: &crate::declarative::frame::ElementInstance) -> bool {
        matches!(
            instance,
            crate::declarative::frame::ElementInstance::Pressable(_)
                | crate::declarative::frame::ElementInstance::TextInput(_)
                | crate::declarative::frame::ElementInstance::TextArea(_)
        )
    }

    fn is_roving_group_wrapper_instance(
        instance: &crate::declarative::frame::ElementInstance,
    ) -> bool {
        match instance {
            // PointerRegion is a structural wrapper used by many composites (e.g. context menu
            // triggers). Treat it as transparent so roving navigation can still find the
            // interactive descendants it wraps.
            crate::declarative::frame::ElementInstance::PointerRegion(_) => true,
            crate::declarative::frame::ElementInstance::Semantics(props) => matches!(
                props.role,
                fret_core::SemanticsRole::Group | fret_core::SemanticsRole::RadioGroup
            ),
            crate::declarative::frame::ElementInstance::SemanticFlex(props) => matches!(
                props.role,
                fret_core::SemanticsRole::Group | fret_core::SemanticsRole::RadioGroup
            ),
            _ => false,
        }
    }

    fn collect_roving_items_in_subtree(
        app: &mut Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        window: AppWindowId,
        node: NodeId,
        out: &mut Vec<NodeId>,
    ) {
        let children = phase.children_for_node(app, window, node);
        for child in children {
            let Some(record) = phase.frame_record_for_node(app, window, child) else {
                continue;
            };

            if is_roving_item_instance(&record.instance) {
                out.push(child);
                continue;
            }

            // Within a group wrapper subtree, we want to pick up all focusable items in visual
            // order, even if they are nested under layout containers (e.g. Flex).
            collect_roving_items_in_subtree(app, phase, window, child, out);
        }
    }

    fn node_contains_in_subtree(
        app: &mut Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        window: AppWindowId,
        root: NodeId,
        target: NodeId,
    ) -> bool {
        root == target
            || phase
                .children_for_node(app, window, root)
                .into_iter()
                .any(|child| node_contains_in_subtree(app, phase, window, child, target))
    }

    let Event::KeyDown {
        key,
        modifiers,
        repeat,
    } = event
    else {
        return;
    };
    if *repeat {
        return;
    }

    let key_hooks = cx.phase.with_element_state(
        &mut *cx.app,
        window,
        this.record.element(),
        crate::action::RovingActionHooks::default,
        |hooks| hooks.on_key_down.clone(),
    );
    if !key_hooks.is_empty() {
        let ime_composing = cx
            .app
            .global::<fret_runtime::WindowTextInputSnapshotService>()
            .and_then(|service| service.snapshot(window))
            .map(|snapshot| snapshot.is_composing)
            .unwrap_or(false);
        let mut action_cx = action::FocusActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            this.record.element(),
            None,
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
            &mut cx.requested_focus_target,
            Some(&mut cx.requested_focus),
        );
        let handled = key_hooks.iter().any(|h| {
            h(
                &mut action_cx,
                action::KeyDownCx {
                    key: *key,
                    modifiers: *modifiers,
                    repeat: *repeat,
                    ime_composing,
                },
            )
        });
        if handled {
            cx.request_redraw();
            cx.stop_propagation();
            return;
        }
    }

    let len = cx.children.len();
    if len == 0 {
        return;
    }

    // By default, roving items are expected to be direct children of the roving container.
    //
    // Some composite widgets (e.g. menu `Group`/`RadioGroup`) introduce structural wrappers for
    // semantics while keeping the same visual/interaction model. For those wrappers, we collect
    // roving items from their descendant subtree.
    let mut roving_items: Vec<NodeId> = Vec::new();
    for &child in cx.children {
        let Some(record) = cx.phase.frame_record_for_node(cx.app, window, child) else {
            continue;
        };
        if is_roving_item_instance(&record.instance) {
            roving_items.push(child);
            continue;
        }
        if is_roving_group_wrapper_instance(&record.instance) {
            collect_roving_items_in_subtree(cx.app, &cx.phase, window, child, &mut roving_items);
        }
    }
    if roving_items.is_empty() {
        return;
    }

    let current = cx.focus.and_then(|focus| {
        roving_items.iter().position(|n| *n == focus).or_else(|| {
            roving_items
                .iter()
                .position(|&root| node_contains_in_subtree(cx.app, &cx.phase, window, root, focus))
        })
    });

    let navigate_hook = cx.phase.with_element_state(
        &mut *cx.app,
        window,
        this.record.element(),
        crate::action::RovingActionHooks::default,
        |hooks| hooks.on_navigate.clone(),
    );

    let mut target: Option<usize> = None;
    let mut handled = false;

    if let Some(h) = navigate_hook {
        let mut action_cx = action::ActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            this.record.element(),
            None,
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
        );
        let result = h(
            &mut action_cx,
            crate::action::RovingNavigateCx {
                key: *key,
                modifiers: *modifiers,
                repeat: *repeat,
                axis: props.flex.direction,
                current,
                len: roving_items.len(),
                disabled: props.roving.disabled.clone(),
                wrap: props.roving.wrap,
            },
        );

        if let crate::action::RovingNavigateResult::Handled {
            target: next_target,
        } = result
        {
            handled = true;
            target = next_target;
        }
    }

    if !handled
        && target.is_none()
        && let Some(ch) = fret_core::keycode_to_ascii_lowercase(*key)
    {
        let hook = cx.phase.with_element_state(
            &mut *cx.app,
            window,
            this.record.element(),
            crate::action::RovingActionHooks::default,
            |hooks| hooks.on_typeahead.clone(),
        );

        if let Some(h) = hook {
            let tick = cx.app.tick_id().0;
            let mut action_cx = action::ActionCx::new_in_phase(
                &mut *cx.app,
                cx.phase.reborrow(),
                window,
                this.record.element(),
                None,
                Some(&mut cx.notify_requested),
                Some(&mut cx.notify_requested_location),
            );
            target = h(
                &mut action_cx,
                crate::action::RovingTypeaheadCx {
                    input: ch,
                    current,
                    len: roving_items.len(),
                    disabled: props.roving.disabled.clone(),
                    wrap: props.roving.wrap,
                    tick,
                },
            );
        }
    }

    if handled && target.is_none() {
        cx.stop_propagation();
        return;
    }

    let Some(target) = target else {
        return;
    };
    if current.is_some_and(|current| target == current) {
        if handled {
            cx.stop_propagation();
        }
        return;
    }

    if target >= roving_items.len() {
        return;
    }
    cx.request_focus(roving_items[target]);

    let hook = cx.phase.with_element_state(
        &mut *cx.app,
        window,
        this.record.element(),
        crate::action::RovingActionHooks::default,
        |hooks| hooks.on_active_change.clone(),
    );

    if let Some(h) = hook {
        let mut action_cx = action::ActionCx::new_in_phase(
            &mut *cx.app,
            cx.phase.reborrow(),
            window,
            this.record.element(),
            None,
            Some(&mut cx.notify_requested),
            Some(&mut cx.notify_requested_location),
        );
        h(&mut action_cx, target);
    }

    cx.request_redraw();
    cx.stop_propagation();
}
