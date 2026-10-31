use super::*;

// Preserve the stack-local Region snapshot selected above rather than heap-allocating it for
// every platform text-input operation. The test-only branch has no production representation.
#[allow(clippy::large_enum_variant)]
enum FocusedPlatformTextInput {
    Frame(crate::declarative::PlatformTextInputFrame),
    #[cfg(test)]
    TestBehavior,
}

fn empty_platform_text_input_query_result(
    query: &fret_runtime::PlatformTextInputQuery,
) -> fret_runtime::PlatformTextInputQueryResult {
    match query {
        fret_runtime::PlatformTextInputQuery::SelectedTextRange
        | fret_runtime::PlatformTextInputQuery::MarkedTextRange => {
            fret_runtime::PlatformTextInputQueryResult::Range(None)
        }
        fret_runtime::PlatformTextInputQuery::TextForRange { .. } => {
            fret_runtime::PlatformTextInputQueryResult::Text(None)
        }
        fret_runtime::PlatformTextInputQuery::BoundsForRange { .. } => {
            fret_runtime::PlatformTextInputQueryResult::Bounds(None)
        }
        fret_runtime::PlatformTextInputQuery::CharacterIndexForPoint { .. } => {
            fret_runtime::PlatformTextInputQueryResult::Index(None)
        }
    }
}

impl UiTree {
    fn focused_platform_text_input_in_phase(
        &self,
        app: &mut fret_runtime::Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
    ) -> Option<(NodeId, FocusedPlatformTextInput)> {
        let focus = self.focus?;
        let kernel = self.nodes.get(focus)?.kernel.as_ref()?;

        match kernel {
            NodeKernel::Element(element) => {
                let window = self.window?;
                let frame =
                    element.platform_text_input_frame_in_phase(phase, app, window, focus)?;
                Some((focus, FocusedPlatformTextInput::Frame(frame)))
            }
            #[cfg(test)]
            NodeKernel::TestBehavior(behavior) => behavior
                .is_text_input()
                .then_some((focus, FocusedPlatformTextInput::TestBehavior)),
        }
    }

    #[cfg(test)]
    pub(in crate::tree) fn focus_is_text_input(
        &mut self,
        app: &mut fret_runtime::Application,
    ) -> bool {
        let phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.focus_is_text_input_in_phase(app, &phase)
    }

    pub(in crate::tree) fn focus_is_text_input_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
    ) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        let Some(kernel) = self.nodes.get(focus).and_then(|node| node.kernel.as_ref()) else {
            return false;
        };

        match kernel {
            NodeKernel::Element(element) => self.window.is_some_and(|window| {
                element.platform_text_input_is_live_in_phase(phase, app, window, focus)
            }),
            #[cfg(test)]
            NodeKernel::TestBehavior(behavior) => behavior.is_text_input(),
        }
    }

    pub(in crate::tree) fn focused_platform_text_input_snapshot_in_phase(
        &self,
        app: &mut fret_runtime::Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        let (focus, route) = self.focused_platform_text_input_in_phase(app, phase)?;
        if matches!(
            &route,
            FocusedPlatformTextInput::Frame(frame) if !frame.model_is_live(app)
        ) {
            return None;
        }
        if let FocusedPlatformTextInput::Frame(
            crate::declarative::PlatformTextInputFrame::Region { props, .. },
        ) = route
        {
            return Some(text_input_region_platform_text_input_snapshot(&props));
        }

        self.nodes
            .get(focus)
            .and_then(|node| node.kernel.as_ref())
            .and_then(NodeKernel::platform_text_input_snapshot)
    }

    pub fn platform_text_input_query(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        scale_factor: f32,
        query: &fret_runtime::PlatformTextInputQuery,
    ) -> fret_runtime::PlatformTextInputQueryResult {
        let mut phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.platform_text_input_query_in_phase(app, services, &mut phase, scale_factor, query)
    }

    pub(crate) fn platform_text_input_query_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        scale_factor: f32,
        query: &fret_runtime::PlatformTextInputQuery,
    ) -> fret_runtime::PlatformTextInputQueryResult {
        let Some((focus, route)) = self.focused_platform_text_input_in_phase(app, phase) else {
            return empty_platform_text_input_query_result(query);
        };

        let bounds = self.nodes.get(focus).map(|n| n.bounds).unwrap_or_default();

        if let FocusedPlatformTextInput::Frame(
            crate::declarative::PlatformTextInputFrame::Region { element, props },
        ) = &route
        {
            let ctx = TextInputRegionPlatformCtx {
                window: self
                    .window
                    .expect("validated frame route requires a window"),
                element: *element,
                node: focus,
                bounds,
                scale_factor,
                props,
            };
            return text_input_region_platform_text_input_query_with_hooks(phase, app, ctx, query);
        }

        if !self.sync_focused_platform_text_input_binding(
            app,
            services,
            phase,
            focus,
            bounds,
            scale_factor,
        ) {
            return empty_platform_text_input_query_result(query);
        }

        match query {
            fret_runtime::PlatformTextInputQuery::SelectedTextRange => {
                let range = self
                    .nodes
                    .get(focus)
                    .and_then(|n| n.kernel.as_ref())
                    .and_then(|w| w.platform_text_input_selected_range_utf16());
                fret_runtime::PlatformTextInputQueryResult::Range(range)
            }
            fret_runtime::PlatformTextInputQuery::MarkedTextRange => {
                let range = self
                    .nodes
                    .get(focus)
                    .and_then(|n| n.kernel.as_ref())
                    .and_then(|w| w.platform_text_input_marked_range_utf16());
                fret_runtime::PlatformTextInputQueryResult::Range(range)
            }
            fret_runtime::PlatformTextInputQuery::TextForRange { range } => {
                let text = self
                    .nodes
                    .get(focus)
                    .and_then(|n| n.kernel.as_ref())
                    .and_then(|w| w.platform_text_input_text_for_range_utf16(*range));
                fret_runtime::PlatformTextInputQueryResult::Text(text)
            }
            fret_runtime::PlatformTextInputQuery::BoundsForRange { range } => {
                let controlled_transform = matches!(
                    &route,
                    FocusedPlatformTextInput::Frame(
                        crate::declarative::PlatformTextInputFrame::Controlled { .. }
                    )
                )
                .then(|| self.controlled_text_visual_transform(focus));
                let out = self.with_node_kernel_mut(focus, |w, _tree| {
                    let mut cx = PlatformTextInputCx {
                        app,
                        services,
                        phase: phase.reborrow(),
                        window: _tree.window,
                        node: focus,
                        bounds,
                        scale_factor,
                    };
                    w.platform_text_input_bounds_for_range_utf16(&mut cx, *range)
                });
                fret_runtime::PlatformTextInputQueryResult::Bounds(out.map(|rect| {
                    controlled_transform.map_or(rect, |transform| {
                        super::util::rect_aabb_transformed(rect, transform)
                    })
                }))
            }
            fret_runtime::PlatformTextInputQuery::CharacterIndexForPoint { point } => {
                let point = if matches!(
                    &route,
                    FocusedPlatformTextInput::Frame(
                        crate::declarative::PlatformTextInputFrame::Controlled { .. }
                    )
                ) {
                    self.map_window_point_to_node_layout_space(focus, *point)
                        .unwrap_or(*point)
                } else {
                    *point
                };
                let out = self.with_node_kernel_mut(focus, |w, _tree| {
                    let mut cx = PlatformTextInputCx {
                        app,
                        services,
                        phase: phase.reborrow(),
                        window: _tree.window,
                        node: focus,
                        bounds,
                        scale_factor,
                    };
                    w.platform_text_input_character_index_for_point_utf16(&mut cx, point)
                });
                fret_runtime::PlatformTextInputQueryResult::Index(out)
            }
        }
    }

    pub fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        let mut phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.platform_text_input_replace_text_in_range_utf16_in_phase(
            app,
            services,
            &mut phase,
            scale_factor,
            range,
            text,
        )
    }

    pub(crate) fn platform_text_input_replace_text_in_range_utf16_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        let Some((focus, route)) = self.focused_platform_text_input_in_phase(app, phase) else {
            return false;
        };
        let bounds = self.nodes.get(focus).map(|n| n.bounds).unwrap_or_default();

        let text_input_invalidation = match &route {
            FocusedPlatformTextInput::Frame(frame) => frame.text_change_invalidation(),
            #[cfg(test)]
            FocusedPlatformTextInput::TestBehavior => Invalidation::Layout,
        };

        if let FocusedPlatformTextInput::Frame(
            crate::declarative::PlatformTextInputFrame::Region { element, props },
        ) = &route
        {
            let ctx = TextInputRegionPlatformCtx {
                window: self
                    .window
                    .expect("validated frame route requires a window"),
                element: *element,
                node: focus,
                bounds,
                scale_factor,
                props,
            };
            let (changed, requests) =
                text_input_region_platform_text_input_replace_text_in_range_utf16_with_hooks(
                    phase, app, ctx, range, text,
                );
            return self.finish_text_input_region_edit(app, focus, changed, requests);
        }

        if !self.sync_focused_platform_text_input_binding(
            app,
            services,
            phase,
            focus,
            bounds,
            scale_factor,
        ) {
            return false;
        }

        let changed = self.with_node_kernel_mut(focus, |w, _tree| {
            let mut cx = PlatformTextInputCx {
                app,
                services,
                phase: phase.reborrow(),
                window: _tree.window,
                node: focus,
                bounds,
                scale_factor,
            };
            w.platform_text_input_replace_text_in_range_utf16(&mut cx, range, text)
        });
        if let Some(input) = self.controlled_text_state(focus) {
            self.ime_composing = input.composing();
        }
        if changed {
            self.invalidate(focus, text_input_invalidation);
            self.request_redraw_coalesced(app);
        }
        changed
    }

    pub fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        let mut phase = crate::window_phase::WindowUiPhase::legacy(self.window);
        self.platform_text_input_replace_and_mark_text_in_range_utf16_in_phase(
            app,
            services,
            &mut phase,
            scale_factor,
            range,
            text,
            marked,
            selected,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn platform_text_input_replace_and_mark_text_in_range_utf16_in_phase(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        let Some((focus, route)) = self.focused_platform_text_input_in_phase(app, phase) else {
            return false;
        };
        let bounds = self.nodes.get(focus).map(|n| n.bounds).unwrap_or_default();

        let text_input_invalidation = match &route {
            FocusedPlatformTextInput::Frame(frame) => frame.text_change_invalidation(),
            #[cfg(test)]
            FocusedPlatformTextInput::TestBehavior => Invalidation::Layout,
        };

        if let FocusedPlatformTextInput::Frame(
            crate::declarative::PlatformTextInputFrame::Region { element, props },
        ) = &route
        {
            let ctx = TextInputRegionPlatformCtx {
                window: self
                    .window
                    .expect("validated frame route requires a window"),
                element: *element,
                node: focus,
                bounds,
                scale_factor,
                props,
            };
            let (changed, requests) =
                text_input_region_platform_text_input_replace_and_mark_text_in_range_utf16_with_hooks(
                    phase, app, ctx, range, text, marked, selected,
                );
            return self.finish_text_input_region_edit(app, focus, changed, requests);
        }

        if !self.sync_focused_platform_text_input_binding(
            app,
            services,
            phase,
            focus,
            bounds,
            scale_factor,
        ) {
            return false;
        }

        let changed = self.with_node_kernel_mut(focus, |w, _tree| {
            let mut cx = PlatformTextInputCx {
                app,
                services,
                phase: phase.reborrow(),
                window: _tree.window,
                node: focus,
                bounds,
                scale_factor,
            };
            w.platform_text_input_replace_and_mark_text_in_range_utf16(
                &mut cx, range, text, marked, selected,
            )
        });
        if let Some(input) = self.controlled_text_state(focus) {
            self.ime_composing = input.composing();
        }
        if changed {
            self.invalidate(focus, text_input_invalidation);
            self.request_redraw_coalesced(app);
        }
        changed
    }

    fn sync_focused_platform_text_input_binding(
        &mut self,
        app: &mut fret_runtime::Application,
        services: &mut dyn UiServices,
        phase: &mut crate::window_phase::WindowUiPhase<'_>,
        focus: NodeId,
        bounds: Rect,
        scale_factor: f32,
    ) -> bool {
        self.with_node_kernel_mut(focus, |kernel, tree| {
            let mut cx = PlatformTextInputCx {
                app,
                services,
                phase: phase.reborrow(),
                window: tree.window,
                node: focus,
                bounds,
                scale_factor,
            };
            kernel.sync_platform_text_input_binding_in_phase(&mut cx)
        })
    }

    fn finish_text_input_region_edit(
        &mut self,
        app: &mut fret_runtime::Application,
        target: NodeId,
        changed: bool,
        requests: crate::action::TextInputEditRequests,
    ) -> bool {
        if requests.notify_requested {
            self.debug_record_notify_request(
                app.frame_id(),
                target,
                requests.notify_requested_location,
            );
            self.mark_invalidation_with_source(
                target,
                Invalidation::Paint,
                UiDebugInvalidationSource::Notify,
            );
        }
        if changed {
            self.invalidate(target, Invalidation::Layout);
        }
        if changed || requests.notify_requested || requests.redraw_requested {
            self.request_redraw_coalesced(app);
        }
        changed
    }

    pub(in crate::tree) fn set_ime_allowed(
        &mut self,
        app: &mut fret_runtime::Application,
        enabled: bool,
    ) {
        if self.ime_allowed == enabled {
            return;
        }
        self.ime_allowed = enabled;
        let Some(window) = self.window else {
            return;
        };
        app.push_effect(Effect::ImeAllow { window, enabled });
    }
}

fn text_input_region_platform_text_input_snapshot(
    props: &crate::element::TextInputRegionProps,
) -> fret_runtime::WindowTextInputSnapshot {
    let value = props.a11y_value.as_deref().unwrap_or("");

    let len_utf16_usize = fret_core::utf::utf8_byte_offset_to_utf16_offset(
        value,
        value.len(),
        fret_core::utf::UtfIndexClamp::Down,
    );
    let len_utf16 = u32::try_from(len_utf16_usize).unwrap_or(u32::MAX);

    let selection_utf16 = props.a11y_text_selection.map(|(anchor, focus)| {
        let anchor_u16 = fret_core::utf::utf8_byte_offset_to_utf16_offset(
            value,
            usize::try_from(anchor).unwrap_or(usize::MAX),
            fret_core::utf::UtfIndexClamp::Down,
        );
        let focus_u16 = fret_core::utf::utf8_byte_offset_to_utf16_offset(
            value,
            usize::try_from(focus).unwrap_or(usize::MAX),
            fret_core::utf::UtfIndexClamp::Down,
        );
        (
            u32::try_from(anchor_u16).unwrap_or(u32::MAX),
            u32::try_from(focus_u16).unwrap_or(u32::MAX),
        )
    });

    let marked_utf16 = props.a11y_text_composition.map(|(start, end)| {
        let (s, e) = fret_core::utf::utf8_byte_range_to_utf16_range(
            value,
            usize::try_from(start).unwrap_or(usize::MAX),
            usize::try_from(end).unwrap_or(usize::MAX),
        );
        (
            u32::try_from(s).unwrap_or(u32::MAX),
            u32::try_from(e).unwrap_or(u32::MAX),
        )
    });

    fret_runtime::WindowTextInputSnapshot {
        focus_is_text_input: true,
        is_composing: marked_utf16.is_some(),
        text_len_utf16: len_utf16,
        selection_utf16,
        marked_utf16,
        ime_cursor_area: props.ime_cursor_area,
        visual: None,
        surrounding_text: props.ime_surrounding_text.clone(),
    }
}

fn text_input_region_platform_text_input_query(
    props: &crate::element::TextInputRegionProps,
    query: &fret_runtime::PlatformTextInputQuery,
) -> fret_runtime::PlatformTextInputQueryResult {
    let value = props.a11y_value.as_deref().unwrap_or("");

    match query {
        fret_runtime::PlatformTextInputQuery::SelectedTextRange => {
            let Some((anchor, focus)) = props.a11y_text_selection else {
                return fret_runtime::PlatformTextInputQueryResult::Range(None);
            };

            let anchor_u16 = fret_core::utf::utf8_byte_offset_to_utf16_offset(
                value,
                usize::try_from(anchor).unwrap_or(usize::MAX),
                fret_core::utf::UtfIndexClamp::Down,
            );
            let focus_u16 = fret_core::utf::utf8_byte_offset_to_utf16_offset(
                value,
                usize::try_from(focus).unwrap_or(usize::MAX),
                fret_core::utf::UtfIndexClamp::Down,
            );
            let range = fret_runtime::Utf16Range::new(
                u32::try_from(anchor_u16).unwrap_or(u32::MAX),
                u32::try_from(focus_u16).unwrap_or(u32::MAX),
            )
            .normalized();

            fret_runtime::PlatformTextInputQueryResult::Range(Some(range))
        }
        fret_runtime::PlatformTextInputQuery::MarkedTextRange => {
            let Some((start, end)) = props.a11y_text_composition else {
                return fret_runtime::PlatformTextInputQueryResult::Range(None);
            };

            let (s, e) = fret_core::utf::utf8_byte_range_to_utf16_range(
                value,
                usize::try_from(start).unwrap_or(usize::MAX),
                usize::try_from(end).unwrap_or(usize::MAX),
            );
            let range = fret_runtime::Utf16Range::new(
                u32::try_from(s).unwrap_or(u32::MAX),
                u32::try_from(e).unwrap_or(u32::MAX),
            )
            .normalized();

            fret_runtime::PlatformTextInputQueryResult::Range(Some(range))
        }
        fret_runtime::PlatformTextInputQuery::TextForRange { range } => {
            if value.is_empty() {
                return fret_runtime::PlatformTextInputQueryResult::Text(None);
            }

            let range = range.normalized();
            let (bs, be) = fret_core::utf::utf16_range_to_utf8_byte_range(
                value,
                usize::try_from(range.start).unwrap_or(usize::MAX),
                usize::try_from(range.end).unwrap_or(usize::MAX),
            );

            let out = value.get(bs..be).map(ToString::to_string);
            fret_runtime::PlatformTextInputQueryResult::Text(out)
        }
        fret_runtime::PlatformTextInputQuery::BoundsForRange { .. } => {
            fret_runtime::PlatformTextInputQueryResult::Bounds(None)
        }
        fret_runtime::PlatformTextInputQuery::CharacterIndexForPoint { .. } => {
            fret_runtime::PlatformTextInputQueryResult::Index(None)
        }
    }
}

struct TextInputRegionPlatformCtx<'a> {
    window: fret_core::AppWindowId,
    element: crate::GlobalElementId,
    node: fret_core::NodeId,
    bounds: Rect,
    scale_factor: f32,
    props: &'a crate::element::TextInputRegionProps,
}

fn text_input_region_platform_text_input_query_with_hooks(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut fret_runtime::Application,
    ctx: TextInputRegionPlatformCtx<'_>,
    query: &fret_runtime::PlatformTextInputQuery,
) -> fret_runtime::PlatformTextInputQueryResult {
    match query {
        fret_runtime::PlatformTextInputQuery::BoundsForRange { .. }
        | fret_runtime::PlatformTextInputQuery::CharacterIndexForPoint { .. } => {
            let hook = phase.with_element_state(
                app,
                ctx.window,
                ctx.element,
                crate::action::TextInputRegionActionHooks::default,
                |hooks| hooks.on_platform_text_input_query.clone(),
            );

            if let Some(hook) = hook {
                let query_cx = crate::action::TextInputQueryCx::new(
                    app,
                    ctx.window,
                    ctx.element,
                    ctx.node,
                    ctx.bounds,
                    ctx.scale_factor,
                    ctx.props,
                );
                if let Some(out) = hook(&query_cx, query) {
                    return out;
                }
            }

            empty_platform_text_input_query_result(query)
        }
        _ => text_input_region_platform_text_input_query(ctx.props, query),
    }
}

fn text_input_region_platform_text_input_replace_text_in_range_utf16_with_hooks(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut fret_runtime::Application,
    ctx: TextInputRegionPlatformCtx<'_>,
    range: fret_runtime::Utf16Range,
    text: &str,
) -> (bool, crate::action::TextInputEditRequests) {
    let hook = phase.with_element_state(
        app,
        ctx.window,
        ctx.element,
        crate::action::TextInputRegionActionHooks::default,
        |hooks| {
            hooks
                .on_platform_text_input_replace_text_in_range_utf16
                .clone()
        },
    );

    let Some(hook) = hook else {
        return (false, crate::action::TextInputEditRequests::default());
    };

    let mut edit_cx = crate::action::TextInputEditCx::new(
        app,
        ctx.window,
        ctx.element,
        ctx.bounds,
        ctx.scale_factor,
        ctx.props,
    );
    let changed = hook(&mut edit_cx, range, text);
    (changed, edit_cx.finish())
}

fn text_input_region_platform_text_input_replace_and_mark_text_in_range_utf16_with_hooks(
    phase: &mut crate::window_phase::WindowUiPhase<'_>,
    app: &mut fret_runtime::Application,
    ctx: TextInputRegionPlatformCtx<'_>,
    range: fret_runtime::Utf16Range,
    text: &str,
    marked: Option<fret_runtime::Utf16Range>,
    selected: Option<fret_runtime::Utf16Range>,
) -> (bool, crate::action::TextInputEditRequests) {
    let hook = phase.with_element_state(
        app,
        ctx.window,
        ctx.element,
        crate::action::TextInputRegionActionHooks::default,
        |hooks| {
            hooks
                .on_platform_text_input_replace_and_mark_text_in_range_utf16
                .clone()
        },
    );

    let Some(hook) = hook else {
        return (false, crate::action::TextInputEditRequests::default());
    };

    let mut edit_cx = crate::action::TextInputEditCx::new(
        app,
        ctx.window,
        ctx.element,
        ctx.bounds,
        ctx.scale_factor,
        ctx.props,
    );
    let changed = hook(&mut edit_cx, range, text, marked, selected);
    (changed, edit_cx.finish())
}
