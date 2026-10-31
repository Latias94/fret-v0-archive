use super::frame::ElementInstance;
use super::prelude::*;
use super::{ElementRecord, KernelElementKind};
use crate::widget::{MeasureCx, PrepaintCx};

mod accessibility;
mod command;
mod event;
mod layout;
mod measure;
mod paint;
mod platform_text_input;
mod semantics;

pub(crate) use platform_text_input::PlatformTextInputFrame;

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

fn action_source_test_id_for_node_in_phase(
    phase: &crate::window_phase::WindowUiPhase<'_>,
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
) -> Option<std::sync::Arc<str>> {
    phase
        .with_frame_record(app, window, node, |record| {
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

impl CachedPreparedTextByWidth {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            width: _,
            blob: _,
            metrics: _,
            ink_pad_top: _,
            ink_pad_bottom: _,
        } = self;
        true
    }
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
    fn is_empty_for_virtual_row_custody(&self) -> bool {
        let Self {
            blob,
            metrics,
            ink_pad_top: _,
            ink_pad_bottom: _,
            prepared_scale_factor_bits,
            measured_scale_factor_bits,
            prepared_by_width,
            last_text,
            last_rich,
            last_style,
            last_wrap,
            last_overflow,
            last_align,
            last_ink_overflow,
            last_width,
            last_measure_width,
            last_font_stack_key,
        } = self;

        blob.is_none()
            && metrics.is_none()
            && prepared_scale_factor_bits.is_none()
            && measured_scale_factor_bits.is_none()
            && prepared_by_width.is_empty()
            && last_text.is_none()
            && last_rich.is_none()
            && last_style.is_none()
            && last_wrap.is_none()
            && last_overflow.is_none()
            && last_align.is_none()
            && last_ink_overflow.is_none()
            && last_width.is_none()
            && last_measure_width.is_none()
            && last_font_stack_key.is_none()
    }

    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            blob: _,
            metrics: _,
            ink_pad_top: _,
            ink_pad_bottom: _,
            prepared_scale_factor_bits: _,
            measured_scale_factor_bits: _,
            prepared_by_width,
            last_text: _,
            last_rich: _,
            last_style: _,
            last_wrap: _,
            last_overflow: _,
            last_align: _,
            last_ink_overflow: _,
            last_width: _,
            last_measure_width: _,
            last_font_stack_key: _,
        } = self;

        prepared_by_width
            .iter()
            .all(CachedPreparedTextByWidth::retained_product_is_code_free)
    }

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

impl SvgCacheKey {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Static { ptr: _, len: _ } | Self::Bytes { ptr: _, len: _ } => true,
        }
    }
}

impl SvgCache {
    fn is_empty_for_virtual_row_custody(&self) -> bool {
        let Self { key, svg } = self;
        key.is_none() && svg.is_none()
    }

    fn retained_product_is_code_free(&self) -> bool {
        let Self { key, svg: _ } = self;
        key.as_ref()
            .is_none_or(SvgCacheKey::retained_product_is_code_free)
    }
}

#[derive(Default)]
struct KernelLocalState {
    // Migration-only model bindings are cold for the ordinary published kernel. Allocate each
    // only when its corresponding retained control is used; presence still rejects code-free
    // retention, and resource cleanup remains owned by the enclosing kernel.
    text_input: Option<Box<BoundTextInput>>,
    controlled_text: Option<Box<crate::text_input::ControlledTextInput>>,
    text_area: Option<Box<crate::text_area::BoundTextArea>>,
    resizable_panel_group: Option<Box<crate::resizable_panel_group::BoundResizablePanelGroup>>,
}

impl KernelLocalState {
    fn is_empty_for_shared_description_kernel_transfer(&self) -> bool {
        let Self {
            text_input,
            controlled_text,
            text_area,
            resizable_panel_group,
        } = self;
        text_input.is_none()
            && text_area.is_none()
            && resizable_panel_group.is_none()
            && controlled_text.is_none()
    }

    fn is_empty_for_virtual_row_custody(&self) -> bool {
        let Self {
            text_input,
            controlled_text,
            text_area,
            resizable_panel_group,
        } = self;
        text_input.is_none()
            && text_area.is_none()
            && resizable_panel_group.is_none()
            && controlled_text.is_none()
    }

    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            text_input,
            controlled_text,
            text_area,
            resizable_panel_group,
        } = self;

        text_input.is_none()
            && text_area.is_none()
            && resizable_panel_group.is_none()
            && controlled_text
                .as_ref()
                .is_none_or(|input| input.retained_product_is_code_free())
    }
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
    can_scroll_descendant: bool,
    clips_hit_test: bool,
    clip_hit_test_corner_radii: Option<fret_core::Corners>,
}

impl KernelPhaseProducts {
    fn can_transfer_shared_description_kernel(&self, kind: KernelElementKind) -> bool {
        let Self {
            text_cache,
            deferred_paint_text_blobs,
            svg_cache,
            canvas_cache,
            render_transform,
            scroll_child_transform,
            managed_surface_hit_test_mask,
            hit_testable: _,
            hit_test_children: _,
            focus_traversal_children: _,
            semantics_present: _,
            semantics_children: _,
            semantics_hook: _,
            is_focusable: _,
            can_scroll_descendant: _,
            clips_hit_test: _,
            clip_hit_test_corner_radii: _,
        } = self;

        self.retained_product_is_code_free()
            && (kind == KernelElementKind::Text
                || (text_cache.is_empty_for_virtual_row_custody()
                    && deferred_paint_text_blobs.is_empty()))
            && svg_cache.is_empty_for_virtual_row_custody()
            && canvas_cache.has_no_hosted_resources()
            && render_transform.is_none()
            && scroll_child_transform.is_none()
            && managed_surface_hit_test_mask.is_none()
    }

    fn is_resource_free_for_virtual_row_custody(&self) -> bool {
        let Self {
            text_cache,
            deferred_paint_text_blobs,
            svg_cache,
            canvas_cache,
            render_transform,
            scroll_child_transform,
            managed_surface_hit_test_mask,
            hit_testable: _,
            hit_test_children: _,
            focus_traversal_children: _,
            semantics_present: _,
            semantics_children: _,
            semantics_hook: _,
            is_focusable: _,
            can_scroll_descendant: _,
            clips_hit_test: _,
            clip_hit_test_corner_radii: _,
        } = self;

        text_cache.is_empty_for_virtual_row_custody()
            && deferred_paint_text_blobs.is_empty()
            && svg_cache.is_empty_for_virtual_row_custody()
            && canvas_cache.has_no_hosted_resources()
            && render_transform.is_none()
            && scroll_child_transform.is_none()
            && managed_surface_hit_test_mask.is_none()
    }

    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            text_cache,
            deferred_paint_text_blobs: _,
            svg_cache,
            canvas_cache,
            render_transform: _,
            scroll_child_transform,
            managed_surface_hit_test_mask,
            hit_testable: _,
            hit_test_children: _,
            focus_traversal_children: _,
            semantics_present: _,
            semantics_children: _,
            semantics_hook,
            is_focusable: _,
            can_scroll_descendant: _,
            clips_hit_test: _,
            clip_hit_test_corner_radii: _,
        } = self;

        text_cache.retained_product_is_code_free()
            && svg_cache.retained_product_is_code_free()
            && canvas_cache.retained_product_is_code_free()
            && scroll_child_transform
                .as_ref()
                .is_none_or(ScrollChildTransform::retained_product_is_code_free)
            && managed_surface_hit_test_mask.as_ref().is_none_or(
                crate::managed_surface::ManagedSurfaceHitTestMask::retained_product_is_code_free,
            )
            && semantics_hook.retained_product_is_code_free()
    }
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

impl SemanticsHookKind {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Full | Self::RootGeneric | Self::None => true,
        }
    }
}

#[derive(Debug, Clone)]
struct ScrollChildTransform {
    source: ScrollChildTransformSource,
    axis: crate::element::ScrollAxis,
}

#[derive(Debug, Clone)]
enum ScrollChildTransformSource {
    SharedHandle(crate::scroll::ScrollHandle),
    PlacementOffset(Point),
}

impl ScrollChildTransform {
    fn retained_product_is_code_free(&self) -> bool {
        let Self { source, axis: _ } = self;
        match source {
            ScrollChildTransformSource::SharedHandle(handle) => {
                handle.retained_product_is_code_free()
            }
            ScrollChildTransformSource::PlacementOffset(_) => true,
        }
    }
}

impl ElementKernelState {
    pub(crate) fn controlled_text_state(&self) -> Option<&crate::text_input::ControlledTextInput> {
        self.local.controlled_text.as_deref()
    }
    pub(crate) fn take_controlled_text(
        &mut self,
    ) -> Option<Box<crate::text_input::ControlledTextInput>> {
        self.local.controlled_text.take()
    }
    pub(crate) fn install_controlled_text(
        &mut self,
        input: Box<crate::text_input::ControlledTextInput>,
    ) {
        self.local.controlled_text = Some(input);
    }
    pub(crate) fn stage_controlled_text(&mut self) -> bool {
        if self.record.kind() != KernelElementKind::TextInput {
            return false;
        }
        self.local
            .controlled_text
            .get_or_insert_with(|| Box::new(crate::text_input::ControlledTextInput::staged(None)));
        true
    }

    pub(crate) fn continue_controlled_text(
        &mut self,
        props: crate::element::TextInputProps,
        binding: Option<crate::authoring::UiHandlerBinding>,
        releases: Vec<fret_core::TextBlobId>,
    ) -> Result<(), ()> {
        let input = self.local.controlled_text.as_mut().ok_or(())?;
        input.continue_with(props, binding, releases);
        Ok(())
    }

    pub(crate) fn prepare_controlled_text_geometry(
        &mut self,
        cx: &mut crate::widget::LayoutCx<'_>,
        visual_rect_aabb: impl Fn(fret_core::Rect) -> fret_core::Rect,
    ) {
        if let Some(input) = self.local.controlled_text.as_mut() {
            input.prepare_geometry(cx, visual_rect_aabb);
        }
    }

    pub(crate) fn is_cold_shared_description_kernel(&self) -> bool {
        self.can_transfer_shared_description_kernel()
            && self.products.is_resource_free_for_virtual_row_custody()
    }

    /// Checks local custody only; the publication owner must authenticate shared description,
    /// occurrence, environment, Window, and exact source/target heads before transferring it.
    pub(crate) fn can_transfer_shared_description_kernel(&self) -> bool {
        let Self {
            record,
            local,
            products,
        } = self;

        matches!(
            record.kind(),
            KernelElementKind::Container
                | KernelElementKind::Flex
                | KernelElementKind::Stack
                | KernelElementKind::Text
                | KernelElementKind::Pressable
        ) && record.retained_product_is_code_free()
            && local.is_empty_for_shared_description_kernel_transfer()
            && products.can_transfer_shared_description_kernel(record.kind())
    }

    #[cfg(test)]
    pub(crate) fn test_seed_shared_description_text_resources(
        &mut self,
        blobs: [fret_core::TextBlobId; 3],
    ) {
        assert_eq!(self.record.kind(), KernelElementKind::Text);
        assert!(self.products.text_cache.is_empty_for_virtual_row_custody());
        assert!(self.products.deferred_paint_text_blobs.is_empty());
        let metrics = TextMetrics {
            size: Size::new(Px(32.0), Px(16.0)),
            baseline: Px(12.0),
        };
        self.products.text_cache.blob = Some(blobs[0]);
        self.products.text_cache.metrics = Some(metrics);
        self.products.text_cache.prepared_scale_factor_bits = Some(1.0_f32.to_bits());
        self.products.text_cache.last_text = Some(std::sync::Arc::from("warm shared text"));
        self.products
            .text_cache
            .prepared_by_width
            .push(CachedPreparedTextByWidth {
                width: Px(100.0),
                blob: blobs[1],
                metrics,
                ink_pad_top: Px(0.0),
                ink_pad_bottom: Px(0.0),
            });
        self.products.deferred_paint_text_blobs.push(blobs[2]);
    }

    /// Exhaustively classifies the concrete state retained by a mounted production node.
    ///
    /// Each nested owner continues the audit for its own private fields. Adding a retained field
    /// therefore fails compilation until its code and drop provenance is classified here or by the
    /// owning nested type.
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            record,
            local,
            products,
        } = self;

        record.retained_product_is_code_free()
            && local.retained_product_is_code_free()
            && products.retained_product_is_code_free()
    }

    pub(crate) fn can_transfer_virtual_row_custody(&self) -> bool {
        let Self {
            record,
            local,
            products,
        } = self;
        matches!(
            record.kind(),
            KernelElementKind::Stack | KernelElementKind::Spacer
        ) && local.is_empty_for_virtual_row_custody()
            && products.is_resource_free_for_virtual_row_custody()
    }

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

    pub(crate) fn bind_text_edit_handler(
        &mut self,
        binding: crate::authoring::UiHandlerBinding,
    ) -> bool {
        if self.record.kind() != KernelElementKind::TextInput {
            return false;
        }
        self.local
            .controlled_text
            .get_or_insert_with(|| {
                Box::new(crate::text_input::ControlledTextInput::staged(Some(
                    binding,
                )))
            })
            .set_handler(binding);
        true
    }

    fn controlled_text(
        &mut self,
        props: &crate::element::TextInputProps,
    ) -> &mut crate::text_input::ControlledTextInput {
        let input = self.local.controlled_text.get_or_insert_with(|| {
            Box::new(crate::text_input::ControlledTextInput::new(
                props.controlled_value().expect("controlled props").clone(),
            ))
        });
        input.configure(props);
        input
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
            .get_or_insert_with(|| Box::new(BoundTextInput::from_model_id(model)));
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
            .get_or_insert_with(|| Box::new(crate::text_area::BoundTextArea::from_model_id(model)));
        area.set_model_id(app, window, model);
        area
    }

    fn resizable_panel_group_for_model(
        &mut self,
        axis: fret_core::Axis,
        model: fret_runtime::ModelId,
    ) -> &mut crate::resizable_panel_group::BoundResizablePanelGroup {
        let group = self.local.resizable_panel_group.get_or_insert_with(|| {
            Box::new(
                crate::resizable_panel_group::BoundResizablePanelGroup::from_model_id(axis, model),
            )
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

    #[cfg(test)]
    fn universal_element_instance(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> Option<ElementInstance> {
        let phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
        self.universal_element_instance_in_phase(&phase, app, window, node)
            .map(|record| record.instance.clone())
    }

    fn universal_element_instance_in_phase(
        &self,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> Option<crate::declarative::frame::FrameRecordHandle> {
        let record = phase.frame_record_for_node(app, window, node)?;
        let frame_element = record.element;
        let frame_kind = record.instance.kernel_kind();
        if frame_element == self.record.element() && frame_kind == self.record.kind() {
            return Some(record);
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

    #[cfg(test)]
    fn frame_props<T>(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
        expected_kind: KernelElementKind,
        project: impl FnOnce(&ElementInstance) -> Option<T>,
    ) -> Option<T> {
        let phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
        self.frame_props_in_phase(&phase, app, window, node, expected_kind, project)
    }

    fn frame_props_in_phase<T>(
        &self,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
        expected_kind: KernelElementKind,
        project: impl FnOnce(&ElementInstance) -> Option<T>,
    ) -> Option<T> {
        if self.record.kind() != expected_kind {
            tracing::error!(
                ?node,
                retained_element = self.record.element().0,
                retained_kind = self.record.kind().name(),
                expected_kind = expected_kind.name(),
                "static element route disagrees with the retained record; phase dispatch rejected"
            );
            if crate::strict_runtime::strict_runtime_enabled() {
                panic!(
                    "static element route mismatch for {node:?}: retained={}, expected={}",
                    self.record.kind().name(),
                    expected_kind.name()
                );
            }
            return None;
        }

        phase.with_frame_record(app, window, node, |frame_record| {
            let frame_kind = frame_record.instance.kernel_kind();
            if frame_record.element != self.record.element() || frame_kind != expected_kind {
                tracing::error!(
                    ?node,
                    retained_element = self.record.element().0,
                    retained_kind = self.record.kind().name(),
                    frame_element = frame_record.element.0,
                    frame_kind = frame_kind.name(),
                    expected_kind = expected_kind.name(),
                    "retained element record disagrees with the current frame; typed phase projection rejected"
                );
                if crate::strict_runtime::strict_runtime_enabled() {
                    panic!(
                        "typed phase projection mismatch for {node:?}: retained={:?}, frame=({}, {}), expected={}",
                        self.record,
                        frame_record.element.0,
                        frame_kind.name(),
                        expected_kind.name()
                    );
                }
                return None;
            }

            let projected = project(&frame_record.instance);
            if projected.is_none() {
                tracing::error!(
                    ?node,
                    retained_element = self.record.element().0,
                    retained_kind = self.record.kind().name(),
                    expected_kind = expected_kind.name(),
                    "typed phase projector rejected its statically selected element kind"
                );
                if crate::strict_runtime::strict_runtime_enabled() {
                    panic!(
                        "typed phase projector mismatch for {node:?}: retained={}, expected={}",
                        self.record.kind().name(),
                        expected_kind.name()
                    );
                }
            }
            projected
        })
        .flatten()
    }
}

impl ElementKernelState {
    pub(crate) fn event_capture(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        self.event_capture_impl(cx, event);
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
        let offset = match &scroll.source {
            ScrollChildTransformSource::SharedHandle(handle) => handle.offset(),
            ScrollChildTransformSource::PlacementOffset(offset) => *offset,
        };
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

    pub(crate) fn set_virtual_list_scroll_offset(&mut self, axis: fret_core::Axis, offset: Px) {
        let point = match axis {
            fret_core::Axis::Vertical => Point::new(Px(0.0), offset),
            fret_core::Axis::Horizontal => Point::new(offset, Px(0.0)),
        };
        self.products.scroll_child_transform = Some(ScrollChildTransform {
            source: ScrollChildTransformSource::PlacementOffset(point),
            axis: match axis {
                fret_core::Axis::Vertical => crate::element::ScrollAxis::Y,
                fret_core::Axis::Horizontal => crate::element::ScrollAxis::X,
            },
        });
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

    pub(crate) fn scroll_by(
        &mut self,
        cx: &mut crate::widget::ScrollByCx<'_>,
        delta: Point,
    ) -> crate::widget::ScrollByResult {
        let Some(window) = cx.window else {
            return crate::widget::ScrollByResult::NotHandled;
        };
        let Some(record) =
            self.universal_element_instance_in_phase(&cx.phase, cx.app, window, cx.node)
        else {
            return crate::widget::ScrollByResult::NotHandled;
        };
        let instance = &record.instance;

        match instance {
            ElementInstance::Scroll(props) => {
                let external_handle = props.scroll_handle.clone();
                let handle = cx.phase.with_window_state(&mut *cx.app, window, |state| {
                    state.with_scroll_state(self.record.element(), |state| {
                        external_handle
                            .as_ref()
                            .unwrap_or(&state.scroll_handle)
                            .clone()
                    })
                });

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
                    let handle = &props.scroll_handle;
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
        let Some(record) =
            self.universal_element_instance_in_phase(&cx.phase, cx.app, window, cx.node)
        else {
            return crate::widget::ScrollIntoViewResult::NotHandled;
        };
        let instance = &record.instance;

        match instance {
            ElementInstance::Scroll(props) => {
                let handle = if let Some(handle) = props.scroll_handle.as_ref() {
                    handle.clone()
                } else {
                    cx.phase.with_window_state(&mut *cx.app, window, |state| {
                        state.with_scroll_state(self.record.element(), |state| {
                            state.scroll_handle.clone()
                        })
                    })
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

    pub(crate) fn event(
        &mut self,
        cx: &mut EventCx<'_>,
        event: &Event,
        activation_handler: Option<crate::authoring::UiHandlerBinding>,
    ) {
        self.event_impl(cx, event, activation_handler);
    }

    pub(crate) fn event_observer(&mut self, cx: &mut crate::widget::ObserverCx<'_>, event: &Event) {
        self.event_observer_impl(cx, event);
    }

    pub(crate) fn prepaint(&mut self, cx: &mut PrepaintCx<'_>) {
        let Some(window) = cx.window else {
            return;
        };
        let Some(record) =
            self.universal_element_instance_in_phase(&cx.phase, cx.app, window, cx.node)
        else {
            return;
        };
        let instance = &record.instance;

        sync_internal_drag_region_route(cx.app, window, cx.node, instance);

        if let ElementInstance::ManagedSurface(props) = instance {
            if !props.prepaint {
                return;
            }

            let on_prepaint = cx.phase.with_element_state(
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

        let on_prepaint = cx.phase.with_element_state(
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
        if let Some(input) = self.local.controlled_text.as_mut() {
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
    #[cfg(target_pointer_width = "64")]
    fn common_kernel_inline_storage_stays_within_one_kib() {
        assert!(
            std::mem::size_of::<ElementKernelState>() <= 1024,
            "simple mounted nodes must not reserve inline storage for unused legacy controls: {} bytes",
            std::mem::size_of::<ElementKernelState>(),
        );
    }

    #[test]
    #[ignore = "manual U26 retained kernel type-layout evidence"]
    fn retained_kernel_type_layout_evidence() {
        println!(
            "element_kernel={} local_state={} phase_products={} text_cache={} bound_input={} bound_area={} bound_resize={} resource_dependency={} environment_key={}",
            std::mem::size_of::<ElementKernelState>(),
            std::mem::size_of::<KernelLocalState>(),
            std::mem::size_of::<KernelPhaseProducts>(),
            std::mem::size_of::<TextCache>(),
            std::mem::size_of::<BoundTextInput>(),
            std::mem::size_of::<crate::text_area::BoundTextArea>(),
            std::mem::size_of::<crate::resizable_panel_group::BoundResizablePanelGroup>(),
            std::mem::size_of::<fret_runtime::resource::ResourceDependency>(),
            std::mem::size_of::<crate::environment::EnvironmentCacheKey>(),
        );
    }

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
                frame
                    .windows
                    .entry(window)
                    .or_default()
                    .staging_mut()
                    .instances
                    .insert(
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
            state.universal_element_instance(&mut app, window, node),
            Some(ElementInstance::Spacer(_))
        ));

        state.replace_record(ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::Stack,
        ));
        assert!(
            state
                .universal_element_instance(&mut app, window, node)
                .is_none(),
            "a frame instance with a different kind must fail closed"
        );
        assert!(
            state
                .frame_props(
                    &mut app,
                    window,
                    node,
                    crate::declarative::KernelElementKind::Stack,
                    |instance| matches!(instance, ElementInstance::Stack(_)).then_some(()),
                )
                .is_none(),
            "a static route with a different frame kind must fail closed"
        );
    }

    #[test]
    fn retained_kind_revokes_text_input_capability_after_kind_change() {
        let element = GlobalElementId(0xE002);
        let mut state = ElementKernelState::new(ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::TextInput,
        ));

        assert!(state.is_text_input());

        state.replace_record(ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::Spacer,
        ));
        assert!(
            !state.is_text_input(),
            "the retained record must revoke platform text input without waiting for another phase"
        );
    }

    #[test]
    fn retained_kernel_inventory_is_recursive_and_rejects_model_bindings() {
        let element = GlobalElementId(0xE003);
        let mut state = ElementKernelState::new(ElementRecord::new(
            element,
            crate::declarative::KernelElementKind::Spacer,
        ));
        state.products.scroll_child_transform = Some(ScrollChildTransform {
            source: ScrollChildTransformSource::SharedHandle(crate::scroll::ScrollHandle::default()),
            axis: crate::element::ScrollAxis::Y,
        });
        state.products.managed_surface_hit_test_mask = Some(
            crate::managed_surface::ManagedSurfaceHitTestMask::new(vec![Rect::default()]),
        );

        assert!(state.retained_product_is_code_free());

        let mut app = Application::new();
        let model = app.models_mut().insert(String::new());
        state.local.text_input = Some(Box::new(BoundTextInput::from_model_id(model.id())));

        assert!(
            !state.retained_product_is_code_free(),
            "a model-backed local binding must keep the enclosing product incomplete"
        );
    }

    #[test]
    fn shared_description_kernel_transfer_has_a_closed_kind_whitelist() {
        let element = GlobalElementId(0xE004);
        for kind in [
            KernelElementKind::Container,
            KernelElementKind::Flex,
            KernelElementKind::Stack,
            KernelElementKind::Text,
            KernelElementKind::Pressable,
        ] {
            let state = ElementKernelState::new(ElementRecord::new(element, kind));
            assert!(state.can_transfer_shared_description_kernel(), "{kind:?}");
        }
        for kind in [
            KernelElementKind::Spacer,
            KernelElementKind::StyledText,
            KernelElementKind::SvgIcon,
            KernelElementKind::Canvas,
            KernelElementKind::ManagedSurface,
            KernelElementKind::Scroll,
            KernelElementKind::VirtualList,
        ] {
            let state = ElementKernelState::new(ElementRecord::new(element, kind));
            assert!(state.retained_product_is_code_free());
            assert!(!state.can_transfer_shared_description_kernel(), "{kind:?}");
        }
    }

    #[test]
    fn shared_description_kernel_transfer_keeps_warm_text_but_rejects_other_resource_owners() {
        let element = GlobalElementId(0xE005);
        let text = ElementRecord::new(element, KernelElementKind::Text);
        let mut state = ElementKernelState::new(text);
        state.test_seed_shared_description_text_resources([fret_core::TextBlobId::default(); 3]);
        assert!(state.can_transfer_shared_description_kernel());

        state.replace_record(ElementRecord::new(element, KernelElementKind::Stack));
        assert!(!state.can_transfer_shared_description_kernel());
        state.replace_record(text);
        state.products.svg_cache.svg = Some(fret_core::SvgId::default());
        assert!(!state.can_transfer_shared_description_kernel());
        state.products.svg_cache.svg = None;
        state.products.scroll_child_transform = Some(ScrollChildTransform {
            source: ScrollChildTransformSource::SharedHandle(crate::scroll::ScrollHandle::default()),
            axis: crate::element::ScrollAxis::Y,
        });
        assert!(state.retained_product_is_code_free());
        assert!(!state.can_transfer_shared_description_kernel());
        state.products.scroll_child_transform = None;
        state.products.managed_surface_hit_test_mask = Some(
            crate::managed_surface::ManagedSurfaceHitTestMask::new(vec![Rect::default()]),
        );
        assert!(!state.can_transfer_shared_description_kernel());
        state.products.managed_surface_hit_test_mask = None;
        state.products.render_transform = Some(fret_core::Transform2D::IDENTITY);
        assert!(!state.can_transfer_shared_description_kernel());
        state.products.render_transform = None;
        assert!(state.can_transfer_shared_description_kernel());
    }

    #[test]
    fn shared_description_kernel_transfer_rejects_legacy_typed_locals_on_allowed_kinds() {
        let mut state = ElementKernelState::new(ElementRecord::new(
            GlobalElementId(0xE006),
            KernelElementKind::Container,
        ));
        let mut app = Application::new();
        let model = app.models_mut().insert(String::new());
        state.local.text_input = Some(Box::new(BoundTextInput::from_model_id(model.id())));
        assert!(!state.can_transfer_shared_description_kernel());
    }
}
