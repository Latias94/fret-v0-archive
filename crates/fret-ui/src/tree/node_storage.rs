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
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            enabled: _,
            parent_layout_dependency,
            layout_definite: _,
        } = self;
        parent_layout_dependency.retained_product_is_code_free()
    }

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
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::ParentDependent | Self::ContainedWhenBoundsKnown => true,
        }
    }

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

impl ChildrenWritePolicy {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Standard | Self::Barrier => true,
        }
    }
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

impl NodeMeasureCacheKey {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            known_w_bits: _,
            known_h_bits: _,
            avail_w: _,
            avail_h: _,
            scale_bits: _,
            text_style_present: _,
            text_style_fingerprint: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct NodeMeasureCache {
    pub(super) key: NodeMeasureCacheKey,
    pub(super) size: Size,
}

impl NodeMeasureCache {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self { key, size: _ } = self;
        key.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct TextWrapNoneMeasureCache {
    pub(super) fingerprint: u64,
    pub(super) size: Size,
}

impl TextWrapNoneMeasureCache {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            fingerprint: _,
            size: _,
        } = self;
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct TextWrappedMeasureCache {
    pub(super) fingerprint: u64,
    pub(super) constraints_max_width: Option<Px>,
    pub(super) measured_size: Size,
    pub(super) clamped_size: Size,
}

impl TextWrappedMeasureCache {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            fingerprint: _,
            constraints_max_width: _,
            measured_size: _,
            clamped_size: _,
        } = self;
        true
    }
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

    fn retained_product_is_code_free(&self) -> bool {
        let Self { entries } = self;
        entries
            .iter()
            .all(TextWrappedMeasureCache::retained_product_is_code_free)
    }
}

impl NodePaintPassthrough {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            paint_children: _,
            clip: _,
            clip_corner_radii: _,
            foreground: _,
        } = self;
        true
    }
}

impl InvalidationFlags {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            layout: _,
            paint: _,
            hit_test: _,
        } = self;
        true
    }
}

const fn text_boundary_mode_is_code_free(mode: &fret_runtime::TextBoundaryMode) -> bool {
    match mode {
        fret_runtime::TextBoundaryMode::UnicodeWord
        | fret_runtime::TextBoundaryMode::Identifier => true,
    }
}

/// Production node lifecycle enters through this sealed kernel. The test-only branch preserves
/// focused mechanism probes without making a trait object part of the shipping graph.
pub(super) enum NodeKernel {
    Element(ElementKernelStorage),
    #[cfg(test)]
    TestBehavior(Box<dyn TestNodeBehavior>),
}

/// A candidate retains only identity until post-publication kernel custody arrives.
///
/// Keeping this state inside the element branch also seals the two direct platform text-input
/// routes without adding a candidate execution fallback outside this module.
pub(super) enum ElementKernelStorage {
    Installed(Box<crate::declarative::ElementKernelState>),
    Pending(crate::declarative::ElementRecord),
}

impl ElementKernelStorage {
    #[track_caller]
    fn installed(&self) -> &crate::declarative::ElementKernelState {
        match self {
            Self::Installed(element) => element,
            Self::Pending(record) => {
                panic!("pending element kernel cannot execute before custody transfer: {record:?}")
            }
        }
    }

    #[track_caller]
    fn installed_mut(&mut self) -> &mut crate::declarative::ElementKernelState {
        match self {
            Self::Installed(element) => element,
            Self::Pending(record) => {
                panic!("pending element kernel cannot execute before custody transfer: {record:?}")
            }
        }
    }

    fn record(&self) -> crate::declarative::ElementRecord {
        match self {
            Self::Installed(element) => element.record(),
            Self::Pending(record) => *record,
        }
    }

    fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Installed(element) => element.retained_product_is_code_free(),
            Self::Pending(record) => record.retained_product_is_code_free(),
        }
    }

    fn can_transfer_virtual_row_custody(&self) -> bool {
        match self {
            Self::Installed(element) => element.can_transfer_virtual_row_custody(),
            Self::Pending(_) => false,
        }
    }

    fn debug_type_name(&self) -> &'static str {
        match self {
            Self::Installed(element) => element.debug_type_name(),
            Self::Pending(_) => "PendingElementKernel",
        }
    }

    fn cleanup_resources(&mut self, services: &mut dyn UiServices) {
        match self {
            Self::Installed(element) => element.cleanup_resources(services),
            Self::Pending(_) => {}
        }
    }

    pub(super) fn platform_text_input_frame_in_phase(
        &self,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        node: NodeId,
    ) -> Option<crate::declarative::PlatformTextInputFrame> {
        self.installed()
            .platform_text_input_frame_in_phase(phase, app, window, node)
    }

    pub(super) fn platform_text_input_is_live_in_phase(
        &self,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        app: &mut fret_runtime::Application,
        window: AppWindowId,
        node: NodeId,
    ) -> bool {
        self.installed()
            .platform_text_input_is_live_in_phase(phase, app, window, node)
    }
}

impl NodeKernel {
    pub(super) fn continue_controlled_text(
        &mut self,
        props: crate::element::TextInputProps,
        binding: Option<crate::authoring::UiHandlerBinding>,
        releases: Vec<fret_core::TextBlobId>,
    ) -> Result<(), ()> {
        if let Self::Element(ElementKernelStorage::Installed(kernel)) = self {
            kernel.continue_controlled_text(props, binding, releases)
        } else {
            Err(())
        }
    }
    pub(super) fn prepare_controlled_text_geometry(
        &mut self,
        cx: &mut crate::widget::LayoutCx<'_>,
        visual_rect_aabb: impl Fn(fret_core::Rect) -> fret_core::Rect,
    ) {
        if let Self::Element(ElementKernelStorage::Installed(kernel)) = self {
            kernel.prepare_controlled_text_geometry(cx, visual_rect_aabb);
        }
    }
    pub(super) fn stage_controlled_text(&mut self) -> bool {
        match self {
            Self::Element(ElementKernelStorage::Installed(kernel)) => {
                kernel.stage_controlled_text()
            }
            _ => false,
        }
    }
    pub(super) fn controlled_text_state(&self) -> Option<&crate::text_input::ControlledTextInput> {
        match self {
            Self::Element(ElementKernelStorage::Installed(kernel)) => {
                kernel.controlled_text_state()
            }
            _ => None,
        }
    }
    pub(super) fn take_controlled_text(
        &mut self,
    ) -> Option<Box<crate::text_input::ControlledTextInput>> {
        match self {
            Self::Element(ElementKernelStorage::Installed(kernel)) => kernel.take_controlled_text(),
            _ => None,
        }
    }
    pub(super) fn install_controlled_text(
        &mut self,
        input: Box<crate::text_input::ControlledTextInput>,
    ) -> Result<(), Box<crate::text_input::ControlledTextInput>> {
        match self {
            Self::Element(ElementKernelStorage::Installed(kernel)) => {
                kernel.install_controlled_text(input);
                Ok(())
            }
            _ => Err(input),
        }
    }
    pub(super) fn bind_text_edit_handler(
        &mut self,
        binding: crate::authoring::UiHandlerBinding,
    ) -> bool {
        match self {
            Self::Element(element) => element.installed_mut().bind_text_edit_handler(binding),
            #[cfg(test)]
            Self::TestBehavior(_) => false,
        }
    }

    pub(super) fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Element(element) => element.retained_product_is_code_free(),
            #[cfg(test)]
            Self::TestBehavior(_) => false,
        }
    }

    pub(super) fn can_transfer_virtual_row_custody(&self) -> bool {
        match self {
            Self::Element(element) => element.can_transfer_virtual_row_custody(),
            #[cfg(test)]
            Self::TestBehavior(_) => false,
        }
    }

    pub(super) fn element(record: crate::declarative::ElementRecord) -> Self {
        Self::Element(ElementKernelStorage::Installed(Box::new(
            crate::declarative::ElementKernelState::new(record),
        )))
    }

    pub(super) fn pending_element(record: crate::declarative::ElementRecord) -> Self {
        Self::Element(ElementKernelStorage::Pending(record))
    }

    pub(super) fn element_record(&self) -> Option<crate::declarative::ElementRecord> {
        match self {
            Self::Element(element) => Some(element.record()),
            #[cfg(test)]
            Self::TestBehavior(_) => None,
        }
    }

    pub(super) fn replace_element_record(
        &mut self,
        record: crate::declarative::ElementRecord,
    ) -> Option<crate::declarative::ElementRecord> {
        match self {
            Self::Element(element) => Some(element.installed_mut().replace_record(record)),
            #[cfg(test)]
            Self::TestBehavior(_) => None,
        }
    }

    pub(super) fn set_virtual_list_scroll_offset(&mut self, axis: fret_core::Axis, offset: Px) {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .set_virtual_list_scroll_offset(axis, offset),
            #[cfg(test)]
            Self::TestBehavior(_) => {}
        }
    }

    #[cfg(test)]
    pub(super) fn test_behavior(behavior: impl TestNodeBehavior + 'static) -> Self {
        Self::TestBehavior(Box::new(behavior))
    }
}

impl NodeKernel {
    pub(super) fn event_capture(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        match self {
            Self::Element(element) => element.installed_mut().event_capture(cx, event),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.event_capture(cx, event),
        }
    }

    pub(super) fn event_observer(&mut self, cx: &mut crate::widget::ObserverCx<'_>, event: &Event) {
        match self {
            Self::Element(element) => element.installed_mut().event_observer(cx, event),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.event_observer(cx, event),
        }
    }

    pub(super) fn debug_type_name(&self) -> &'static str {
        match self {
            Self::Element(element) => element.debug_type_name(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.debug_type_name(),
        }
    }

    pub(super) fn event(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &Event,
        activation_handler: Option<crate::authoring::UiHandlerBinding>,
    ) {
        match self {
            Self::Element(element) => element.installed_mut().event(cx, event, activation_handler),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.event(cx, event),
        }
    }

    pub(super) fn command(
        &mut self,
        cx: &mut CommandCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> bool {
        match self {
            Self::Element(element) => element.installed_mut().command(cx, command),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.command(cx, command),
        }
    }

    pub(super) fn command_availability(
        &self,
        cx: &mut crate::widget::CommandAvailabilityCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> CommandAvailability {
        match self {
            Self::Element(element) => element.installed().command_availability(cx, command),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.command_availability(cx, command),
        }
    }

    pub(super) fn accessibility_action_capabilities(
        &self,
        cx: &mut crate::accessibility::AccessibilityActionQueryCx<'_>,
    ) -> crate::accessibility::AccessibilityActionCapabilities {
        match self {
            Self::Element(element) => element.installed().accessibility_action_capabilities(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.accessibility_action_capabilities(cx),
        }
    }

    pub(super) fn validate_accessibility_action(
        &self,
        action: &fret_core::SemanticsAction,
    ) -> Result<(), fret_core::SemanticsActionRejectReason> {
        match self {
            Self::Element(element) => element.installed().validate_accessibility_action(action),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.validate_accessibility_action(action),
        }
    }

    pub(super) fn accessibility_action(
        &mut self,
        cx: &mut crate::accessibility::AccessibilityActionCx<'_>,
        action: &fret_core::SemanticsAction,
    ) {
        match self {
            Self::Element(element) => element.installed_mut().accessibility_action(cx, action),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.accessibility_action(cx, action),
        }
    }

    pub(super) fn cleanup_resources(&mut self, services: &mut dyn UiServices) {
        match self {
            Self::Element(element) => element.cleanup_resources(services),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.cleanup_resources(services),
        }
    }

    pub(super) fn render_transform(&self, bounds: Rect) -> Option<Transform2D> {
        match self {
            Self::Element(element) => element.installed().render_transform(bounds),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.render_transform(bounds),
        }
    }

    pub(super) fn children_render_transform(&self, bounds: Rect) -> Option<Transform2D> {
        match self {
            Self::Element(element) => element.installed().children_render_transform(bounds),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.children_render_transform(bounds),
        }
    }

    pub(super) fn cursor_icon_at(
        &self,
        bounds: Rect,
        position: Point,
        input_ctx: &fret_runtime::InputContext,
    ) -> Option<fret_core::CursorIcon> {
        match self {
            Self::Element(element) => element
                .installed()
                .cursor_icon_at(bounds, position, input_ctx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.cursor_icon_at(bounds, position, input_ctx),
        }
    }

    pub(super) fn clips_hit_test(&self, bounds: Rect) -> bool {
        match self {
            Self::Element(element) => element.installed().clips_hit_test(bounds),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.clips_hit_test(bounds),
        }
    }

    pub(super) fn clip_hit_test_corner_radii(&self, bounds: Rect) -> Option<Corners> {
        match self {
            Self::Element(element) => element.installed().clip_hit_test_corner_radii(bounds),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.clip_hit_test_corner_radii(bounds),
        }
    }

    pub(super) fn hit_test(&self, bounds: Rect, position: Point) -> bool {
        match self {
            Self::Element(element) => element.installed().hit_test(bounds, position),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.hit_test(bounds, position),
        }
    }

    pub(super) fn hit_test_children(&self, bounds: Rect, position: Point) -> bool {
        match self {
            Self::Element(element) => element.installed().hit_test_children(bounds, position),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.hit_test_children(bounds, position),
        }
    }

    pub(super) fn semantics_present(&self) -> bool {
        match self {
            Self::Element(element) => element.installed().semantics_present(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.semantics_present(),
        }
    }

    pub(super) fn semantics_children(&self) -> bool {
        match self {
            Self::Element(element) => element.installed().semantics_children(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.semantics_children(),
        }
    }

    pub(super) fn sync_interactivity_gate(&mut self, present: bool, interactive: bool) {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .sync_interactivity_gate(present, interactive),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.sync_interactivity_gate(present, interactive),
        }
    }

    pub(super) fn sync_hit_test_gate(&mut self, hit_test: bool) {
        match self {
            Self::Element(element) => element.installed_mut().sync_hit_test_gate(hit_test),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.sync_hit_test_gate(hit_test),
        }
    }

    pub(super) fn sync_focus_traversal_gate(&mut self, traverse: bool) {
        match self {
            Self::Element(element) => element.installed_mut().sync_focus_traversal_gate(traverse),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.sync_focus_traversal_gate(traverse),
        }
    }

    pub(super) fn focus_traversal_children(&self) -> bool {
        match self {
            Self::Element(element) => element.installed().focus_traversal_children(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.focus_traversal_children(),
        }
    }

    pub(super) fn is_focusable(&self) -> bool {
        match self {
            Self::Element(element) => element.installed().is_focusable(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.is_focusable(),
        }
    }

    pub(super) fn is_text_input(&self) -> bool {
        match self {
            Self::Element(element) => element.installed().is_text_input(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.is_text_input(),
        }
    }

    pub(super) fn platform_text_input_snapshot(
        &self,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        match self {
            Self::Element(element) => element.installed().platform_text_input_snapshot(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.platform_text_input_snapshot(),
        }
    }

    pub(super) fn sync_platform_text_input_binding_in_phase(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
    ) -> bool {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .sync_platform_text_input_binding_in_phase(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.is_text_input(),
        }
    }

    pub(super) fn platform_text_input_selected_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        match self {
            Self::Element(element) => element
                .installed()
                .platform_text_input_selected_range_utf16(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.platform_text_input_selected_range_utf16(),
        }
    }

    pub(super) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        match self {
            Self::Element(element) => element.installed().platform_text_input_marked_range_utf16(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.platform_text_input_marked_range_utf16(),
        }
    }

    pub(super) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        match self {
            Self::Element(element) => element
                .installed()
                .platform_text_input_text_for_range_utf16(range),
            #[cfg(test)]
            Self::TestBehavior(behavior) => {
                behavior.platform_text_input_text_for_range_utf16(range)
            }
        }
    }

    pub(super) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .platform_text_input_bounds_for_range_utf16(cx, range),
            #[cfg(test)]
            Self::TestBehavior(behavior) => {
                behavior.platform_text_input_bounds_for_range_utf16(cx, range)
            }
        }
    }

    pub(super) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .platform_text_input_character_index_for_point_utf16(cx, point),
            #[cfg(test)]
            Self::TestBehavior(behavior) => {
                behavior.platform_text_input_character_index_for_point_utf16(cx, point)
            }
        }
    }

    pub(super) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .platform_text_input_replace_text_in_range_utf16(cx, range, text),
            #[cfg(test)]
            Self::TestBehavior(behavior) => {
                behavior.platform_text_input_replace_text_in_range_utf16(cx, range, text)
            }
        }
    }

    pub(super) fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .platform_text_input_replace_and_mark_text_in_range_utf16(
                    cx, range, text, marked, selected,
                ),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior
                .platform_text_input_replace_and_mark_text_in_range_utf16(
                    cx, range, text, marked, selected,
                ),
        }
    }

    pub(super) fn scroll_by(
        &mut self,
        cx: &mut crate::widget::ScrollByCx<'_>,
        delta: Point,
    ) -> crate::widget::ScrollByResult {
        match self {
            Self::Element(element) => element.installed_mut().scroll_by(cx, delta),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.scroll_by(cx, delta),
        }
    }

    pub(super) fn can_scroll_descendant_into_view(&self) -> bool {
        match self {
            Self::Element(element) => element.installed().can_scroll_descendant_into_view(),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.can_scroll_descendant_into_view(),
        }
    }

    pub(super) fn scroll_descendant_into_view(
        &mut self,
        cx: &mut crate::widget::ScrollIntoViewCx<'_>,
        descendant_bounds: Rect,
    ) -> crate::widget::ScrollIntoViewResult {
        match self {
            Self::Element(element) => element
                .installed_mut()
                .scroll_descendant_into_view(cx, descendant_bounds),
            #[cfg(test)]
            Self::TestBehavior(behavior) => {
                behavior.scroll_descendant_into_view(cx, descendant_bounds)
            }
        }
    }

    pub(super) fn measure(&mut self, cx: &mut crate::widget::MeasureCx<'_>) -> Size {
        match self {
            Self::Element(element) => element.installed_mut().measure(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.measure(cx),
        }
    }

    pub(super) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        match self {
            Self::Element(element) => element.installed_mut().layout(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.layout(cx),
        }
    }

    pub(super) fn prepaint(&mut self, cx: &mut crate::widget::PrepaintCx<'_>) {
        match self {
            Self::Element(element) => element.installed_mut().prepaint(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.prepaint(cx),
        }
    }

    pub(super) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        match self {
            Self::Element(element) => element.installed_mut().paint(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.paint(cx),
        }
    }

    pub(super) fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        match self {
            Self::Element(element) => element.installed_mut().semantics(cx),
            #[cfg(test)]
            Self::TestBehavior(behavior) => behavior.semantics(cx),
        }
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

impl Node {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            kernel,
            element: _,
            element_binding_generation: _,
            parent: _,
            children: _,
            children_write_policy,
            bounds: _,
            bounds_written_paint_pass: _,
            measured_size: _,
            paint_geometry_fingerprint: _,
            inherited_text_style_fingerprint: _,
            paint_passthrough,
            measure_cache,
            text_wrap_none_measure_cache,
            text_wrapped_measure_cache,
            invalidation,
            semantics_dirty: _,
            subtree_semantics_dirty_count: _,
            subtree_layout_dirty_count: _,
            layout_dirty_children_suppressed: _,
            paint_invalidated_by_hit_test_only: _,
            prepaint_hit_test,
            widget_prepaint_enabled: _,
            view_cache,
            view_cache_needs_rerender: _,
            text_boundary_mode_override,
        } = self;
        kernel
            .as_ref()
            .is_none_or(NodeKernel::retained_product_is_code_free)
            && children_write_policy.retained_product_is_code_free()
            && paint_passthrough
                .as_ref()
                .is_none_or(NodePaintPassthrough::retained_product_is_code_free)
            && measure_cache
                .as_ref()
                .is_none_or(NodeMeasureCache::retained_product_is_code_free)
            && text_wrap_none_measure_cache
                .as_ref()
                .is_none_or(TextWrapNoneMeasureCache::retained_product_is_code_free)
            && text_wrapped_measure_cache
                .as_ref()
                .is_none_or(TextWrappedMeasureCaches::retained_product_is_code_free)
            && invalidation.retained_product_is_code_free()
            && prepaint_hit_test
                .as_ref()
                .is_none_or(PrepaintHitTestCache::retained_product_is_code_free)
            && view_cache.retained_product_is_code_free()
            && text_boundary_mode_override
                .as_ref()
                .is_none_or(text_boundary_mode_is_code_free)
    }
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
        let element = crate::elements::GlobalElementId(42);
        let record = crate::declarative::ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::Spacer,
        );
        let node = Node::new_element(record);

        assert_eq!(
            node.kernel.as_ref().and_then(NodeKernel::element_record),
            Some(record)
        );
        assert_eq!(node.element, Some(element));
        assert_eq!(node.element_binding_generation, 1);
    }

    #[test]
    fn node_retained_product_inventory_recurses_through_populated_local_state() {
        let element = crate::elements::GlobalElementId(43);
        let record = crate::declarative::ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::Spacer,
        );
        let mut node = Node::new_element(record);
        let measure_key = NodeMeasureCacheKey {
            known_w_bits: Some(100.0_f32.to_bits()),
            known_h_bits: Some(40.0_f32.to_bits()),
            avail_w: (1, 200.0_f32.to_bits()),
            avail_h: (2, 300.0_f32.to_bits()),
            scale_bits: 1.0_f32.to_bits(),
            text_style_present: true,
            text_style_fingerprint: 17,
        };
        let mut wrapped = TextWrappedMeasureCaches::default();
        wrapped.insert(wrapped_cache_entry(17, 200.0, 40.0));

        node.children_write_policy = ChildrenWritePolicy::Barrier;
        node.paint_passthrough = Some(NodePaintPassthrough {
            paint_children: true,
            clip: true,
            clip_corner_radii: Some(Corners::all(Px(4.0))),
            foreground: Some(Color::TRANSPARENT),
        });
        node.measure_cache = Some(NodeMeasureCache {
            key: measure_key,
            size: Size::new(Px(100.0), Px(40.0)),
        });
        node.text_wrap_none_measure_cache = Some(TextWrapNoneMeasureCache {
            fingerprint: 17,
            size: Size::new(Px(100.0), Px(20.0)),
        });
        node.text_wrapped_measure_cache = Some(wrapped);
        node.invalidation = InvalidationFlags {
            layout: false,
            paint: true,
            hit_test: false,
        };
        node.prepaint_hit_test = Some(PrepaintHitTestCache {
            render_transform_inv: Some(Transform2D::IDENTITY),
            children_render_transform_inv: Some(Transform2D::IDENTITY),
            clips_hit_test: true,
            clip_hit_test_corner_radii: Some(Corners::all(Px(4.0))),
            is_focusable: true,
            focus_traversal_children: true,
            can_scroll_descendant_into_view: true,
        });
        node.view_cache = ViewCacheFlags::from_contain_layout_when_bounds_known(true, true, true);
        node.text_boundary_mode_override = Some(fret_runtime::TextBoundaryMode::Identifier);

        assert!(node.retained_product_is_code_free());
    }

    #[test]
    fn node_retained_product_inventory_rejects_test_behavior() {
        struct NoopBehavior;

        impl TestNodeBehavior for NoopBehavior {}

        let node = Node::new_test_behavior(NoopBehavior);

        assert!(!node.retained_product_is_code_free());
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

impl PrepaintHitTestCache {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            render_transform_inv: _,
            children_render_transform_inv: _,
            clips_hit_test: _,
            clip_hit_test_corner_radii: _,
            is_focusable: _,
            focus_traversal_children: _,
            can_scroll_descendant_into_view: _,
        } = self;
        true
    }
}

impl Node {
    pub(super) fn new_element(record: crate::declarative::ElementRecord) -> Self {
        let mut node = Self::new_with_kernel(NodeKernel::element(record));
        node.element = Some(record.element());
        node.element_binding_generation = 1;
        node
    }

    pub(super) fn new_pending_element(record: crate::declarative::ElementRecord) -> Self {
        let mut node = Self::new_with_kernel(NodeKernel::pending_element(record));
        node.element = Some(record.element());
        node.element_binding_generation = 1;
        node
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
