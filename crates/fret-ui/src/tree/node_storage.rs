use super::*;
use fret_core::{NodeId, Px};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct ViewCacheFlags {
    pub(super) enabled: bool,
    pub(super) parent_layout_dependency: ViewCacheParentLayoutDependency,
    /// Whether the cache root's own box is layout-definite (i.e. it does not size-to-content).
    ///
    /// This is used to decide whether layout/hit-test invalidations can be truncated at the cache
    /// root when view caching is active. Auto-sized cache roots must allow invalidations to reach
    /// ancestors so the root can be placed before running contained relayouts.
    pub(super) layout_definite: bool,
}

impl ViewCacheFlags {
    pub(super) fn from_contain_layout_when_bounds_known(
        enabled: bool,
        contain_layout_when_bounds_known: bool,
        layout_definite: bool,
    ) -> Self {
        Self {
            enabled,
            parent_layout_dependency:
                ViewCacheParentLayoutDependency::from_contain_layout_when_bounds_known(
                    contain_layout_when_bounds_known,
                ),
            layout_definite,
        }
    }

    pub(super) fn layout_contained_when_bounds_known(self) -> bool {
        self.parent_layout_dependency == ViewCacheParentLayoutDependency::ContainedWhenBoundsKnown
    }

    #[cfg(test)]
    pub(crate) fn test_set_layout_contained_when_bounds_known(&mut self, value: bool) {
        self.parent_layout_dependency =
            ViewCacheParentLayoutDependency::from_contain_layout_when_bounds_known(value);
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewCacheParentLayoutDependency {
    #[default]
    ParentDependent,
    ContainedWhenBoundsKnown,
}

impl ViewCacheParentLayoutDependency {
    fn from_contain_layout_when_bounds_known(value: bool) -> Self {
        if value {
            Self::ContainedWhenBoundsKnown
        } else {
            Self::ParentDependent
        }
    }

    pub(super) fn as_debug_str(self) -> &'static str {
        match self {
            Self::ParentDependent => "parent_dependent",
            Self::ContainedWhenBoundsKnown => "contained_when_bounds_known",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChildrenWritePolicy {
    #[default]
    Standard,
    Barrier,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct NodeMeasureCacheKey {
    pub(super) known_w_bits: Option<u32>,
    pub(super) known_h_bits: Option<u32>,
    pub(super) avail_w: (u8, u32),
    pub(super) avail_h: (u8, u32),
    pub(super) scale_bits: u32,
    pub(super) text_style_present: bool,
    pub(super) text_style_fingerprint: u64,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct NodeMeasureCache {
    pub(super) key: NodeMeasureCacheKey,
    pub(super) size: Size,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct TextWrapNoneMeasureCache {
    pub(super) fingerprint: u64,
    pub(super) size: Size,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct TextWrappedMeasureCache {
    pub(super) fingerprint: u64,
    pub(super) constraints_max_width: Option<Px>,
    pub(super) measured_size: Size,
    pub(super) clamped_size: Size,
}

#[derive(Debug, Default, Clone)]
pub(super) struct TextWrappedMeasureCaches {
    entries: Vec<TextWrappedMeasureCache>,
}

impl TextWrappedMeasureCaches {
    const MAX_ENTRIES: usize = 8;

    pub(super) fn get(
        &self,
        fingerprint: u64,
        constraints_max_width: Option<Px>,
    ) -> Option<TextWrappedMeasureCache> {
        self.entries.iter().rev().copied().find(|cache| {
            cache.fingerprint == fingerprint && cache.constraints_max_width == constraints_max_width
        })
    }

    pub(super) fn latest_for_fingerprint(
        &self,
        fingerprint: u64,
    ) -> Option<TextWrappedMeasureCache> {
        self.entries
            .iter()
            .rev()
            .copied()
            .find(|cache| cache.fingerprint == fingerprint)
    }

    pub(super) fn insert(&mut self, entry: TextWrappedMeasureCache) {
        self.entries
            .retain(|cache| cache.fingerprint == entry.fingerprint);

        if let Some(index) = self
            .entries
            .iter()
            .position(|cache| cache.constraints_max_width == entry.constraints_max_width)
        {
            self.entries.remove(index);
        }

        if self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }
}

/// Production node lifecycle enters through this sealed kernel. The test-only branch preserves
/// focused mechanism probes without making a trait object part of the shipping graph.
pub(super) enum NodeKernel {
    Element(Box<crate::declarative::ElementKernelState>),
    #[cfg(test)]
    TestBehavior(Box<dyn TestNodeBehavior>),
}

macro_rules! dispatch_node_kernel {
    ($kernel:expr, $method:ident($($arg:expr),* $(,)?)) => {
        match $kernel {
            NodeKernel::Element(element) => element.$method($($arg),*),
            #[cfg(test)]
            NodeKernel::TestBehavior(behavior) => behavior.$method($($arg),*),
        }
    };
}

impl NodeKernel {
    pub(super) fn element(element: GlobalElementId) -> Self {
        Self::Element(Box::new(crate::declarative::ElementKernelState::new(
            element,
        )))
    }

    #[cfg(test)]
    pub(super) fn test_behavior(behavior: impl TestNodeBehavior + 'static) -> Self {
        Self::TestBehavior(Box::new(behavior))
    }
}

impl NodeKernel {
    pub(super) fn event_capture(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        dispatch_node_kernel!(self, event_capture(cx, event));
    }

    pub(super) fn event_observer(&mut self, cx: &mut crate::widget::ObserverCx<'_>, event: &Event) {
        dispatch_node_kernel!(self, event_observer(cx, event));
    }

    pub(super) fn debug_type_name(&self) -> &'static str {
        dispatch_node_kernel!(self, debug_type_name())
    }

    pub(super) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        dispatch_node_kernel!(self, event(cx, event));
    }

    pub(super) fn command(
        &mut self,
        cx: &mut CommandCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> bool {
        dispatch_node_kernel!(self, command(cx, command))
    }

    pub(super) fn command_availability(
        &self,
        cx: &mut crate::widget::CommandAvailabilityCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> CommandAvailability {
        dispatch_node_kernel!(self, command_availability(cx, command))
    }

    pub(super) fn accessibility_action_capabilities(
        &self,
        cx: &mut crate::accessibility::AccessibilityActionQueryCx<'_>,
    ) -> crate::accessibility::AccessibilityActionCapabilities {
        dispatch_node_kernel!(self, accessibility_action_capabilities(cx))
    }

    pub(super) fn validate_accessibility_action(
        &self,
        action: &fret_core::SemanticsAction,
    ) -> Result<(), fret_core::SemanticsActionRejectReason> {
        dispatch_node_kernel!(self, validate_accessibility_action(action))
    }

    pub(super) fn accessibility_action(
        &mut self,
        cx: &mut crate::accessibility::AccessibilityActionCx<'_>,
        action: &fret_core::SemanticsAction,
    ) {
        dispatch_node_kernel!(self, accessibility_action(cx, action));
    }

    pub(super) fn cleanup_resources(&mut self, services: &mut dyn UiServices) {
        dispatch_node_kernel!(self, cleanup_resources(services));
    }

    pub(super) fn render_transform(&self, bounds: Rect) -> Option<Transform2D> {
        dispatch_node_kernel!(self, render_transform(bounds))
    }

    pub(super) fn children_render_transform(&self, bounds: Rect) -> Option<Transform2D> {
        dispatch_node_kernel!(self, children_render_transform(bounds))
    }

    pub(super) fn cursor_icon_at(
        &self,
        bounds: Rect,
        position: Point,
        input_ctx: &fret_runtime::InputContext,
    ) -> Option<fret_core::CursorIcon> {
        dispatch_node_kernel!(self, cursor_icon_at(bounds, position, input_ctx))
    }

    pub(super) fn clips_hit_test(&self, bounds: Rect) -> bool {
        dispatch_node_kernel!(self, clips_hit_test(bounds))
    }

    pub(super) fn clip_hit_test_corner_radii(&self, bounds: Rect) -> Option<Corners> {
        dispatch_node_kernel!(self, clip_hit_test_corner_radii(bounds))
    }

    pub(super) fn hit_test(&self, bounds: Rect, position: Point) -> bool {
        dispatch_node_kernel!(self, hit_test(bounds, position))
    }

    pub(super) fn hit_test_children(&self, bounds: Rect, position: Point) -> bool {
        dispatch_node_kernel!(self, hit_test_children(bounds, position))
    }

    pub(super) fn semantics_present(&self) -> bool {
        dispatch_node_kernel!(self, semantics_present())
    }

    pub(super) fn semantics_children(&self) -> bool {
        dispatch_node_kernel!(self, semantics_children())
    }

    pub(super) fn sync_interactivity_gate(&mut self, present: bool, interactive: bool) {
        dispatch_node_kernel!(self, sync_interactivity_gate(present, interactive));
    }

    pub(super) fn sync_hit_test_gate(&mut self, hit_test: bool) {
        dispatch_node_kernel!(self, sync_hit_test_gate(hit_test));
    }

    pub(super) fn sync_focus_traversal_gate(&mut self, traverse: bool) {
        dispatch_node_kernel!(self, sync_focus_traversal_gate(traverse));
    }

    pub(super) fn focus_traversal_children(&self) -> bool {
        dispatch_node_kernel!(self, focus_traversal_children())
    }

    pub(super) fn is_focusable(&self) -> bool {
        dispatch_node_kernel!(self, is_focusable())
    }

    pub(super) fn is_text_input(&self) -> bool {
        dispatch_node_kernel!(self, is_text_input())
    }

    pub(super) fn platform_text_input_snapshot(
        &self,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        dispatch_node_kernel!(self, platform_text_input_snapshot())
    }

    pub(super) fn platform_text_input_selected_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        dispatch_node_kernel!(self, platform_text_input_selected_range_utf16())
    }

    pub(super) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        dispatch_node_kernel!(self, platform_text_input_marked_range_utf16())
    }

    pub(super) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        dispatch_node_kernel!(self, platform_text_input_text_for_range_utf16(range))
    }

    pub(super) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        dispatch_node_kernel!(self, platform_text_input_bounds_for_range_utf16(cx, range))
    }

    pub(super) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        dispatch_node_kernel!(
            self,
            platform_text_input_character_index_for_point_utf16(cx, point)
        )
    }

    pub(super) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        dispatch_node_kernel!(
            self,
            platform_text_input_replace_text_in_range_utf16(cx, range, text)
        )
    }

    pub(super) fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        dispatch_node_kernel!(
            self,
            platform_text_input_replace_and_mark_text_in_range_utf16(
                cx, range, text, marked, selected
            )
        )
    }

    pub(super) fn scroll_by(
        &mut self,
        cx: &mut crate::widget::ScrollByCx<'_>,
        delta: Point,
    ) -> crate::widget::ScrollByResult {
        dispatch_node_kernel!(self, scroll_by(cx, delta))
    }

    pub(super) fn can_scroll_descendant_into_view(&self) -> bool {
        dispatch_node_kernel!(self, can_scroll_descendant_into_view())
    }

    pub(super) fn scroll_descendant_into_view(
        &mut self,
        cx: &mut crate::widget::ScrollIntoViewCx<'_>,
        descendant_bounds: Rect,
    ) -> crate::widget::ScrollIntoViewResult {
        dispatch_node_kernel!(self, scroll_descendant_into_view(cx, descendant_bounds))
    }

    pub(super) fn measure(&mut self, cx: &mut crate::widget::MeasureCx<'_>) -> Size {
        dispatch_node_kernel!(self, measure(cx))
    }

    pub(super) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        dispatch_node_kernel!(self, layout(cx))
    }

    pub(super) fn prepaint(&mut self, cx: &mut crate::widget::PrepaintCx<'_>) {
        dispatch_node_kernel!(self, prepaint(cx));
    }

    pub(super) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        dispatch_node_kernel!(self, paint(cx));
    }

    pub(super) fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        dispatch_node_kernel!(self, semantics(cx));
    }
}

pub(super) struct Node {
    pub(super) kernel: Option<NodeKernel>,
    pub(super) element: Option<crate::elements::GlobalElementId>,
    pub(super) element_binding_generation: u64,
    pub(super) parent: Option<NodeId>,
    pub(super) children: Vec<NodeId>,
    pub(super) children_write_policy: ChildrenWritePolicy,
    pub(super) bounds: Rect,
    pub(super) bounds_written_paint_pass: u64,
    pub(super) measured_size: Size,
    pub(super) paint_geometry_fingerprint: u64,
    pub(super) inherited_text_style_fingerprint: Option<u64>,
    pub(super) paint_passthrough: Option<NodePaintPassthrough>,
    pub(super) measure_cache: Option<NodeMeasureCache>,
    pub(super) text_wrap_none_measure_cache: Option<TextWrapNoneMeasureCache>,
    pub(super) text_wrapped_measure_cache: Option<TextWrappedMeasureCaches>,
    pub(super) invalidation: InvalidationFlags,
    pub(super) semantics_dirty: bool,
    pub(super) subtree_semantics_dirty_count: u32,
    pub(super) subtree_layout_dirty_count: u32,
    pub(super) layout_dirty_children_suppressed: bool,
    pub(super) paint_invalidated_by_hit_test_only: bool,
    pub(super) prepaint_hit_test: Option<PrepaintHitTestCache>,
    pub(super) widget_prepaint_enabled: bool,
    pub(super) view_cache: ViewCacheFlags,
    pub(super) view_cache_needs_rerender: bool,
    pub(super) text_boundary_mode_override: Option<fret_runtime::TextBoundaryMode>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped_cache_entry(fingerprint: u64, width: f32, height: f32) -> TextWrappedMeasureCache {
        TextWrappedMeasureCache {
            fingerprint,
            constraints_max_width: Some(Px(width)),
            measured_size: Size::new(Px(width), Px(height)),
            clamped_size: Size::new(Px(width), Px(height)),
        }
    }

    #[test]
    fn text_wrapped_measure_cache_keeps_multiple_widths_for_same_fingerprint() {
        let mut caches = TextWrappedMeasureCaches::default();
        caches.insert(wrapped_cache_entry(7, 100.0, 20.0));
        caches.insert(wrapped_cache_entry(7, 200.0, 30.0));

        assert_eq!(
            caches
                .get(7, Some(Px(100.0)))
                .map(|entry| entry.measured_size.height),
            Some(Px(20.0))
        );
        assert_eq!(
            caches
                .get(7, Some(Px(200.0)))
                .map(|entry| entry.measured_size.height),
            Some(Px(30.0))
        );
    }

    #[test]
    fn text_wrapped_measure_cache_replaces_width_and_evicts_oldest() {
        let mut caches = TextWrappedMeasureCaches::default();
        caches.insert(wrapped_cache_entry(7, 100.0, 20.0));
        caches.insert(wrapped_cache_entry(7, 100.0, 24.0));

        assert_eq!(caches.entries.len(), 1);
        assert_eq!(
            caches
                .get(7, Some(Px(100.0)))
                .map(|entry| entry.measured_size.height),
            Some(Px(24.0))
        );

        for index in 0..TextWrappedMeasureCaches::MAX_ENTRIES {
            caches.insert(wrapped_cache_entry(7, 200.0 + index as f32, 40.0));
        }

        assert_eq!(caches.entries.len(), TextWrappedMeasureCaches::MAX_ENTRIES);
        assert!(caches.get(7, Some(Px(100.0))).is_none());
    }

    #[test]
    fn text_wrapped_measure_cache_drops_stale_fingerprints() {
        let mut caches = TextWrappedMeasureCaches::default();
        caches.insert(wrapped_cache_entry(7, 100.0, 20.0));
        caches.insert(wrapped_cache_entry(8, 100.0, 30.0));

        assert!(caches.get(7, Some(Px(100.0))).is_none());
        assert_eq!(
            caches
                .latest_for_fingerprint(8)
                .map(|entry| entry.measured_size.height),
            Some(Px(30.0))
        );
    }

    #[test]
    fn element_node_uses_the_sealed_kernel_state() {
        let node = Node::new_element(crate::elements::GlobalElementId(42));

        assert!(matches!(node.kernel, Some(NodeKernel::Element(_))));
        assert_eq!(node.element, None);
        assert_eq!(node.element_binding_generation, 0);
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct PrepaintHitTestCache {
    pub(super) render_transform_inv: Option<Transform2D>,
    pub(super) children_render_transform_inv: Option<Transform2D>,
    pub(super) clips_hit_test: bool,
    pub(super) clip_hit_test_corner_radii: Option<Corners>,
    pub(super) is_focusable: bool,
    pub(super) focus_traversal_children: bool,
    pub(super) can_scroll_descendant_into_view: bool,
}

impl Node {
    pub(super) fn new_element(element: GlobalElementId) -> Self {
        Self::new_with_kernel(NodeKernel::element(element))
    }

    fn new_with_kernel(kernel: NodeKernel) -> Self {
        Self {
            kernel: Some(kernel),
            element: None,
            element_binding_generation: 0,
            parent: None,
            children: Vec::new(),
            children_write_policy: ChildrenWritePolicy::Standard,
            bounds: Rect::default(),
            bounds_written_paint_pass: 0,
            measured_size: Size::default(),
            paint_geometry_fingerprint: 0,
            inherited_text_style_fingerprint: None,
            paint_passthrough: None,
            measure_cache: None,
            text_wrap_none_measure_cache: None,
            text_wrapped_measure_cache: None,
            invalidation: InvalidationFlags {
                layout: true,
                paint: true,
                hit_test: true,
            },
            semantics_dirty: true,
            subtree_semantics_dirty_count: 1,
            subtree_layout_dirty_count: 1,
            layout_dirty_children_suppressed: false,
            paint_invalidated_by_hit_test_only: false,
            prepaint_hit_test: None,
            widget_prepaint_enabled: false,
            view_cache: ViewCacheFlags::default(),
            view_cache_needs_rerender: false,
            text_boundary_mode_override: None,
        }
    }

    #[cfg(test)]
    pub(super) fn new_test_behavior(behavior: impl TestNodeBehavior + 'static) -> Self {
        Self::new_with_kernel(NodeKernel::test_behavior(behavior))
    }

    #[cfg(test)]
    pub(super) fn replace_test_behavior(&mut self, behavior: impl TestNodeBehavior + 'static) {
        self.kernel = Some(NodeKernel::test_behavior(behavior));
    }

    #[cfg(test)]
    pub(super) fn new_for_element(
        element: GlobalElementId,
        behavior: impl TestNodeBehavior + 'static,
    ) -> Self {
        let mut node = Self::new_test_behavior(behavior);
        node.element = Some(element);
        node.element_binding_generation = 1;
        node
    }
}
