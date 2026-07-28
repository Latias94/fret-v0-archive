use super::ElementRecord;
use super::frame::ElementInstance;
use super::frame::with_frame_element_record_for_node;
use super::prelude::*;
use crate::widget::{CommandAvailability, CommandAvailabilityCx, CommandCx, MeasureCx, PrepaintCx};
use fret_runtime::CommandId;

mod accessibility;
mod event;
mod layout;
mod measure;
mod paint;
mod semantics;

fn sync_internal_drag_region_route(
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
    instance: &ElementInstance,
) {
    let ElementInstance::InternalDragRegion(props) = instance else {
        return;
    };
    let Some(kind) = props.route_kind else {
        return;
    };

    if props.enabled {
        crate::internal_drag::set_route(app, window, kind, node);
    } else if crate::internal_drag::route(&*app, window, kind) == Some(node) {
        crate::internal_drag::remove_route(app, window, kind);
    }
}

fn interactive_resize_text_width_cache_entries() -> usize {
    crate::runtime_config::ui_runtime_config().interactive_resize_text_width_cache_entries
}

fn text_input_text_change_invalidation(props: &crate::element::TextInputProps) -> Invalidation {
    if matches!(props.layout.size.height, Length::Px(_)) {
        Invalidation::Paint
    } else {
        Invalidation::Layout
    }
}

fn action_source_test_id_for_node(
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
) -> Option<std::sync::Arc<str>> {
    with_frame_element_record_for_node(app, window, node, |record| {
        super::frame::effective_test_id_arc_for_record(record).cloned()
    })
    .flatten()
}

pub(crate) fn text_input_props_text_change_invalidation(
    props: &crate::element::TextInputProps,
) -> Invalidation {
    text_input_text_change_invalidation(props)
}

#[derive(Debug, Clone)]
struct CachedPreparedTextByWidth {
    width: Px,
    blob: fret_core::TextBlobId,
    metrics: TextMetrics,
    ink_pad_top: Px,
    ink_pad_bottom: Px,
}

#[derive(Debug, Default, Clone)]
struct TextCache {
    blob: Option<fret_core::TextBlobId>,
    metrics: Option<TextMetrics>,
    ink_pad_top: Px,
    ink_pad_bottom: Px,
    prepared_scale_factor_bits: Option<u32>,
    measured_scale_factor_bits: Option<u32>,
    prepared_by_width: Vec<CachedPreparedTextByWidth>,
    last_text: Option<std::sync::Arc<str>>,
    last_rich: Option<fret_core::AttributedText>,
    last_style: Option<TextStyle>,
    last_wrap: Option<fret_core::TextWrap>,
    last_overflow: Option<TextOverflow>,
    last_align: Option<fret_core::TextAlign>,
    last_ink_overflow: Option<crate::element::TextInkOverflow>,
    last_width: Option<Px>,
    last_measure_width: Option<Px>,
    last_font_stack_key: Option<u64>,
}

impl TextCache {
    fn release_prepared_by_width(&mut self, services: &mut dyn fret_core::UiServices) {
        for cached in self.prepared_by_width.drain(..) {
            services.text().release(cached.blob);
        }
    }

    fn take_prepared_for_width(&mut self, width: Px) -> Option<CachedPreparedTextByWidth> {
        self.prepared_by_width
            .iter()
            .position(|v| v.width == width)
            .map(|idx| self.prepared_by_width.remove(idx))
    }

    fn push_prepared_for_width(
        &mut self,
        services: &mut dyn fret_core::UiServices,
        max_entries: usize,
        cached: CachedPreparedTextByWidth,
    ) {
        if max_entries <= 1 {
            services.text().release(cached.blob);
            return;
        }

        if let Some(idx) = self
            .prepared_by_width
            .iter()
            .position(|v| v.width == cached.width)
        {
            let old = self.prepared_by_width.remove(idx);
            services.text().release(old.blob);
        }

        self.prepared_by_width.push(cached);
        while self.prepared_by_width.len() > max_entries.saturating_sub(1) {
            let old = self.prepared_by_width.remove(0);
            services.text().release(old.blob);
        }
    }
}

#[derive(Debug, Default, Clone)]
struct SvgCache {
    key: Option<SvgCacheKey>,
    svg: Option<fret_core::SvgId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SvgCacheKey {
    Static { ptr: usize, len: usize },
    Bytes { ptr: usize, len: usize },
}

#[derive(Default)]
struct KernelLocalState {
    text_input: Option<BoundTextInput>,
    text_area: Option<crate::text_area::BoundTextArea>,
    resizable_panel_group: Option<crate::resizable_panel_group::BoundResizablePanelGroup>,
}

struct KernelPhaseProducts {
    text_cache: TextCache,
    deferred_paint_text_blobs: Vec<fret_core::TextBlobId>,
    svg_cache: SvgCache,
    canvas_cache: crate::canvas::CanvasCache,
    render_transform: Option<fret_core::Transform2D>,
    scroll_child_transform: Option<ScrollChildTransform>,
    managed_surface_hit_test_mask: Option<crate::managed_surface::ManagedSurfaceHitTestMask>,
    hit_testable: bool,
    hit_test_children: bool,
    focus_traversal_children: bool,
    semantics_present: bool,
    semantics_children: bool,
    semantics_hook: SemanticsHookKind,
    is_focusable: bool,
    is_text_input: bool,
    can_scroll_descendant: bool,
    clips_hit_test: bool,
    clip_hit_test_corner_radii: Option<fret_core::Corners>,
}

pub(crate) struct ElementKernelState {
    record: ElementRecord,
    local: KernelLocalState,
    products: KernelPhaseProducts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SemanticsHookKind {
    Full,
    RootGeneric,
    None,
}

#[derive(Debug, Clone)]
struct ScrollChildTransform {
    handle: crate::scroll::ScrollHandle,
    axis: crate::element::ScrollAxis,
}

impl ElementKernelState {
    pub(crate) fn new(record: ElementRecord) -> Self {
        Self {
            record,
            local: KernelLocalState::default(),
            products: KernelPhaseProducts {
                text_cache: TextCache::default(),
                deferred_paint_text_blobs: Vec::new(),
                svg_cache: SvgCache::default(),
                canvas_cache: crate::canvas::CanvasCache::default(),
                render_transform: None,
                scroll_child_transform: None,
                managed_surface_hit_test_mask: None,
                hit_testable: true,
                hit_test_children: true,
                focus_traversal_children: true,
                semantics_present: true,
                semantics_children: true,
                semantics_hook: SemanticsHookKind::Full,
                is_focusable: false,
                is_text_input: false,
                can_scroll_descendant: false,
                clips_hit_test: true,
                clip_hit_test_corner_radii: None,
            },
        }
    }

    pub(crate) fn record(&self) -> ElementRecord {
        self.record
    }

    pub(crate) fn replace_record(&mut self, record: ElementRecord) -> ElementRecord {
        std::mem::replace(&mut self.record, record)
    }

    pub(crate) fn debug_type_name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }

    pub(crate) fn cursor_icon_at(
        &self,
        _bounds: Rect,
        _position: Point,
        _input_ctx: &fret_runtime::InputContext,
    ) -> Option<fret_core::CursorIcon> {
        None
    }

    fn text_input_for_model(
        &mut self,
        app: &mut fret_runtime::Application,
        window: Option<fret_core::AppWindowId>,
        model: fret_runtime::ModelId,
    ) -> &mut BoundTextInput {
        let input = self
            .local
            .text_input
            .get_or_insert_with(|| BoundTextInput::from_model_id(model));
        input.set_model_id(app, window, model);
        input
    }

    fn text_area_for_model(
        &mut self,
        app: &mut fret_runtime::Application,
        window: Option<fret_core::AppWindowId>,
        model: fret_runtime::ModelId,
    ) -> &mut crate::text_area::BoundTextArea {
        let area = self
            .local
            .text_area
            .get_or_insert_with(|| crate::text_area::BoundTextArea::from_model_id(model));
        area.set_model_id(app, window, model);
        area
    }

    fn resizable_panel_group_for_model(
        &mut self,
        axis: fret_core::Axis,
        model: fret_runtime::ModelId,
    ) -> &mut crate::resizable_panel_group::BoundResizablePanelGroup {
        let group = self.local.resizable_panel_group.get_or_insert_with(|| {
            crate::resizable_panel_group::BoundResizablePanelGroup::from_model_id(axis, model)
        });
        group.set_model_id(model);
        group.set_axis(axis);
        group
    }

    fn resolve_svg_for_icon(
        &mut self,
        services: &mut dyn fret_core::UiServices,
        source: &crate::SvgSource,
    ) -> fret_core::SvgId {
        match source {
            crate::SvgSource::Id(id) => *id,
            crate::SvgSource::Static(bytes) => {
                let key = SvgCacheKey::Static {
                    ptr: bytes.as_ptr() as usize,
                    len: bytes.len(),
                };
                if self.products.svg_cache.key == Some(key)
                    && let Some(svg) = self.products.svg_cache.svg
                {
                    return svg;
                }

                let svg = services.svg().register_svg(bytes);
                if let Some(old) = self.products.svg_cache.svg.replace(svg) {
                    let _ = services.svg().unregister_svg(old);
                }
                self.products.svg_cache.key = Some(key);
                svg
            }
            crate::SvgSource::Bytes(bytes) => {
                let key = SvgCacheKey::Bytes {
                    ptr: bytes.as_ptr() as usize,
                    len: bytes.len(),
                };
                if self.products.svg_cache.key == Some(key)
                    && let Some(svg) = self.products.svg_cache.svg
                {
                    return svg;
                }

                let svg = services.svg().register_svg(bytes);
                if let Some(old) = self.products.svg_cache.svg.replace(svg) {
                    let _ = services.svg().unregister_svg(old);
                }
                self.products.svg_cache.key = Some(key);
                svg
            }
        }
    }

    fn instance(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> Option<ElementInstance> {
        let (frame_element, instance) =
            with_frame_element_record_for_node(app, window, node, |frame_record| {
                (frame_record.element, frame_record.instance.clone())
            })?;
        let frame_kind = instance.kernel_kind();
        if frame_element == self.record.element() && frame_kind == self.record.kind() {
            return Some(instance);
        }

        tracing::error!(
            ?node,
            retained_element = self.record.element().0,
            retained_kind = self.record.kind().name(),
            frame_element = frame_element.0,
            frame_kind = frame_kind.name(),
            "retained element record disagrees with the current frame; phase dispatch rejected"
        );
        if crate::strict_runtime::strict_runtime_enabled() {
            panic!(
                "retained element record mismatch for {node:?}: retained={:?}, frame=({}, {})",
                self.record,
                frame_element.0,
                frame_kind.name()
            );
        }
        None
    }
}

impl ElementKernelState {
    pub(crate) fn event_capture(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        self.event_capture_impl(cx, event);
    }

    pub(crate) fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
        let Some(window) = cx.window else {
            return false;
        };
        let managed_surface_command = crate::elements::with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            crate::managed_surface::ManagedSurfaceHooks::default,
            |hooks| hooks.on_command.clone(),
        );
        if let Some(managed_surface_command) = managed_surface_command {
            let mut managed_cx = crate::managed_surface::ManagedSurfaceCommandCx::new(cx);
            if (managed_surface_command)(&mut managed_cx, command) {
                managed_cx.stop_propagation();
                return true;
            }
        }

        let action_hooks = crate::elements::with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            crate::action::ActionRouteHooks::default,
            |hooks| hooks.on_command_handlers(),
        );
        let legacy_hook = crate::elements::with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            crate::action::CommandActionHooks::default,
            |hooks| hooks.on_command.clone(),
        );
        if !action_hooks.is_empty() || legacy_hook.is_some() {
            let source_test_id = action_source_test_id_for_node(cx.app, window, cx.node);
            let mut requested_focus_target = None;
            for hook in action_hooks {
                let handled = {
                    let mut action_cx = crate::action::FocusActionCx::new(
                        &mut *cx.app,
                        window,
                        self.record.element(),
                        source_test_id.clone(),
                        Some(&mut cx.notify_requested),
                        Some(&mut cx.notify_requested_location),
                        &mut requested_focus_target,
                        None,
                    );
                    hook(&mut action_cx, command.clone())
                };
                if let Some(target) = requested_focus_target.take()
                    && let Some(node) = cx.tree.resolve_live_attached_node_for_element(
                        &mut *cx.app,
                        Some(window),
                        target,
                    )
                {
                    cx.requested_focus = Some(node);
                }
                if handled {
                    cx.stop_propagation();
                    return true;
                }
            }
            if let Some(hook) = legacy_hook {
                let handled = {
                    let mut action_cx = crate::action::FocusActionCx::new(
                        &mut *cx.app,
                        window,
                        self.record.element(),
                        source_test_id,
                        Some(&mut cx.notify_requested),
                        Some(&mut cx.notify_requested_location),
                        &mut requested_focus_target,
                        None,
                    );
                    hook(&mut action_cx, command.clone())
                };
                if let Some(target) = requested_focus_target.take()
                    && let Some(node) = cx.tree.resolve_live_attached_node_for_element(
                        &mut *cx.app,
                        Some(window),
                        target,
                    )
                {
                    cx.requested_focus = Some(node);
                }
                if handled {
                    cx.stop_propagation();
                    return true;
                }
            }
        }

        let Some(instance) = self.instance(cx.app, window, cx.node) else {
            return false;
        };

        match instance {
            ElementInstance::SelectableText(props) => {
                if cx.focus != Some(cx.node) {
                    return false;
                }
                if command.as_str() == "edit.copy" && !cx.input_ctx.caps.clipboard.text.write {
                    return false;
                }
                let (outcome, range) = crate::elements::with_selectable_text_state(
                    &mut *cx.app,
                    window,
                    self.record.element(),
                    |state| {
                        let outcome = crate::text_surface::apply_selectable_text_command(
                            &props.rich.text,
                            state,
                            command.as_str(),
                            cx.input_ctx.text_boundary_mode,
                        );
                        let range = match outcome {
                            crate::text_surface::SelectableTextCommandOutcome::Handled {
                                copy_range: Some(r),
                                ..
                            } => Some(r),
                            _ => None,
                        };
                        (outcome, range)
                    },
                );

                let crate::text_surface::SelectableTextCommandOutcome::Handled {
                    needs_repaint,
                    copy_range: _,
                } = outcome
                else {
                    return false;
                };

                if let Some((start, end)) = range
                    && end <= props.rich.text.len()
                    && let Some(sel) = props.rich.text.get(start..end)
                {
                    let token = cx.app.next_clipboard_token();
                    cx.app.push_effect(Effect::ClipboardWriteText {
                        window,
                        token,
                        text: sel.to_string(),
                    });
                }

                if needs_repaint {
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }

                cx.stop_propagation();
                true
            }
            ElementInstance::TextInput(props) => {
                let input = self.text_input_for_model(cx.app, cx.window, props.model_id());
                let text_change_invalidation = text_input_text_change_invalidation(&props);
                input.set_enabled(props.enabled);
                input.set_focusable(props.focusable);
                input.set_read_only(props.read_only);
                input.set_obscure_text(props.obscure_text);
                input.set_chrome_style(props.chrome);
                input.set_text_style(props.text_style);
                input.set_placeholder(props.placeholder);
                input.set_insert_filter(props.insert_filter);
                input.set_text_change_invalidation(text_change_invalidation);
                input.set_submit_command(props.submit_command);
                input.set_cancel_command(props.cancel_command);
                crate::text_input::BoundTextInput::command(input, cx, command)
            }
            ElementInstance::TextArea(props) => {
                let area = self.text_area_for_model(cx.app, cx.window, props.model_id());
                area.set_enabled(props.enabled);
                area.set_focusable(props.focusable);
                area.set_read_only(props.read_only);
                area.set_allow_tab_input(props.allow_tab_input);
                area.set_style(props.chrome);
                area.set_text_style(props.text_style);
                area.set_min_height(props.min_height);
                area.set_max_height(props.max_height);
                crate::text_area::BoundTextArea::command(area, cx, command)
            }
            ElementInstance::FocusScope(props) if props.trap_focus => {
                let forward = match command.as_str() {
                    "focus.next" => Some(true),
                    "focus.previous" => Some(false),
                    _ => None,
                };
                let Some(forward) = forward else {
                    return false;
                };

                cx.tree
                    .focus_traverse_in_roots(cx.app, &[cx.node], forward, Some(cx.node));
                cx.stop_propagation();
                true
            }
            _ => false,
        }
    }

    pub(crate) fn command_availability(
        &self,
        cx: &mut CommandAvailabilityCx<'_>,
        command: &CommandId,
    ) -> CommandAvailability {
        let Some(window) = cx.window else {
            return CommandAvailability::NotHandled;
        };
        let managed_surface_availability = crate::elements::try_with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            |hooks: &mut crate::managed_surface::ManagedSurfaceHooks| {
                hooks.on_command_availability.clone()
            },
        )
        .flatten();
        if let Some(managed_surface_availability) = managed_surface_availability {
            let mut managed_cx =
                crate::managed_surface::ManagedSurfaceCommandAvailabilityCx::new(cx);
            let availability = (managed_surface_availability)(&mut managed_cx, command);
            if availability != CommandAvailability::NotHandled {
                return availability;
            }
        }

        let action_hooks = crate::elements::try_with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            |hooks: &mut crate::action::ActionRouteHooks| {
                hooks.on_command_availability_handlers_for(command)
            },
        )
        .unwrap_or_default();
        let legacy_hook = crate::elements::try_with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            |hooks: &mut crate::action::CommandAvailabilityActionHooks| {
                hooks.on_command_availability.clone()
            },
        )
        .flatten();
        if !action_hooks.is_empty() || legacy_hook.is_some() {
            let focus_in_subtree = cx
                .focus
                .map(|focus| cx.tree.is_descendant(cx.node, focus))
                .unwrap_or(false);
            let action_cx = crate::action::CommandAvailabilityActionCx::new(
                &*cx.app,
                window,
                self.record.element(),
                cx.node,
                cx.focus,
                focus_in_subtree,
                cx.input_ctx.clone(),
            );
            for hook in action_hooks {
                let availability = hook(&action_cx, command.clone());
                if availability != CommandAvailability::NotHandled {
                    return availability;
                }
            }
            if let Some(hook) = legacy_hook {
                let availability = hook(&action_cx, command.clone());
                if availability != CommandAvailability::NotHandled {
                    return availability;
                }
            }
        }

        let Some(instance) = self.instance(cx.app, window, cx.node) else {
            return CommandAvailability::NotHandled;
        };

        match instance {
            ElementInstance::SelectableText(props) => {
                if cx.focus != Some(cx.node) {
                    return CommandAvailability::NotHandled;
                }
                match command.as_str() {
                    "edit.select_all" => {
                        // A focused selectable text surface should always be able to select its full
                        // content (if non-empty), even though it is not an editable text input.
                        let has_any_text = !props.rich.text.is_empty();
                        if has_any_text {
                            return CommandAvailability::Available;
                        }
                        return CommandAvailability::Blocked;
                    }
                    "edit.copy" => {
                        if !cx.input_ctx.caps.clipboard.text.write {
                            return CommandAvailability::Blocked;
                        }
                    }
                    _ => return CommandAvailability::NotHandled,
                }
                let has_selection = crate::elements::with_selectable_text_state(
                    &mut *cx.app,
                    window,
                    self.record.element(),
                    |state| state.selection_anchor != state.caret,
                );
                if has_selection {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            ElementInstance::TextInput(_props) => self
                .local
                .text_input
                .as_ref()
                .map(|input| {
                    crate::text_input::BoundTextInput::command_availability(input, cx, command)
                })
                .unwrap_or(CommandAvailability::NotHandled),
            ElementInstance::TextArea(_props) => self
                .local
                .text_area
                .as_ref()
                .map(|area| {
                    crate::text_area::BoundTextArea::command_availability(area, cx, command)
                })
                .unwrap_or(CommandAvailability::NotHandled),
            ElementInstance::FocusScope(props) if props.trap_focus => match command.as_str() {
                "focus.next" | "focus.previous" => CommandAvailability::Available,
                _ => CommandAvailability::NotHandled,
            },
            _ => CommandAvailability::NotHandled,
        }
    }

    pub(crate) fn clips_hit_test(&self, _bounds: Rect) -> bool {
        self.products.clips_hit_test
    }

    pub(crate) fn render_transform(&self, _bounds: Rect) -> Option<fret_core::Transform2D> {
        self.products.render_transform
    }

    pub(crate) fn children_render_transform(
        &self,
        _bounds: Rect,
    ) -> Option<fret_core::Transform2D> {
        let scroll = self.products.scroll_child_transform.as_ref()?;
        let offset = scroll.handle.offset();
        let offset_x = if scroll.axis.scroll_x() {
            Px(-offset.x.0)
        } else {
            Px(0.0)
        };
        let offset_y = if scroll.axis.scroll_y() {
            Px(-offset.y.0)
        } else {
            Px(0.0)
        };

        let transform = fret_core::Transform2D::translation(Point::new(offset_x, offset_y));
        (transform != fret_core::Transform2D::IDENTITY).then_some(transform)
    }

    pub(crate) fn clip_hit_test_corner_radii(&self, _bounds: Rect) -> Option<fret_core::Corners> {
        self.products.clip_hit_test_corner_radii
    }

    pub(crate) fn hit_test(&self, _bounds: Rect, _position: Point) -> bool {
        self.products.hit_testable
            && self
                .products
                .managed_surface_hit_test_mask
                .as_ref()
                .is_none_or(|mask| mask.hit_test(_position))
    }

    pub(crate) fn hit_test_children(&self, _bounds: Rect, _position: Point) -> bool {
        if !self.products.hit_test_children {
            return false;
        }
        self.products
            .managed_surface_hit_test_mask
            .as_ref()
            .is_none_or(|mask| mask.hit_test(_position))
    }

    pub(crate) fn focus_traversal_children(&self) -> bool {
        self.products.focus_traversal_children
    }

    pub(crate) fn semantics_present(&self) -> bool {
        self.products.semantics_present
    }

    pub(crate) fn semantics_children(&self) -> bool {
        self.products.semantics_children
    }

    pub(crate) fn sync_interactivity_gate(&mut self, present: bool, interactive: bool) {
        // Keep gate-derived traversal flags in sync even if layout is skipped for display-none
        // subtrees.
        self.products.hit_testable = false;
        self.products.hit_test_children = present && interactive;
        self.products.focus_traversal_children = present && interactive;
        self.products.semantics_present = present;
        self.products.semantics_children = present;
        self.products.semantics_hook = SemanticsHookKind::Full;
        self.products.is_focusable = false;
        self.products.is_text_input = false;
    }

    pub(crate) fn sync_hit_test_gate(&mut self, hit_test: bool) {
        self.products.hit_testable = false;
        self.products.hit_test_children = hit_test;
    }

    pub(crate) fn sync_focus_traversal_gate(&mut self, traverse: bool) {
        self.products.hit_testable = false;
        self.products.focus_traversal_children = traverse;
    }

    pub(crate) fn is_focusable(&self) -> bool {
        self.products.is_focusable
    }

    pub(crate) fn is_text_input(&self) -> bool {
        self.products.is_text_input
    }

    pub(crate) fn accessibility_action_capabilities(
        &self,
        cx: &mut crate::accessibility::AccessibilityActionQueryCx<'_>,
    ) -> crate::accessibility::AccessibilityActionCapabilities {
        self.accessibility_action_capabilities_impl(cx)
    }

    pub(crate) fn validate_accessibility_action(
        &self,
        action: &fret_core::SemanticsAction,
    ) -> Result<(), fret_core::SemanticsActionRejectReason> {
        self.validate_accessibility_action_impl(action)
    }

    pub(crate) fn accessibility_action(
        &mut self,
        cx: &mut crate::accessibility::AccessibilityActionCx<'_>,
        action: &fret_core::SemanticsAction,
    ) {
        self.accessibility_action_impl(cx, action);
    }

    pub(crate) fn platform_text_input_snapshot(
        &self,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        if let Some(input) = self.local.text_input.as_ref() {
            return BoundTextInput::platform_text_input_snapshot(input);
        }
        if let Some(area) = self.local.text_area.as_ref() {
            return crate::text_area::BoundTextArea::platform_text_input_snapshot(area);
        }
        None
    }

    pub(crate) fn platform_text_input_selected_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        if let Some(input) = self.local.text_input.as_ref() {
            return BoundTextInput::platform_text_input_selected_range_utf16(input);
        }
        if let Some(area) = self.local.text_area.as_ref() {
            return crate::text_area::BoundTextArea::platform_text_input_selected_range_utf16(area);
        }
        None
    }

    pub(crate) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        if let Some(input) = self.local.text_input.as_ref() {
            return BoundTextInput::platform_text_input_marked_range_utf16(input);
        }
        if let Some(area) = self.local.text_area.as_ref() {
            return crate::text_area::BoundTextArea::platform_text_input_marked_range_utf16(area);
        }
        None
    }

    pub(crate) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        if let Some(input) = self.local.text_input.as_ref() {
            return BoundTextInput::platform_text_input_text_for_range_utf16(input, range);
        }
        if let Some(area) = self.local.text_area.as_ref() {
            return crate::text_area::BoundTextArea::platform_text_input_text_for_range_utf16(
                area, range,
            );
        }
        None
    }

    pub(crate) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        if let Some(input) = self.local.text_input.as_mut() {
            return BoundTextInput::platform_text_input_bounds_for_range_utf16(input, cx, range);
        }
        if let Some(area) = self.local.text_area.as_mut() {
            return crate::text_area::BoundTextArea::platform_text_input_bounds_for_range_utf16(
                area, cx, range,
            );
        }
        None
    }

    pub(crate) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        if let Some(input) = self.local.text_input.as_mut() {
            return BoundTextInput::platform_text_input_character_index_for_point_utf16(
                input, cx, point,
            );
        }
        if let Some(area) = self.local.text_area.as_mut() {
            return crate::text_area::BoundTextArea::platform_text_input_character_index_for_point_utf16(area, cx, point);
        }
        None
    }

    pub(crate) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        if let Some(input) = self.local.text_input.as_mut() {
            return BoundTextInput::platform_text_input_replace_text_in_range_utf16(
                input, cx, range, text,
            );
        }
        if let Some(area) = self.local.text_area.as_mut() {
            return crate::text_area::BoundTextArea::platform_text_input_replace_text_in_range_utf16(area, cx, range, text);
        }
        false
    }

    pub(crate) fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        if let Some(input) = self.local.text_input.as_mut() {
            return BoundTextInput::platform_text_input_replace_and_mark_text_in_range_utf16(
                input, cx, range, text, marked, selected,
            );
        }
        if let Some(area) = self.local.text_area.as_mut() {
            return crate::text_area::BoundTextArea::platform_text_input_replace_and_mark_text_in_range_utf16(area, cx, range, text, marked, selected);
        }
        false
    }

    pub(crate) fn scroll_by(
        &mut self,
        cx: &mut crate::widget::ScrollByCx<'_>,
        delta: Point,
    ) -> crate::widget::ScrollByResult {
        let Some(window) = cx.window else {
            return crate::widget::ScrollByResult::NotHandled;
        };
        let Some(instance) = self.instance(cx.app, window, cx.node) else {
            return crate::widget::ScrollByResult::NotHandled;
        };

        match instance {
            ElementInstance::Scroll(props) => {
                let external_handle = props.scroll_handle.clone();
                let handle = crate::elements::with_scroll_state(
                    &mut *cx.app,
                    window,
                    self.record.element(),
                    |state| {
                        external_handle
                            .as_ref()
                            .unwrap_or(&state.scroll_handle)
                            .clone()
                    },
                );

                crate::widget::ScrollByResult::Handled {
                    did_scroll: {
                        let before = handle.offset();
                        handle.scroll_to_offset(Point::new(
                            Px(before.x.0 + delta.x.0),
                            Px(before.y.0 + delta.y.0),
                        ));
                        let after = handle.offset();
                        (after.x.0 - before.x.0).abs() > 0.01
                            || (after.y.0 - before.y.0).abs() > 0.01
                    },
                }
            }
            ElementInstance::Scrollbar(props) => crate::widget::ScrollByResult::Handled {
                did_scroll: {
                    let handle = props.scroll_handle;
                    let before = handle.offset();
                    match props.axis {
                        crate::element::ScrollbarAxis::Horizontal => {
                            handle.set_offset(Point::new(Px(before.x.0 + delta.x.0), before.y));
                        }
                        crate::element::ScrollbarAxis::Vertical => {
                            handle.set_offset(Point::new(before.x, Px(before.y.0 + delta.y.0)));
                        }
                    }
                    let after = handle.offset();
                    (after.x.0 - before.x.0).abs() > 0.01 || (after.y.0 - before.y.0).abs() > 0.01
                },
            },
            ElementInstance::VirtualList(props) => crate::widget::ScrollByResult::Handled {
                did_scroll: {
                    let handle = props.scroll_handle.base_handle();
                    let before = handle.offset();
                    handle.scroll_to_offset(Point::new(
                        Px(before.x.0 + delta.x.0),
                        Px(before.y.0 + delta.y.0),
                    ));
                    let after = handle.offset();
                    (after.x.0 - before.x.0).abs() > 0.01 || (after.y.0 - before.y.0).abs() > 0.01
                },
            },
            _ => crate::widget::ScrollByResult::NotHandled,
        }
    }

    pub(crate) fn can_scroll_descendant_into_view(&self) -> bool {
        self.products.can_scroll_descendant
    }

    pub(crate) fn scroll_descendant_into_view(
        &mut self,
        cx: &mut crate::widget::ScrollIntoViewCx<'_>,
        descendant_bounds: Rect,
    ) -> crate::widget::ScrollIntoViewResult {
        let Some(window) = cx.window else {
            return crate::widget::ScrollIntoViewResult::NotHandled;
        };
        let Some(instance) = self.instance(cx.app, window, cx.node) else {
            return crate::widget::ScrollIntoViewResult::NotHandled;
        };

        match instance {
            ElementInstance::Scroll(props) => {
                let handle = if let Some(handle) = props.scroll_handle.as_ref() {
                    handle.clone()
                } else {
                    crate::elements::with_scroll_state(
                        &mut *cx.app,
                        window,
                        self.record.element(),
                        |state| state.scroll_handle.clone(),
                    )
                };

                let viewport_bounds = scroll_viewport_bounds(&handle, cx.bounds);
                crate::widget::ScrollIntoViewResult::Handled {
                    did_scroll: {
                        // Scroll content is translated at paint/input time (children-only transform),
                        // so `descendant_bounds` is expressed in the unscrolled content coordinate
                        // space. Map the effective viewport into that same space before computing
                        // the delta.
                        let offset = handle.offset();
                        let viewport_in_content = Rect::new(
                            Point::new(
                                Px(viewport_bounds.origin.x.0 + offset.x.0),
                                Px(viewport_bounds.origin.y.0 + offset.y.0),
                            ),
                            viewport_bounds.size,
                        );
                        scroll_handle_into_view(&handle, viewport_in_content, descendant_bounds)
                    },
                    propagated_bounds: Some(viewport_bounds),
                }
            }
            ElementInstance::VirtualList(props) => {
                let handle = props.scroll_handle.base_handle();
                let viewport_bounds = scroll_viewport_bounds(handle, cx.bounds);
                crate::widget::ScrollIntoViewResult::Handled {
                    did_scroll: {
                        // VirtualList content is translated at paint/input time (children-only
                        // transform), so `descendant_bounds` is expressed in the unscrolled content
                        // coordinate space. Map the effective viewport into that same space before
                        // computing the delta.
                        let offset = handle.offset();
                        let viewport_in_content = Rect::new(
                            Point::new(
                                Px(viewport_bounds.origin.x.0 + offset.x.0),
                                Px(viewport_bounds.origin.y.0 + offset.y.0),
                            ),
                            viewport_bounds.size,
                        );
                        scroll_handle_into_view(handle, viewport_in_content, descendant_bounds)
                    },
                    propagated_bounds: Some(viewport_bounds),
                }
            }
            _ => crate::widget::ScrollIntoViewResult::NotHandled,
        }
    }

    pub(crate) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        self.event_impl(cx, event);
    }

    pub(crate) fn event_observer(&mut self, cx: &mut crate::widget::ObserverCx<'_>, event: &Event) {
        self.event_observer_impl(cx, event);
    }

    pub(crate) fn prepaint(&mut self, cx: &mut PrepaintCx<'_>) {
        let Some(window) = cx.window else {
            return;
        };
        let Some(instance) = self.instance(cx.app, window, cx.node) else {
            return;
        };

        sync_internal_drag_region_route(cx.app, window, cx.node, &instance);

        if let ElementInstance::ManagedSurface(props) = instance {
            if !props.prepaint {
                return;
            }

            let on_prepaint = crate::elements::with_element_state(
                &mut *cx.app,
                window,
                self.record.element(),
                crate::managed_surface::ManagedSurfaceHooks::default,
                |hooks| hooks.on_prepaint.clone(),
            );
            if let Some(on_prepaint) = on_prepaint {
                let mut managed_cx = crate::managed_surface::ManagedSurfacePrepaintCx::new(cx);
                (on_prepaint)(&mut managed_cx);
            }
            return;
        }

        let canvas_props = match instance {
            ElementInstance::Canvas(props) if props.prepaint => props,
            _ => return,
        };

        let on_prepaint = crate::elements::with_element_state(
            &mut *cx.app,
            window,
            self.record.element(),
            crate::canvas::CanvasPaintHooks::default,
            |hooks| hooks.on_prepaint.clone(),
        );
        let Some(on_prepaint) = on_prepaint else {
            return;
        };

        self.products
            .canvas_cache
            .begin_paint(cx.app.frame_id().0, canvas_props.cache_policy);
        let mut host = crate::canvas::UiCanvasPrepaintHostAdapter::new(cx);
        let mut canvas_cx =
            crate::canvas::CanvasPrepaintCx::new(&mut host, &mut self.products.canvas_cache);
        (on_prepaint)(&mut canvas_cx);
    }

    pub(crate) fn cleanup_resources(&mut self, services: &mut dyn fret_core::UiServices) {
        for blob in self.products.deferred_paint_text_blobs.drain(..) {
            services.text().release(blob);
        }
        if let Some(blob) = self.products.text_cache.blob.take() {
            services.text().release(blob);
        }
        self.products.text_cache.release_prepared_by_width(services);
        self.products.text_cache.prepared_scale_factor_bits = None;
        self.products.text_cache.metrics = None;
        self.products.text_cache.last_text = None;
        self.products.text_cache.last_rich = None;
        if let Some(svg) = self.products.svg_cache.svg.take() {
            let _ = services.svg().unregister_svg(svg);
        }
        self.products.svg_cache.key = None;
        self.products.canvas_cache.cleanup_resources(services);
        if let Some(input) = self.local.text_input.as_mut() {
            input.cleanup_resources(services);
        }
        if let Some(area) = self.local.text_area.as_mut() {
            area.cleanup_resources(services);
        }
        if let Some(group) = self.local.resizable_panel_group.as_mut() {
            group.cleanup_resources(services);
        }
    }

    pub(crate) fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        let role = *cx.role;
        if !self.should_run_semantics_hook_for_role(role) {
            return;
        }
        self.semantics_impl(cx);
    }

    pub(crate) fn measure(&mut self, cx: &mut MeasureCx<'_>) -> Size {
        self.measure_impl(cx)
    }

    pub(crate) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        self.layout_impl(cx)
    }

    pub(crate) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        self.paint_impl(cx);
    }
}

fn scroll_viewport_bounds(handle: &crate::scroll::ScrollHandle, fallback: Rect) -> Rect {
    // The scroll handle owns the authoritative viewport size after layout. Some scroll nodes can
    // keep a zero-sized layout bounds entry in nested shrink-wrapping trees, so scroll-into-view
    // must not rely on `cx.bounds.size` alone.
    let viewport = handle.viewport_size();
    Rect::new(
        fallback.origin,
        Size::new(
            if viewport.width.0 > 0.0 {
                viewport.width
            } else {
                fallback.size.width
            },
            if viewport.height.0 > 0.0 {
                viewport.height
            } else {
                fallback.size.height
            },
        ),
    )
}

fn scroll_handle_into_view(
    handle: &crate::scroll::ScrollHandle,
    viewport: Rect,
    child: Rect,
) -> bool {
    let viewport_w = viewport.size.width.0.max(0.0);
    let viewport_h = viewport.size.height.0.max(0.0);
    if viewport_w <= 0.0 && viewport_h <= 0.0 {
        return false;
    }

    let view_left = viewport.origin.x.0;
    let view_top = viewport.origin.y.0;
    let view_right = view_left + viewport_w;
    let view_bottom = view_top + viewport_h;

    let child_left = child.origin.x.0;
    let child_top = child.origin.y.0;
    let child_right = child_left + child.size.width.0.max(0.0);
    let child_bottom = child_top + child.size.height.0.max(0.0);

    let delta_x = if viewport_w <= 0.0 {
        0.0
    } else if child_left < view_left {
        child_left - view_left
    } else if child_right > view_right {
        child_right - view_right
    } else {
        0.0
    };

    let delta_y = if viewport_h <= 0.0 {
        0.0
    } else if child_top < view_top {
        child_top - view_top
    } else if child_bottom > view_bottom {
        child_bottom - view_bottom
    } else {
        0.0
    };

    if delta_x.abs() <= 0.01 && delta_y.abs() <= 0.01 {
        return false;
    }

    let prev = handle.offset();
    handle.set_offset(Point::new(Px(prev.x.0 + delta_x), Px(prev.y.0 + delta_y)));

    let next = handle.offset();
    (prev.x.0 - next.x.0).abs() > 0.01 || (prev.y.0 - next.y.0).abs() > 0.01
}

#[cfg(test)]
mod tests {
    use super::*;
    use slotmap::SlotMap;

    #[test]
    fn frame_instance_dispatch_requires_the_exact_retained_record() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(0xE001);
        let mut nodes: SlotMap<NodeId, ()> = SlotMap::with_key();
        let node = nodes.insert(());

        app.with_global_mut_untracked(
            crate::declarative::frame::ElementFrame::default,
            |frame, _app| {
                frame.windows.entry(window).or_default().instances.insert(
                    node,
                    crate::declarative::frame::FrameElementRecord {
                        element,
                        instance: ElementInstance::Spacer(SpacerProps::default()),
                        inherited_foreground: None,
                        inherited_text_style: None,
                        semantics_decoration: None,
                        key_context: None,
                        layout_direction: fret_core::LayoutDirection::default(),
                    },
                );
            },
        );

        let matching = ElementRecord::new(element, crate::declarative::KernelElementKind::Spacer);
        let mut state = ElementKernelState::new(matching);
        assert!(matches!(
            state.instance(&mut app, window, node),
            Some(ElementInstance::Spacer(_))
        ));

        state.replace_record(ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::Stack,
        ));
        assert!(
            state.instance(&mut app, window, node).is_none(),
            "a frame instance with a different kind must fail closed"
        );
    }
}
