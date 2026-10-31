use super::frame::layout_style_for_instance;
use super::frame::{
    ElementFrame, ElementInstance, FrameElementRecord, FrameRecordHandle,
    LayerInteractionRootProps, WindowFrame,
};
use super::prelude::*;
use super::{ElementRecord, KernelElementKind};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::tree::{UiDebugInvalidationDetail, UiDebugInvalidationSource};

fn lower_element_kind(kind: ElementKind) -> ElementInstance {
    match kind {
        ElementKind::Container(props) => ElementInstance::Container(props),
        ElementKind::Semantics(props) => ElementInstance::Semantics(props),
        ElementKind::SemanticFlex(props) => ElementInstance::SemanticFlex(props),
        ElementKind::FocusScope(props) => ElementInstance::FocusScope(props),
        ElementKind::LayoutQueryRegion(props) => ElementInstance::LayoutQueryRegion(props),
        ElementKind::InteractivityGate(props) => ElementInstance::InteractivityGate(props),
        ElementKind::HitTestGate(props) => ElementInstance::HitTestGate(props),
        ElementKind::FocusTraversalGate(props) => ElementInstance::FocusTraversalGate(props),
        ElementKind::ForegroundScope(props) => ElementInstance::ForegroundScope(props),
        ElementKind::Opacity(props) => ElementInstance::Opacity(props),
        ElementKind::EffectLayer(props) => ElementInstance::EffectLayer(props),
        ElementKind::BackdropSourceGroup(props) => ElementInstance::BackdropSourceGroup(props),
        ElementKind::MaskLayer(props) => ElementInstance::MaskLayer(props),
        ElementKind::CompositeGroup(props) => ElementInstance::CompositeGroup(props),
        ElementKind::ViewCache(props) => ElementInstance::ViewCache(props),
        ElementKind::VisualTransform(props) => ElementInstance::VisualTransform(props),
        ElementKind::RenderTransform(props) => ElementInstance::RenderTransform(props),
        ElementKind::FractionalRenderTransform(props) => {
            ElementInstance::FractionalRenderTransform(props)
        }
        ElementKind::Anchored(props) => ElementInstance::Anchored(props),
        ElementKind::Pressable(props) => ElementInstance::Pressable(props),
        ElementKind::PointerRegion(props) => ElementInstance::PointerRegion(props),
        ElementKind::TextInputRegion(props) => ElementInstance::TextInputRegion(props),
        ElementKind::InternalDragRegion(props) => ElementInstance::InternalDragRegion(props),
        ElementKind::ExternalDragRegion(props) => ElementInstance::ExternalDragRegion(props),
        ElementKind::RovingFlex(props) => ElementInstance::RovingFlex(props),
        ElementKind::Stack(props) => ElementInstance::Stack(props),
        ElementKind::Column(props) => ElementInstance::Flex(FlexProps {
            layout: props.layout,
            direction: fret_core::Axis::Vertical,
            gap: props.gap,
            padding: props.padding,
            justify: props.justify,
            align: props.align,
            wrap: false,
        }),
        ElementKind::Row(props) => ElementInstance::Flex(FlexProps {
            layout: props.layout,
            direction: fret_core::Axis::Horizontal,
            gap: props.gap,
            padding: props.padding,
            justify: props.justify,
            align: props.align,
            wrap: false,
        }),
        ElementKind::Spacer(props) => ElementInstance::Spacer(props),
        ElementKind::Text(props) => ElementInstance::Text(props),
        ElementKind::StyledText(props) => ElementInstance::StyledText(props),
        ElementKind::SelectableText(props) => ElementInstance::SelectableText(props),
        ElementKind::TextInput(props) => ElementInstance::TextInput(props),
        ElementKind::TextArea(props) => ElementInstance::TextArea(props),
        ElementKind::ResizablePanelGroup(props) => ElementInstance::ResizablePanelGroup(props),
        ElementKind::VirtualList(props) => ElementInstance::VirtualList(props),
        ElementKind::Flex(props) => ElementInstance::Flex(props),
        ElementKind::Grid(props) => ElementInstance::Grid(props),
        ElementKind::Image(props) => ElementInstance::Image(props),
        ElementKind::Canvas(props) => ElementInstance::Canvas(props),
        ElementKind::ManagedSurface(props) => ElementInstance::ManagedSurface(props),
        ElementKind::ViewportSurface(props) => ElementInstance::ViewportSurface(props),
        ElementKind::SvgIcon(props) => ElementInstance::SvgIcon(props),
        ElementKind::SvgImage(props) => ElementInstance::SvgImage(props),
        ElementKind::Spinner(props) => ElementInstance::Spinner(props),
        ElementKind::HoverRegion(props) => ElementInstance::HoverRegion(props),
        ElementKind::WheelRegion(props) => ElementInstance::WheelRegion(props),
        ElementKind::ScrollContentTransform(props) => {
            ElementInstance::ScrollContentTransform(props)
        }
        ElementKind::Scroll(props) => ElementInstance::Scroll(props),
        ElementKind::Scrollbar(props) => ElementInstance::Scrollbar(props),
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct AccessibilityHookKinds {
    pressable: Option<fret_runtime::LegacyGlobalId>,
    accessibility: Option<fret_runtime::LegacyGlobalId>,
    text_input: Option<fret_runtime::LegacyGlobalId>,
}

impl AccessibilityHookKinds {
    pub(crate) fn from_app(app: &Application) -> Self {
        let mut kinds = Self::default();
        kinds.refresh_missing(app);
        kinds
    }

    fn refresh_missing(&mut self, app: &Application) {
        if self.pressable.is_none() {
            self.pressable = app
                .legacy_element_state_kind_id_if_registered::<crate::action::PressableActionHooks>(
                );
        }
        if self.accessibility.is_none() {
            self.accessibility = app.legacy_element_state_kind_id_if_registered::<
                crate::action::AccessibilityActionHooks,
            >();
        }
        if self.text_input.is_none() {
            self.text_input = app.legacy_element_state_kind_id_if_registered::<
                crate::action::TextInputRegionActionHooks,
            >();
        }
    }
}

fn keep_alive_view_cache_scratch_disabled() -> bool {
    crate::runtime_config::ui_runtime_config().keep_alive_view_cache_scratch_disabled
}

fn validate_element_tree_unique_ids_enabled() -> (bool, bool) {
    let strict = crate::strict_runtime::strict_runtime_enabled();
    let cfg = crate::runtime_config::ui_runtime_config();
    let enabled = strict
        || cfg.validate_element_tree_unique_ids
        || cfg.validate_element_tree_unique_ids_panic;
    let should_panic = strict || cfg.validate_element_tree_unique_ids_panic;
    (enabled, should_panic)
}

pub(super) fn element_tree_duplicate_ids(elements: &[AnyElement]) -> Vec<GlobalElementId> {
    let mut seen: HashSet<GlobalElementId> = HashSet::new();
    let mut duplicates: HashSet<GlobalElementId> = HashSet::new();
    let mut stack: Vec<&AnyElement> = Vec::new();
    stack.extend(elements.iter());

    while let Some(el) = stack.pop() {
        if !seen.insert(el.id) {
            duplicates.insert(el.id);
        }
        stack.extend(el.children.iter());
    }

    let mut out: Vec<GlobalElementId> = duplicates.into_iter().collect();
    out.sort_by_key(|id| id.0);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DetachedMountIdentityError {
    pub(crate) element: GlobalElementId,
}

fn validate_detached_element_tree_ids(
    root: GlobalElementId,
    elements: &[AnyElement],
) -> Result<(), DetachedMountIdentityError> {
    let mut seen = HashSet::from([root]);
    let mut stack = elements.iter().rev().collect::<Vec<_>>();
    while let Some(element) = stack.pop() {
        if !seen.insert(element.id) {
            return Err(DetachedMountIdentityError {
                element: element.id,
            });
        }
        stack.extend(element.children.iter().rev());
    }
    Ok(())
}

enum GcNodeRetentionDecision {
    Keep,
    Drop,
    NeedLayerReachability,
}

fn gc_node_retention_decision(
    id: GlobalElementId,
    entry_node: NodeId,
    entry_last_seen_frame: &mut FrameId,
    entry_root: GlobalElementId,
    root_id: GlobalElementId,
    frame_id: FrameId,
    cutoff: u64,
    keep_alive_view_cache_elements: &HashSet<GlobalElementId>,
    reachable_from_layers: Option<&HashSet<NodeId>>,
    reachable_from_view_cache_roots_active: bool,
    reachable_from_view_cache_roots: &HashSet<NodeId>,
) -> GcNodeRetentionDecision {
    if id == root_id {
        return GcNodeRetentionDecision::Keep;
    }
    if entry_root != root_id {
        return GcNodeRetentionDecision::Keep;
    }
    if !keep_alive_view_cache_elements.is_empty() && keep_alive_view_cache_elements.contains(&id) {
        *entry_last_seen_frame = frame_id;
        return GcNodeRetentionDecision::Keep;
    }
    if entry_last_seen_frame.0 >= cutoff {
        return GcNodeRetentionDecision::Keep;
    }
    // Parent-pointer-derived layer membership is not authoritative for GC: fearless refactors can
    // temporarily or accidentally leave a stale parent path even after the child is detached from
    // the authoritative UI/window-frame child lists.
    if reachable_from_view_cache_roots_active
        && reachable_from_view_cache_roots.contains(&entry_node)
    {
        return GcNodeRetentionDecision::Keep;
    }
    let Some(reachable_from_layers) = reachable_from_layers else {
        return GcNodeRetentionDecision::NeedLayerReachability;
    };
    if reachable_from_layers.contains(&entry_node) {
        return GcNodeRetentionDecision::Keep;
    }
    GcNodeRetentionDecision::Drop
}

fn collect_live_retained_keep_alive_roots(
    ui: &UiTree,
    window_state: &mut crate::elements::WindowElementState,
) -> Vec<NodeId> {
    // Retained keep-alive roots are authoritative only while the retained node still exists.
    // Structural removal must not leave a dead NodeId widening GC reachability forever.
    window_state.retain_retained_virtual_list_keep_alive_roots(|node| ui.node_exists(node));
    window_state
        .retained_virtual_list_keep_alive_roots()
        .collect()
}

fn element_resolves_live_attached_node(
    ui: &mut UiTree,
    window_state: &crate::elements::WindowElementState,
    element: GlobalElementId,
) -> bool {
    let seeded = window_state.node_entry(element).map(|entry| entry.node);
    ui.resolve_live_attached_node_for_element_seeded(element, seeded)
        .is_some()
}

fn collect_keep_alive_view_cache_elements_in_place(
    ui: &mut UiTree,
    window_state: &crate::elements::WindowElementState,
    out: &mut HashSet<GlobalElementId>,
    visited_roots: &mut HashSet<GlobalElementId>,
    stack: &mut Vec<GlobalElementId>,
) {
    out.clear();
    visited_roots.clear();
    stack.clear();
    stack.extend(window_state.view_cache_reuse_roots());

    while let Some(root) = stack.pop() {
        if !visited_roots.insert(root) {
            continue;
        }
        if !element_resolves_live_attached_node(ui, window_state, root) {
            continue;
        }
        let Some(elements) = window_state.view_cache_elements_for_root(root) else {
            continue;
        };
        for &element in elements {
            if !element_resolves_live_attached_node(ui, window_state, element) {
                continue;
            }
            out.insert(element);
            if !visited_roots.contains(&element)
                && window_state.view_cache_elements_for_root(element).is_some()
            {
                stack.push(element);
            }
        }
    }
}

fn debug_path_for_element(
    runtime: &crate::elements::ElementRuntime,
    window: AppWindowId,
    element: GlobalElementId,
) -> Option<String> {
    #[cfg(feature = "diagnostics")]
    {
        runtime.debug_path_for_element(window, element)
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        let _ = (runtime, window, element);
        None
    }
}

fn validate_element_tree_unique_ids_or_log(
    window: AppWindowId,
    root_name: &str,
    frame_id: fret_runtime::FrameId,
    runtime: &crate::elements::ElementRuntime,
    elements: &[AnyElement],
) {
    let (enabled, should_panic) = validate_element_tree_unique_ids_enabled();
    if !enabled {
        return;
    }

    let duplicates = element_tree_duplicate_ids(elements);
    if duplicates.is_empty() {
        return;
    }

    let mut msg = String::new();
    use std::fmt::Write;
    let _ = writeln!(
        &mut msg,
        "duplicate element ids detected while building declarative element tree: window={window:?} root_name={root_name:?} frame_id={}",
        frame_id.0
    );
    for (idx, id) in duplicates.iter().take(12).enumerate() {
        let path = debug_path_for_element(runtime, window, *id);
        let _ = writeln!(&mut msg, "  {idx}. element={id:?} debug_path={path:?}");
    }
    if duplicates.len() > 12 {
        let _ = writeln!(&mut msg, "  ... ({} more)", duplicates.len() - 12);
    }
    let _ = writeln!(
        &mut msg,
        "hint: this usually means the same AnyElement value was reused in multiple places (e.g. via .clone()), or the same keyed element id was produced twice under one parent"
    );

    if should_panic {
        panic!("{msg}");
    }
    tracing::error!("{msg}");
}

pub struct RenderRootContext<'a> {
    pub ui: &'a mut UiTree,
    pub app: &'a mut Application,
    pub services: &'a mut dyn fret_core::UiServices,
    pub window: AppWindowId,
    pub bounds: Rect,
}

impl<'a> RenderRootContext<'a> {
    pub fn new(
        ui: &'a mut UiTree,
        app: &'a mut Application,
        services: &'a mut dyn fret_core::UiServices,
        window: AppWindowId,
        bounds: Rect,
    ) -> Self {
        Self {
            ui,
            app,
            services,
            window,
            bounds,
        }
    }

    pub fn render_root<I>(
        self,
        root_name: &str,
        render: impl FnOnce(&mut ElementContext<'_>) -> I,
    ) -> NodeId
    where
        I: IntoIterator<Item = AnyElement>,
    {
        crate::declarative::render_root(
            self.ui,
            self.app,
            self.services,
            self.window,
            self.bounds,
            root_name,
            render,
        )
    }

    pub fn render_layer_interaction_root_with_hooks<I>(
        self,
        root_name: &str,
        render: impl FnOnce(&mut ElementContext<'_>) -> I,
    ) -> NodeId
    where
        I: IntoIterator<Item = AnyElement>,
    {
        crate::declarative::render_layer_interaction_root_with_hooks(
            self.ui,
            self.app,
            self.services,
            self.window,
            self.bounds,
            root_name,
            render,
        )
    }
}

pub(crate) fn with_window_frame<R>(
    app: &mut Application,
    window: AppWindowId,
    f: impl FnOnce(Option<&WindowFrame>) -> R,
) -> R {
    app.with_global_mut_untracked(ElementFrame::default, |frame, _app| {
        f(frame.windows.get(&window))
    })
}

pub(crate) fn node_for_element_in_window_frame(
    app: &mut Application,
    window: AppWindowId,
    element: GlobalElementId,
) -> Option<NodeId> {
    with_window_frame(app, window, |window_frame| {
        let window_frame = window_frame?;
        window_frame.instances.node_for_element(element)
    })
}

#[derive(Clone, Copy)]
struct StaleNodeRecord {
    node: NodeId,
    element: GlobalElementId,
    #[cfg(feature = "diagnostics")]
    element_root: GlobalElementId,
}

fn prepare_window_frame_for_frame(window_frame: &mut WindowFrame, frame_id: FrameId) {
    if window_frame.frame_id != frame_id {
        window_frame.staging_mut().frame_id = frame_id;
    }
}

fn sync_window_frame_children(
    window_frame: &mut WindowFrame,
    parent: NodeId,
    children: &[NodeId],
    construction: Option<&mut crate::publication::WindowUiConstructionWork>,
) {
    if let Some(prev) = window_frame.children.get(parent)
        && prev.as_ref() == children
    {
        return;
    }
    window_frame
        .staging_mut()
        .children
        .insert(parent, Arc::<[NodeId]>::from(children));
    if let Some(work) = construction {
        let elements = u64::try_from(children.len()).unwrap_or(u64::MAX);
        work.child_slice_constructions = work.child_slice_constructions.saturating_add(1);
        work.child_slice_elements = work.child_slice_elements.saturating_add(elements);
        work.child_slice_payload_bytes = work
            .child_slice_payload_bytes
            .saturating_add(elements.saturating_mul(size_of::<NodeId>() as u64));
    }
}

pub(crate) fn children_for_node_in_window_frame(
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
) -> Vec<NodeId> {
    with_window_frame(app, window, |window_frame| {
        window_frame
            .and_then(|w| w.children.get(node))
            .map(|children| children.as_ref().to_vec())
            .unwrap_or_default()
    })
}

pub(crate) fn node_contains_in_window_frame(
    app: &mut Application,
    window: AppWindowId,
    root: NodeId,
    needle: NodeId,
) -> bool {
    if root == needle {
        return true;
    }

    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let children = children_for_node_in_window_frame(app, window, node);
        for child in children {
            if child == needle {
                return true;
            }
            stack.push(child);
        }
    }

    false
}

fn finish_declarative_window_snapshot_commit_after_root_render(
    ui: &mut UiTree,
    app: &mut Application,
    root_node: NodeId,
) {
    let root_attached = ui.node_is_attached_to_layer_tree(root_node);

    if ui.layout_active() {
        if root_attached {
            ui.clear_declarative_window_snapshot_commit(root_node);
        } else {
            ui.defer_declarative_window_snapshot_commit(root_node);
        }
        ui.request_post_layout_window_runtime_snapshot_refine();
        return;
    }

    if root_attached {
        ui.clear_declarative_window_snapshot_commit(root_node);
        ui.publish_window_runtime_snapshots(app);
    } else {
        ui.defer_declarative_window_snapshot_commit(root_node);
    }
}

/// Render a declarative element tree into an existing `UiTree` root.
///
/// Call this once per frame *before* `layout_all`/`paint_all`, for the relevant window.
///
/// If a mechanism widget invokes this during an active layout pass (for example nested cached
/// panel content), window-level runtime snapshots are deferred until the post-layout refine step
/// to avoid re-entering widget borrows from command/input snapshot publication.
pub fn render_root<I>(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut dyn fret_core::UiServices,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    render: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> NodeId
where
    I: IntoIterator<Item = AnyElement>,
{
    let frame_id = app.frame_id();
    #[cfg(debug_assertions)]
    ui.debug_note_declarative_render_root_called(frame_id);
    let focused = ui.focus();
    ui.begin_debug_frame_if_needed(frame_id);

    // Prepare per-window element runtime state up-front so render code can observe last-frame
    // geometry via `ElementContext::last_bounds_for_element` (e.g. measured-height motion).
    app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, _app| {
        runtime.prepare_window_for_frame(window, frame_id);
        let window_state = runtime.for_window_mut(window);
        window_state.record_committed_viewport_bounds(bounds);
        if let Some(svc) = _app.global::<fret_core::window::WindowMetricsService>() {
            let scale_factor = svc.scale_factor(window).unwrap_or(1.0);
            window_state.record_committed_scale_factor(scale_factor);

            if svc.prefers_reduced_motion_is_known(window) {
                window_state
                    .set_committed_prefers_reduced_motion(svc.prefers_reduced_motion(window));
            }
            if svc.text_scale_factor_is_known(window) {
                window_state.set_committed_text_scale_factor(svc.text_scale_factor(window));
            }
            if svc.prefers_reduced_transparency_is_known(window) {
                window_state.set_committed_prefers_reduced_transparency(
                    svc.prefers_reduced_transparency(window),
                );
            }
            if svc.accent_color_is_known(window) {
                window_state.set_committed_accent_color(svc.accent_color(window));
            }
            if svc.color_scheme_is_known(window) {
                window_state.set_committed_color_scheme(svc.color_scheme(window));
            }
            if svc.contrast_preference_is_known(window) {
                window_state.set_committed_contrast_preference(svc.contrast_preference(window));
            }
            if svc.forced_colors_mode_is_known(window) {
                window_state.set_committed_forced_colors_mode(svc.forced_colors_mode(window));
            }
            if svc.safe_area_insets_is_known(window) {
                window_state.record_committed_safe_area_insets(svc.safe_area_insets(window));
            }
            if svc.occlusion_insets_is_known(window) {
                window_state.record_committed_occlusion_insets(svc.occlusion_insets(window));
            }
        } else {
            window_state.record_committed_scale_factor(1.0);
        }
    });

    // Out-of-band scroll handle mutations (e.g. deferred scroll-to-item) must be visible to view
    // caching decisions. Apply scroll-handle-driven invalidations before running the declarative
    // render closure so cache-hit frames cannot replay stale virtual-surface output.
    ui.invalidate_scroll_handle_bindings_for_changed_handles(
        app,
        crate::layout_pass::LayoutPassKind::Final,
        false,
        false,
    );

    let ui_ref: &UiTree = &*ui;
    let children: Vec<AnyElement> =
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, app| {
            runtime.prepare_window_for_frame(window, frame_id);
            let mut should_reuse_view_cache =
                |node: NodeId| ui_ref.should_reuse_view_cache_node(node);
            let mut cx = crate::elements::ElementContext::new_for_root_name(
                app, runtime, window, bounds, root_name,
            );
            cx.set_view_cache_should_reuse(&mut should_reuse_view_cache);
            cx.sync_focused_element_from_focused_node(focused);
            cx.layer_interaction_clear_on_request();
            cx.layer_interaction_clear_on_pointer_move();
            let built = render(&mut cx);
            let children = cx.collect_children(built);
            validate_element_tree_unique_ids_or_log(
                window, root_name, frame_id, &*runtime, &children,
            );
            children
        });

    let root_node =
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, app| {
            runtime.prepare_window_for_frame(window, frame_id);
            let node_gc_lag_frames = runtime.node_gc_lag_frames();
            let cutoff = frame_id.0.saturating_sub(node_gc_lag_frames);

            let window_state = runtime.for_window_mut(window);
            let root_id = crate::elements::global_root(window, root_name);
            let mut scroll_bindings: Vec<crate::declarative::frame::ScrollHandleBinding> =
                Vec::new();
            let theme = crate::Theme::global(&*app).snapshot();
            let accessibility_hook_kinds = AccessibilityHookKinds::from_app(&*app);
            let root_record = ElementRecord::new(root_id, KernelElementKind::Stack);

            let seeded_root = window_state.node_entry(root_id).map(|e| e.node);
            let root_node = ui
                .resolve_reusable_node_for_element_seeded(root_id, seeded_root)
                .unwrap_or_else(|| {
                    let node = ui.create_element_node(root_record);
                    window_state.set_node_entry(
                        root_id,
                        NodeEntry {
                            node,
                            last_seen_frame: frame_id,
                            root: root_id,
                        },
                    );
                    node
                });
            ui.set_node_element_record(root_node, root_record);

            window_state.set_node_entry(
                root_id,
                NodeEntry {
                    node: root_node,
                    last_seen_frame: frame_id,
                    root: root_id,
                },
            );

            // Declarative GC walks from the current layer roots. On the first frame, the base layer is
            // typically registered by the app after `render_root` returns (e.g. `ui.set_root(root_node)`),
            // which is too late for the GC pass below unless we install the base root here first.
            //
            // However, `render_root` is also used for non-base roots (e.g. overlay helper roots). Do not
            // steal the base layer if it is already installed.
            if ui.node_layer(root_node).is_none() && ui.base_root().is_none() {
                ui.set_root(root_node);
            }

            let mut pending_invalidations = ui.take_scratch_pending_invalidations();
            pending_invalidations.clear();
            app.with_global_mut_untracked(ElementFrame::default, |frame, _app| {
                let window_frame = frame.windows.entry(window).or_default();
                prepare_window_frame_for_frame(window_frame, frame_id);

                let mut root_stack = crate::element::StackProps::default();
                root_stack.layout.size.width = crate::element::Length::Fill;
                root_stack.layout.size.height = crate::element::Length::Fill;
                let inserted = window_frame
                    .staging_mut()
                    .instances
                    .insert(
                        root_node,
                        FrameElementRecord {
                            element: root_id,
                            instance: ElementInstance::Stack(root_stack),
                            inherited_foreground: None,
                            inherited_text_style: None,
                            semantics_decoration: None,
                            key_context: None,
                            layout_direction: fret_core::LayoutDirection::default(),
                        },
                    )
                    .is_none();
                ui.set_node_paint_passthrough(
                    root_node,
                    Some(crate::tree::NodePaintPassthrough {
                        paint_children: true,
                        clip: false,
                        clip_corner_radii: None,
                        foreground: None,
                    }),
                );

                let mut mounted_children: Vec<NodeId> = Vec::with_capacity(children.len());
                let mut children = children;
                for child in children.drain(..) {
                    mounted_children.push(mount_element(
                        ui,
                        window,
                        root_id,
                        frame_id,
                        window_state,
                        accessibility_hook_kinds,
                        window_frame,
                        child,
                        None,
                        1.0,
                        &theme,
                        &mut scroll_bindings,
                        &mut pending_invalidations,
                        None,
                    ));
                }
                ui.set_children(root_node, mounted_children);
                sync_window_frame_children(
                    window_frame,
                    root_node,
                    ui.children_ref(root_node),
                    None,
                );
                if inserted {
                    window_frame.staging_mut().revision = window_frame.revision.saturating_add(1);
                }
                let retained_virtual_lists = window_state.take_retained_virtual_list_reconciles();
                if !retained_virtual_lists.is_empty() {
                    reconcile_retained_virtual_list_hosts(
                        ui,
                        _app,
                        window,
                        bounds,
                        root_id,
                        frame_id,
                        window_state,
                        window_frame,
                        &theme,
                        &mut scroll_bindings,
                        &mut pending_invalidations,
                        retained_virtual_lists,
                    );
                }
            });

            // Retained parent pointers are now a shadow oracle during mount. Normal cache-root and
            // layer queries use child-edge topology; U5 must not repair retained parents here.
            if ui.view_cache_enabled() {
                let would_repair = ui.parent_pointers_would_repair_from_layer_roots();
                ui.debug_record_parent_pointer_would_repair(would_repair);
            }

            apply_pending_invalidations(ui, &mut pending_invalidations);
            ui.restore_scratch_pending_invalidations(pending_invalidations);

            if ui.view_cache_enabled() {
                ui.propagate_auto_sized_view_cache_root_invalidations();
            }

            for element in window_state.take_notify_for_animation_frame() {
                let seeded = window_state.node_entry(element).map(|e| e.node);
                if let Some(node) =
                    ui.resolve_live_attached_node_for_element_seeded(element, seeded)
                {
                    ui.invalidate_with_source_and_detail(
                        node,
                        Invalidation::Paint,
                        UiDebugInvalidationSource::Notify,
                        UiDebugInvalidationDetail::AnimationFrameRequest,
                    );
                }
            }

            crate::declarative::frame::register_scroll_handle_bindings_batch(
                app,
                window,
                frame_id,
                scroll_bindings,
            );

            // Record the root's coordinate space for placement/collision logic (anchored overlays).
            window_state.set_root_bounds(root_id, bounds);

            let mut keep_alive_view_cache_elements: HashSet<GlobalElementId>;
            let keep_alive_view_cache_elements_from_scratch: bool;
            if keep_alive_view_cache_scratch_disabled() {
                keep_alive_view_cache_elements = HashSet::new();
                keep_alive_view_cache_elements_from_scratch = false;
                let mut visited_roots: HashSet<GlobalElementId> = HashSet::new();
                let mut stack: Vec<GlobalElementId> = Vec::new();
                collect_keep_alive_view_cache_elements_in_place(
                    ui,
                    window_state,
                    &mut keep_alive_view_cache_elements,
                    &mut visited_roots,
                    &mut stack,
                );
            } else {
                keep_alive_view_cache_elements =
                    window_state.take_scratch_view_cache_keep_alive_elements();
                keep_alive_view_cache_elements_from_scratch = true;
                {
                    let mut visited_roots =
                        window_state.take_scratch_view_cache_keep_alive_visited_roots();
                    let mut stack = window_state.take_scratch_view_cache_keep_alive_stack();
                    collect_keep_alive_view_cache_elements_in_place(
                        ui,
                        window_state,
                        &mut keep_alive_view_cache_elements,
                        &mut visited_roots,
                        &mut stack,
                    );
                    window_state.restore_scratch_view_cache_keep_alive_visited_roots(visited_roots);
                    window_state.restore_scratch_view_cache_keep_alive_stack(stack);
                }
            }

            // Node GC is keyed off `last_seen_frame`. Cache-hit frames can legitimately skip
            // re-mounting cached subtrees, so view-cache reuse must keep the retained subtree alive
            // via build-time recorded membership (ADR 0176), not by scanning retained subtrees.
            //
            // We only sweep nodes that are both stale and unreachable from the window's liveness
            // roots:
            // - layer roots (base + overlays),
            // - view-cache reuse roots, and
            // - retained windowed-surface keep-alive roots (ADR 0177),
            // - recorded view-cache subtree memberships (to tolerate temporarily-incomplete child
            //   edges on cache-hit frames).
            //
            // Note: retained parent storage can transiently drift under fearless refactors (e.g.
            // when reusing cached subtrees), so child-edge reachability from liveness roots is the
            // authoritative predicate for GC.
            let liveness_roots = ui.all_layer_roots();
            let keep_alive_roots = collect_live_retained_keep_alive_roots(ui, window_state);
            with_window_frame(app, window, |window_frame| {
                let Some(window_frame) = window_frame else {
                    return;
                };
                for &keep_alive_root in &keep_alive_roots {
                    inherit_cached_products_for_existing_subtree(
                        ui,
                        window_state,
                        window_frame,
                        keep_alive_root,
                        frame_id,
                        root_id,
                        true,
                    );
                }
            });
            let mut stale: Vec<StaleNodeRecord> = Vec::new();
            let mut reachable_from_layers = ui.take_scratch_gc_reachable_from_layers();
            reachable_from_layers.clear();
            let mut reachable_from_layers_computed = false;
            let view_cache_has_reuse_roots = window_state.view_cache_reuse_roots().next().is_some();
            let mut reachable_from_view_cache_roots =
                ui.take_scratch_gc_reachable_from_view_cache_roots();
            reachable_from_view_cache_roots.clear();
            let mut reachable_from_view_cache_roots_active = false;
            let mut gc_stack = ui.take_scratch_gc_stack();
            gc_stack.clear();

            if view_cache_has_reuse_roots {
                let view_cache_reuse_roots: Vec<GlobalElementId> =
                    window_state.view_cache_reuse_roots().collect();
                let view_cache_reuse_root_nodes: Vec<NodeId> = view_cache_reuse_roots
                    .iter()
                    .filter_map(|root| {
                        let seeded = window_state.node_entry(*root).map(|e| e.node);
                        ui.resolve_live_attached_node_for_element_seeded(*root, seeded)
                    })
                    .collect();

                if !view_cache_reuse_root_nodes.is_empty() {
                    with_window_frame(app, window, |window_frame| {
                        collect_reachable_nodes_for_gc_in_place(
                            ui,
                            window_frame,
                            view_cache_reuse_root_nodes.iter().copied(),
                            &mut reachable_from_view_cache_roots,
                            &mut gc_stack,
                        );
                    });
                }

                // Also treat recorded view-cache subtree memberships as authoritative reachability,
                // so cache hits can keep subtrees alive even when child edges are temporarily
                // incomplete (ADR 0176).
                for root in view_cache_reuse_roots {
                    if let Some(elements) = window_state.view_cache_elements_for_root(root) {
                        for &element in elements {
                            let seeded = window_state.node_entry(element).map(|entry| entry.node);
                            if let Some(node) =
                                ui.resolve_live_attached_node_for_element_seeded(element, seeded)
                            {
                                reachable_from_view_cache_roots.insert(node);
                            }
                        }
                    }
                }
                ui.debug_record_gc_view_cache_reachability_nodes(
                    reachable_from_view_cache_roots.len().min(u64::MAX as usize) as u64,
                );
                reachable_from_view_cache_roots_active = true;
            }
            window_state.retain_nodes(|id, entry| {
                let mut decision = gc_node_retention_decision(
                    *id,
                    entry.node,
                    &mut entry.last_seen_frame,
                    entry.root,
                    root_id,
                    frame_id,
                    cutoff,
                    &keep_alive_view_cache_elements,
                    reachable_from_layers_computed.then_some(&reachable_from_layers),
                    reachable_from_view_cache_roots_active,
                    &reachable_from_view_cache_roots,
                );
                if matches!(decision, GcNodeRetentionDecision::NeedLayerReachability) {
                    with_window_frame(app, window, |window_frame| {
                        if liveness_roots.is_empty() {
                            collect_reachable_nodes_for_gc_in_place(
                                ui,
                                window_frame,
                                std::iter::once(root_node).chain(keep_alive_roots.iter().copied()),
                                &mut reachable_from_layers,
                                &mut gc_stack,
                            );
                        } else {
                            collect_reachable_nodes_for_gc_in_place(
                                ui,
                                window_frame,
                                liveness_roots
                                    .iter()
                                    .copied()
                                    .chain(keep_alive_roots.iter().copied()),
                                &mut reachable_from_layers,
                                &mut gc_stack,
                            )
                        }
                    });
                    ui.debug_record_gc_layer_reachability_nodes(
                        reachable_from_layers.len().min(u64::MAX as usize) as u64,
                    );
                    reachable_from_layers_computed = true;
                    decision = gc_node_retention_decision(
                        *id,
                        entry.node,
                        &mut entry.last_seen_frame,
                        entry.root,
                        root_id,
                        frame_id,
                        cutoff,
                        &keep_alive_view_cache_elements,
                        Some(&reachable_from_layers),
                        reachable_from_view_cache_roots_active,
                        &reachable_from_view_cache_roots,
                    );
                }
                if matches!(decision, GcNodeRetentionDecision::Keep) {
                    return true;
                }
                stale.push(StaleNodeRecord {
                    node: entry.node,
                    element: *id,
                    #[cfg(feature = "diagnostics")]
                    element_root: entry.root,
                });
                false
            });

            ui.debug_record_gc_stale_candidates(stale.len().min(u32::MAX as usize) as u32);
            for record in &stale {
                window_state.forget_view_cache_subtree_elements(record.element);
            }

            for record in stale {
                let node = record.node;
                #[cfg(feature = "diagnostics")]
                if let Some(ctx) = with_window_frame(app, window, |window_frame| {
                    let window_frame = window_frame?;
                    let parent = ui.node_parent_in_layer_tree(node);
                    let parent_frame_children = parent.and_then(|p| window_frame.children.get(p));
                    let root_reachable_from_layer_roots =
                        reachable_from_layers_computed && reachable_from_layers.contains(&node);
                    let root_reachable_from_view_cache_roots =
                        reachable_from_view_cache_roots_active
                            .then(|| reachable_from_view_cache_roots.contains(&node));
                    let view_cache_reuse_roots: Vec<GlobalElementId> =
                        window_state.view_cache_reuse_roots().collect();
                    let liveness_layer_roots_len =
                        liveness_roots.len().min(u32::MAX as usize) as u32;
                    let view_cache_reuse_roots_len =
                        view_cache_reuse_roots.len().min(u32::MAX as usize) as u32;
                    let view_cache_reuse_root_nodes_len = view_cache_reuse_roots
                        .iter()
                        .filter(|root| window_state.node_entry(**root).is_some())
                        .count()
                        .min(u32::MAX as usize)
                        as u32;
                    let mut path_edge_frame_contains_child: [u8; 16] = [2u8; 16];
                    let mut path_edge_len: u8 = 0;
                    let mut current = Some(node);
                    while let Some(child) = current {
                        let Some(parent) = ui.node_parent_in_layer_tree(child) else {
                            break;
                        };
                        if (path_edge_len as usize) >= path_edge_frame_contains_child.len() {
                            break;
                        }
                        let contains = window_frame
                            .children
                            .get(parent)
                            .map(|children| children.contains(&child));
                        path_edge_frame_contains_child[path_edge_len as usize] = match contains {
                            Some(true) => 1,
                            Some(false) => 0,
                            None => 2,
                        };
                        path_edge_len = path_edge_len.saturating_add(1);
                        current = Some(parent);
                    }
                    Some(crate::tree::UiDebugRemoveSubtreeFrameContext {
                        parent_frame_children_len: parent_frame_children
                            .map(|v| v.len().min(u32::MAX as usize) as u32),
                        parent_frame_children_contains_root: parent_frame_children
                            .map(|v| v.contains(&node)),
                        root_frame_instance_present: window_frame.instances.contains_key(node),
                        root_frame_children_len: window_frame
                            .children
                            .get(node)
                            .map(|v| v.len().min(u32::MAX as usize) as u32),
                        root_reachable_from_layer_roots,
                        root_reachable_from_view_cache_roots,
                        liveness_layer_roots_len,
                        view_cache_reuse_roots_len,
                        view_cache_reuse_root_nodes_len,
                        trigger_element: Some(record.element),
                        trigger_element_root: Some(record.element_root),
                        trigger_element_in_view_cache_keep_alive: Some(
                            keep_alive_view_cache_elements.contains(&record.element),
                        ),
                        trigger_element_listed_under_reuse_root: window_state
                            .view_cache_reuse_roots()
                            .find(|&root| {
                                window_state
                                    .view_cache_elements_for_root(root)
                                    .is_some_and(|elements| elements.contains(&record.element))
                            }),
                        path_edge_len,
                        path_edge_frame_contains_child,
                    })
                }) {
                    ui.debug_set_remove_subtree_frame_context(node, ctx);
                }

                let removed = ui.remove_subtree(services, node);
                ui.debug_record_gc_stale_removed(removed.len().min(u32::MAX as usize) as u32);
                app.with_global_mut_untracked(ElementFrame::default, |frame, _app| {
                    let window_frame = frame.windows.entry(window).or_default();
                    let any_removed = !removed.is_empty();
                    for removed in removed {
                        window_frame.staging_mut().instances.remove(removed);
                        window_frame.staging_mut().children.remove(removed);
                        window_frame
                            .staging_mut()
                            .accessibility_hook_stamps
                            .remove(removed);
                    }
                    if any_removed {
                        window_frame.staging_mut().revision =
                            window_frame.revision.saturating_add(1);
                    }
                });
            }

            reachable_from_layers.clear();
            reachable_from_view_cache_roots.clear();
            gc_stack.clear();
            ui.restore_scratch_gc_reachable_from_layers(reachable_from_layers);
            ui.restore_scratch_gc_reachable_from_view_cache_roots(reachable_from_view_cache_roots);
            ui.restore_scratch_gc_stack(gc_stack);

            if keep_alive_view_cache_elements_from_scratch {
                keep_alive_view_cache_elements.clear();
                window_state
                    .restore_scratch_view_cache_keep_alive_elements(keep_alive_view_cache_elements);
            }

            if window_state.wants_continuous_frames() {
                app.push_effect(Effect::RequestAnimationFrame(window));
            }

            root_node
        });
    finish_declarative_window_snapshot_commit_after_root_render(ui, app, root_node);
    root_node
}

/// Render a declarative element tree into a full-window, input-transparent overlay root.
///
/// The root handles:
/// - Escape dismissal (bubbling from any focused descendant).
/// - Outside-press dismissal via the runtime outside-press observer pass (ADR 0069).
///
/// Notes:
/// - If the returned root is already attached to a parent or layer, this helper finishes the
///   authoritative window-snapshot commit before returning.
/// - If the root is still detached (for example, it will be attached later via
///   `push_overlay_root(...)` or `set_children(...)`), the window-snapshot commit is deferred.
///   Call `UiTree::commit_pending_declarative_window_runtime_snapshots(...)` after attachment when
///   same-frame window-level consumers must observe the rebuilt root immediately.
#[allow(clippy::too_many_arguments)]
pub fn render_layer_interaction_root_with_hooks<I>(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut dyn fret_core::UiServices,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    render: impl FnOnce(&mut ElementContext<'_>) -> I,
) -> NodeId
where
    I: IntoIterator<Item = AnyElement>,
{
    render_layer_interaction_root_impl(ui, app, services, window, bounds, root_name, render)
}

#[allow(clippy::too_many_arguments)]
fn render_layer_interaction_root_impl<F, I>(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut dyn fret_core::UiServices,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    render: F,
) -> NodeId
where
    F: FnOnce(&mut ElementContext<'_>) -> I,
    I: IntoIterator<Item = AnyElement>,
{
    let frame_id = app.frame_id();
    #[cfg(debug_assertions)]
    ui.debug_note_declarative_render_root_called(frame_id);
    let focused = ui.focus();
    ui.begin_debug_frame_if_needed(frame_id);

    // Match `render_root`: apply out-of-band scroll handle invalidations before render so view
    // caching can make a correct reuse decision.
    ui.invalidate_scroll_handle_bindings_for_changed_handles(
        app,
        crate::layout_pass::LayoutPassKind::Final,
        false,
        false,
    );

    let ui_ref: &UiTree = &*ui;
    let children: Vec<AnyElement> =
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, app| {
            runtime.prepare_window_for_frame(window, frame_id);
            let mut should_reuse_view_cache =
                |node: NodeId| ui_ref.should_reuse_view_cache_node(node);
            let mut cx = crate::elements::ElementContext::new_for_root_name(
                app, runtime, window, bounds, root_name,
            );
            cx.set_view_cache_should_reuse(&mut should_reuse_view_cache);
            cx.sync_focused_element_from_focused_node(focused);
            cx.layer_interaction_clear_on_request();
            cx.layer_interaction_clear_on_pointer_move();
            let built = render(&mut cx);
            cx.collect_children(built)
        });

    let root_node =
        app.with_global_mut_untracked(crate::elements::ElementRuntime::new, |runtime, app| {
            runtime.prepare_window_for_frame(window, frame_id);
            let node_gc_lag_frames = runtime.node_gc_lag_frames();
            let cutoff = frame_id.0.saturating_sub(node_gc_lag_frames);

            let window_state = runtime.for_window_mut(window);
            let root_id = crate::elements::global_root(window, root_name);
            let mut scroll_bindings: Vec<crate::declarative::frame::ScrollHandleBinding> =
                Vec::new();
            let accessibility_hook_kinds = AccessibilityHookKinds::from_app(&*app);
            let root_record = ElementRecord::new(root_id, KernelElementKind::LayerInteractionRoot);

            let seeded_root = window_state.node_entry(root_id).map(|e| e.node);
            let root_node = ui
                .resolve_reusable_node_for_element_seeded(root_id, seeded_root)
                .unwrap_or_else(|| {
                    let node = ui.create_element_node(root_record);
                    window_state.set_node_entry(
                        root_id,
                        NodeEntry {
                            node,
                            last_seen_frame: frame_id,
                            root: root_id,
                        },
                    );
                    node
                });
            ui.set_node_element_record(root_node, root_record);

            window_state.set_node_entry(
                root_id,
                NodeEntry {
                    node: root_node,
                    last_seen_frame: frame_id,
                    root: root_id,
                },
            );

            let mut pending_invalidations = ui.take_scratch_pending_invalidations();
            pending_invalidations.clear();
            app.with_global_mut_untracked(ElementFrame::default, |frame, _app| {
                let window_frame = frame.windows.entry(window).or_default();
                prepare_window_frame_for_frame(window_frame, frame_id);
                let theme = crate::Theme::global(&*_app).snapshot();

                let inserted = window_frame
                    .staging_mut()
                    .instances
                    .insert(
                        root_node,
                        FrameElementRecord {
                            element: root_id,
                            instance: ElementInstance::LayerInteractionRoot(
                                LayerInteractionRootProps::default(),
                            ),
                            inherited_foreground: None,
                            inherited_text_style: None,
                            semantics_decoration: None,
                            key_context: None,
                            layout_direction: fret_core::LayoutDirection::default(),
                        },
                    )
                    .is_none();
                ui.set_node_paint_passthrough(
                    root_node,
                    Some(crate::tree::NodePaintPassthrough {
                        paint_children: true,
                        clip: false,
                        clip_corner_radii: None,
                        foreground: None,
                    }),
                );
                if inserted {
                    window_frame.staging_mut().revision = window_frame.revision.saturating_add(1);
                }

                let mut mounted_children: Vec<NodeId> = Vec::with_capacity(children.len());
                let mut children = children;
                for child in children.drain(..) {
                    mounted_children.push(mount_element(
                        ui,
                        window,
                        root_id,
                        frame_id,
                        window_state,
                        accessibility_hook_kinds,
                        window_frame,
                        child,
                        None,
                        1.0,
                        &theme,
                        &mut scroll_bindings,
                        &mut pending_invalidations,
                        None,
                    ));
                }
                ui.set_children(root_node, mounted_children);
            });

            if ui.view_cache_enabled() {
                let would_repair = ui.parent_pointers_would_repair_from_layer_roots();
                ui.debug_record_parent_pointer_would_repair(would_repair);
            }

            apply_pending_invalidations(ui, &mut pending_invalidations);
            ui.restore_scratch_pending_invalidations(pending_invalidations);

            crate::declarative::frame::register_scroll_handle_bindings_batch(
                app,
                window,
                frame_id,
                scroll_bindings,
            );

            // Record the root's coordinate space for placement/collision logic (anchored overlays).
            window_state.set_root_bounds(root_id, bounds);

            let mut keep_alive_view_cache_elements: HashSet<GlobalElementId>;
            let keep_alive_view_cache_elements_from_scratch: bool;
            if keep_alive_view_cache_scratch_disabled() {
                keep_alive_view_cache_elements = HashSet::new();
                keep_alive_view_cache_elements_from_scratch = false;
                let mut visited_roots: HashSet<GlobalElementId> = HashSet::new();
                let mut stack: Vec<GlobalElementId> = Vec::new();
                collect_keep_alive_view_cache_elements_in_place(
                    ui,
                    window_state,
                    &mut keep_alive_view_cache_elements,
                    &mut visited_roots,
                    &mut stack,
                );
            } else {
                keep_alive_view_cache_elements =
                    window_state.take_scratch_view_cache_keep_alive_elements();
                keep_alive_view_cache_elements_from_scratch = true;
                {
                    let mut visited_roots =
                        window_state.take_scratch_view_cache_keep_alive_visited_roots();
                    let mut stack = window_state.take_scratch_view_cache_keep_alive_stack();
                    collect_keep_alive_view_cache_elements_in_place(
                        ui,
                        window_state,
                        &mut keep_alive_view_cache_elements,
                        &mut visited_roots,
                        &mut stack,
                    );
                    window_state.restore_scratch_view_cache_keep_alive_visited_roots(visited_roots);
                    window_state.restore_scratch_view_cache_keep_alive_stack(stack);
                }
            }

            // See `render_root`: cache-hit frames can skip re-mounting cached subtrees, so retained
            // liveness comes from build-time recorded membership rather than retained subtree scans.
            let liveness_roots = ui.all_layer_roots();
            let keep_alive_roots = collect_live_retained_keep_alive_roots(ui, window_state);
            with_window_frame(app, window, |window_frame| {
                let Some(window_frame) = window_frame else {
                    return;
                };
                for &keep_alive_root in &keep_alive_roots {
                    inherit_cached_products_for_existing_subtree(
                        ui,
                        window_state,
                        window_frame,
                        keep_alive_root,
                        frame_id,
                        root_id,
                        true,
                    );
                }
            });
            let mut stale: Vec<StaleNodeRecord> = Vec::new();
            let mut reachable_from_layers = ui.take_scratch_gc_reachable_from_layers();
            reachable_from_layers.clear();
            let mut reachable_from_layers_computed = false;
            let view_cache_has_reuse_roots = window_state.view_cache_reuse_roots().next().is_some();
            let mut reachable_from_view_cache_roots =
                ui.take_scratch_gc_reachable_from_view_cache_roots();
            reachable_from_view_cache_roots.clear();
            let mut reachable_from_view_cache_roots_active = false;
            let mut gc_stack = ui.take_scratch_gc_stack();
            gc_stack.clear();

            if view_cache_has_reuse_roots {
                let view_cache_reuse_roots: Vec<GlobalElementId> =
                    window_state.view_cache_reuse_roots().collect();
                let view_cache_reuse_root_nodes: Vec<NodeId> = view_cache_reuse_roots
                    .iter()
                    .filter_map(|root| {
                        let seeded = window_state.node_entry(*root).map(|e| e.node);
                        ui.resolve_live_attached_node_for_element_seeded(*root, seeded)
                    })
                    .collect();

                if !view_cache_reuse_root_nodes.is_empty() {
                    with_window_frame(app, window, |window_frame| {
                        collect_reachable_nodes_for_gc_in_place(
                            ui,
                            window_frame,
                            view_cache_reuse_root_nodes.iter().copied(),
                            &mut reachable_from_view_cache_roots,
                            &mut gc_stack,
                        );
                    });
                }

                for root in view_cache_reuse_roots {
                    if let Some(elements) = window_state.view_cache_elements_for_root(root) {
                        for &element in elements {
                            let seeded = window_state.node_entry(element).map(|entry| entry.node);
                            if let Some(node) =
                                ui.resolve_live_attached_node_for_element_seeded(element, seeded)
                            {
                                reachable_from_view_cache_roots.insert(node);
                            }
                        }
                    }
                }

                ui.debug_record_gc_view_cache_reachability_nodes(
                    reachable_from_view_cache_roots.len().min(u64::MAX as usize) as u64,
                );
                reachable_from_view_cache_roots_active = true;
            }
            window_state.retain_nodes(|id, entry| {
                let mut decision = gc_node_retention_decision(
                    *id,
                    entry.node,
                    &mut entry.last_seen_frame,
                    entry.root,
                    root_id,
                    frame_id,
                    cutoff,
                    &keep_alive_view_cache_elements,
                    reachable_from_layers_computed.then_some(&reachable_from_layers),
                    reachable_from_view_cache_roots_active,
                    &reachable_from_view_cache_roots,
                );
                if matches!(decision, GcNodeRetentionDecision::NeedLayerReachability) {
                    with_window_frame(app, window, |window_frame| {
                        if liveness_roots.is_empty() {
                            collect_reachable_nodes_for_gc_in_place(
                                ui,
                                window_frame,
                                std::iter::once(root_node).chain(keep_alive_roots.iter().copied()),
                                &mut reachable_from_layers,
                                &mut gc_stack,
                            );
                        } else {
                            collect_reachable_nodes_for_gc_in_place(
                                ui,
                                window_frame,
                                liveness_roots
                                    .iter()
                                    .copied()
                                    .chain(keep_alive_roots.iter().copied()),
                                &mut reachable_from_layers,
                                &mut gc_stack,
                            )
                        }
                    });
                    ui.debug_record_gc_layer_reachability_nodes(
                        reachable_from_layers.len().min(u64::MAX as usize) as u64,
                    );
                    reachable_from_layers_computed = true;
                    decision = gc_node_retention_decision(
                        *id,
                        entry.node,
                        &mut entry.last_seen_frame,
                        entry.root,
                        root_id,
                        frame_id,
                        cutoff,
                        &keep_alive_view_cache_elements,
                        Some(&reachable_from_layers),
                        reachable_from_view_cache_roots_active,
                        &reachable_from_view_cache_roots,
                    );
                }
                if matches!(decision, GcNodeRetentionDecision::Keep) {
                    return true;
                }
                stale.push(StaleNodeRecord {
                    node: entry.node,
                    element: *id,
                    #[cfg(feature = "diagnostics")]
                    element_root: entry.root,
                });
                false
            });

            ui.debug_record_gc_stale_candidates(stale.len().min(u32::MAX as usize) as u32);
            for record in &stale {
                window_state.forget_view_cache_subtree_elements(record.element);
            }

            for record in stale {
                let node = record.node;
                #[cfg(feature = "diagnostics")]
                if let Some(ctx) = with_window_frame(app, window, |window_frame| {
                    let window_frame = window_frame?;
                    let parent = ui.node_parent_in_layer_tree(node);
                    let parent_frame_children = parent.and_then(|p| window_frame.children.get(p));
                    let root_reachable_from_layer_roots =
                        reachable_from_layers_computed && reachable_from_layers.contains(&node);
                    let root_reachable_from_view_cache_roots =
                        reachable_from_view_cache_roots_active
                            .then(|| reachable_from_view_cache_roots.contains(&node));
                    let view_cache_reuse_roots: Vec<GlobalElementId> =
                        window_state.view_cache_reuse_roots().collect();
                    let liveness_layer_roots_len =
                        liveness_roots.len().min(u32::MAX as usize) as u32;
                    let view_cache_reuse_roots_len =
                        view_cache_reuse_roots.len().min(u32::MAX as usize) as u32;
                    let view_cache_reuse_root_nodes_len = view_cache_reuse_roots
                        .iter()
                        .filter(|root| window_state.node_entry(**root).is_some())
                        .count()
                        .min(u32::MAX as usize)
                        as u32;
                    let mut path_edge_frame_contains_child: [u8; 16] = [2u8; 16];
                    let mut path_edge_len: u8 = 0;
                    let mut current = Some(node);
                    while let Some(child) = current {
                        let Some(parent) = ui.node_parent_in_layer_tree(child) else {
                            break;
                        };
                        if (path_edge_len as usize) >= path_edge_frame_contains_child.len() {
                            break;
                        }
                        let contains = window_frame
                            .children
                            .get(parent)
                            .map(|children| children.contains(&child));
                        path_edge_frame_contains_child[path_edge_len as usize] = match contains {
                            Some(true) => 1,
                            Some(false) => 0,
                            None => 2,
                        };
                        path_edge_len = path_edge_len.saturating_add(1);
                        current = Some(parent);
                    }
                    Some(crate::tree::UiDebugRemoveSubtreeFrameContext {
                        parent_frame_children_len: parent_frame_children
                            .map(|v| v.len().min(u32::MAX as usize) as u32),
                        parent_frame_children_contains_root: parent_frame_children
                            .map(|v| v.contains(&node)),
                        root_frame_instance_present: window_frame.instances.contains_key(node),
                        root_frame_children_len: window_frame
                            .children
                            .get(node)
                            .map(|v| v.len().min(u32::MAX as usize) as u32),
                        root_reachable_from_layer_roots,
                        root_reachable_from_view_cache_roots,
                        liveness_layer_roots_len,
                        view_cache_reuse_roots_len,
                        view_cache_reuse_root_nodes_len,
                        trigger_element: Some(record.element),
                        trigger_element_root: Some(record.element_root),
                        trigger_element_in_view_cache_keep_alive: Some(
                            keep_alive_view_cache_elements.contains(&record.element),
                        ),
                        trigger_element_listed_under_reuse_root: window_state
                            .view_cache_reuse_roots()
                            .find(|&root| {
                                window_state
                                    .view_cache_elements_for_root(root)
                                    .is_some_and(|elements| elements.contains(&record.element))
                            }),
                        path_edge_len,
                        path_edge_frame_contains_child,
                    })
                }) {
                    ui.debug_set_remove_subtree_frame_context(node, ctx);
                }

                let removed = ui.remove_subtree(services, node);
                ui.debug_record_gc_stale_removed(removed.len().min(u32::MAX as usize) as u32);
                app.with_global_mut_untracked(ElementFrame::default, |frame, _app| {
                    let window_frame = frame.windows.entry(window).or_default();
                    let any_removed = !removed.is_empty();
                    for removed in removed {
                        window_frame.staging_mut().instances.remove(removed);
                        window_frame.staging_mut().children.remove(removed);
                        window_frame
                            .staging_mut()
                            .accessibility_hook_stamps
                            .remove(removed);
                    }
                    if any_removed {
                        window_frame.staging_mut().revision =
                            window_frame.revision.saturating_add(1);
                    }
                });
            }

            reachable_from_layers.clear();
            reachable_from_view_cache_roots.clear();
            gc_stack.clear();
            ui.restore_scratch_gc_reachable_from_layers(reachable_from_layers);
            ui.restore_scratch_gc_reachable_from_view_cache_roots(reachable_from_view_cache_roots);
            ui.restore_scratch_gc_stack(gc_stack);

            if keep_alive_view_cache_elements_from_scratch {
                keep_alive_view_cache_elements.clear();
                window_state
                    .restore_scratch_view_cache_keep_alive_elements(keep_alive_view_cache_elements);
            }

            if window_state.wants_continuous_frames() {
                app.push_effect(Effect::RequestAnimationFrame(window));
            }

            root_node
        });
    finish_declarative_window_snapshot_commit_after_root_render(ui, app, root_node);
    root_node
}

/// A temporary publication mount input; shared descriptions never become authored props again.
pub(crate) enum DetachedMountElement {
    Authored(AnyElement),
    OwnedShell {
        element: AnyElement,
        children: Vec<DetachedMountElement>,
    },
    Shared {
        record: FrameRecordHandle,
        parent: SharedDescriptionParent,
        pending_kernel: bool,
        children: Vec<DetachedMountElement>,
    },
}

/// A temporary data-only proof of the unchanged enclosing description, never retained in a block.
pub(crate) enum SharedDescriptionParent {
    WindowRoot(GlobalElementId),
    Description(FrameRecordHandle),
}

fn validate_detached_description_ids(
    root: GlobalElementId,
    elements: &[DetachedMountElement],
) -> Result<(), DetachedMountIdentityError> {
    let mut seen = HashSet::from([root]);
    let mut stack = elements.iter().rev().collect::<Vec<_>>();
    let mut authored = Vec::new();
    while let Some(element) = stack.pop() {
        match element {
            DetachedMountElement::OwnedShell { element, children } => {
                if !seen.insert(element.id) {
                    return Err(DetachedMountIdentityError {
                        element: element.id,
                    });
                }
                stack.extend(children.iter().rev());
            }
            DetachedMountElement::Authored(element) => {
                authored.push(element);
                while let Some(element) = authored.pop() {
                    if !seen.insert(element.id) {
                        return Err(DetachedMountIdentityError {
                            element: element.id,
                        });
                    }
                    authored.extend(element.children.iter().rev());
                }
            }
            DetachedMountElement::Shared {
                record, children, ..
            } => {
                if !seen.insert(record.element) {
                    return Err(DetachedMountIdentityError {
                        element: record.element,
                    });
                }
                stack.extend(children.iter().rev());
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mount_detached_description_root(
    ui: &mut UiTree,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    frame_id: FrameId,
    window_state: &mut crate::elements::WindowElementState,
    accessibility_hook_kinds: AccessibilityHookKinds,
    window_frame: &mut WindowFrame,
    children: Vec<DetachedMountElement>,
    theme: &crate::ThemeSnapshot,
    construction: Option<&mut crate::publication::WindowUiConstructionWork>,
) -> Result<(NodeId, Vec<crate::declarative::frame::ScrollHandleBinding>), DetachedMountIdentityError>
{
    mount_detached_description_root_with_context(
        ui,
        window,
        bounds,
        root_name,
        frame_id,
        window_state,
        accessibility_hook_kinds,
        window_frame,
        children,
        theme,
        construction,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn mount_detached_description_root_with_context(
    ui: &mut UiTree,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    frame_id: FrameId,
    window_state: &mut crate::elements::WindowElementState,
    accessibility_hook_kinds: AccessibilityHookKinds,
    window_frame: &mut WindowFrame,
    mut children: Vec<DetachedMountElement>,
    theme: &crate::ThemeSnapshot,
    mut construction: Option<&mut crate::publication::WindowUiConstructionWork>,
    inherited_text_style: Option<fret_core::TextStyleRefinement>,
) -> Result<(NodeId, Vec<crate::declarative::frame::ScrollHandleBinding>), DetachedMountIdentityError>
{
    let root_id = crate::elements::global_root(window, root_name);
    validate_detached_description_ids(root_id, &children)?;

    ui.set_window(window);
    ui.begin_debug_frame_if_needed(frame_id);
    prepare_window_frame_for_frame(window_frame, frame_id);

    let root_record = ElementRecord::new(root_id, KernelElementKind::Stack);
    let root_node = ui.create_element_node(root_record);
    if let Some(work) = construction.as_deref_mut() {
        work.node_constructions = work.node_constructions.saturating_add(1);
    }
    window_state.set_node_entry(
        root_id,
        NodeEntry {
            node: root_node,
            last_seen_frame: frame_id,
            root: root_id,
        },
    );
    ui.set_root(root_node);

    let mut root_stack = crate::element::StackProps::default();
    root_stack.layout.size.width = crate::element::Length::Fill;
    root_stack.layout.size.height = crate::element::Length::Fill;
    let replaced = window_frame.staging_mut().instances.insert(
        root_node,
        FrameElementRecord {
            element: root_id,
            instance: ElementInstance::Stack(root_stack),
            inherited_foreground: None,
            inherited_text_style: None,
            semantics_decoration: None,
            key_context: None,
            layout_direction: fret_core::LayoutDirection::default(),
        },
    );
    if let Some(work) = construction.as_deref_mut() {
        work.record_frame_record_write(replaced.is_some());
    }
    debug_assert!(
        replaced.is_none(),
        "a detached root must start from a fresh frame"
    );
    window_frame.staging_mut().revision = window_frame.revision.saturating_add(1);
    ui.set_node_paint_passthrough(
        root_node,
        Some(crate::tree::NodePaintPassthrough {
            paint_children: true,
            clip: false,
            clip_corner_radii: None,
            foreground: None,
        }),
    );

    let mut pending_invalidations = ui.take_scratch_pending_invalidations();
    pending_invalidations.clear();
    let mut scroll_bindings = Vec::new();
    let mut mounted_children = Vec::with_capacity(children.len());
    for child in children.drain(..) {
        mounted_children.push(mount_publication_element(
            ui,
            window,
            root_id,
            frame_id,
            window_state,
            accessibility_hook_kinds,
            window_frame,
            child,
            inherited_text_style.clone(),
            1.0,
            theme,
            &mut scroll_bindings,
            &mut pending_invalidations,
            construction.as_deref_mut(),
            None,
        ));
    }
    ui.set_children(root_node, mounted_children);
    sync_window_frame_children(
        window_frame,
        root_node,
        ui.children_ref(root_node),
        construction,
    );
    apply_pending_invalidations(ui, &mut pending_invalidations);
    ui.restore_scratch_pending_invalidations(pending_invalidations);
    window_state.set_root_bounds(root_id, bounds);

    Ok((root_node, scroll_bindings))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DetachedOverlayRootKind {
    Backdrop,
    Interaction,
}

/// Mount one detached publication-owned overlay root into the candidate layer forest.
#[allow(clippy::too_many_arguments)]
pub(crate) fn mount_detached_overlay_root(
    ui: &mut UiTree,
    window: AppWindowId,
    bounds: Rect,
    root_id: GlobalElementId,
    frame_id: FrameId,
    window_state: &mut crate::elements::WindowElementState,
    accessibility_hook_kinds: AccessibilityHookKinds,
    window_frame: &mut WindowFrame,
    mut children: Vec<AnyElement>,
    theme: &crate::ThemeSnapshot,
    kind: DetachedOverlayRootKind,
    options: crate::tree::OverlayRootOptions,
    wants_outside_press: bool,
    wants_escape_dismiss: bool,
    mut construction: Option<&mut crate::publication::WindowUiConstructionWork>,
) -> Result<
    (
        NodeId,
        crate::tree::UiLayerId,
        Vec<crate::declarative::frame::ScrollHandleBinding>,
    ),
    DetachedMountIdentityError,
> {
    validate_detached_element_tree_ids(root_id, &children)?;

    ui.set_window(window);
    ui.begin_debug_frame_if_needed(frame_id);
    prepare_window_frame_for_frame(window_frame, frame_id);

    let (record_kind, instance) = match kind {
        DetachedOverlayRootKind::Backdrop => (
            KernelElementKind::Stack,
            ElementInstance::Stack(crate::element::StackProps::default()),
        ),
        DetachedOverlayRootKind::Interaction => (
            KernelElementKind::LayerInteractionRoot,
            ElementInstance::LayerInteractionRoot(LayerInteractionRootProps::default()),
        ),
    };
    let root_record = ElementRecord::new(root_id, record_kind);
    let root_node = ui.create_element_node(root_record);
    if let Some(work) = construction.as_deref_mut() {
        work.node_constructions = work.node_constructions.saturating_add(1);
    }
    window_state.set_node_entry(
        root_id,
        NodeEntry {
            node: root_node,
            last_seen_frame: frame_id,
            root: root_id,
        },
    );

    let replaced = window_frame.staging_mut().instances.insert(
        root_node,
        FrameElementRecord {
            element: root_id,
            instance,
            inherited_foreground: None,
            inherited_text_style: None,
            semantics_decoration: None,
            key_context: None,
            layout_direction: fret_core::LayoutDirection::default(),
        },
    );
    debug_assert!(
        replaced.is_none(),
        "a detached overlay root must start from a fresh frame"
    );
    if let Some(work) = construction.as_deref_mut() {
        work.record_frame_record_write(replaced.is_some());
    }
    window_frame.staging_mut().revision = window_frame.revision.saturating_add(1);
    ui.set_node_paint_passthrough(
        root_node,
        Some(crate::tree::NodePaintPassthrough {
            paint_children: true,
            clip: false,
            clip_corner_radii: None,
            foreground: None,
        }),
    );

    let mut pending_invalidations = ui.take_scratch_pending_invalidations();
    pending_invalidations.clear();
    let mut scroll_bindings = Vec::new();
    let mut mounted_children = Vec::with_capacity(children.len());
    for child in children.drain(..) {
        mounted_children.push(mount_element(
            ui,
            window,
            root_id,
            frame_id,
            window_state,
            accessibility_hook_kinds,
            window_frame,
            child,
            None,
            1.0,
            theme,
            &mut scroll_bindings,
            &mut pending_invalidations,
            construction.as_deref_mut(),
        ));
    }
    ui.set_children(root_node, mounted_children);
    sync_window_frame_children(
        window_frame,
        root_node,
        ui.children_ref(root_node),
        construction,
    );
    apply_pending_invalidations(ui, &mut pending_invalidations);
    ui.restore_scratch_pending_invalidations(pending_invalidations);
    window_state.set_root_bounds(root_id, bounds);

    let layer = ui.push_overlay_root_with_options(root_node, options);
    ui.set_layer_wants_pointer_down_outside_events(layer, wants_outside_press);
    ui.set_layer_consume_pointer_down_outside_events(layer, wants_outside_press);
    ui.set_layer_wants_escape_dismiss(layer, wants_escape_dismiss);
    Ok((root_node, layer, scroll_bindings))
}

#[allow(clippy::too_many_arguments)]
fn mount_publication_element(
    ui: &mut UiTree,
    window: AppWindowId,
    root_id: GlobalElementId,
    frame_id: FrameId,
    window_state: &mut crate::elements::WindowElementState,
    accessibility_hook_kinds: AccessibilityHookKinds,
    window_frame: &mut WindowFrame,
    element: DetachedMountElement,
    parent_inherited_text_style: Option<fret_core::TextStyleRefinement>,
    parent_effective_opacity: f32,
    theme: &crate::ThemeSnapshot,
    scroll_bindings: &mut Vec<crate::declarative::frame::ScrollHandleBinding>,
    pending_invalidations: &mut HashMap<NodeId, u8>,
    mut construction: Option<&mut crate::publication::WindowUiConstructionWork>,
    parent_description: Option<&FrameRecordHandle>,
) -> NodeId {
    let (record, parent, pending_kernel, children) = match element {
        DetachedMountElement::Authored(element) => {
            return mount_element(
                ui,
                window,
                root_id,
                frame_id,
                window_state,
                accessibility_hook_kinds,
                window_frame,
                element,
                parent_inherited_text_style,
                parent_effective_opacity,
                theme,
                scroll_bindings,
                pending_invalidations,
                construction,
            );
        }
        DetachedMountElement::OwnedShell { element, children } => {
            return mount_element_with_descriptions(
                ui,
                window,
                root_id,
                frame_id,
                window_state,
                accessibility_hook_kinds,
                window_frame,
                element,
                parent_inherited_text_style,
                parent_effective_opacity,
                theme,
                scroll_bindings,
                pending_invalidations,
                construction,
                Some(children),
            );
        }
        DetachedMountElement::Shared {
            record,
            parent,
            pending_kernel,
            children,
        } => (record, parent, pending_kernel, children),
    };
    assert!(record.is_shared() && record.supports_shared_description());
    assert!(
        match &parent {
            SharedDescriptionParent::WindowRoot(element) =>
                parent_description.is_none()
                    && *element == root_id
                    && parent_inherited_text_style.is_none()
                    && parent_effective_opacity == 1.0,
            SharedDescriptionParent::Description(expected) =>
                parent_description.is_some_and(|actual| actual.same_shared_description(expected)),
        },
        "a shared effective description requires its exact preserved enclosing context"
    );
    let id = record.element;
    window_state.admit_declared_action_route_fallback_root(id);
    window_state.admit_declared_retained_subtree_boundary(id);
    let identity = ElementRecord::new(id, record.instance.kernel_kind());
    let node = if pending_kernel {
        ui.create_pending_element_node(identity)
    } else {
        ui.create_element_node(identity)
    };
    if let Some(work) = construction.as_deref_mut() {
        work.node_constructions = work.node_constructions.saturating_add(1);
        work.pending_kernel_constructions = work
            .pending_kernel_constructions
            .saturating_add(u64::from(pending_kernel));
    }
    ui.set_node_widget_prepaint_enabled(node, false);
    ui.set_node_inherited_text_style_fingerprint(
        node,
        record
            .inherited_text_style
            .as_ref()
            .map(crate::text_props::text_style_refinement_fingerprint),
    );
    ui.set_node_view_cache_flags(node, false, false, false);
    ui.set_node_text_boundary_mode_override(node, None);
    window_state.set_node_entry(
        id,
        NodeEntry {
            node,
            last_seen_frame: frame_id,
            root: root_id,
        },
    );
    window_state.record_effective_opacity(id, parent_effective_opacity);
    let gesture_owner = matches!(&record.instance, ElementInstance::Pressable(_))
        .then_some(crate::tree::PointerGestureOwnerKind::Pressable);
    ui.sync_node_pointer_gesture_owner(node, None, gesture_owner);
    ui.set_node_paint_passthrough(
        node,
        paint_passthrough_for_instance(&record.instance, record.inherited_foreground),
    );
    let mask = declarative_instance_change_mask(
        None,
        None,
        &record.instance,
        record.inherited_text_style.as_ref(),
        theme,
    );
    if mask != 0 {
        pending_invalidations.insert(node, mask);
    }
    let stamp = current_accessibility_hook_stamp(window_state, accessibility_hook_kinds, id);
    // Keep only an Arc pin while recursively mounting new topology; no payload is copied.
    let replaced = window_frame
        .staging_mut()
        .instances
        .insert(node, record.clone());
    assert!(
        replaced.is_none(),
        "shared descriptions mount only into fresh candidate nodes"
    );
    window_frame.staging_mut().revision = window_frame.revision.saturating_add(1);
    window_frame
        .staging_mut()
        .accessibility_hook_stamps
        .insert(node, stamp);
    if let Some(work) = construction.as_deref_mut() {
        work.record_frame_record_write(false);
    }
    let mut nodes = Vec::with_capacity(children.len());
    for child in children {
        let inherited = match &child {
            DetachedMountElement::Authored(_) => record.inherited_text_style.clone(),
            DetachedMountElement::OwnedShell { .. } | DetachedMountElement::Shared { .. } => None,
        };
        nodes.push(mount_publication_element(
            ui,
            window,
            root_id,
            frame_id,
            window_state,
            accessibility_hook_kinds,
            window_frame,
            child,
            inherited,
            parent_effective_opacity,
            theme,
            scroll_bindings,
            pending_invalidations,
            construction.as_deref_mut(),
            Some(&record),
        ));
    }
    ui.set_children_in_mount(node, nodes);
    sync_window_frame_children(window_frame, node, ui.children_ref(node), construction);
    node
}

#[allow(clippy::too_many_arguments)]
fn mount_element(
    ui: &mut UiTree,
    _window: AppWindowId,
    root_id: GlobalElementId,
    frame_id: fret_runtime::FrameId,
    window_state: &mut crate::elements::WindowElementState,
    accessibility_hook_kinds: AccessibilityHookKinds,
    window_frame: &mut WindowFrame,
    element: AnyElement,
    parent_inherited_text_style: Option<fret_core::TextStyleRefinement>,
    parent_effective_opacity: f32,
    theme: &crate::ThemeSnapshot,
    scroll_bindings: &mut Vec<crate::declarative::frame::ScrollHandleBinding>,
    pending_invalidations: &mut HashMap<NodeId, u8>,
    construction: Option<&mut crate::publication::WindowUiConstructionWork>,
) -> NodeId {
    mount_element_with_descriptions(
        ui,
        _window,
        root_id,
        frame_id,
        window_state,
        accessibility_hook_kinds,
        window_frame,
        element,
        parent_inherited_text_style,
        parent_effective_opacity,
        theme,
        scroll_bindings,
        pending_invalidations,
        construction,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn mount_element_with_descriptions(
    ui: &mut UiTree,
    _window: AppWindowId,
    root_id: GlobalElementId,
    frame_id: fret_runtime::FrameId,
    window_state: &mut crate::elements::WindowElementState,
    accessibility_hook_kinds: AccessibilityHookKinds,
    window_frame: &mut WindowFrame,
    element: AnyElement,
    parent_inherited_text_style: Option<fret_core::TextStyleRefinement>,
    parent_effective_opacity: f32,
    theme: &crate::ThemeSnapshot,
    scroll_bindings: &mut Vec<crate::declarative::frame::ScrollHandleBinding>,
    pending_invalidations: &mut HashMap<NodeId, u8>,
    mut construction: Option<&mut crate::publication::WindowUiConstructionWork>,
    mut description_children: Option<Vec<DetachedMountElement>>,
) -> NodeId {
    let mut element = element;
    let id = element.id;
    window_state.admit_declared_action_route_fallback_root(id);
    window_state.admit_declared_retained_subtree_boundary(id);
    if let ElementKind::LayoutQueryRegion(props) = &element.kind {
        window_state.register_layout_query_region(id, props.name.clone());
    }
    let inherited_foreground = element.inherited_foreground;
    let local_inherited_text_style = element.inherited_text_style.take();
    let inherited_text_style = if description_children.is_some() {
        // A preserved owned shell, like a shared record, already has effective metadata.
        // Only newly authored inputs merge their local refinement with the parent.
        local_inherited_text_style
    } else {
        match (
            parent_inherited_text_style.as_ref(),
            local_inherited_text_style.as_ref(),
        ) {
            (Some(parent), Some(local)) => Some(parent.merged(local)),
            (Some(parent), None) => Some(parent.clone()),
            (None, Some(local)) => Some(local.clone()),
            (None, None) => None,
        }
    }
    .filter(|style| !style.is_empty());
    let inherited_text_style_fingerprint = inherited_text_style
        .as_ref()
        .map(crate::text_props::text_style_refinement_fingerprint);
    let semantics_decoration = element.semantics_decoration.clone();
    let key_context = element.key_context.clone();
    let layout_direction = element.layout_direction;
    let mut children = std::mem::take(&mut element.children);
    let parent_effective_opacity = if parent_effective_opacity.is_finite() {
        parent_effective_opacity
    } else {
        1.0
    };
    let local_opacity = match &element.kind {
        ElementKind::Opacity(props) => props.opacity,
        _ => 1.0,
    };
    let local_opacity = if local_opacity.is_finite() {
        local_opacity
    } else {
        1.0
    };
    let effective_opacity = (parent_effective_opacity * local_opacity).clamp(0.0, 1.0);
    let existing_node_entry = window_state.node_entry(id);
    let had_existing_node_entry = existing_node_entry.is_some();
    let had_existing_node = existing_node_entry
        .map(|e| ui.node_exists(e.node))
        .unwrap_or(false);
    let view_cache_props = match &element.kind {
        ElementKind::ViewCache(props) => Some(*props),
        _ => None,
    };
    let widget_prepaint_enabled = matches!(&element.kind, ElementKind::Canvas(props) if props.prepaint)
        || matches!(&element.kind, ElementKind::ManagedSurface(props) if props.prepaint);
    let text_boundary_mode_override = match &element.kind {
        ElementKind::TextInputRegion(props) => props.text_boundary_mode_override,
        _ => None,
    };
    let reuse_view_cache =
        view_cache_props.is_some() && window_state.should_reuse_view_cache_root(id);
    let instance = lower_element_kind(element.kind);
    let retained_record = ElementRecord::new(id, instance.kernel_kind());

    let span = if view_cache_props.is_some() && tracing::enabled!(tracing::Level::TRACE) {
        tracing::trace_span!(
            "ui.cache_root.mount",
            element = ?id,
            node = tracing::field::Empty,
            cache_hit = reuse_view_cache,
            layout_dependency = if view_cache_props
                .map(|p| p.boundary_hints.contain_layout_when_bounds_known)
                .unwrap_or(false)
            {
                "contained_when_bounds_known"
            } else {
                "parent_dependent"
            },
            frame_id = frame_id.0,
        )
    } else {
        tracing::Span::none()
    };
    let _span_guard = span.enter();

    let seeded = window_state.node_entry(id).map(|e| e.node);
    let node = ui
        .resolve_reusable_node_for_element_seeded(id, seeded)
        .unwrap_or_else(|| {
            let node = ui.create_element_node(retained_record);
            if let Some(work) = construction.as_deref_mut() {
                work.node_constructions = work.node_constructions.saturating_add(1);
            }
            window_state.set_node_entry(
                id,
                NodeEntry {
                    node,
                    last_seen_frame: frame_id,
                    root: root_id,
                },
            );
            node
        });
    ui.set_node_element_record(node, retained_record);
    ui.set_node_widget_prepaint_enabled(node, widget_prepaint_enabled);
    ui.set_node_inherited_text_style_fingerprint(node, inherited_text_style_fingerprint);

    window_state.set_node_entry(
        id,
        NodeEntry {
            node,
            last_seen_frame: frame_id,
            root: root_id,
        },
    );
    window_state.record_effective_opacity(id, effective_opacity);

    if view_cache_props.is_some() && tracing::enabled!(tracing::Level::TRACE) {
        span.record("node", tracing::field::debug(node));
    }

    match view_cache_props {
        Some(props) => {
            let layout_definite = !matches!(props.layout.size.width, crate::element::Length::Auto)
                && !matches!(props.layout.size.height, crate::element::Length::Auto);
            let contain_layout = props.boundary_hints.contain_layout_when_bounds_known;
            ui.set_node_view_cache_flags(node, true, contain_layout, layout_definite);
            let layout_dependency = if contain_layout {
                "contained_when_bounds_known"
            } else {
                "parent_dependent"
            };
            let reuse_reason = if !had_existing_node_entry {
                crate::tree::UiDebugCacheRootReuseReason::FirstMount
            } else if !had_existing_node {
                crate::tree::UiDebugCacheRootReuseReason::NodeRecreated
            } else if reuse_view_cache {
                crate::tree::UiDebugCacheRootReuseReason::MarkedReuseRoot
            } else if !ui.view_cache_enabled() {
                crate::tree::UiDebugCacheRootReuseReason::ViewCacheDisabled
            } else if ui.inspection_active() {
                crate::tree::UiDebugCacheRootReuseReason::InspectionActive
            } else if window_state.view_cache_key_mismatch(id) {
                crate::tree::UiDebugCacheRootReuseReason::CacheKeyMismatch
            } else if ui.view_cache_node_needs_rerender(node) {
                crate::tree::UiDebugCacheRootReuseReason::NeedsRerender
            } else if ui.node_layout_invalidated(node) {
                crate::tree::UiDebugCacheRootReuseReason::LayoutInvalidated
            } else {
                crate::tree::UiDebugCacheRootReuseReason::NotMarkedReuseRoot
            };
            ui.debug_record_view_cache_root(
                node,
                reuse_view_cache,
                layout_dependency,
                reuse_reason,
            );
            if !reuse_view_cache {
                ui.set_node_view_cache_needs_rerender(node, false);
            }
        }
        None => {
            ui.set_node_view_cache_flags(node, false, false, false);
        }
    }

    ui.set_node_text_boundary_mode_override(node, text_boundary_mode_override);

    let previous_record = window_frame.instances.get(node);
    let previous_instance = previous_record.map(|record| &record.instance);
    let pointer_gesture_owner_kind = |instance: &ElementInstance| match instance {
        ElementInstance::PointerRegion(_) => {
            Some(crate::tree::PointerGestureOwnerKind::PointerRegion)
        }
        ElementInstance::Pressable(_) => Some(crate::tree::PointerGestureOwnerKind::Pressable),
        ElementInstance::Scroll(_) => Some(crate::tree::PointerGestureOwnerKind::Scroll),
        ElementInstance::VirtualList(_) => Some(crate::tree::PointerGestureOwnerKind::VirtualList),
        _ => None,
    };
    let previous_pointer_gesture_owner_kind =
        previous_instance.and_then(pointer_gesture_owner_kind);
    let current_pointer_gesture_owner_kind = pointer_gesture_owner_kind(&instance);
    let pointer_gesture_owner_changed = previous_pointer_gesture_owner_kind
        != current_pointer_gesture_owner_kind
        || previous_record.is_some_and(|record| record.element != id);
    ui.sync_node_pointer_gesture_owner(
        node,
        previous_pointer_gesture_owner_kind,
        current_pointer_gesture_owner_kind,
    );
    if previous_pointer_gesture_owner_kind == Some(crate::tree::PointerGestureOwnerKind::Pressable)
        && pointer_gesture_owner_changed
    {
        window_state.clear_pressed_pressable_for_node(node);
    }

    collect_scroll_handle_bindings(id, &instance, window_state, scroll_bindings);
    let interactivity_gate_state = match &instance {
        ElementInstance::InteractivityGate(p) => Some((p.present, p.interactive)),
        _ => None,
    };
    let hit_test_gate_state = match &instance {
        ElementInstance::HitTestGate(p) => Some(p.hit_test),
        _ => None,
    };
    let focus_traversal_gate_state = match &instance {
        ElementInstance::FocusTraversalGate(p) => Some(p.traverse),
        _ => None,
    };
    let use_barrier_set_children = matches!(
        &instance,
        ElementInstance::VirtualList(props) if virtual_list_can_be_layout_barrier(props)
    );

    let accessibility_hook_stamp =
        current_accessibility_hook_stamp(window_state, accessibility_hook_kinds, id);

    let previous_inherited_foreground = previous_record.and_then(|r| r.inherited_foreground);
    let previous_inherited_text_style =
        previous_record.and_then(|r| r.inherited_text_style.as_ref());
    if !reuse_view_cache {
        let mut mask = declarative_instance_change_mask(
            previous_instance,
            previous_inherited_text_style,
            &instance,
            inherited_text_style.as_ref(),
            theme,
        );
        if previous_inherited_foreground != inherited_foreground {
            mask |= INVALIDATION_PAINT;
        }
        if previous_inherited_text_style != inherited_text_style.as_ref() {
            mask |= INVALIDATION_LAYOUT | INVALIDATION_PAINT;
        }
        if window_frame
            .accessibility_hook_stamps
            .get(node)
            .copied()
            .unwrap_or_default()
            != accessibility_hook_stamp
        {
            mask |= INVALIDATION_SEMANTICS;
        }
        if ui.interactive_resize_active() && ui.hover_edge_changed_this_frame() {
            mask &= !INVALIDATION_LAYOUT;
        }
        if mask != 0 {
            ui.debug_record_hover_declarative_invalidation(
                node,
                (mask & INVALIDATION_HIT_TEST) != 0,
                (mask & INVALIDATION_LAYOUT) != 0,
                (mask & INVALIDATION_PAINT) != 0,
            );
            pending_invalidations
                .entry(node)
                .and_modify(|m| *m |= mask)
                .or_insert(mask);
        }
    }

    if let Some((present, interactive)) = interactivity_gate_state {
        ui.sync_interactivity_gate_kernel(node, present, interactive);
    }
    if let Some(hit_test) = hit_test_gate_state {
        ui.sync_hit_test_gate_kernel(node, hit_test);
    }
    if let Some(traverse) = focus_traversal_gate_state {
        ui.sync_focus_traversal_gate_kernel(node, traverse);
    }
    ui.set_node_paint_passthrough(
        node,
        paint_passthrough_for_instance(&instance, inherited_foreground),
    );
    let inserted = window_frame
        .staging_mut()
        .instances
        .insert(
            node,
            FrameElementRecord {
                element: id,
                instance,
                inherited_foreground,
                inherited_text_style: inherited_text_style.clone(),
                semantics_decoration,
                key_context,
                layout_direction,
            },
        )
        .is_none();
    if inserted {
        window_frame.staging_mut().revision = window_frame.revision.saturating_add(1);
    }
    window_frame
        .staging_mut()
        .accessibility_hook_stamps
        .insert(node, accessibility_hook_stamp);
    if let Some(work) = construction.as_deref_mut() {
        work.record_frame_record_write(!inserted);
    }

    if reuse_view_cache {
        let reuse_span = if tracing::enabled!(tracing::Level::TRACE) {
            tracing::trace_span!(
                "ui.cache_root.reuse",
                element = ?id,
                node = ?node,
                cache_hit = true,
                layout_dependency = if view_cache_props
                    .map(|p| p.boundary_hints.contain_layout_when_bounds_known)
                    .unwrap_or(false)
                {
                    "contained_when_bounds_known"
                } else {
                    "parent_dependent"
                },
                frame_id = frame_id.0,
                reason = "marked_reuse_root",
            )
        } else {
            tracing::Span::none()
        };
        let _reuse_guard = reuse_span.enter();

        if window_frame.children.get(node).is_none() {
            sync_window_frame_children(
                window_frame,
                node,
                ui.children_ref(node),
                construction.as_deref_mut(),
            );
        }

        window_state.touch_view_cache_authoring_identities_if_recorded(id);
        let resolved = window_state.resolve_view_cache_subtree_and_touch_kernel_state_if_recorded(
            id,
            frame_id,
            root_id,
            |element, seeded| {
                let node = ui.resolve_live_attached_node_for_element_seeded(element, seeded)?;
                window_frame
                    .instances
                    .get(node)
                    .is_some_and(|record| record.element == element)
                    .then_some(node)
            },
        );
        if resolved.is_none() {
            tracing::debug!(
                element = ?id,
                node = ?node,
                frame_id = frame_id.0,
                "view-cache reuse skipped retained subtree membership touch because no build-time membership was recorded"
            );
        }
        let replay = resolved.as_deref().and_then(|members| {
            replay_cached_products_for_recorded_membership(
                ui,
                window_state,
                window_frame,
                id,
                members,
                frame_id,
                root_id,
                scroll_bindings,
            )
        });
        if replay.is_none() {
            ui.set_node_view_cache_needs_rerender(node, true);
            ui.invalidate(node, Invalidation::Layout);
        } else if replay.is_some_and(|replay| replay.needs_layout) {
            // A deferred scroll request means we must run a contained relayout for this cache root,
            // even when its authoring closure was skipped. The exact membership replay discovers
            // the affected VirtualList without walking retained topology.
            ui.invalidate(node, Invalidation::Layout);
        }
        return node;
    }

    if view_cache_props.is_some() {
        let reuse_span = if tracing::enabled!(tracing::Level::TRACE) {
            tracing::trace_span!(
                "ui.cache_root.reuse",
                element = ?id,
                node = ?node,
                cache_hit = false,
                layout_dependency = if view_cache_props
                    .map(|p| p.boundary_hints.contain_layout_when_bounds_known)
                    .unwrap_or(false)
                {
                    "contained_when_bounds_known"
                } else {
                    "parent_dependent"
                },
                frame_id = frame_id.0,
                reason = "not_marked_reuse_root",
            )
        } else {
            tracing::Span::none()
        };
        let _reuse_guard = reuse_span.enter();

        let mut child_nodes: Vec<NodeId> = Vec::with_capacity(children.len());
        for child in children
            .drain(..)
            .map(DetachedMountElement::Authored)
            .chain(
                description_children
                    .iter_mut()
                    .flat_map(|children| children.drain(..)),
            )
        {
            let child_inherited_text_style = matches!(&child, DetachedMountElement::Authored(_))
                .then(|| inherited_text_style.clone())
                .flatten();
            child_nodes.push(mount_publication_element(
                ui,
                _window,
                root_id,
                frame_id,
                window_state,
                accessibility_hook_kinds,
                window_frame,
                child,
                child_inherited_text_style,
                effective_opacity,
                theme,
                scroll_bindings,
                pending_invalidations,
                construction.as_deref_mut(),
                None,
            ));
        }
        if use_barrier_set_children {
            ui.set_children_barrier(node, child_nodes);
        } else if had_existing_node {
            ui.set_children(node, child_nodes);
        } else {
            ui.set_children_in_mount(node, child_nodes);
        }
        sync_window_frame_children(
            window_frame,
            node,
            ui.children_ref(node),
            construction.as_deref_mut(),
        );

        // Build-time element membership is recorded while the view-cache scope is active.
        // Cache-hit frames replay that membership without scanning retained subtrees.
    } else {
        let mut child_nodes: Vec<NodeId> = Vec::with_capacity(children.len());
        for child in children
            .drain(..)
            .map(DetachedMountElement::Authored)
            .chain(
                description_children
                    .iter_mut()
                    .flat_map(|children| children.drain(..)),
            )
        {
            let child_inherited_text_style = matches!(&child, DetachedMountElement::Authored(_))
                .then(|| inherited_text_style.clone())
                .flatten();
            child_nodes.push(mount_publication_element(
                ui,
                _window,
                root_id,
                frame_id,
                window_state,
                accessibility_hook_kinds,
                window_frame,
                child,
                child_inherited_text_style,
                effective_opacity,
                theme,
                scroll_bindings,
                pending_invalidations,
                construction.as_deref_mut(),
                None,
            ));
        }
        if use_barrier_set_children {
            ui.set_children_barrier(node, child_nodes);
        } else if had_existing_node {
            ui.set_children(node, child_nodes);
        } else {
            ui.set_children_in_mount(node, child_nodes);
        }
        sync_window_frame_children(window_frame, node, ui.children_ref(node), construction);
    }

    node
}

fn resolve_retained_virtual_list_host_node(
    ui: &mut UiTree,
    window_frame: &WindowFrame,
    element: GlobalElementId,
    seeded: Option<NodeId>,
) -> Option<NodeId> {
    ui.resolve_live_attached_node_for_element_seeded(element, seeded)
        .or_else(|| {
            // View-cache reuse can skip declarative re-mounting of subtrees, which means neither
            // the element runtime nor UiTree's normal identity index is guaranteed to have a fresh
            // seed. The frame index supplies one candidate, but UiTree still proves that candidate
            // is live and attached before retained-host reconciliation can use it.
            let frame_seed = window_frame.instances.node_for_element(element)?;
            ui.resolve_live_attached_node_for_element_seeded(element, Some(frame_seed))
        })
}

#[allow(clippy::too_many_arguments)]
fn reconcile_retained_virtual_list_hosts(
    ui: &mut UiTree,
    app: &mut Application,
    window: AppWindowId,
    bounds: Rect,
    root_id: GlobalElementId,
    frame_id: FrameId,
    window_state: &mut crate::elements::WindowElementState,
    window_frame: &mut WindowFrame,
    theme: &crate::ThemeSnapshot,
    scroll_bindings: &mut Vec<crate::declarative::frame::ScrollHandleBinding>,
    pending_invalidations: &mut HashMap<NodeId, u8>,
    elements: Vec<(
        GlobalElementId,
        crate::tree::UiDebugRetainedVirtualListReconcileKind,
    )>,
) {
    if elements.is_empty() {
        return;
    }
    let Some(callbacks_kind) = app.legacy_element_state_kind_id_if_registered::<
        crate::windowed_surface_host::RetainedVirtualListHostCallbacks,
    >() else {
        return;
    };
    let mut row_accessibility_hook_kinds = AccessibilityHookKinds::from_app(&*app);

    enum RetainedVirtualListReconcileItems {
        Ready(Vec<crate::virtual_list::VirtualItem>),
        DeferUntilViewportKnown,
    }

    for (element, reconcile_kind) in elements {
        #[cfg(test)]
        if let Some(removed_node) =
            window_state.test_consume_retained_virtual_list_dual_seed_fault(element)
        {
            assert_eq!(
                window_frame.instances.node_for_element(element),
                Some(removed_node),
                "the dual-seed fault must preserve the current-frame identity candidate"
            );
            ui.test_unindex_node_element_binding(removed_node, element);
        }
        let seeded = window_state.node_entry(element).map(|e| e.node);
        let node = resolve_retained_virtual_list_host_node(ui, window_frame, element, seeded);
        let Some(node) = node else {
            continue;
        };
        if seeded != Some(node) {
            window_state.set_node_entry(
                element,
                NodeEntry {
                    node,
                    last_seen_frame: frame_id,
                    root: root_id,
                },
            );
        }

        let Some(record) = window_frame.instances.get(node) else {
            continue;
        };
        let ElementInstance::VirtualList(props) = &record.instance else {
            continue;
        };
        if !virtual_list_can_be_layout_barrier(props) {
            continue;
        }
        let props = props.clone();
        let prepaint_window = ui
            .virtual_list_prepaint_window(node)
            .copied()
            .filter(|output| {
                output.element == element
                    && output.axis == props.axis
                    && output.len == props.len
                    && output.items_revision == props.items_revision
                    && output.measure_mode == props.measure_mode
                    && output.overscan == props.effective_overscan
                    && output.estimate_row_height == props.estimate_row_height
                    && output.gap == props.gap
                    && output.scroll_margin == props.scroll_margin
            });

        let Some((key_at, row, range_extractor)) = window_state
            .try_with_state_mut::<
                crate::windowed_surface_host::RetainedVirtualListHostCallbacks,
                _,
            >(
                element,
                callbacks_kind,
                |st| (Arc::clone(&st.key_at), Arc::clone(&st.row), st.range_extractor),
            )
        else {
            continue;
        };

        let desired_items = window_state.with_virtual_list_state(element, |state| {
            state.metrics.ensure_with_mode(
                props.measure_mode,
                props.len,
                props.estimate_row_height,
                props.gap,
                props.scroll_margin,
            );

            if props.len == 0 {
                state.window_range = None;
                state.render_window_range = None;
                return RetainedVirtualListReconcileItems::Ready(Vec::new());
            }

            let viewport = match props.axis {
                fret_core::Axis::Vertical => Px(state.viewport_h.0.max(0.0)),
                fret_core::Axis::Horizontal => Px(state.viewport_w.0.max(0.0)),
            };

            if viewport.0 <= 0.0 {
                return RetainedVirtualListReconcileItems::DeferUntilViewportKnown;
            }

            let valid_window = |range: crate::virtual_list::VirtualRange| {
                range.count == props.len
                    && range.overscan == props.effective_overscan
                    && range.start_index <= range.end_index
                    && range.end_index < range.count
            };

            let offset_point = props.scroll_handle.offset();
            let offset_axis = match props.axis {
                fret_core::Axis::Vertical => offset_point.y,
                fret_core::Axis::Horizontal => offset_point.x,
            };
            let offset_axis = state.metrics.clamp_offset(offset_axis, viewport);
            let visible_range = state.metrics.visible_range(offset_axis, viewport, 0);
            let ideal_window_range =
                state
                    .metrics
                    .visible_range(offset_axis, viewport, props.effective_overscan);
            let boundary_window = prepaint_window.and_then(|output| {
                output.window_range.filter(|range| {
                    valid_window(*range)
                        && output.visible_range == visible_range
                        && output.viewport == viewport
                        && output.offset == offset_axis
                })
            });

            // Prefer the prepaint-derived window range (ADR 0175), but only while it still
            // covers the current visible range. Programmatic scroll-handle changes can schedule
            // retained reconcile without a preceding prepaint pass; in that case re-derive the
            // next retained window from the current offset instead of preserving stale rows.
            let cached_window = state
                .window_range
                .or(state.render_window_range)
                .filter(|r| valid_window(*r));
            let window_range = match (
                boundary_window,
                cached_window,
                visible_range,
                ideal_window_range,
            ) {
                (Some(boundary), _, _, _) => Some(boundary),
                (None, Some(cached), Some(visible), Some(ideal)) => {
                    let cached_start = cached.start_index.saturating_sub(cached.overscan);
                    let cached_end =
                        (cached.end_index + cached.overscan).min(cached.count.saturating_sub(1));
                    if visible.start_index < cached_start || visible.end_index > cached_end {
                        Some(crate::virtual_list::shift_virtual_range_minimally(
                            cached, visible,
                        ))
                        .or(Some(ideal))
                    } else {
                        Some(cached)
                    }
                }
                (None, Some(cached), _, _) => Some(cached),
                (None, None, _, ideal) => ideal,
            };

            let Some(range) = window_range else {
                return RetainedVirtualListReconcileItems::DeferUntilViewportKnown;
            };

            state.window_range = Some(range);
            state.render_window_range = Some(range);

            let mut indices = (range_extractor)(range)
                .into_iter()
                .filter(|&idx| idx < props.len)
                .collect::<Vec<_>>();
            indices.sort_unstable();
            indices.dedup();

            let items = indices
                .iter()
                .copied()
                .map(|idx| {
                    let key = (key_at)(idx);
                    state.metrics.virtual_item(idx, key)
                })
                .collect::<Vec<_>>();
            RetainedVirtualListReconcileItems::Ready(items)
        });

        let desired_items = match desired_items {
            RetainedVirtualListReconcileItems::Ready(items) => items,
            RetainedVirtualListReconcileItems::DeferUntilViewportKnown => {
                window_state.mark_retained_virtual_list_needs_reconcile(element, reconcile_kind);
                ui.request_redraw_coalesced(app);
                continue;
            }
        };

        let reconcile_start = fret_core::time::Instant::now();

        let prev_items_len = props.visible_items.len();
        let next_items_len = desired_items.len();
        let keep_alive_budget = props.keep_alive;
        let desired_keys = (keep_alive_budget > 0).then(|| {
            desired_items
                .iter()
                .map(|item| item.key)
                .collect::<HashSet<crate::ItemKey>>()
        });

        let mut existing_by_key: HashMap<crate::ItemKey, NodeId> = HashMap::new();
        let mut detached_by_key: Vec<(crate::ItemKey, NodeId)> = Vec::new();
        let current_children = ui.children(node);
        let ordered_overlap = retained_virtual_list_ordered_overlap(
            &props.visible_items,
            &desired_items,
            &current_children,
        );
        if ordered_overlap.is_none() {
            for (&child, item) in current_children.iter().zip(props.visible_items.iter()) {
                existing_by_key.insert(item.key, child);
            }
        }

        if let Some(desired_keys) = desired_keys.as_ref() {
            for (&child, item) in current_children.iter().zip(props.visible_items.iter()) {
                if !desired_keys.contains(&item.key) {
                    detached_by_key.push((item.key, child));
                }
            }
        }

        let mut keep_alive_state =
            window_state.with_retained_virtual_list_host_state(element, std::mem::take);
        let mut keep_alive_by_key: HashMap<crate::ItemKey, NodeId> = keep_alive_state.by_key;
        let mut keep_alive_order = keep_alive_state.order;
        let keep_alive_pool_len_before = keep_alive_by_key.len().min(u32::MAX as usize) as u32;

        let mut preserved: u32 = 0;
        let mut attached: u32 = 0;
        let mut reused_from_keep_alive: u32 = 0;
        let mut kept_alive: u32 = 0;
        let mut evicted_keep_alive: u32 = 0;
        let mut next_children: Vec<NodeId> = Vec::with_capacity(desired_items.len());
        for (desired_index, item) in desired_items.iter().enumerate() {
            if let Some(existing) = ordered_overlap
                .and_then(|overlap| {
                    overlap.existing_child_for_desired_index(desired_index, &current_children)
                })
                .or_else(|| existing_by_key.get(&item.key).copied())
            {
                inherit_cached_products_for_existing_subtree(
                    ui,
                    window_state,
                    window_frame,
                    existing,
                    frame_id,
                    root_id,
                    true,
                );
                next_children.push(existing);
                preserved = preserved.saturating_add(1);
                continue;
            }

            if let Some(existing) = keep_alive_by_key.remove(&item.key) {
                window_state.remove_retained_virtual_list_keep_alive_root(existing);
                inherit_cached_products_for_existing_subtree(
                    ui,
                    window_state,
                    window_frame,
                    existing,
                    frame_id,
                    root_id,
                    true,
                );
                next_children.push(existing);
                preserved = preserved.saturating_add(1);
                reused_from_keep_alive = reused_from_keep_alive.saturating_add(1);
                continue;
            }

            attached = attached.saturating_add(1);
            let child_element = {
                let mut cx = crate::elements::ElementContext::new_for_existing_window_state(
                    app,
                    window,
                    bounds,
                    element,
                    window_state,
                );
                cx.set_observation_owner_override(element);
                let ui_ref: &UiTree = &*ui;
                let mut should_reuse_view_cache =
                    |node: NodeId| ui_ref.should_reuse_view_cache_node(node);
                cx.set_view_cache_should_reuse(&mut should_reuse_view_cache);
                cx.retained_virtual_list_row_any_element(item.key, item.index, &row)
            };
            row_accessibility_hook_kinds.refresh_missing(&*app);

            let child_node = mount_element(
                ui,
                window,
                root_id,
                frame_id,
                window_state,
                row_accessibility_hook_kinds,
                window_frame,
                child_element,
                None,
                1.0,
                theme,
                scroll_bindings,
                pending_invalidations,
                None,
            );
            next_children.push(child_node);
        }

        let detached =
            (prev_items_len.saturating_sub(preserved as usize)).min(u32::MAX as usize) as u32;

        if keep_alive_budget == 0 {
            if !keep_alive_by_key.is_empty() {
                for node in keep_alive_by_key.values().copied() {
                    window_state.remove_retained_virtual_list_keep_alive_root(node);
                    forget_retained_subtree_boundary_for_node(window_state, window_frame, node);
                }
                keep_alive_by_key.clear();
            }
            keep_alive_order.clear();
        } else {
            for (key, child) in detached_by_key {
                inherit_cached_products_for_existing_subtree(
                    ui,
                    window_state,
                    window_frame,
                    child,
                    frame_id,
                    root_id,
                    true,
                );
                if let Some(prev) = keep_alive_by_key.remove(&key) {
                    window_state.remove_retained_virtual_list_keep_alive_root(prev);
                    forget_retained_subtree_boundary_for_node(window_state, window_frame, prev);
                }
                keep_alive_by_key.insert(key, child);
                keep_alive_order.push_back(key);
                window_state.add_retained_virtual_list_keep_alive_root(child);
                kept_alive = kept_alive.saturating_add(1);
                while keep_alive_by_key.len() > keep_alive_budget {
                    let Some(evict_key) = keep_alive_order.pop_front() else {
                        break;
                    };
                    let Some(evicted) = keep_alive_by_key.remove(&evict_key) else {
                        continue;
                    };
                    window_state.remove_retained_virtual_list_keep_alive_root(evicted);
                    forget_retained_subtree_boundary_for_node(window_state, window_frame, evicted);
                    evicted_keep_alive = evicted_keep_alive.saturating_add(1);
                }
            }
            // We allow `keep_alive_order` to contain duplicates to keep the per-detach hot path O(1)
            // (no `retain` scans). Eviction skips keys that no longer exist in the map.
            //
            // Occasionally compact to keep memory bounded and preserve an LRU-like ordering for
            // evictions (least recent detached keys at the front).
            let order_len = keep_alive_order.len();
            let budget = keep_alive_budget.max(1);
            if order_len > budget.saturating_mul(16).saturating_add(256) {
                let mut seen: HashSet<crate::ItemKey> = HashSet::new();
                let mut compact_rev: Vec<crate::ItemKey> =
                    Vec::with_capacity(keep_alive_by_key.len());
                for &k in keep_alive_order.iter().rev() {
                    if !keep_alive_by_key.contains_key(&k) {
                        continue;
                    }
                    if seen.insert(k) {
                        compact_rev.push(k);
                    }
                }
                compact_rev.reverse();
                keep_alive_order = VecDeque::from(compact_rev);
            }
        }

        let keep_alive_pool_len_after = keep_alive_by_key.len().min(u32::MAX as usize) as u32;

        keep_alive_state.by_key = keep_alive_by_key;
        keep_alive_state.order = keep_alive_order;
        window_state.with_retained_virtual_list_host_state(element, |state| {
            *state = keep_alive_state;
        });
        ui.set_children_barrier(node, next_children.clone());
        window_frame
            .staging_mut()
            .children
            .insert(node, Arc::<[NodeId]>::from(next_children));

        if let Some(ElementInstance::VirtualList(props)) =
            window_frame.staging_mut().instances.instance_mut(node)
        {
            props.visible_items = desired_items;
        }

        // Retained virtual-list reconcile mutates descendants under a live cache root without
        // rerendering the cache-root closure. Refresh ancestor cache-root membership lists so
        // later cache-hit frames touch the updated subtree rather than an older visible window.
        refresh_view_cache_membership_for_ancestor_roots(ui, window_state, window_frame, node);

        let reconcile_time_us = reconcile_start.elapsed().as_micros().min(u32::MAX as u128) as u32;

        ui.debug_record_retained_virtual_list_reconcile(
            crate::tree::UiDebugRetainedVirtualListReconcile {
                node,
                element,
                reconcile_kind,
                reconcile_time_us,
                prev_items: prev_items_len.min(u32::MAX as usize) as u32,
                next_items: next_items_len.min(u32::MAX as usize) as u32,
                preserved_items: preserved,
                attached_items: attached,
                detached_items: detached,
                keep_alive_pool_len_before,
                reused_from_keep_alive_items: reused_from_keep_alive,
                kept_alive_items: kept_alive,
                evicted_keep_alive_items: evicted_keep_alive,
                keep_alive_pool_len_after,
            },
        );
    }
}

fn forget_retained_subtree_boundary_for_node(
    window_state: &mut crate::elements::WindowElementState,
    window_frame: &WindowFrame,
    node: NodeId,
) {
    let Some(record) = window_frame.instances.get(node) else {
        return;
    };
    window_state.forget_retained_subtree_boundary(record.element);
}

#[derive(Clone, Copy)]
struct RetainedVirtualListOrderedOverlap {
    desired_start: usize,
    current_start: usize,
    len: usize,
}

impl RetainedVirtualListOrderedOverlap {
    fn existing_child_for_desired_index(
        self,
        desired_index: usize,
        current_children: &[NodeId],
    ) -> Option<NodeId> {
        if desired_index < self.desired_start {
            return None;
        }
        let offset = desired_index - self.desired_start;
        if offset >= self.len {
            return None;
        }
        current_children.get(self.current_start + offset).copied()
    }
}

fn retained_virtual_list_ordered_overlap(
    current_items: &[crate::virtual_list::VirtualItem],
    desired_items: &[crate::virtual_list::VirtualItem],
    current_children: &[NodeId],
) -> Option<RetainedVirtualListOrderedOverlap> {
    if current_items.is_empty()
        || desired_items.is_empty()
        || current_items.len() != current_children.len()
    {
        return None;
    }

    if !virtual_items_are_contiguous(current_items) || !virtual_items_are_contiguous(desired_items)
    {
        return None;
    }

    let current_first = current_items.first()?.index;
    let current_last = current_items.last()?.index;
    let desired_first = desired_items.first()?.index;
    let desired_last = desired_items.last()?.index;

    if desired_last < current_first || current_last < desired_first {
        return None;
    }

    let overlap_first = current_first.max(desired_first);
    let overlap_last = current_last.min(desired_last);
    let current_start = overlap_first.saturating_sub(current_first);
    let desired_start = overlap_first.saturating_sub(desired_first);
    let mut len = 0usize;
    while current_start + len < current_items.len()
        && desired_start + len < desired_items.len()
        && current_items[current_start + len].index == desired_items[desired_start + len].index
        && current_items[current_start + len].key == desired_items[desired_start + len].key
    {
        len += 1;
    }

    if len == 0 || current_items[current_start + len - 1].index != overlap_last {
        return None;
    }

    Some(RetainedVirtualListOrderedOverlap {
        desired_start,
        current_start,
        len,
    })
}

fn virtual_items_are_contiguous(items: &[crate::virtual_list::VirtualItem]) -> bool {
    items
        .windows(2)
        .all(|pair| pair[1].index == pair[0].index.saturating_add(1))
}

const INVALIDATION_HIT_TEST: u8 = 1 << 0;
const INVALIDATION_LAYOUT: u8 = 1 << 1;
const INVALIDATION_PAINT: u8 = 1 << 2;
const INVALIDATION_SEMANTICS: u8 = 1 << 3;
const INVALIDATION_TEXT_CONTENT: u8 = 1 << 4;

fn current_accessibility_hook_stamp(
    window_state: &crate::elements::WindowElementState,
    kinds: AccessibilityHookKinds,
    element: GlobalElementId,
) -> crate::declarative::frame::AccessibilityHookStamp {
    let invoke = kinds
        .pressable
        .and_then(|kind| {
            window_state.try_with_current_frame_state::<crate::action::PressableActionHooks, _>(
                element,
                kind,
                |hooks| hooks.on_activate.is_some() || hooks.on_activate_focus.is_some(),
            )
        })
        .unwrap_or(false);
    let (set_numeric_value, increment, decrement) = kinds
        .accessibility
        .and_then(|kind| {
            window_state.try_with_current_frame_state::<crate::action::AccessibilityActionHooks, _>(
                element,
                kind,
                |hooks| {
                    (
                        hooks.on_set_numeric_value.is_some(),
                        hooks.on_increment.is_some(),
                        hooks.on_decrement.is_some(),
                    )
                },
            )
        })
        .unwrap_or_default();
    let set_text_selection = kinds
        .text_input
        .and_then(|kind| {
            window_state
                .try_with_current_frame_state::<crate::action::TextInputRegionActionHooks, _>(
                    element,
                    kind,
                    |hooks| hooks.on_set_selection.is_some(),
                )
        })
        .unwrap_or(false);

    crate::declarative::frame::AccessibilityHookStamp {
        invoke,
        set_numeric_value,
        increment,
        decrement,
        set_text_selection,
    }
}

fn paint_passthrough_for_layout(
    layout: LayoutStyle,
    inherited_foreground: Option<Color>,
) -> crate::tree::NodePaintPassthrough {
    crate::tree::NodePaintPassthrough {
        paint_children: true,
        clip: matches!(layout.overflow, Overflow::Clip),
        clip_corner_radii: None,
        foreground: inherited_foreground,
    }
}

fn pure_container_paint_passthrough(
    props: crate::element::ContainerProps,
    inherited_foreground: Option<Color>,
) -> Option<crate::tree::NodePaintPassthrough> {
    let paints_chrome = props.shadow.is_some()
        || props.background.is_some()
        || props.background_paint.is_some()
        || props.border_color.is_some()
        || props.border_paint.is_some()
        || props.border != Edges::all(Px(0.0))
        || props.border_dash.is_some()
        || props.focus_ring.is_some()
        || props.focus_ring_always_paint
        || props.focus_border_color.is_some();
    if paints_chrome {
        return None;
    }

    Some(crate::tree::NodePaintPassthrough {
        paint_children: true,
        clip: matches!(props.layout.overflow, Overflow::Clip),
        clip_corner_radii: Some(props.corner_radii),
        foreground: inherited_foreground,
    })
}

fn paint_passthrough_for_instance(
    instance: &ElementInstance,
    inherited_foreground: Option<Color>,
) -> Option<crate::tree::NodePaintPassthrough> {
    match instance {
        ElementInstance::Container(props) => {
            pure_container_paint_passthrough(*props, inherited_foreground)
        }
        ElementInstance::Semantics(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::SemanticFlex(props) => Some(paint_passthrough_for_layout(
            props.flex.layout,
            inherited_foreground,
        )),
        ElementInstance::ViewCache(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::FocusScope(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::LayoutQueryRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::InteractivityGate(props) => Some(crate::tree::NodePaintPassthrough {
            paint_children: props.present,
            clip: matches!(props.layout.overflow, Overflow::Clip),
            clip_corner_radii: None,
            foreground: inherited_foreground,
        }),
        ElementInstance::HitTestGate(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::FocusTraversalGate(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::LayerInteractionRoot(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::Stack(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::Flex(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::RovingFlex(props) => Some(paint_passthrough_for_layout(
            props.flex.layout,
            inherited_foreground,
        )),
        ElementInstance::Grid(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::ForegroundScope(props) => Some(crate::tree::NodePaintPassthrough {
            paint_children: true,
            clip: matches!(props.layout.overflow, Overflow::Clip),
            clip_corner_radii: None,
            foreground: props.foreground.or(inherited_foreground),
        }),
        ElementInstance::HoverRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::PointerRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::TextInputRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::InternalDragRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::ExternalDragRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::WheelRegion(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::ScrollContentTransform(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::Scroll(props) => Some(paint_passthrough_for_layout(
            props.layout,
            inherited_foreground,
        )),
        ElementInstance::Spacer(_) => Some(crate::tree::NodePaintPassthrough {
            paint_children: false,
            clip: false,
            clip_corner_radii: None,
            foreground: inherited_foreground,
        }),
        _ => None,
    }
}

fn declarative_instance_change_mask(
    previous: Option<&ElementInstance>,
    previous_inherited_text_style: Option<&fret_core::TextStyleRefinement>,
    next: &ElementInstance,
    next_inherited_text_style: Option<&fret_core::TextStyleRefinement>,
    theme: &crate::ThemeSnapshot,
) -> u8 {
    let Some(previous) = previous else {
        // Newly mounted nodes already start invalidated (layout/paint/hit-test) and structural
        // changes are handled via parent `set_children` updates. Avoid redundant invalidation
        // propagation in large rerender frames (e.g. VirtualList window jumps).
        return 0;
    };

    if std::mem::discriminant(previous) != std::mem::discriminant(next) {
        return INVALIDATION_HIT_TEST | INVALIDATION_LAYOUT | INVALIDATION_PAINT;
    }

    let mut hit_test_changed = false;
    let mut layout_changed = layout_style_for_instance(previous) != layout_style_for_instance(next);
    let mut paint_changed = false;
    let mut semantics_changed = false;

    match (previous, next) {
        (ElementInstance::Container(a), ElementInstance::Container(b)) => {
            // Container padding/border affect child layout (box-sizing: border-box).
            if a.padding != b.padding || a.border != b.border {
                layout_changed = true;
            }

            if a.background != b.background
                || a.background_paint != b.background_paint
                || a.shadow != b.shadow
                || a.border_color != b.border_color
                || a.border_paint != b.border_paint
                || a.border_dash != b.border_dash
                || a.focus_ring != b.focus_ring
                || a.focus_border_color != b.focus_border_color
                || a.focus_within != b.focus_within
                || a.corner_radii != b.corner_radii
                || a.snap_to_device_pixels != b.snap_to_device_pixels
            {
                paint_changed = true;
            }
        }
        (ElementInstance::InteractivityGate(a), ElementInstance::InteractivityGate(b)) => {
            // Presence/interactivity gates affect layout participation, hit-testing, focus traversal,
            // and semantics inclusion. Even when the wrapper layout is unchanged, we need a layout
            // refresh so the element kernel can recompute its derived flags.
            if a.present != b.present || a.interactive != b.interactive {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (ElementInstance::HitTestGate(a), ElementInstance::HitTestGate(b)) => {
            if a.hit_test != b.hit_test {
                hit_test_changed = true;
            }
        }
        (ElementInstance::FocusTraversalGate(a), ElementInstance::FocusTraversalGate(b)) => {
            if a.traverse != b.traverse {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (ElementInstance::Opacity(a), ElementInstance::Opacity(b)) => {
            if a.opacity != b.opacity {
                paint_changed = true;
            }
        }
        (ElementInstance::ForegroundScope(a), ElementInstance::ForegroundScope(b)) => {
            if a.foreground != b.foreground {
                paint_changed = true;
            }
        }
        (ElementInstance::MaskLayer(a), ElementInstance::MaskLayer(b)) => {
            if a.mask != b.mask {
                paint_changed = true;
            }
        }
        (ElementInstance::CompositeGroup(a), ElementInstance::CompositeGroup(b)) => {
            if a.mode != b.mode || a.quality != b.quality {
                paint_changed = true;
            }
        }
        (ElementInstance::VisualTransform(a), ElementInstance::VisualTransform(b)) => {
            if a.transform != b.transform {
                paint_changed = true;
            }
        }
        (ElementInstance::RenderTransform(a), ElementInstance::RenderTransform(b)) => {
            // Render transforms affect paint and hit-testing. We treat them as a layout refresh so
            // the retained tree updates its per-node transform stack for hit-test/debug queries.
            if a.transform != b.transform {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (
            ElementInstance::FractionalRenderTransform(a),
            ElementInstance::FractionalRenderTransform(b),
        ) => {
            // Fractional transforms are resolved during layout (dependent on bounds), but any input
            // change requires a layout refresh so we can recompute the pixel transform.
            if a.translate_x_fraction != b.translate_x_fraction
                || a.translate_y_fraction != b.translate_y_fraction
            {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (ElementInstance::Anchored(a), ElementInstance::Anchored(b)) => {
            // Anchored placement is resolved during layout and affects the render transform stack.
            // Treat any meaningful input change as requiring a layout refresh.
            if a.outer_margin != b.outer_margin
                || a.anchor != b.anchor
                || a.anchor_element != b.anchor_element
                || a.side != b.side
                || a.align != b.align
                || a.side_offset != b.side_offset
                || a.options != b.options
                || a.layout_out != b.layout_out
            {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (ElementInstance::Text(a), ElementInstance::Text(b)) => {
            if a.style != b.style
                || a.wrap != b.wrap
                || a.overflow != b.overflow
                || a.align != b.align
                || a.ink_overflow != b.ink_overflow
            {
                layout_changed = true;
                paint_changed = true;
            }
            if a.text != b.text {
                semantics_changed = true;
                let theme = (*theme).clone();
                let previous_style = a.resolved_text_style_with_inherited(
                    theme.clone(),
                    previous_inherited_text_style,
                );
                let next_style =
                    b.resolved_text_style_with_inherited(theme, next_inherited_text_style);
                if text_content_update_can_skip_layout(
                    &a.layout,
                    &previous_style,
                    a.wrap,
                    a.overflow,
                    a.align,
                    a.ink_overflow,
                ) && text_content_update_can_skip_layout(
                    &b.layout,
                    &next_style,
                    b.wrap,
                    b.overflow,
                    b.align,
                    b.ink_overflow,
                ) {
                    paint_changed = true;
                } else {
                    layout_changed = true;
                    paint_changed = true;
                }
            }
            if a.color != b.color {
                paint_changed = true;
            }
        }
        (ElementInstance::StyledText(a), ElementInstance::StyledText(b)) => {
            if a.rich != b.rich
                || a.style != b.style
                || a.wrap != b.wrap
                || a.overflow != b.overflow
                || a.align != b.align
                || a.ink_overflow != b.ink_overflow
            {
                layout_changed = true;
                paint_changed = true;
            }
            if a.color != b.color {
                paint_changed = true;
            }
        }
        (ElementInstance::SelectableText(a), ElementInstance::SelectableText(b)) => {
            if a.rich != b.rich
                || a.style != b.style
                || a.wrap != b.wrap
                || a.overflow != b.overflow
                || a.align != b.align
                || a.ink_overflow != b.ink_overflow
                || a.interactive_spans != b.interactive_spans
            {
                layout_changed = true;
                paint_changed = true;
            }
            if a.color != b.color {
                paint_changed = true;
            }
        }
        (ElementInstance::TextInput(a), ElementInstance::TextInput(b)) => {
            if a.model_id() != b.model_id() {
                paint_changed = true;
                if matches!(
                    super::text_input_props_text_change_invalidation(b),
                    crate::Invalidation::Layout
                ) {
                    layout_changed = true;
                }
            }
            if a.layout != b.layout
                || a.chrome != b.chrome
                || a.text_style != b.text_style
                || a.placeholder != b.placeholder
                || a.obscure_text != b.obscure_text
            {
                layout_changed = true;
                paint_changed = true;
            }
            if a.enabled != b.enabled || a.focusable != b.focusable {
                layout_changed = true;
                paint_changed = true;
            }
            if a.focus_ring_always_paint != b.focus_ring_always_paint {
                paint_changed = true;
            }
            if text_input_semantics_changed(a, b) {
                semantics_changed = true;
            }
            if a.submit_command != b.submit_command || a.cancel_command != b.cancel_command {
                semantics_changed = true;
            }
        }
        (ElementInstance::VirtualList(a), ElementInstance::VirtualList(b)) => {
            if virtual_list_layout_inputs_changed(a, b) {
                layout_changed = true;
            }
        }
        (ElementInstance::Scroll(a), ElementInstance::Scroll(b)) => {
            let a_handle = a.scroll_handle.as_ref().map(|handle| handle.binding_key());
            let b_handle = b.scroll_handle.as_ref().map(|handle| handle.binding_key());
            if a.axis != b.axis
                || a_handle != b_handle
                || a.known_content_size != b.known_content_size
                || a.intrinsic_measure_mode != b.intrinsic_measure_mode
                || a.windowed_paint != b.windowed_paint
                || a.probe_unbounded != b.probe_unbounded
            {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (
            ElementInstance::ScrollContentTransform(a),
            ElementInstance::ScrollContentTransform(b),
        ) => {
            if a.axis != b.axis
                || a.scroll_handle.binding_key() != b.scroll_handle.binding_key()
                || a.layout != b.layout
            {
                layout_changed = true;
                paint_changed = true;
            }
        }
        (ElementInstance::Pressable(a), ElementInstance::Pressable(b)) => {
            if a.enabled != b.enabled || a.focusable != b.focusable {
                layout_changed = true;
                paint_changed = true;
                semantics_changed = true;
            }
            if a.focus_ring != b.focus_ring
                || a.focus_ring_always_paint != b.focus_ring_always_paint
                || a.focus_ring_bounds != b.focus_ring_bounds
            {
                paint_changed = true;
            }
            if pressable_a11y_semantics_changed(&a.a11y, &b.a11y) {
                semantics_changed = true;
            }
        }
        (ElementInstance::ManagedSurface(_), ElementInstance::ManagedSurface(_)) => {
            // Managed surface hooks are opaque element-state closures. They can capture host policy
            // inputs that are not represented in `ManagedSurfaceProps`, so each declarative render
            // must refresh host-selected layout, paint, and hit-test outputs.
            layout_changed = true;
            paint_changed = true;
        }
        _ => {}
    }

    let mut mask = 0;
    if hit_test_changed {
        mask |= INVALIDATION_HIT_TEST;
    }
    if layout_changed {
        mask |= INVALIDATION_HIT_TEST | INVALIDATION_LAYOUT | INVALIDATION_PAINT;
    } else if paint_changed {
        mask |= INVALIDATION_PAINT;
    }
    if semantics_changed && !layout_changed {
        mask |= INVALIDATION_SEMANTICS;
    }
    if semantics_changed
        && matches!(
            (previous, next),
            (ElementInstance::Text(a), ElementInstance::Text(b)) if a.text != b.text
        )
    {
        mask |= INVALIDATION_TEXT_CONTENT;
    }
    mask
}

fn pressable_a11y_semantics_changed(
    a: &crate::element::PressableA11y,
    b: &crate::element::PressableA11y,
) -> bool {
    a.role != b.role
        || a.label != b.label
        || a.value != b.value
        || a.state_description != b.state_description
        || a.level != b.level
        || a.test_id != b.test_id
        || a.hidden != b.hidden
        || a.visited != b.visited
        || a.multiselectable != b.multiselectable
        || a.required != b.required
        || a.invalid != b.invalid
        || a.selected != b.selected
        || a.expanded != b.expanded
        || a.checked != b.checked
        || a.checked_state != b.checked_state
        || a.pressed_state != b.pressed_state
        || a.active_descendant != b.active_descendant
        || a.labelled_by_element != b.labelled_by_element
        || a.described_by_element != b.described_by_element
        || a.controls_element != b.controls_element
        || a.pos_in_set != b.pos_in_set
        || a.set_size != b.set_size
}

fn text_input_semantics_changed(
    a: &crate::element::TextInputProps,
    b: &crate::element::TextInputProps,
) -> bool {
    a.enabled != b.enabled
        || a.focusable != b.focusable
        || a.model_id() != b.model_id()
        || a.placeholder != b.placeholder
        || a.a11y_label != b.a11y_label
        || a.a11y_state_description != b.a11y_state_description
        || a.a11y_role != b.a11y_role
        || a.test_id != b.test_id
        || a.read_only != b.read_only
        || a.a11y_required != b.a11y_required
        || a.a11y_invalid != b.a11y_invalid
        || a.active_descendant != b.active_descendant
        || a.labelled_by_element != b.labelled_by_element
        || a.described_by_element != b.described_by_element
        || a.active_descendant_element != b.active_descendant_element
        || a.controls_element != b.controls_element
        || a.expanded != b.expanded
}

fn text_content_update_can_skip_layout(
    layout: &LayoutStyle,
    style: &fret_core::TextStyle,
    wrap: fret_core::TextWrap,
    overflow: fret_core::TextOverflow,
    align: fret_core::TextAlign,
    ink_overflow: crate::element::TextInkOverflow,
) -> bool {
    if !matches!(wrap, fret_core::TextWrap::None) {
        return false;
    }
    if !matches!(
        overflow,
        fret_core::TextOverflow::Clip | fret_core::TextOverflow::Ellipsis
    ) {
        return false;
    }
    if !matches!(align, fret_core::TextAlign::Start) {
        return false;
    }
    if ink_overflow != crate::element::TextInkOverflow::None {
        return false;
    }
    if matches!(layout.size.width, crate::element::Length::Auto) {
        return false;
    }

    matches!(layout.size.height, crate::element::Length::Px(_))
        || matches!(
            style.line_height_policy,
            fret_core::TextLineHeightPolicy::FixedFromStyle
        ) && (style.line_height.is_some() || style.line_height_em.is_some())
}

fn virtual_list_can_be_layout_barrier(props: &crate::element::VirtualListProps) -> bool {
    match props.axis {
        fret_core::Axis::Vertical => {
            !matches!(props.layout.size.height, crate::element::Length::Auto)
        }
        fret_core::Axis::Horizontal => {
            !matches!(props.layout.size.width, crate::element::Length::Auto)
        }
    }
}

fn virtual_list_layout_inputs_changed(
    previous: &crate::element::VirtualListProps,
    next: &crate::element::VirtualListProps,
) -> bool {
    previous.axis != next.axis
        || previous.len != next.len
        || previous.items_revision != next.items_revision
        || previous.estimate_row_height != next.estimate_row_height
        || previous.measure_mode != next.measure_mode
        || previous.key_cache != next.key_cache
        || previous.overscan != next.overscan
        || previous.keep_alive != next.keep_alive
        || previous.scroll_margin != next.scroll_margin
        || previous.gap != next.gap
}

fn apply_pending_invalidations(ui: &mut UiTree, pending: &mut HashMap<NodeId, u8>) {
    for (node, mask) in pending.drain() {
        let detail = if (mask & INVALIDATION_TEXT_CONTENT) != 0 {
            UiDebugInvalidationDetail::DeclarativeTextContentChanged
        } else if (mask & INVALIDATION_SEMANTICS) != 0 {
            UiDebugInvalidationDetail::DeclarativeSemanticsChanged
        } else {
            UiDebugInvalidationDetail::DeclarativeInstanceChanged
        };
        if (mask & INVALIDATION_HIT_TEST) != 0 {
            ui.invalidate_with_source_and_detail(
                node,
                Invalidation::HitTest,
                UiDebugInvalidationSource::Other,
                detail,
            );
        }
        if (mask & INVALIDATION_LAYOUT) != 0 {
            ui.invalidate_with_source_and_detail(
                node,
                Invalidation::Layout,
                UiDebugInvalidationSource::Other,
                detail,
            );
        }
        if (mask & (INVALIDATION_PAINT | INVALIDATION_SEMANTICS)) != 0 {
            ui.invalidate_with_source_and_detail(
                node,
                Invalidation::Paint,
                UiDebugInvalidationSource::Other,
                detail,
            );
        }
    }
}

#[derive(Default)]
struct ViewCacheFrameSubtreeMembership {
    elements: Vec<GlobalElementId>,
    layout_query_regions: Vec<(GlobalElementId, Option<Arc<str>>)>,
}

fn collect_view_cache_membership_for_frame_subtree(
    ui: &mut UiTree,
    window_frame: &WindowFrame,
    root: NodeId,
) -> ViewCacheFrameSubtreeMembership {
    let mut membership = ViewCacheFrameSubtreeMembership::default();
    let mut seen_elements: HashSet<GlobalElementId> = HashSet::new();
    let mut seen_regions: HashSet<GlobalElementId> = HashSet::new();
    let mut stack: Vec<NodeId> = vec![root];
    let mut scanned_nodes = 0usize;
    while let Some(node) = stack.pop() {
        scanned_nodes = scanned_nodes.saturating_add(1);
        if let Some(record) = window_frame.instances.get(node) {
            if seen_elements.insert(record.element) {
                membership.elements.push(record.element);
            }
            if let ElementInstance::LayoutQueryRegion(props) = &record.instance
                && seen_regions.insert(record.element)
            {
                membership
                    .layout_query_regions
                    .push((record.element, props.name.clone()));
            }
        }

        if let Some(children) = window_frame.children.get(node) {
            for &child in children.iter().rev() {
                stack.push(child);
            }
        }
    }
    ui.debug_record_retained_subtree_membership_scan(scanned_nodes);
    membership
}

fn refresh_view_cache_membership_for_ancestor_roots(
    ui: &mut UiTree,
    window_state: &mut crate::elements::WindowElementState,
    window_frame: &WindowFrame,
    node: NodeId,
) {
    let mut visited_roots: HashSet<GlobalElementId> = HashSet::new();
    let mut current = Some(node);
    while let Some(node) = current {
        if let Some(record) = window_frame.instances.get(node)
            && matches!(&record.instance, ElementInstance::ViewCache(_))
            && visited_roots.insert(record.element)
        {
            let membership =
                collect_view_cache_membership_for_frame_subtree(ui, window_frame, node);
            window_state.replace_view_cache_subtree_membership_from_frame(
                record.element,
                membership.elements,
                membership.layout_query_regions,
            );
        }
        current = ui.node_parent_in_layer_tree(node);
    }
}

#[cfg(test)]
fn collect_reachable_nodes_for_gc(
    ui: &UiTree,
    window_frame: Option<&WindowFrame>,
    roots: impl IntoIterator<Item = NodeId>,
) -> HashSet<NodeId> {
    let mut out: HashSet<NodeId> = HashSet::new();
    let mut stack: Vec<NodeId> = Vec::new();
    collect_reachable_nodes_for_gc_in_place(ui, window_frame, roots, &mut out, &mut stack);
    out
}

fn collect_reachable_nodes_for_gc_in_place(
    ui: &UiTree,
    window_frame: Option<&WindowFrame>,
    roots: impl IntoIterator<Item = NodeId>,
    out: &mut HashSet<NodeId>,
    stack: &mut Vec<NodeId>,
) {
    out.clear();
    stack.clear();
    stack.extend(roots);
    while let Some(node) = stack.pop() {
        if !ui.node_exists(node) {
            continue;
        }
        if !out.insert(node) {
            continue;
        }
        if let Some(window_frame) = window_frame {
            push_existing_subtree_children(ui, window_frame, node, stack);
        } else {
            stack.extend(ui.children(node));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ViewCacheMembershipReplay {
    needs_layout: bool,
}

fn replay_cached_products_for_recorded_membership(
    ui: &mut UiTree,
    window_state: &mut crate::elements::WindowElementState,
    window_frame: &WindowFrame,
    root: GlobalElementId,
    members: &[crate::elements::ResolvedViewCacheMember],
    frame_id: FrameId,
    root_id: GlobalElementId,
    out: &mut Vec<crate::declarative::frame::ScrollHandleBinding>,
) -> Option<ViewCacheMembershipReplay> {
    // Validate the complete recorded membership before touching any retained product. A partial
    // replay would make a later stale node look healthy for the rest of this frame and could leave
    // observations, action roots, or scroll bindings from only a prefix of the cache boundary.
    for member in members.iter().copied() {
        let Some(record) = window_frame.instances.get(member.node) else {
            return None;
        };
        if record.element != member.element {
            return None;
        }
    }

    let mut needs_layout = false;
    for member in members.iter().copied() {
        let element = member.element;
        let node = member.node;
        let record = window_frame
            .instances
            .get(node)
            .expect("view-cache membership was prevalidated before replay");

        window_state.mark_authoring_identity_seen(element);
        window_state.touch_observed_models_for_element_if_recorded(element);
        window_state.touch_observed_globals_for_element_if_recorded(element);
        window_state.touch_observed_environment_for_element_if_recorded(element);
        window_state.touch_observed_layout_queries_for_element_if_recorded(element);
        window_state.touch_action_route_fallback_root_if_recorded(element);
        if let Some(boundary) = window_state.touch_retained_subtree_boundary_if_recorded(element) {
            inherit_retention_boundary_products(
                ui,
                window_state,
                boundary,
                frame_id,
                root_id,
                false,
            );
        }
        if element != root && matches!(&record.instance, ElementInstance::ViewCache(_)) {
            window_state.touch_view_cache_key_if_recorded(element);
            window_state.inherit_view_cache_state_if_recorded(element);
            window_state.touch_view_cache_layout_query_regions_if_recorded(element);
            window_state.touch_view_cache_authoring_identities_if_recorded(element);
            let _ = window_state.revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                element,
                frame_id,
                root_id,
                |member, seeded| {
                    let node = ui.resolve_live_attached_node_for_element_seeded(member, seeded)?;
                    window_frame
                        .instances
                        .get(node)
                        .is_some_and(|nested_record| nested_record.element == member)
                        .then_some(node)
                },
            );
        }
        needs_layout |= matches!(
            &record.instance,
            ElementInstance::VirtualList(props)
                if props.scroll_handle.deferred_scroll_to_item().is_some()
        );
        collect_scroll_handle_bindings(element, &record.instance, window_state, out);
    }

    Some(ViewCacheMembershipReplay { needs_layout })
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use fret_core::{PathConstraints, PathMetrics, PathStyle, TextConstraints, TextMetrics};

    #[derive(Default)]
    struct TestWidget;

    impl TestNodeBehavior for TestWidget {
        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            for &child in cx.children {
                let _ = cx.layout_in(child, cx.bounds);
            }
            cx.available
        }

        fn paint(&mut self, _cx: &mut PaintCx<'_>) {}
    }

    #[derive(Default)]
    struct FakeUiServices;

    impl fret_core::TextService for FakeUiServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: TextConstraints,
        ) -> (fret_core::TextBlobId, TextMetrics) {
            (
                fret_core::TextBlobId::default(),
                TextMetrics {
                    size: Size::new(fret_core::Px(10.0), fret_core::Px(10.0)),
                    baseline: fret_core::Px(8.0),
                },
            )
        }

        fn release(&mut self, _blob: fret_core::TextBlobId) {}
    }

    impl fret_core::PathService for FakeUiServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: PathStyle,
            _constraints: PathConstraints,
        ) -> (fret_core::PathId, PathMetrics) {
            (fret_core::PathId::default(), PathMetrics::default())
        }

        fn release(&mut self, _path: fret_core::PathId) {}
    }

    impl fret_core::SvgService for FakeUiServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            fret_core::SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            false
        }
    }

    impl fret_core::MaterialService for FakeUiServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            Err(fret_core::MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            false
        }
    }

    fn virtual_item(index: usize, key: crate::ItemKey) -> crate::virtual_list::VirtualItem {
        crate::virtual_list::VirtualItem {
            key,
            index,
            start: Px(index as f32 * 10.0),
            end: Px(index as f32 * 10.0 + 10.0),
            size: Px(10.0),
        }
    }

    fn test_element_record(element: GlobalElementId) -> FrameElementRecord {
        FrameElementRecord {
            element,
            instance: ElementInstance::Spacer(crate::element::SpacerProps::default()),
            inherited_foreground: None,
            inherited_text_style: None,
            semantics_decoration: None,
            key_context: None,
            layout_direction: fret_core::LayoutDirection::default(),
        }
    }

    #[test]
    fn child_directory_construction_counts_changes_and_preserves_unchanged_slice() {
        let mut ui = UiTree::new();
        let parent = ui.create_node(TestWidget);
        let first = ui.create_node(TestWidget);
        let second = ui.create_node(TestWidget);
        let mut frame = WindowFrame::default();
        let mut work = crate::publication::WindowUiConstructionWork::default();

        sync_window_frame_children(&mut frame, parent, &[first], Some(&mut work));
        assert_eq!(work.child_slice_constructions, 1);
        assert_eq!(work.child_slice_elements, 1);
        assert_eq!(work.child_slice_payload_bytes, size_of::<NodeId>() as u64);
        let original = Arc::clone(frame.children.get(parent).unwrap());

        sync_window_frame_children(&mut frame, parent, &[first], Some(&mut work));
        assert!(Arc::ptr_eq(&original, frame.children.get(parent).unwrap()));
        assert_eq!(work.child_slice_constructions, 1);

        sync_window_frame_children(&mut frame, parent, &[first, second], Some(&mut work));
        assert_eq!(
            frame.children.get(parent).unwrap().as_ref(),
            &[first, second]
        );
        assert_eq!(work.child_slice_constructions, 2);
        assert_eq!(work.child_slice_elements, 3);
        assert_eq!(
            work.child_slice_payload_bytes,
            3 * size_of::<NodeId>() as u64
        );

        sync_window_frame_children(&mut frame, parent, &[], Some(&mut work));
        assert_eq!(work.child_slice_constructions, 3);
        assert_eq!(work.child_slice_elements, 3);
        sync_window_frame_children(&mut frame, parent, &[second], None);
        assert_eq!(frame.children.get(parent).unwrap().as_ref(), &[second]);
        assert_eq!(work.child_slice_constructions, 3);
    }

    #[test]
    fn legacy_retained_subtree_walk_records_membership_scan_cost() {
        let mut ui = UiTree::new();
        ui.set_window(AppWindowId::default());
        ui.set_debug_enabled(true);

        let root = ui.create_node(TestWidget);
        let child = ui.create_node(TestWidget);
        ui.set_root(root);
        ui.add_child(root, child);

        let root_element = GlobalElementId(80_901);
        let child_element = GlobalElementId(80_902);
        let mut window_frame = WindowFrame::default();
        window_frame
            .staging_mut()
            .instances
            .insert(root, test_element_record(root_element));
        window_frame
            .staging_mut()
            .instances
            .insert(child, test_element_record(child_element));

        let mut window_state = crate::elements::WindowElementState::default();
        inherit_cached_products_for_existing_subtree(
            &mut ui,
            &mut window_state,
            &window_frame,
            root,
            FrameId(1),
            root_element,
            true,
        );

        let stats = ui.debug_stats();
        assert_eq!(stats.retained_subtree_membership_scan_roots, 1);
        assert_eq!(stats.retained_subtree_membership_scan_nodes, 2);
    }

    #[test]
    fn stale_recorded_view_cache_member_rejects_before_replaying_a_prefix() {
        let mut ui = UiTree::new();
        ui.set_window(AppWindowId::default());

        let live_node = ui.create_node(TestWidget);
        let stale_node = ui.create_node(TestWidget);
        let live_element = GlobalElementId(80_903);
        let stale_element = GlobalElementId(80_904);
        let mut live_record = test_element_record(live_element);
        live_record.instance = ElementInstance::Scroll(crate::element::ScrollProps::default());

        let mut window_frame = WindowFrame::default();
        window_frame
            .staging_mut()
            .instances
            .insert(live_node, live_record);
        let members = [
            crate::elements::ResolvedViewCacheMember {
                element: live_element,
                node: live_node,
            },
            crate::elements::ResolvedViewCacheMember {
                element: stale_element,
                node: stale_node,
            },
        ];
        let mut window_state = crate::elements::WindowElementState::default();
        let mut scroll_bindings = Vec::new();

        let replay = replay_cached_products_for_recorded_membership(
            &mut ui,
            &mut window_state,
            &window_frame,
            live_element,
            &members,
            FrameId(1),
            live_element,
            &mut scroll_bindings,
        );

        assert_eq!(replay, None);
        assert!(scroll_bindings.is_empty());
        assert!(!window_state.authoring_identity_seen_in_current_frame(live_element));
    }

    #[test]
    fn retained_virtual_list_frame_seed_rejects_a_detached_candidate() {
        let mut ui = UiTree::new();
        let window = AppWindowId::default();
        let element = GlobalElementId(81_001);
        ui.set_window(window);

        let root = ui.create_node(TestWidget);
        let host = ui.create_node_for_element(element, TestWidget);
        ui.set_root(root);
        ui.add_child(root, host);

        let mut window_frame = WindowFrame::default();
        window_frame
            .staging_mut()
            .instances
            .insert(host, test_element_record(element));
        ui.test_unindex_node_element_binding(host, element);

        assert_eq!(
            resolve_retained_virtual_list_host_node(&mut ui, &window_frame, element, None),
            Some(host)
        );
        assert_eq!(
            ui.resolve_live_attached_node_for_element_seeded(element, None),
            None,
            "frame fallback must not repair UiTree's identity index as a query side effect"
        );

        ui.set_children(root, Vec::new());
        assert!(
            ui.node_exists(host),
            "the detached probe must retain the candidate as a live UiTree node"
        );
        assert!(
            !ui.node_is_attached_to_layer_tree(host),
            "the detached probe must remove only the candidate's live-tree membership"
        );
        assert!(
            window_frame.instances.get(host).is_some(),
            "the test must retain the current-frame index candidate after UiTree detaches it"
        );
        assert_eq!(
            resolve_retained_virtual_list_host_node(&mut ui, &window_frame, element, None),
            None,
            "a frame index candidate cannot prove that a retained host is still live and attached"
        );
    }

    #[test]
    fn retained_virtual_list_ordered_overlap_reuses_contiguous_window_shift() {
        let current = vec![
            virtual_item(10, 10),
            virtual_item(11, 11),
            virtual_item(12, 12),
            virtual_item(13, 13),
        ];
        let desired = vec![
            virtual_item(12, 12),
            virtual_item(13, 13),
            virtual_item(14, 14),
            virtual_item(15, 15),
        ];
        let mut ui: UiTree = UiTree::new();
        let children = (0..4)
            .map(|_| ui.create_node(TestWidget))
            .collect::<Vec<_>>();

        let overlap = retained_virtual_list_ordered_overlap(&current, &desired, &children)
            .expect("expected contiguous shifted windows to use ordered overlap");

        assert_eq!(
            overlap.existing_child_for_desired_index(0, &children),
            Some(children[2])
        );
        assert_eq!(
            overlap.existing_child_for_desired_index(1, &children),
            Some(children[3])
        );
        assert_eq!(overlap.existing_child_for_desired_index(2, &children), None);
    }

    #[test]
    fn retained_virtual_list_ordered_overlap_rejects_non_contiguous_windows() {
        let current = vec![
            virtual_item(10, 10),
            virtual_item(12, 12),
            virtual_item(13, 13),
        ];
        let desired = vec![virtual_item(12, 12), virtual_item(13, 13)];
        let mut ui: UiTree = UiTree::new();
        let children = (0..3)
            .map(|_| ui.create_node(TestWidget))
            .collect::<Vec<_>>();

        assert!(
            retained_virtual_list_ordered_overlap(&current, &desired, &children).is_none(),
            "custom range extractors with holes must stay on the generic keyed reconcile path"
        );
    }

    #[test]
    fn gc_reachability_unions_ui_and_window_frame_children() {
        use fret_runtime::FrameId;

        let mut ui: UiTree = UiTree::new();
        ui.set_window(AppWindowId::default());
        ui.set_debug_enabled(true);
        ui.begin_debug_frame_if_needed(FrameId(1));

        let root = ui.create_node(TestWidget);
        let ui_child = ui.create_node(TestWidget);
        let frame_child = ui.create_node(TestWidget);

        ui.set_root(root);
        ui.set_children(root, vec![ui_child]);

        let mut window_frame = WindowFrame::default();
        window_frame
            .staging_mut()
            .children
            .insert(root, Arc::<[NodeId]>::from(vec![ui_child, frame_child]));

        let reachable = collect_reachable_nodes_for_gc(&ui, Some(&window_frame), [root]);
        assert!(reachable.contains(&root));
        assert!(reachable.contains(&ui_child));
        assert!(reachable.contains(&frame_child));
    }

    #[test]
    fn gc_retention_rejects_stale_parent_pointer_layer_membership() {
        let mut ui: UiTree = UiTree::new();
        ui.set_window(AppWindowId::default());

        let root = ui.create_node(TestWidget);
        let stale = ui.create_node(TestWidget);
        let root_id = GlobalElementId(900);
        let stale_id = GlobalElementId(901);
        let frame_id = FrameId(2);
        let cutoff = 1;

        ui.set_root(root);
        ui.test_set_node_parent(stale, Some(root));

        assert!(
            ui.node_layer(stale).is_none(),
            "stale retained parents must not prove layer membership"
        );

        let reachable = collect_reachable_nodes_for_gc(&ui, None, [root]);
        assert!(
            !reachable.contains(&stale),
            "stale node must stay unreachable from authoritative children traversal"
        );

        let keep_alive_view_cache_elements: HashSet<GlobalElementId> = HashSet::new();
        let reachable_from_view_cache_roots: HashSet<NodeId> = HashSet::new();
        let mut last_seen_frame = FrameId(0);

        assert!(matches!(
            gc_node_retention_decision(
                stale_id,
                stale,
                &mut last_seen_frame,
                root_id,
                root_id,
                frame_id,
                cutoff,
                &keep_alive_view_cache_elements,
                None,
                false,
                &reachable_from_view_cache_roots,
            ),
            GcNodeRetentionDecision::NeedLayerReachability
        ));

        assert!(matches!(
            gc_node_retention_decision(
                stale_id,
                stale,
                &mut last_seen_frame,
                root_id,
                root_id,
                frame_id,
                cutoff,
                &keep_alive_view_cache_elements,
                Some(&reachable),
                false,
                &reachable_from_view_cache_roots,
            ),
            GcNodeRetentionDecision::Drop
        ));
    }

    #[test]
    fn gc_prunes_removed_retained_keep_alive_roots_before_reachability() {
        let mut ui: UiTree = UiTree::new();
        ui.set_window(AppWindowId::default());

        let root = ui.create_node(TestWidget);
        let stale = ui.create_node(TestWidget);
        let root_id = GlobalElementId(950);
        let stale_id = GlobalElementId(951);
        let frame_id = FrameId(2);
        let cutoff = 1;

        ui.set_root(root);

        let mut services = FakeUiServices;
        let removed = ui.remove_subtree(&mut services, stale);
        assert_eq!(
            removed,
            vec![stale],
            "expected stale keep-alive root to be removed"
        );
        assert!(
            !ui.node_exists(stale),
            "removed keep-alive roots must not remain live in UiTree"
        );

        let raw_reachable = collect_reachable_nodes_for_gc(&ui, None, [stale]);
        assert!(
            raw_reachable.is_empty(),
            "dead NodeId roots must not be treated as reachable by the GC walk"
        );

        let mut window_state = crate::elements::WindowElementState::default();
        window_state.add_retained_virtual_list_keep_alive_root(stale);
        window_state.set_node_entry(
            stale_id,
            NodeEntry {
                node: stale,
                last_seen_frame: FrameId(0),
                root: root_id,
            },
        );

        let keep_alive_roots = collect_live_retained_keep_alive_roots(&ui, &mut window_state);
        assert!(
            keep_alive_roots.is_empty(),
            "removed keep-alive roots must be pruned before they participate in GC liveness"
        );
        assert!(
            window_state
                .retained_virtual_list_keep_alive_roots()
                .next()
                .is_none(),
            "pruning should update the retained keep-alive root set itself"
        );

        let reachable = collect_reachable_nodes_for_gc(
            &ui,
            None,
            std::iter::once(root).chain(keep_alive_roots.iter().copied()),
        );
        assert!(
            !reachable.contains(&stale),
            "a removed keep-alive root must not keep the stale node reachable"
        );

        let keep_alive_view_cache_elements: HashSet<GlobalElementId> = HashSet::new();
        let reachable_from_view_cache_roots: HashSet<NodeId> = HashSet::new();
        let mut last_seen_frame = FrameId(0);
        assert!(matches!(
            gc_node_retention_decision(
                stale_id,
                stale,
                &mut last_seen_frame,
                root_id,
                root_id,
                frame_id,
                cutoff,
                &keep_alive_view_cache_elements,
                Some(&reachable),
                false,
                &reachable_from_view_cache_roots,
            ),
            GcNodeRetentionDecision::Drop
        ));
    }

    #[test]
    fn keep_alive_view_cache_membership_ignores_stale_nested_cache_roots() {
        let mut ui: UiTree = UiTree::new();
        ui.set_window(AppWindowId::default());

        let outer_node = ui.create_node(TestWidget);
        let stale_inner_node = ui.create_node(TestWidget);
        let stale_leaf_node = ui.create_node(TestWidget);
        let outer = GlobalElementId(960);
        let inner = GlobalElementId(961);
        let leaf = GlobalElementId(962);

        ui.set_root(outer_node);
        ui.set_node_element(outer_node, Some(outer));
        ui.set_node_element(stale_inner_node, Some(inner));
        ui.set_node_element(stale_leaf_node, Some(leaf));

        let mut window_state = crate::elements::WindowElementState::default();
        window_state.set_node_entry(
            outer,
            NodeEntry {
                node: outer_node,
                last_seen_frame: FrameId(1),
                root: outer,
            },
        );
        window_state.set_node_entry(
            inner,
            NodeEntry {
                node: stale_inner_node,
                last_seen_frame: FrameId(0),
                root: outer,
            },
        );
        window_state.set_node_entry(
            leaf,
            NodeEntry {
                node: stale_leaf_node,
                last_seen_frame: FrameId(0),
                root: outer,
            },
        );
        window_state.mark_view_cache_reuse_root(outer);
        window_state.record_view_cache_subtree_elements(outer, vec![outer, inner, leaf]);
        window_state.record_view_cache_subtree_elements(inner, vec![inner, leaf]);

        let mut keep_alive_view_cache_elements: HashSet<GlobalElementId> = HashSet::new();
        let mut visited_roots: HashSet<GlobalElementId> = HashSet::new();
        let mut stack: Vec<GlobalElementId> = Vec::new();
        collect_keep_alive_view_cache_elements_in_place(
            &mut ui,
            &window_state,
            &mut keep_alive_view_cache_elements,
            &mut visited_roots,
            &mut stack,
        );

        assert!(
            keep_alive_view_cache_elements.contains(&outer),
            "expected live reused cache root to stay in the keep-alive closure"
        );
        assert!(
            !keep_alive_view_cache_elements.contains(&inner),
            "stale nested cache root membership must not recurse into detached roots"
        );
        assert!(
            !keep_alive_view_cache_elements.contains(&leaf),
            "stale nested descendants must not remain in the keep-alive closure"
        );
    }
}

fn push_existing_subtree_children(
    ui: &UiTree,
    window_frame: &WindowFrame,
    node: NodeId,
    stack: &mut Vec<NodeId>,
) {
    // GC reachability should be conservative: a retained subtree can temporarily have incomplete
    // `UiTree` child edges (eg. during view-cache reuse) while the `WindowFrame` still retains the
    // authoritative element-tree edges. Prefer the union of both sources so we don't misclassify
    // a still-live subtree as detached.
    let ui_children = ui.children(node);
    if !ui_children.is_empty() {
        stack.extend(ui_children.iter().copied());
    }
    if let Some(frame_children) = window_frame.children.get(node) {
        if ui_children.is_empty() {
            stack.extend(frame_children.iter().copied());
        } else {
            for &child in frame_children.iter() {
                if !ui_children.contains(&child) {
                    stack.push(child);
                }
            }
        }
    }
}

fn inherit_cached_products_for_existing_subtree(
    ui: &mut UiTree,
    window_state: &mut crate::elements::WindowElementState,
    window_frame: &WindowFrame,
    root: NodeId,
    frame_id: FrameId,
    root_id: GlobalElementId,
    allow_detached: bool,
) {
    let mut stack: Vec<NodeId> = vec![root];
    let mut scanned_nodes = 0usize;
    while let Some(node) = stack.pop() {
        scanned_nodes = scanned_nodes.saturating_add(1);
        if let Some(record) = window_frame.instances.get(node) {
            let element = record.element;
            window_state.mark_authoring_identity_seen(element);
            window_state.touch_observed_models_for_element_if_recorded(element);
            window_state.touch_observed_globals_for_element_if_recorded(element);
            window_state.touch_observed_environment_for_element_if_recorded(element);
            window_state.touch_observed_layout_queries_for_element_if_recorded(element);
            window_state.touch_action_route_fallback_root_if_recorded(element);
            if let Some(boundary) =
                window_state.touch_retained_subtree_boundary_if_recorded(element)
            {
                inherit_retention_boundary_products(
                    ui,
                    window_state,
                    boundary,
                    frame_id,
                    root_id,
                    allow_detached,
                );
            }
            if matches!(&record.instance, ElementInstance::ViewCache(_)) {
                // A reused parent skips every nested authoring closure. Preserve each accepted
                // nested cache boundary from the mounted subtree so it remains independently
                // reusable if an ancestor rebuilds on the next frame.
                window_state.touch_view_cache_key_if_recorded(element);
                window_state.inherit_view_cache_state_if_recorded(element);
                window_state.touch_view_cache_layout_query_regions_if_recorded(element);
                window_state.touch_view_cache_authoring_identities_if_recorded(element);
                let _ = window_state
                    .revalidate_view_cache_subtree_and_touch_kernel_state_if_recorded(
                        element,
                        frame_id,
                        root_id,
                        |member, seeded| {
                            if allow_detached {
                                ui.resolve_reusable_node_for_element_seeded(member, seeded)
                            } else {
                                ui.resolve_live_attached_node_for_element_seeded(member, seeded)
                            }
                        },
                    );
            }
        }

        push_existing_subtree_children(ui, window_frame, node, &mut stack);
    }
    ui.debug_record_retained_subtree_membership_scan(scanned_nodes);
}

fn inherit_retention_boundary_products(
    ui: &mut UiTree,
    window_state: &mut crate::elements::WindowElementState,
    boundary: GlobalElementId,
    frame_id: FrameId,
    root_id: GlobalElementId,
    allow_detached: bool,
) {
    let _ = window_state.touch_retained_subtree_products_if_recorded(
        boundary,
        frame_id,
        root_id,
        |member, seeded| {
            if allow_detached {
                ui.resolve_reusable_node_for_element_seeded(member, seeded)
            } else {
                ui.resolve_live_attached_node_for_element_seeded(member, seeded)
            }
        },
    );
}

fn collect_scroll_handle_bindings(
    element: GlobalElementId,
    instance: &ElementInstance,
    window_state: &mut crate::elements::WindowElementState,
    out: &mut Vec<crate::declarative::frame::ScrollHandleBinding>,
) {
    use crate::declarative::frame::ScrollHandleBindingRole;

    match instance {
        ElementInstance::VirtualList(props) => {
            let handle = props.scroll_handle.base_handle();
            out.push(crate::declarative::frame::ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element,
                handle: handle.clone(),
                role: ScrollHandleBindingRole::VirtualList,
            });
        }
        ElementInstance::Scroll(props) => {
            let (handle, role) = match props.scroll_handle.as_ref() {
                Some(handle) => (
                    handle.clone(),
                    ScrollHandleBindingRole::ExternalScroll { axis: props.axis },
                ),
                None => (
                    window_state.with_scroll_state(element, |state| state.scroll_handle.clone()),
                    ScrollHandleBindingRole::PublicationOwnedScroll { axis: props.axis },
                ),
            };
            out.push(crate::declarative::frame::ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element,
                handle,
                role,
            });
        }
        ElementInstance::WheelRegion(props) => {
            out.push(crate::declarative::frame::ScrollHandleBinding {
                handle_key: props.scroll_handle.binding_key(),
                element,
                handle: props.scroll_handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            });
        }
        ElementInstance::ScrollContentTransform(props) => {
            out.push(crate::declarative::frame::ScrollHandleBinding {
                handle_key: props.scroll_handle.binding_key(),
                element,
                handle: props.scroll_handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            });
        }
        ElementInstance::Scrollbar(props) => {
            out.push(crate::declarative::frame::ScrollHandleBinding {
                handle_key: props.scroll_handle.binding_key(),
                element,
                handle: props.scroll_handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            });
        }
        _ => {}
    }
}
