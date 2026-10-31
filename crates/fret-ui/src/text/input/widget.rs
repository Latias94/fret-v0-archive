use fret_core::time::Duration;
use fret_core::{
    Color, DrawOrder, Event, MouseButton, Paint, Point, Px, Rect, SceneOp, SemanticsAction,
    SemanticsActionRejectReason, SemanticsActionValue, Size, TextConstraints, TextOverflow,
    TextWrap,
};
use fret_runtime::{CommandId, Effect};

use super::TextInput;
use crate::Invalidation;
use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionCx, AccessibilityActionQueryCx,
    AccessibilityValueKind,
};
use crate::widget::{
    CommandAvailability, CommandAvailabilityCx, CommandCx, EventCx, LayoutCx, PaintCx,
    PlatformTextInputCx,
};

fn text_input_command_mutates_text(command: &str) -> bool {
    matches!(command, "edit.cut" | "edit.paste" | "text.clear")
        || command.starts_with("text.delete")
        || command.starts_with("text.insert")
}

fn rect_intersection(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.origin.x.0.max(b.origin.x.0);
    let top = a.origin.y.0.max(b.origin.y.0);
    let right =
        (a.origin.x.0 + a.size.width.0.max(0.0)).min(b.origin.x.0 + b.size.width.0.max(0.0));
    let bottom =
        (a.origin.y.0 + a.size.height.0.max(0.0)).min(b.origin.y.0 + b.size.height.0.max(0.0));

    if right <= left || bottom <= top {
        return None;
    }

    Some(Rect::new(
        Point::new(Px(left), Px(top)),
        Size::new(Px(right - left), Px(bottom - top)),
    ))
}

struct TextInputGeometry {
    show_placeholder: bool,
    inner_height: Px,
    text_height: Px,
    vertical_offset: Px,
    baseline: Px,
    text_clip_bounds: Rect,
    visual: fret_runtime::WindowTextInputVisualSnapshot,
}

fn ime_anchor_rect(caret: Rect, scale_factor: f32) -> Rect {
    let hairline = Px((1.0 / scale_factor.max(1.0)).max(1.0 / 8.0));
    let w = Px(hairline.0.max(1.0 / 8.0));
    let h = hairline;
    let y_bottom = caret.origin.y.0 + caret.size.height.0;
    let y = Px((y_bottom - h.0).max(caret.origin.y.0));
    Rect::new(Point::new(caret.origin.x, y), Size::new(w, h))
}

impl TextInput {
    /// Refresh CPU text and platform geometry after either layout method on a final pass.
    ///
    /// `cx.bounds` must be the target layout bounds, and `visual_rect_aabb` must map those
    /// layout coordinates through the current render transforms (identity when untransformed).
    /// The layout methods have already synchronized theme/style and clamped the selection.
    /// No scene, GPU paint, caret-blink timer, or model edit is required here.
    pub(super) fn prepare_layout_text_geometry(
        &mut self,
        cx: &mut LayoutCx<'_>,
        visual_rect_aabb: impl Fn(Rect) -> Rect,
    ) {
        if cx.pass_kind != crate::layout_pass::LayoutPassKind::Final {
            return;
        }
        self.last_bounds = cx.bounds;
        let font_stack_key = cx.text_font_stack_key();
        self.sync_prepared_font_stack(cx.services, font_stack_key);
        self.prepare_text_blobs(cx.services, cx.scale_factor);
        let focused = cx.focus == Some(cx.node);
        let settings = cx
            .app
            .global::<fret_runtime::TextInteractionSettings>()
            .copied()
            .unwrap_or_default();
        let geometry =
            self.prepare_text_geometry(cx.services, cx.bounds, cx.scale_factor, focused, settings);
        self.record_visual_geometry(&geometry, &visual_rect_aabb);
        if focused && let Some(window) = cx.window {
            let ime_rect =
                visual_rect_aabb(self.prepared_ime_anchor(cx.services, cx.bounds, cx.scale_factor));
            if self.last_sent_cursor != Some(ime_rect) {
                self.last_sent_cursor = Some(ime_rect);
                cx.app.push_effect(Effect::ImeSetCursorArea {
                    window,
                    rect: ime_rect,
                });
            }
        }
    }

    fn sync_prepared_font_stack(
        &mut self,
        services: &mut dyn fret_core::UiServices,
        font_stack_key: u64,
    ) {
        self.flush_pending_releases(services);

        if self.last_font_stack_key != Some(font_stack_key) {
            self.queue_release_all_text_blobs();
            self.flush_pending_releases(services);
            self.last_font_stack_key = Some(font_stack_key);
        }
    }

    fn prepare_text_blobs(&mut self, services: &mut dyn fret_core::UiServices, scale_factor: f32) {
        let constraints = TextConstraints {
            max_width: None,
            wrap: TextWrap::None,
            overflow: TextOverflow::Clip,
            align: fret_core::TextAlign::Start,
            scale_factor,
        };

        let scale_bits = scale_factor.to_bits();
        if self.prepared_scale_factor_bits != Some(scale_bits) {
            self.queue_release_all_text_blobs();
            self.flush_pending_releases(services);
            self.prepared_scale_factor_bits = Some(scale_bits);
        }

        if self.text_blob.is_none() {
            let paint_text = if self.obscure_text_enabled_for_paint() {
                self.ensure_obscure_cache();
                self.obscure_text_cache.masked.as_str()
            } else {
                self.editing.text.as_str()
            };
            let (blob, metrics) = services
                .text()
                .prepare_str(paint_text, &self.style, constraints);
            self.text_blob = Some(blob);
            self.text_metrics = Some(metrics);
            services.caret_stops(blob, &mut self.caret_stops);
            self.remap_caret_stops_from_paint_to_base();
        }

        let show_placeholder = self.editing.preedit.is_empty()
            && self.editing.text.is_empty()
            && self.placeholder.as_ref().is_some_and(|s| !s.is_empty());
        if show_placeholder && self.placeholder_blob.is_none() {
            let Some(placeholder) = self.placeholder.as_deref() else {
                debug_assert!(false, "placeholder checked above");
                return;
            };
            let (blob, metrics) =
                services
                    .text()
                    .prepare_str(placeholder, &self.style, constraints);
            self.placeholder_blob = Some(blob);
            self.placeholder_metrics = Some(metrics);
        }

        if self.editing.preedit.is_empty() {
            if self.prefix_blob.is_some()
                || self.suffix_blob.is_some()
                || self.preedit_blob.is_some()
            {
                self.queue_release_all_text_blobs();
                // The call above also clears `text_blob`, so re-prepare it.
                self.flush_pending_releases(services);
                let paint_text = if self.obscure_text_enabled_for_paint() {
                    self.ensure_obscure_cache();
                    self.obscure_text_cache.masked.as_str()
                } else {
                    self.editing.text.as_str()
                };
                let (blob, metrics) =
                    services
                        .text()
                        .prepare_str(paint_text, &self.style, constraints);
                self.text_blob = Some(blob);
                self.text_metrics = Some(metrics);
                services.caret_stops(blob, &mut self.caret_stops);
                self.remap_caret_stops_from_paint_to_base();
            }
        } else if self.prefix_blob.is_none()
            || self.suffix_blob.is_none()
            || self.preedit_blob.is_none()
        {
            // Preedit mode: render prefix/preedit/suffix as separate runs.
            self.queue_release_all_text_blobs();
            self.flush_pending_releases(services);

            let caret_paint = self.base_to_paint_index(self.editing.caret);
            let (blob, metrics) = {
                let paint_text = if self.obscure_text_enabled_for_paint() {
                    self.ensure_obscure_cache();
                    self.obscure_text_cache.masked.as_str()
                } else {
                    self.editing.text.as_str()
                };
                services
                    .text()
                    .prepare_str(paint_text, &self.style, constraints)
            };
            self.text_blob = Some(blob);
            self.text_metrics = Some(metrics);
            services.caret_stops(blob, &mut self.caret_stops);

            let (prefix_blob, prefix_metrics, suffix_blob, suffix_metrics) = {
                let paint_text = if self.obscure_text_enabled_for_paint() {
                    self.ensure_obscure_cache();
                    self.obscure_text_cache.masked.as_str()
                } else {
                    self.editing.text.as_str()
                };
                let (prefix_blob, prefix_metrics) = services.text().prepare_str(
                    &paint_text[..caret_paint],
                    &self.style,
                    constraints,
                );
                let (suffix_blob, suffix_metrics) = services.text().prepare_str(
                    &paint_text[caret_paint..],
                    &self.style,
                    constraints,
                );
                (prefix_blob, prefix_metrics, suffix_blob, suffix_metrics)
            };
            self.remap_caret_stops_from_paint_to_base();
            let (pre_blob, pre_metrics) = services.text().prepare_str(
                self.editing.preedit.as_str(),
                &self.style,
                constraints,
            );

            self.prefix_blob = Some(prefix_blob);
            self.prefix_metrics = Some(prefix_metrics);
            self.suffix_blob = Some(suffix_blob);
            self.suffix_metrics = Some(suffix_metrics);
            self.preedit_blob = Some(pre_blob);
            self.preedit_metrics = Some(pre_metrics);
        }
    }

    fn prepare_text_geometry(
        &mut self,
        services: &mut dyn fret_core::UiServices,
        bounds: Rect,
        scale_factor: f32,
        focused: bool,
        settings: fret_runtime::TextInteractionSettings,
    ) -> TextInputGeometry {
        let constraints = TextConstraints {
            max_width: None,
            wrap: TextWrap::None,
            overflow: TextOverflow::Clip,
            align: fret_core::TextAlign::Start,
            scale_factor,
        };
        let show_placeholder = self.editing.preedit.is_empty()
            && self.editing.text.is_empty()
            && self.placeholder.as_ref().is_some_and(|s| !s.is_empty());
        let padding_left = self.chrome_style.padding.left;
        let padding_right = self.chrome_style.padding.right;
        let padding_top = self.chrome_style.padding.top;
        let padding_bottom = self.chrome_style.padding.bottom;
        let inner_width = Px((bounds.size.width.0 - padding_left.0 - padding_right.0).max(0.0));
        let (placement_blob, placement_metrics) = if show_placeholder {
            (self.placeholder_blob, self.placeholder_metrics)
        } else {
            (self.text_blob, self.text_metrics)
        };
        let mut placement_metrics = placement_metrics.unwrap_or_else(|| self.approx_text_metrics());
        if placement_metrics.size.height.0 <= 0.01 {
            placement_metrics = self.approx_text_metrics();
        }
        let text_height = placement_metrics.size.height;
        let inner_height = Px((bounds.size.height.0 - padding_top.0 - padding_bottom.0)
            .max(0.0)
            .max(text_height.0));

        let (vertical_offset, baseline) = if let Some(blob) = placement_blob {
            crate::text::coords::compute_text_vertical_offset_and_baseline(
                services.text(),
                blob,
                inner_height,
                placement_metrics,
                self.style.vertical_placement,
            )
        } else {
            (
                crate::text::coords::compute_text_vertical_offset(inner_height, text_height),
                placement_metrics.baseline,
            )
        };

        let text_end_x = if show_placeholder {
            placement_metrics.size.width
        } else {
            self.text_blob
                .map(|blob| {
                    services.caret_x(blob, self.base_to_paint_index(self.editing.text.len()))
                })
                .unwrap_or(Px(0.0))
        };
        let preedit_w = if self.is_ime_composing() && !self.editing.preedit.is_empty() {
            services
                .text()
                .measure_str(self.editing.preedit.as_str(), &self.style, constraints)
                .size
                .width
        } else {
            Px(0.0)
        };
        let content_w = text_end_x + preedit_w;
        let max_offset = Px((content_w.0 - inner_width.0).max(0.0));

        if inner_width.0 <= 0.0 {
            self.offset_x = Px(0.0);
        } else if focused {
            let margin = (settings.horizontal_autoscroll_margin_px as f32)
                .max(0.0)
                .min(inner_width.0 * 0.45);
            let caret_x = self
                .text_blob
                .map(|blob| services.caret_x(blob, self.base_to_paint_index(self.editing.caret)))
                .unwrap_or(Px(0.0));
            let caret_x = if self.is_ime_composing() && !self.editing.preedit.is_empty() {
                let cursor_end = crate::text_edit::ime::preedit_cursor_end(
                    &self.editing.preedit,
                    self.editing.preedit_cursor,
                );
                let pre_w = services
                    .text()
                    .measure_str(
                        &self.editing.preedit[..cursor_end],
                        &self.style,
                        constraints,
                    )
                    .size
                    .width;
                caret_x + pre_w
            } else {
                caret_x
            };

            let mut desired = self.offset_x;
            let visible_x = Px(caret_x.0 - self.offset_x.0);
            if visible_x.0 < margin {
                desired = Px(caret_x.0 - margin);
            } else if visible_x.0 > inner_width.0 - margin {
                desired = Px(caret_x.0 - (inner_width.0 - margin));
            }
            self.offset_x = Px(desired.0.clamp(0.0, max_offset.0));
        } else {
            self.offset_x = Px(self.offset_x.0.clamp(0.0, max_offset.0));
        }

        let text_viewport_bounds = Rect::new(
            Point::new(
                bounds.origin.x + padding_left,
                bounds.origin.y + padding_top,
            ),
            Size::new(inner_width, inner_height),
        );
        let text_clip_bounds = rect_intersection(text_viewport_bounds, bounds)
            .unwrap_or_else(|| Rect::new(text_viewport_bounds.origin, Size::new(Px(0.0), Px(0.0))));
        let unclipped_text_bounds = Rect::new(
            Point::new(
                bounds.origin.x + padding_left - self.offset_x,
                bounds.origin.y + padding_top + vertical_offset,
            ),
            Size::new(Px(content_w.0.max(0.0)), text_height.max(Px(0.0))),
        );
        let visible_text_bounds = rect_intersection(unclipped_text_bounds, text_clip_bounds);
        let visual = fret_runtime::WindowTextInputVisualSnapshot {
            viewport_bounds: text_viewport_bounds,
            clip_bounds: text_clip_bounds,
            unclipped_text_bounds,
            visible_text_bounds,
            content_width_px: content_w.0.max(0.0),
            viewport_width_px: inner_width.0.max(0.0),
            offset_x_px: self.offset_x.0,
            max_offset_x_px: max_offset.0,
        };
        TextInputGeometry {
            show_placeholder,
            inner_height,
            text_height,
            vertical_offset,
            baseline,
            text_clip_bounds,
            visual,
        }
    }

    fn record_visual_geometry(
        &mut self,
        geometry: &TextInputGeometry,
        visual_rect_aabb: impl Fn(Rect) -> Rect,
    ) {
        let visual = geometry.visual;
        self.last_visual_snapshot = Some(fret_runtime::WindowTextInputVisualSnapshot {
            viewport_bounds: visual_rect_aabb(visual.viewport_bounds),
            clip_bounds: visual_rect_aabb(visual.clip_bounds),
            unclipped_text_bounds: visual_rect_aabb(visual.unclipped_text_bounds),
            visible_text_bounds: visual.visible_text_bounds.map(visual_rect_aabb),
            ..visual
        });
    }

    fn prepared_ime_anchor(
        &mut self,
        services: &mut dyn fret_core::UiServices,
        bounds: Rect,
        scale_factor: f32,
    ) -> Rect {
        let padding = self.chrome_style.padding;
        let mut caret_x = self
            .text_blob
            .map(|blob| services.caret_x(blob, self.base_to_paint_index(self.editing.caret)))
            .unwrap_or(Px(0.0));
        if self.is_ime_composing() && !self.editing.preedit.is_empty() {
            let cursor = self.preedit_cursor_end();
            let constraints = TextConstraints {
                max_width: Some(bounds.size.width),
                wrap: TextWrap::None,
                overflow: TextOverflow::Clip,
                align: fret_core::TextAlign::Start,
                scale_factor,
            };
            caret_x = caret_x
                + services
                    .text()
                    .measure_str(&self.editing.preedit[..cursor], &self.style, constraints)
                    .size
                    .width;
        }
        let mut metrics = self
            .text_metrics
            .unwrap_or_else(|| self.approx_text_metrics());
        if metrics.size.height.0 <= 0.01 {
            metrics = self.approx_text_metrics();
        }
        let inner_height = Px((bounds.size.height.0 - padding.top.0 - padding.bottom.0)
            .max(0.0)
            .max(metrics.size.height.0));
        let (vertical_offset, baseline) = if let Some(blob) = self.text_blob {
            crate::text::coords::compute_text_vertical_offset_and_baseline(
                services.text(),
                blob,
                inner_height,
                metrics,
                self.style.vertical_placement,
            )
        } else {
            (
                crate::text::coords::compute_text_vertical_offset(
                    inner_height,
                    metrics.size.height,
                ),
                metrics.baseline,
            )
        };
        let (caret_top, caret_height) = if let Some(blob) = self.text_blob {
            crate::text::coords::compute_first_line_box_top_and_height(
                services.text(),
                blob,
                baseline,
                metrics.size.height.max(Px(16.0)),
            )
        } else {
            (Px(0.0), metrics.size.height.max(Px(16.0)))
        };
        let hairline = Px((1.0 / scale_factor.max(1.0)).max(1.0 / 8.0));
        let caret = Rect::new(
            Point::new(
                bounds.origin.x + padding.left + caret_x - self.offset_x,
                bounds.origin.y + padding.top + vertical_offset + caret_top,
            ),
            Size::new(Px(hairline.0.max(1.0)), caret_height),
        );
        ime_anchor_rect(caret, scale_factor)
    }

    fn sync_layout_style(&mut self, cx: &mut LayoutCx<'_>) {
        self.last_bounds = cx.bounds;

        let _ = cx.text_font_stack_key();

        self.edit_state()
            .clamp_caret_and_anchor_to_grapheme_boundary();

        let theme = cx.theme().snapshot();
        self.sync_chrome_from_theme(theme.clone());
        self.sync_text_style_from_theme(theme);
    }

    pub(super) fn layout_with_fixed_height(&mut self, cx: &mut LayoutCx<'_>, height: Px) -> Size {
        self.sync_layout_style(cx);
        Size::new(cx.available.width, Px(height.0.max(0.0)))
    }
}

#[cfg(test)]
impl crate::widget::TestNodeBehavior for TextInput {
    fn cleanup_resources(&mut self, services: &mut dyn fret_core::UiServices) {
        TextInput::cleanup_resources(self, services);
    }

    fn is_focusable(&self) -> bool {
        TextInput::is_focusable(self)
    }

    fn is_text_input(&self) -> bool {
        TextInput::is_text_input(self)
    }

    fn accessibility_action_capabilities(
        &self,
        cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        TextInput::accessibility_action_capabilities(self, cx)
    }

    fn validate_accessibility_action(
        &self,
        action: &SemanticsAction,
    ) -> Result<(), SemanticsActionRejectReason> {
        TextInput::validate_accessibility_action(self, action)
    }

    fn accessibility_action(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &SemanticsAction,
    ) {
        TextInput::accessibility_action(self, cx, action);
    }

    fn platform_text_input_snapshot(&self) -> Option<fret_runtime::WindowTextInputSnapshot> {
        TextInput::platform_text_input_snapshot(self)
    }

    fn platform_text_input_selected_range_utf16(&self) -> Option<fret_runtime::Utf16Range> {
        TextInput::platform_text_input_selected_range_utf16(self)
    }

    fn platform_text_input_marked_range_utf16(&self) -> Option<fret_runtime::Utf16Range> {
        TextInput::platform_text_input_marked_range_utf16(self)
    }

    fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        TextInput::platform_text_input_text_for_range_utf16(self, range)
    }

    fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        TextInput::platform_text_input_bounds_for_range_utf16(self, cx, range)
    }

    fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        TextInput::platform_text_input_character_index_for_point_utf16(self, cx, point)
    }

    fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        TextInput::platform_text_input_replace_text_in_range_utf16(self, cx, range, text)
    }

    fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        TextInput::platform_text_input_replace_and_mark_text_in_range_utf16(
            self, cx, range, text, marked, selected,
        )
    }

    fn semantics(&mut self, cx: &mut crate::widget::SemanticsCx<'_>) {
        TextInput::semantics(self, cx);
    }

    fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        TextInput::event(self, cx, event);
    }

    fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
        TextInput::command(self, cx, command)
    }

    fn command_availability(
        &self,
        cx: &mut CommandAvailabilityCx<'_>,
        command: &CommandId,
    ) -> CommandAvailability {
        TextInput::command_availability(self, cx, command)
    }

    fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        TextInput::layout(self, cx)
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>) {
        TextInput::paint(self, cx);
    }
}

impl TextInput {
    pub(crate) fn cleanup_resources(&mut self, services: &mut dyn fret_core::UiServices) {
        self.queue_release_all_text_blobs();
        self.flush_pending_releases(services);
        self.text_metrics = None;
        self.prefix_metrics = None;
        self.suffix_metrics = None;
        self.preedit_metrics = None;
        self.caret_stops.clear();
    }

    pub(crate) fn is_focusable(&self) -> bool {
        self.enabled && self.focusable
    }

    pub(crate) fn is_text_input(&self) -> bool {
        true
    }

    pub(crate) fn accessibility_action_capabilities(
        &self,
        _cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        AccessibilityActionCapabilities {
            focus: self.enabled && self.focusable,
            set_value: (self.enabled && !self.read_only).then_some(AccessibilityValueKind::Text),
            set_text_selection: self.enabled,
            replace_selected_text: self.enabled && !self.read_only,
            ..AccessibilityActionCapabilities::default()
        }
    }

    pub(crate) fn validate_accessibility_action(
        &self,
        action: &SemanticsAction,
    ) -> Result<(), SemanticsActionRejectReason> {
        if !self.enabled {
            return Err(SemanticsActionRejectReason::Disabled);
        }
        if self.read_only
            && matches!(
                action,
                SemanticsAction::SetValue(_) | SemanticsAction::ReplaceSelectedText(_)
            )
        {
            return Err(SemanticsActionRejectReason::ReadOnly);
        }
        if self.is_ime_composing()
            && matches!(
                action,
                SemanticsAction::SetValue(SemanticsActionValue::Text(_))
                    | SemanticsAction::SetTextSelection(_)
                    | SemanticsAction::ReplaceSelectedText(_)
            )
        {
            return Err(SemanticsActionRejectReason::ActiveComposition);
        }
        let value = match action {
            SemanticsAction::SetValue(SemanticsActionValue::Text(value))
            | SemanticsAction::ReplaceSelectedText(value) => Some(value.as_str()),
            _ => None,
        };
        if let Some(value) = value {
            let normalized = value.replace(['\r', '\n'], " ");
            if !normalized.is_empty() && self.filter_insert_text(&normalized).is_empty() {
                return Err(SemanticsActionRejectReason::InvalidPayload);
            }
        }
        Ok(())
    }

    pub(crate) fn accessibility_action(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &SemanticsAction,
    ) {
        let changed = match action {
            SemanticsAction::SetValue(SemanticsActionValue::Text(value)) => {
                let normalized = value.replace(['\r', '\n'], " ");
                let filtered = self.filter_insert_text(&normalized);
                if self.editing.text == filtered.as_ref() {
                    false
                } else {
                    self.set_text(filtered.into_owned());
                    true
                }
            }
            SemanticsAction::SetTextSelection(selection) => {
                let before = (self.editing.selection_anchor, self.editing.caret);
                self.edit_state().set_selection_grapheme_clamped(
                    selection.anchor() as usize,
                    selection.focus() as usize,
                );
                before != (self.editing.selection_anchor, self.editing.caret)
            }
            SemanticsAction::ReplaceSelectedText(value) => {
                let normalized = value.replace(['\r', '\n'], " ");
                let filtered = self.filter_insert_text(&normalized);
                self.replace_selection_changed(&filtered)
            }
            _ => return,
        };
        if changed {
            cx.invalidate_self(self.text_change_invalidation);
            if self.text_change_invalidation != Invalidation::Paint {
                cx.invalidate_self(Invalidation::Paint);
            }
            cx.request_redraw();
        }
    }

    pub(crate) fn platform_text_input_snapshot(
        &self,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        let caret =
            crate::text_edit::utf8::clamp_to_char_boundary(&self.editing.text, self.editing.caret);
        let selection_anchor = crate::text_edit::utf8::clamp_to_char_boundary(
            &self.editing.text,
            self.editing.selection_anchor,
        );

        let preedit_len = self.editing.preedit.len();
        let is_composing = self.is_ime_composing();

        let (display_anchor, display_focus) = if is_composing {
            let (cursor_start, cursor_end) = self
                .editing
                .preedit_cursor
                .map(|(start, end)| (start.min(preedit_len), end.min(preedit_len)))
                .unwrap_or((preedit_len, preedit_len));
            (
                caret.saturating_add(cursor_start),
                caret.saturating_add(cursor_end),
            )
        } else {
            (
                crate::text_edit::ime::base_to_display_index(caret, preedit_len, selection_anchor),
                crate::text_edit::ime::base_to_display_index(caret, preedit_len, caret),
            )
        };

        let anchor_u16 = crate::text_edit::ime::composed_utf16_offset_for_display_byte_offset(
            &self.editing.text,
            caret,
            &self.editing.preedit,
            display_anchor,
            fret_core::utf::UtfIndexClamp::Down,
        );
        let focus_u16 = crate::text_edit::ime::composed_utf16_offset_for_display_byte_offset(
            &self.editing.text,
            caret,
            &self.editing.preedit,
            display_focus,
            fret_core::utf::UtfIndexClamp::Down,
        );

        let marked_utf16 = is_composing.then(|| {
            crate::text_edit::ime::composed_utf16_range_for_display_byte_range(
                &self.editing.text,
                caret,
                &self.editing.preedit,
                caret,
                caret.saturating_add(preedit_len),
            )
        });

        Some(fret_runtime::WindowTextInputSnapshot {
            focus_is_text_input: true,
            is_composing,
            text_len_utf16: crate::text_edit::ime::composed_utf16_len(
                &self.editing.text,
                &self.editing.preedit,
            ),
            selection_utf16: Some((anchor_u16, focus_u16)),
            marked_utf16,
            ime_cursor_area: self.last_sent_cursor,
            visual: self.last_visual_snapshot,
            surrounding_text: Some({
                let key = super::ImeSurroundingTextCacheKey {
                    text_revision: self.editing.base_text_revision,
                    caret,
                    selection_anchor,
                };

                let mut cache = self.ime_surrounding_text_cache.borrow_mut();
                if cache.key == Some(key)
                    && let Some(cached) = cache.value.as_ref()
                {
                    cached.clone()
                } else {
                    let surrounding = fret_runtime::WindowImeSurroundingText::best_effort_for_str(
                        self.editing.text.as_str(),
                        caret,
                        selection_anchor,
                    );
                    cache.key = Some(key);
                    cache.value = Some(surrounding.clone());
                    surrounding
                }
            }),
        })
    }

    pub(crate) fn platform_text_input_selected_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        let caret =
            crate::text_edit::utf8::clamp_to_char_boundary(&self.editing.text, self.editing.caret);
        let selection_anchor = crate::text_edit::utf8::clamp_to_char_boundary(
            &self.editing.text,
            self.editing.selection_anchor,
        );

        let preedit_len = self.editing.preedit.len();
        let is_composing = self.is_ime_composing();

        let (display_anchor, display_focus) = if is_composing {
            let (cursor_start, cursor_end) = self
                .editing
                .preedit_cursor
                .map(|(start, end)| (start.min(preedit_len), end.min(preedit_len)))
                .unwrap_or((preedit_len, preedit_len));
            (
                caret.saturating_add(cursor_start),
                caret.saturating_add(cursor_end),
            )
        } else {
            (
                crate::text_edit::ime::base_to_display_index(caret, preedit_len, selection_anchor),
                crate::text_edit::ime::base_to_display_index(caret, preedit_len, caret),
            )
        };

        let anchor_u16 = crate::text_edit::ime::composed_utf16_offset_for_display_byte_offset(
            &self.editing.text,
            caret,
            &self.editing.preedit,
            display_anchor,
            fret_core::utf::UtfIndexClamp::Down,
        );
        let focus_u16 = crate::text_edit::ime::composed_utf16_offset_for_display_byte_offset(
            &self.editing.text,
            caret,
            &self.editing.preedit,
            display_focus,
            fret_core::utf::UtfIndexClamp::Down,
        );

        Some(fret_runtime::Utf16Range::new(anchor_u16, focus_u16).normalized())
    }

    pub(crate) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        let caret =
            crate::text_edit::utf8::clamp_to_char_boundary(&self.editing.text, self.editing.caret);
        let preedit_len = self.editing.preedit.len();
        let is_composing = self.is_ime_composing();
        let (start, end) = is_composing.then(|| {
            crate::text_edit::ime::composed_utf16_range_for_display_byte_range(
                &self.editing.text,
                caret,
                &self.editing.preedit,
                caret,
                caret.saturating_add(preedit_len),
            )
        })?;
        Some(fret_runtime::Utf16Range::new(start, end).normalized())
    }

    pub(crate) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        let composed = if self.editing.preedit.is_empty() {
            self.editing.text.clone()
        } else {
            crate::text_edit::ime::compose_text_at_caret(
                &self.editing.text,
                self.editing.caret,
                &self.editing.preedit,
            )
            .unwrap_or_else(|| self.editing.text.clone())
        };

        let r = range.normalized();
        let (bs, be) = fret_core::utf::utf16_range_to_utf8_byte_range(
            composed.as_str(),
            r.start as usize,
            r.end as usize,
        );
        Some(composed.get(bs..be)?.to_string())
    }

    pub(crate) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        let composed = if self.editing.preedit.is_empty() {
            self.editing.text.clone()
        } else {
            crate::text_edit::ime::compose_text_at_caret(
                &self.editing.text,
                self.editing.caret,
                &self.editing.preedit,
            )
            .unwrap_or_else(|| self.editing.text.clone())
        };

        let padding_left = self.chrome_style.padding.left;
        let padding_top = self.chrome_style.padding.top;
        let padding_bottom = self.chrome_style.padding.bottom;

        let constraints = TextConstraints {
            max_width: None,
            wrap: TextWrap::None,
            overflow: TextOverflow::Clip,
            align: fret_core::TextAlign::Start,
            scale_factor: cx.scale_factor,
        };
        let (blob, metrics) =
            cx.services
                .text()
                .prepare_str(composed.as_str(), &self.style, constraints);

        let metrics = if metrics.size.height.0 <= 0.01 {
            self.approx_text_metrics()
        } else {
            metrics
        };
        let text_height = metrics.size.height;
        let inner_height = Px(
            (self.last_bounds.size.height.0 - padding_top.0 - padding_bottom.0)
                .max(0.0)
                .max(text_height.0),
        );
        let (vertical_offset, _) = crate::text::coords::compute_text_vertical_offset_and_baseline(
            cx.services.text(),
            blob,
            inner_height,
            metrics,
            self.style.vertical_placement,
        );

        let origin = fret_core::Point::new(
            self.last_bounds.origin.x + padding_left - self.offset_x,
            Px(self.last_bounds.origin.y.0 + padding_top.0 + vertical_offset.0),
        );

        let r = range.normalized();
        let (bs, be) = fret_core::utf::utf16_range_to_utf8_byte_range(
            composed.as_str(),
            r.start as usize,
            r.end as usize,
        );

        let out = if bs == be {
            let caret = cx
                .services
                .caret_rect(blob, bs, fret_core::CaretAffinity::Downstream);
            Some(Rect::new(
                fret_core::Point::new(origin.x + caret.origin.x, origin.y + caret.origin.y),
                Size::new(Px(caret.size.width.0.max(1.0)), caret.size.height),
            ))
        } else {
            let mut rects: Vec<Rect> = Vec::new();
            cx.services.selection_rects(blob, (bs, be), &mut rects);

            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for r in rects {
                if r.size.width.0 <= 0.0 || r.size.height.0 <= 0.0 {
                    continue;
                }
                min_x = min_x.min(r.origin.x.0);
                min_y = min_y.min(r.origin.y.0);
                max_x = max_x.max(r.origin.x.0 + r.size.width.0);
                max_y = max_y.max(r.origin.y.0 + r.size.height.0);
            }

            if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite()
            {
                None
            } else {
                Some(Rect::new(
                    fret_core::Point::new(Px(origin.x.0 + min_x), Px(origin.y.0 + min_y)),
                    Size::new(Px((max_x - min_x).max(1.0)), Px((max_y - min_y).max(1.0))),
                ))
            }
        };

        cx.services.text().release(blob);
        out
    }

    pub(crate) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        point: fret_core::Point,
    ) -> Option<u32> {
        let composed = if self.editing.preedit.is_empty() {
            self.editing.text.clone()
        } else {
            crate::text_edit::ime::compose_text_at_caret(
                &self.editing.text,
                self.editing.caret,
                &self.editing.preedit,
            )
            .unwrap_or_else(|| self.editing.text.clone())
        };

        let padding_left = self.chrome_style.padding.left;
        let padding_top = self.chrome_style.padding.top;
        let padding_bottom = self.chrome_style.padding.bottom;

        let constraints = TextConstraints {
            max_width: None,
            wrap: TextWrap::None,
            overflow: TextOverflow::Clip,
            align: fret_core::TextAlign::Start,
            scale_factor: cx.scale_factor,
        };
        let (blob, metrics) =
            cx.services
                .text()
                .prepare_str(composed.as_str(), &self.style, constraints);

        let metrics = if metrics.size.height.0 <= 0.01 {
            self.approx_text_metrics()
        } else {
            metrics
        };
        let text_height = metrics.size.height;
        let inner_height = Px(
            (self.last_bounds.size.height.0 - padding_top.0 - padding_bottom.0)
                .max(0.0)
                .max(text_height.0),
        );
        let (vertical_offset, _) = crate::text::coords::compute_text_vertical_offset_and_baseline(
            cx.services.text(),
            blob,
            inner_height,
            metrics,
            self.style.vertical_placement,
        );

        let origin = fret_core::Point::new(
            self.last_bounds.origin.x + padding_left - self.offset_x,
            Px(self.last_bounds.origin.y.0 + padding_top.0 + vertical_offset.0),
        );

        let mapping = crate::text::coords::TextBoxMapping::new(origin);
        let local = mapping.window_to_text_local(point);
        let hit = cx.services.hit_test_point(blob, local);
        cx.services.text().release(blob);

        let u16 = fret_core::utf::utf8_byte_offset_to_utf16_offset(
            composed.as_str(),
            hit.index,
            fret_core::utf::UtfIndexClamp::Down,
        );
        Some(u16.min(u32::MAX as usize) as u32)
    }

    pub(crate) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        _cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let composed = if self.editing.preedit.is_empty() {
            self.editing.text.clone()
        } else {
            crate::text_edit::ime::compose_text_at_caret(
                &self.editing.text,
                self.editing.caret,
                &self.editing.preedit,
            )
            .unwrap_or_else(|| self.editing.text.clone())
        };
        let r = range.normalized();
        let (bs, be) = fret_core::utf::utf16_range_to_utf8_byte_range(
            composed.as_str(),
            r.start as usize,
            r.end as usize,
        );

        let preedit_len = self.editing.preedit.len();
        let caret =
            crate::text_edit::utf8::clamp_to_char_boundary(&self.editing.text, self.editing.caret);
        let (start_base, end_base) = if preedit_len == 0 {
            (bs, be)
        } else {
            (
                crate::text_edit::ime::display_to_base_index(caret, preedit_len, bs),
                crate::text_edit::ime::display_to_base_index(caret, preedit_len, be),
            )
        };

        let normalized_insert = text.replace(['\r', '\n'], " ");
        let insert = self.filter_insert_text(normalized_insert.as_str());
        if !normalized_insert.is_empty() && insert.is_empty() {
            return false;
        }

        let mut edit = self.edit_state();
        edit.set_selection_grapheme_clamped(start_base, end_base);
        let changed = edit.replace_selection(&insert);
        if changed {
            self.bump_base_text_revision();
        }
        changed
    }

    pub(crate) fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        if self.read_only {
            return false;
        }
        let normalized_insert = text.replace(['\r', '\n'], " ");
        let insert = self.filter_insert_text(normalized_insert.as_str());
        let rejected = !normalized_insert.is_empty() && insert.is_empty();

        let commit_composition = |this: &mut Self, insert: &str| -> bool {
            if insert.is_empty() {
                if let Some((start, end)) = this.editing.ime_replace_range.take() {
                    this.editing.selection_anchor = start;
                    this.editing.caret = end;
                }
                this.clear_ime_composition();
                this.mark_text_blobs_dirty();
                return true;
            }

            let (start, end) = this
                .editing
                .ime_replace_range
                .unwrap_or((this.editing.caret, this.editing.caret));
            let mut edit = this.edit_state();
            edit.set_selection_grapheme_clamped(start, end);
            let changed = edit.replace_selection(insert);
            if changed {
                this.bump_base_text_revision();
            }
            true
        };

        let Some(marked) = marked else {
            if self.is_ime_composing() {
                return commit_composition(self, insert.as_ref());
            }
            if rejected {
                return false;
            }
            return self.platform_text_input_replace_text_in_range_utf16(cx, range, text);
        };

        let marked = marked.normalized();
        if marked.start == marked.end {
            if self.is_ime_composing() {
                return commit_composition(self, insert.as_ref());
            }
            if rejected {
                return false;
            }
            return self.platform_text_input_replace_text_in_range_utf16(cx, range, text);
        }

        if rejected {
            return false;
        }

        let r = range.normalized();

        if !self.is_ime_composing() {
            // Starting composition: map the requested (UTF-16) replace range into base UTF-8 bytes.
            let (a, b) = fret_core::utf::utf16_range_to_utf8_byte_range(
                self.editing.text.as_str(),
                r.start as usize,
                r.end as usize,
            );
            let a = crate::text_edit::utf8::clamp_to_char_boundary(&self.editing.text, a);
            let b = crate::text_edit::utf8::clamp_to_char_boundary(&self.editing.text, b);
            let (start, end) = if a <= b { (a, b) } else { (b, a) };

            self.editing.caret = start;
            self.editing.selection_anchor = start;
            self.editing.ime_replace_range = (start != end).then_some((start, end));
        } else {
            // When already composing, tolerate unexpected replace ranges by treating the request as
            // a whole-preedit update. This keeps IME integration robust without expanding the v1
            // contract beyond a single caret-anchored marked range.
            let _ = r;
        }

        self.editing.preedit = insert.into_owned();
        let preedit_len = self.editing.preedit.len();
        self.editing.preedit_cursor = selected
            .map(|selected| {
                let composed = crate::text_edit::ime::compose_text_at_caret(
                    self.editing.text.as_str(),
                    self.editing.caret,
                    self.editing.preedit.as_str(),
                )
                .unwrap_or_else(|| self.editing.text.clone());
                let selected = selected.normalized();
                let (bs, be) = fret_core::utf::utf16_range_to_utf8_byte_range(
                    composed.as_str(),
                    usize::try_from(selected.start).unwrap_or(usize::MAX),
                    usize::try_from(selected.end).unwrap_or(usize::MAX),
                );
                let caret = self.editing.caret;
                let preedit_end = caret.saturating_add(preedit_len);

                let rel = |idx: usize| -> usize {
                    if idx <= caret {
                        0
                    } else if idx >= preedit_end {
                        preedit_len
                    } else {
                        idx.saturating_sub(caret).min(preedit_len)
                    }
                };

                let start_rel = crate::text_edit::utf8::clamp_to_char_boundary(
                    self.editing.preedit.as_str(),
                    rel(bs),
                );
                let end_rel = crate::text_edit::utf8::clamp_to_char_boundary(
                    self.editing.preedit.as_str(),
                    rel(be),
                );
                (start_rel, end_rel)
            })
            .or(Some((preedit_len, preedit_len)));
        self.mark_text_blobs_dirty();
        true
    }

    pub(crate) fn semantics(&mut self, cx: &mut crate::widget::SemanticsCx<'_>) {
        cx.set_role(self.a11y_role);
        cx.set_focusable(self.enabled && self.focusable);
        if !self.enabled {
            cx.set_disabled(true);
        }
        cx.set_value_editable(self.enabled && !self.read_only);
        cx.set_read_only(self.read_only);
        cx.set_text_selection_supported(self.enabled);
        cx.set_replace_selected_text_supported(self.enabled && !self.read_only);
        cx.set_placeholder(self.placeholder.as_deref());

        let (value, text_selection, text_composition) = if self.is_ime_composing()
            && let Some(value) = crate::text_edit::ime::compose_text_at_caret(
                &self.editing.text,
                self.editing.caret,
                &self.editing.preedit,
            ) {
            let caret_display = crate::text_edit::ime::caret_display_index(
                self.editing.caret,
                &self.editing.preedit,
                self.editing.preedit_cursor,
            );
            (
                value,
                Some((caret_display as u32, caret_display as u32)),
                Some((
                    self.editing.caret as u32,
                    (self.editing.caret + self.editing.preedit.len()) as u32,
                )),
            )
        } else {
            let mut selection_anchor = self.editing.selection_anchor;
            let mut caret = self.editing.caret;
            crate::text_edit::utf8::clamp_selection_to_grapheme_boundaries(
                &self.editing.text,
                &mut selection_anchor,
                &mut caret,
            );
            (
                self.text().to_string(),
                Some((selection_anchor as u32, caret as u32)),
                None,
            )
        };

        cx.set_value(value);
        if let Some((anchor, focus)) = text_selection {
            cx.set_text_selection(anchor, focus);
        } else {
            cx.clear_text_selection();
        }
        if let Some((start, end)) = text_composition {
            cx.set_text_composition(start, end);
        } else {
            cx.clear_text_composition();
        }
    }

    pub(crate) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        if !self.enabled {
            return;
        }
        let focused = self.is_focused(cx);

        match event {
            Event::SetTextSelection { anchor, focus } => {
                if !focused {
                    return;
                }

                self.reset_caret_blink(cx);

                let mut anchor = *anchor as usize;
                let mut focus = *focus as usize;
                if self.is_ime_composing() {
                    let caret = crate::text_edit::utf8::clamp_to_char_boundary(
                        &self.editing.text,
                        self.editing.caret,
                    );
                    let preedit_len = self.editing.preedit.len();
                    anchor =
                        crate::text_edit::ime::display_to_base_index(caret, preedit_len, anchor);
                    focus = crate::text_edit::ime::display_to_base_index(caret, preedit_len, focus);
                }

                let mut edit = self.edit_state();
                edit.clear_ime_composition();
                edit.set_selection_grapheme_clamped(anchor, focus);

                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
                cx.stop_propagation();
            }
            Event::Pointer(fret_core::PointerEvent::Down {
                button,
                position,
                click_count,
                modifiers,
                pointer_type,
                ..
            }) => match *button {
                MouseButton::Left => {
                    cx.request_focus(cx.node);
                    self.reset_caret_blink(cx);
                    cx.capture_pointer(cx.node);
                    self.last_sent_cursor = None;
                    self.selection_dragging = true;
                    self.last_pointer_pos = Some(*position);
                    self.ensure_selection_autoscroll_timer(cx);
                    let padding = self.chrome_style.padding.left;
                    let local_x = Px((position.x.0 - (self.last_bounds.origin.x.0 + padding.0)
                        + self.offset_x.0)
                        .max(0.0));
                    let mut caret = self
                        .text_blob
                        .map(|blob| cx.services.hit_test_x(blob, local_x))
                        .unwrap_or_else(|| self.caret_from_x(local_x));
                    if self.text_blob.is_some() && self.obscure_text_enabled_for_paint() {
                        caret = self.paint_to_base_index(caret);
                    }

                    // While IME preedit is active, the displayed text is the base buffer with the
                    // preedit spliced at the caret (ADR 0071). Pointer hit-testing is performed
                    // against that composed view, but the widget's internal indices are tracked in
                    // base-text byte offsets. Map the display index back into base coordinates
                    // before applying selection/navigation and then cancel the inline preedit
                    // deterministically (v1 policy).
                    if !self.editing.preedit.is_empty() {
                        caret = crate::text_edit::ime::display_to_base_index(
                            self.editing.caret,
                            self.editing.preedit.len(),
                            caret,
                        );
                    }

                    self.editing.caret = caret;
                    match *click_count {
                        2 => {
                            let (anchor, caret) = crate::text_edit::utf8::select_word_range(
                                self.editing.text.as_str(),
                                caret,
                                cx.input_ctx.text_boundary_mode,
                            );
                            self.editing.selection_anchor = anchor;
                            self.editing.caret = caret;
                        }
                        3 => {
                            let (anchor, caret) = crate::text_edit::utf8::select_line_range(
                                self.editing.text.as_str(),
                                caret,
                            );
                            self.editing.selection_anchor = anchor;
                            self.editing.caret = caret;
                        }
                        _ => {
                            if !modifiers.shift {
                                self.editing.selection_anchor = self.editing.caret;
                            }
                        }
                    }
                    self.clear_ime_composition();
                    cx.invalidate_self(Invalidation::Layout);
                    cx.request_redraw();
                }
                MouseButton::Right => {
                    if *pointer_type != fret_core::PointerType::Mouse {
                        return;
                    }
                    cx.request_focus(cx.node);
                    self.reset_caret_blink(cx);
                    self.last_sent_cursor = None;

                    // Avoid mutating selection/caret during IME composition; a context menu should
                    // not disrupt an in-progress preedit session.
                    if self.is_ime_composing() {
                        return;
                    }

                    let (sel_start, sel_end) = crate::text_edit::buffer::selection_range(
                        self.editing.selection_anchor,
                        self.editing.caret,
                    );

                    let padding = self.chrome_style.padding.left;
                    let local_x = Px((position.x.0 - (self.last_bounds.origin.x.0 + padding.0)
                        + self.offset_x.0)
                        .max(0.0));
                    let caret_at_point = self
                        .text_blob
                        .map(|blob| cx.services.hit_test_x(blob, local_x))
                        .unwrap_or_else(|| self.caret_from_x(local_x));
                    let caret_at_point =
                        if self.text_blob.is_some() && self.obscure_text_enabled_for_paint() {
                            self.paint_to_base_index(caret_at_point)
                        } else {
                            caret_at_point
                        };

                    // Preserve an existing selection when right-clicking inside it so "Copy" and
                    // friends remain enabled in upstream context menus.
                    if sel_start != sel_end
                        && caret_at_point >= sel_start
                        && caret_at_point <= sel_end
                    {
                        return;
                    }

                    self.editing.caret = caret_at_point;
                    self.editing.selection_anchor = caret_at_point;
                    self.clear_ime_composition();
                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();
                }
                MouseButton::Middle => {
                    if *pointer_type != fret_core::PointerType::Mouse {
                        return;
                    }
                    if self.read_only {
                        return;
                    }
                    let settings = cx
                        .app
                        .global::<fret_runtime::TextInteractionSettings>()
                        .copied()
                        .unwrap_or_default();
                    if !settings.linux_primary_selection
                        || !cx.input_ctx.caps.clipboard.primary_text
                    {
                        return;
                    }
                    if self.is_ime_composing() {
                        return;
                    }
                    let Some(window) = cx.window else {
                        return;
                    };

                    cx.request_focus(cx.node);
                    self.reset_caret_blink(cx);
                    self.last_sent_cursor = None;

                    let padding = self.chrome_style.padding.left;
                    let local_x = Px((position.x.0 - (self.last_bounds.origin.x.0 + padding.0)
                        + self.offset_x.0)
                        .max(0.0));
                    let caret = self
                        .text_blob
                        .map(|blob| cx.services.hit_test_x(blob, local_x))
                        .unwrap_or_else(|| self.caret_from_x(local_x));
                    let caret = if self.text_blob.is_some() && self.obscure_text_enabled_for_paint()
                    {
                        self.paint_to_base_index(caret)
                    } else {
                        caret
                    };
                    self.editing.caret = caret;
                    self.editing.selection_anchor = caret;
                    self.clear_ime_composition();
                    cx.invalidate_self(Invalidation::Layout);
                    cx.request_redraw();

                    let token = cx.app.next_clipboard_token();
                    self.pending_primary_selection_token = Some(token);
                    cx.app
                        .push_effect(Effect::PrimarySelectionGetText { window, token });
                    cx.stop_propagation();
                }
                _ => {}
            },
            Event::Pointer(fret_core::PointerEvent::Move {
                position, buttons, ..
            }) => {
                // Ensure the I-beam cursor while hovering (or dragging) inside the text field.
                if cx.captured == Some(cx.node) || self.last_bounds.contains(*position) {
                    cx.set_cursor_icon(fret_core::CursorIcon::Text);
                }
                if cx.captured != Some(cx.node) || !buttons.left {
                    return;
                }

                self.last_pointer_pos = Some(*position);
                self.ensure_selection_autoscroll_timer(cx);
                let padding = self.chrome_style.padding.left;
                let local_x = Px((position.x.0 - (self.last_bounds.origin.x.0 + padding.0)
                    + self.offset_x.0)
                    .max(0.0));
                self.editing.caret = self
                    .text_blob
                    .map(|blob| cx.services.hit_test_x(blob, local_x))
                    .unwrap_or_else(|| self.caret_from_x(local_x));
                if self.text_blob.is_some() && self.obscure_text_enabled_for_paint() {
                    self.editing.caret = self.paint_to_base_index(self.editing.caret);
                }
                self.clear_ime_composition();
                self.selection_autoscroll_tick(cx);
                cx.invalidate_self(Invalidation::Paint);
                cx.request_redraw();
            }
            Event::Pointer(fret_core::PointerEvent::Up { button, .. }) => {
                if cx.captured == Some(cx.node) && *button == MouseButton::Left {
                    cx.release_pointer_capture();
                    self.selection_dragging = false;
                    self.last_pointer_pos = None;
                    if let Some(token) = self.selection_autoscroll_timer.take() {
                        if let Some(window) = cx.window {
                            crate::elements::clear_timer_target_in_phase(
                                &mut cx.phase,
                                cx.app,
                                window,
                                token,
                            );
                        }
                        cx.app.push_effect(Effect::CancelTimer { token });
                    }

                    let settings = cx
                        .app
                        .global::<fret_runtime::TextInteractionSettings>()
                        .copied()
                        .unwrap_or_default();
                    if settings.linux_primary_selection
                        && cx.input_ctx.caps.clipboard.primary_text
                        && !self.is_ime_composing()
                    {
                        let (start, end) = crate::text_edit::buffer::selection_range(
                            self.editing.selection_anchor,
                            self.editing.caret,
                        );
                        if start != end
                            && end <= self.editing.text.len()
                            && let Some(sel) = self.editing.text.get(start..end)
                        {
                            cx.app.push_effect(Effect::PrimarySelectionSetText {
                                text: sel.to_string(),
                            });
                        }
                    }
                }
            }
            Event::PointerCancel(_) => {
                if cx.captured == Some(cx.node) {
                    cx.release_pointer_capture();
                    self.selection_dragging = false;
                    self.last_pointer_pos = None;
                    if let Some(token) = self.selection_autoscroll_timer.take() {
                        if let Some(window) = cx.window {
                            crate::elements::clear_timer_target_in_phase(
                                &mut cx.phase,
                                cx.app,
                                window,
                                token,
                            );
                        }
                        cx.app.push_effect(Effect::CancelTimer { token });
                    }
                }
            }
            Event::KeyDown { key, modifiers, .. } => {
                if !focused {
                    return;
                }

                if self.is_ime_composing() && !modifiers.ctrl && !modifiers.alt && !modifiers.meta {
                    // During IME composition (preedit), reserve common navigation/IME keys for the
                    // platform IME path. The runtime may still map these keys to focus traversal or
                    // global shortcuts, so we must explicitly stop propagation here (ADR 0012).
                    if matches!(
                        key,
                        fret_core::KeyCode::Tab
                            | fret_core::KeyCode::Space
                            | fret_core::KeyCode::Enter
                            | fret_core::KeyCode::NumpadEnter
                            | fret_core::KeyCode::Escape
                            | fret_core::KeyCode::ArrowUp
                            | fret_core::KeyCode::ArrowDown
                            | fret_core::KeyCode::ArrowLeft
                            | fret_core::KeyCode::ArrowRight
                            | fret_core::KeyCode::Backspace
                            | fret_core::KeyCode::Delete
                            | fret_core::KeyCode::Home
                            | fret_core::KeyCode::End
                            | fret_core::KeyCode::PageUp
                            | fret_core::KeyCode::PageDown
                    ) {
                        cx.stop_propagation();
                        return;
                    }
                }

                if !self.is_ime_composing() {
                    match key {
                        fret_core::KeyCode::Backspace | fret_core::KeyCode::Delete
                            if self.read_only =>
                        {
                            cx.stop_propagation();
                        }
                        fret_core::KeyCode::Backspace => {
                            self.reset_caret_blink(cx);
                            let command = if modifiers.ctrl || modifiers.alt {
                                "text.delete_word_backward"
                            } else {
                                "text.delete_backward"
                            };
                            let outcome = self.apply_basic_command(
                                command,
                                false,
                                cx.input_ctx.text_boundary_mode,
                            );
                            let delta =
                                crate::text_edit::commands::singleline_ui_delta(command, outcome);
                            self.apply_singleline_ui_delta(cx, delta);
                        }
                        fret_core::KeyCode::Delete => {
                            self.reset_caret_blink(cx);
                            let command = if modifiers.ctrl || modifiers.alt {
                                "text.delete_word_forward"
                            } else {
                                "text.delete_forward"
                            };
                            let outcome = self.apply_basic_command(
                                command,
                                false,
                                cx.input_ctx.text_boundary_mode,
                            );
                            let delta =
                                crate::text_edit::commands::singleline_ui_delta(command, outcome);
                            self.apply_singleline_ui_delta(cx, delta);
                        }
                        fret_core::KeyCode::ArrowLeft => {
                            self.reset_caret_blink(cx);
                            let word = modifiers.ctrl || modifiers.alt;
                            let command = match (modifiers.shift, word) {
                                (true, true) => "text.select_word_left",
                                (true, false) => "text.select_left",
                                (false, true) => "text.move_word_left",
                                (false, false) => "text.move_left",
                            };
                            let outcome = self.apply_basic_command(
                                command,
                                false,
                                cx.input_ctx.text_boundary_mode,
                            );
                            let delta =
                                crate::text_edit::commands::singleline_ui_delta(command, outcome);
                            self.apply_singleline_ui_delta(cx, delta);
                        }
                        fret_core::KeyCode::ArrowRight => {
                            self.reset_caret_blink(cx);
                            let word = modifiers.ctrl || modifiers.alt;
                            let command = match (modifiers.shift, word) {
                                (true, true) => "text.select_word_right",
                                (true, false) => "text.select_right",
                                (false, true) => "text.move_word_right",
                                (false, false) => "text.move_right",
                            };
                            let outcome = self.apply_basic_command(
                                command,
                                false,
                                cx.input_ctx.text_boundary_mode,
                            );
                            let delta =
                                crate::text_edit::commands::singleline_ui_delta(command, outcome);
                            self.apply_singleline_ui_delta(cx, delta);
                        }
                        fret_core::KeyCode::Home => {
                            self.reset_caret_blink(cx);
                            let command = if modifiers.shift {
                                "text.select_home"
                            } else {
                                "text.move_home"
                            };
                            let outcome = self.apply_basic_command(
                                command,
                                false,
                                cx.input_ctx.text_boundary_mode,
                            );
                            let delta =
                                crate::text_edit::commands::singleline_ui_delta(command, outcome);
                            self.apply_singleline_ui_delta(cx, delta);
                        }
                        fret_core::KeyCode::End => {
                            self.reset_caret_blink(cx);
                            let command = if modifiers.shift {
                                "text.select_end"
                            } else {
                                "text.move_end"
                            };
                            let outcome = self.apply_basic_command(
                                command,
                                false,
                                cx.input_ctx.text_boundary_mode,
                            );
                            let delta =
                                crate::text_edit::commands::singleline_ui_delta(command, outcome);
                            self.apply_singleline_ui_delta(cx, delta);
                        }
                        _ => {}
                    }
                }
            }
            Event::TextInput(text) => {
                if !focused {
                    return;
                }
                if self.read_only {
                    return;
                }
                let tick = cx.app.tick_id();
                if self
                    .editing
                    .ime_deduper
                    .ignore_text_input_after_ime_commit(tick, text.as_str())
                {
                    return;
                }
                if !self.is_ime_composing() {
                    self.editing
                        .ime_deduper
                        .record_text_input(tick, text.as_str());
                    self.reset_caret_blink(cx);
                    let Some(insert) = self.non_empty_filtered_insert_text(text.as_str()) else {
                        return;
                    };
                    let changed = self.replace_selection_changed(insert.as_ref());
                    let outcome = crate::text_edit::commands::Outcome {
                        handled: true,
                        invalidate_paint: false,
                        invalidate_layout: changed,
                    };
                    let delta =
                        crate::text_edit::commands::singleline_ui_delta("text.insert", outcome);
                    self.apply_singleline_ui_delta(cx, delta);
                }
            }
            Event::ClipboardReadText { token, text } => {
                if !focused {
                    return;
                }
                if self.read_only {
                    if self.pending_clipboard_token == Some(*token) {
                        self.pending_clipboard_token = None;
                    }
                    return;
                }
                if self.is_ime_composing() {
                    return;
                }
                if self.pending_clipboard_token != Some(*token) {
                    return;
                }
                self.pending_clipboard_token = None;

                self.reset_caret_blink(cx);

                let insert_filter = self.insert_filter;
                let outcome = crate::text_edit::commands::apply_clipboard_text_with_filter(
                    &mut self.edit_state(),
                    crate::text_edit::commands::ClipboardTextPolicy::SingleLine,
                    text.as_str(),
                    |text| insert_filter.filter_text(text),
                );
                if outcome.invalidate_layout {
                    self.mark_text_blobs_dirty();
                    self.bump_base_text_revision();
                    cx.invalidate_self(Invalidation::Layout);
                    cx.request_redraw();
                }
            }
            Event::ClipboardReadFailed { token, .. } => {
                if self.pending_clipboard_token == Some(*token) {
                    self.pending_clipboard_token = None;
                }
            }
            Event::PrimarySelectionText { token, text } => {
                if !focused {
                    return;
                }
                if self.read_only {
                    if self.pending_primary_selection_token == Some(*token) {
                        self.pending_primary_selection_token = None;
                    }
                    return;
                }
                if self.is_ime_composing() {
                    return;
                }
                if self.pending_primary_selection_token != Some(*token) {
                    return;
                }
                self.pending_primary_selection_token = None;

                self.reset_caret_blink(cx);

                let insert_filter = self.insert_filter;
                let outcome = crate::text_edit::commands::apply_clipboard_text_with_filter(
                    &mut self.edit_state(),
                    crate::text_edit::commands::ClipboardTextPolicy::SingleLine,
                    text.as_str(),
                    |text| insert_filter.filter_text(text),
                );
                if outcome.invalidate_layout {
                    self.mark_text_blobs_dirty();
                    self.bump_base_text_revision();
                    cx.invalidate_self(Invalidation::Layout);
                    cx.request_redraw();
                }
            }
            Event::PrimarySelectionTextUnavailable { token } => {
                if self.pending_primary_selection_token == Some(*token) {
                    self.pending_primary_selection_token = None;
                }
            }
            Event::Ime(ime) => {
                if !focused {
                    return;
                }
                if self.read_only {
                    return;
                }
                self.reset_caret_blink(cx);
                let tick = cx.app.tick_id();
                let insert_filter = self.insert_filter;
                let result = crate::text_edit::ime::apply_event_with_commit_filter(
                    ime,
                    tick,
                    false,
                    &mut self.editing.ime_deduper,
                    crate::text_edit::ime::ImeEditState::new(
                        &mut self.editing.text,
                        &mut self.editing.caret,
                        &mut self.editing.selection_anchor,
                        &mut self.editing.preedit,
                        &mut self.editing.preedit_cursor,
                        &mut self.editing.ime_replace_range,
                    ),
                    |text| insert_filter.filter_text(text),
                );
                if matches!(
                    result,
                    crate::text_edit::ime::ApplyResult::CommitApplied
                        | crate::text_edit::ime::ApplyResult::DeleteSurroundingApplied
                ) {
                    self.bump_base_text_revision();
                }
                if result != crate::text_edit::ime::ApplyResult::Noop {
                    self.mark_text_blobs_dirty();
                    cx.invalidate_self(Invalidation::Layout);
                    cx.request_redraw();
                }
            }
            Event::Timer { token } => {
                if self.caret_blink_timer == Some(*token) {
                    self.caret_blink_timer = None;
                    self.caret_blink_visible = !self.caret_blink_visible;

                    if let Some(window) = cx.window {
                        crate::elements::clear_timer_target_in_phase(
                            &mut cx.phase,
                            cx.app,
                            window,
                            *token,
                        );
                        cx.app.push_effect(Effect::CancelTimer { token: *token });
                    }

                    cx.invalidate_self(Invalidation::Paint);
                    cx.request_redraw();

                    cx.stop_propagation();
                    return;
                }
                if self.selection_autoscroll_timer != Some(*token) {
                    return;
                }
                self.selection_autoscroll_timer = None;
                if let Some(window) = cx.window {
                    crate::elements::clear_timer_target_in_phase(
                        &mut cx.phase,
                        cx.app,
                        window,
                        *token,
                    );
                }
                if !self.selection_dragging {
                    return;
                }
                self.selection_autoscroll_tick(cx);
                self.ensure_selection_autoscroll_timer(cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    pub(crate) fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
        if cx.focus != Some(cx.node) {
            return false;
        }

        let cmd = command.as_str();
        if self.read_only && text_input_command_mutates_text(cmd) {
            return true;
        }

        // During IME composition the displayed text is base text with a preedit splice at the
        // caret (ADR 0071). To keep command-driven navigation/editing deterministic, cancel the
        // inline preedit before applying commands (except copy; clear cancels preedit itself).
        let is_vertical = matches!(
            cmd,
            "text.move_up" | "text.move_down" | "text.select_up" | "text.select_down"
        );
        if self.is_ime_composing() && is_vertical {
            return true;
        }
        if self.is_ime_composing() && cmd != "edit.copy" && cmd != "text.clear" {
            self.clear_ime_composition();
            self.mark_text_blobs_dirty();
            cx.invalidate_self(Invalidation::Layout);
            cx.request_redraw();
        }

        match cmd {
            "text.clear" => {
                self.editing.text.clear();
                self.bump_base_text_revision();
                self.clear_ime_composition();
                self.editing.caret = 0;
                self.editing.selection_anchor = 0;
                self.mark_text_blobs_dirty();
                cx.invalidate_self(Invalidation::Layout);
                cx.request_redraw();
                true
            }
            "edit.copy" => {
                if !cx.input_ctx.caps.clipboard.text.write {
                    return true;
                }
                let result = crate::text_edit::commands::apply_clipboard(
                    &mut self.edit_state(),
                    cmd,
                    cx.window.is_some(),
                );
                if let Some(crate::text_edit::commands::ClipboardRequest::SetText { text }) =
                    result.request
                    && let Some(window) = cx.window
                {
                    let token = cx.app.next_clipboard_token();
                    cx.app.push_effect(Effect::ClipboardWriteText {
                        window,
                        token,
                        text,
                    });
                }
                true
            }
            "edit.cut" => {
                if !cx.input_ctx.caps.clipboard.text.write {
                    return true;
                }
                let result = crate::text_edit::commands::apply_clipboard(
                    &mut self.edit_state(),
                    cmd,
                    cx.window.is_some(),
                );
                if let Some(crate::text_edit::commands::ClipboardRequest::SetText { text }) =
                    result.request
                    && let Some(window) = cx.window
                {
                    let token = cx.app.next_clipboard_token();
                    cx.app.push_effect(Effect::ClipboardWriteText {
                        window,
                        token,
                        text,
                    });
                }

                if result.outcome.invalidate_layout {
                    self.bump_base_text_revision();
                }
                let delta = crate::text_edit::commands::singleline_ui_delta(cmd, result.outcome);
                self.apply_singleline_ui_delta(cx, delta);
                true
            }
            "edit.paste" => {
                if !cx.input_ctx.caps.clipboard.text.read {
                    return true;
                }
                let result = crate::text_edit::commands::apply_clipboard(
                    &mut self.edit_state(),
                    cmd,
                    cx.window.is_some(),
                );
                if let Some(crate::text_edit::commands::ClipboardRequest::GetText) = result.request
                {
                    let Some(window) = cx.window else {
                        return true;
                    };
                    let token = cx.app.next_clipboard_token();
                    self.pending_clipboard_token = Some(token);
                    cx.app
                        .push_effect(Effect::ClipboardReadText { window, token });
                }
                true
            }
            "text.move_up" => {
                let is_ime_composing = self.is_ime_composing();
                let outcome = self.apply_basic_command(
                    "text.move_home",
                    is_ime_composing,
                    cx.input_ctx.text_boundary_mode,
                );
                let delta = crate::text_edit::commands::singleline_ui_delta(cmd, outcome);
                self.apply_singleline_ui_delta(cx, delta);
                true
            }
            "text.move_down" => {
                let is_ime_composing = self.is_ime_composing();
                let outcome = self.apply_basic_command(
                    "text.move_end",
                    is_ime_composing,
                    cx.input_ctx.text_boundary_mode,
                );
                let delta = crate::text_edit::commands::singleline_ui_delta(cmd, outcome);
                self.apply_singleline_ui_delta(cx, delta);
                true
            }
            "text.select_up" => {
                let is_ime_composing = self.is_ime_composing();
                let outcome = self.apply_basic_command(
                    "text.select_home",
                    is_ime_composing,
                    cx.input_ctx.text_boundary_mode,
                );
                let delta = crate::text_edit::commands::singleline_ui_delta(cmd, outcome);
                self.apply_singleline_ui_delta(cx, delta);
                true
            }
            "text.select_down" => {
                let is_ime_composing = self.is_ime_composing();
                let outcome = self.apply_basic_command(
                    "text.select_end",
                    is_ime_composing,
                    cx.input_ctx.text_boundary_mode,
                );
                let delta = crate::text_edit::commands::singleline_ui_delta(cmd, outcome);
                self.apply_singleline_ui_delta(cx, delta);
                true
            }
            _ => {
                let is_ime_composing = self.is_ime_composing();
                let outcome = self.apply_basic_command(
                    cmd,
                    is_ime_composing,
                    cx.input_ctx.text_boundary_mode,
                );
                let delta = crate::text_edit::commands::singleline_ui_delta(cmd, outcome);
                if !delta.handled {
                    return false;
                }

                self.apply_singleline_ui_delta(cx, delta);
                true
            }
        }
    }

    pub(crate) fn command_availability(
        &self,
        cx: &mut CommandAvailabilityCx<'_>,
        command: &CommandId,
    ) -> CommandAvailability {
        if !self.enabled {
            return CommandAvailability::NotHandled;
        }
        if cx.focus != Some(cx.node) {
            return CommandAvailability::NotHandled;
        }

        let clipboard_read = cx.input_ctx.caps.clipboard.text.read;
        let clipboard_write = cx.input_ctx.caps.clipboard.text.write;
        match command.as_str() {
            "edit.copy" => {
                if !clipboard_write {
                    return CommandAvailability::Blocked;
                }
                if self.has_selection() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "edit.cut" => {
                if self.read_only || !clipboard_write {
                    return CommandAvailability::Blocked;
                }
                if self.has_selection() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "edit.paste" => {
                if self.read_only || !clipboard_read {
                    return CommandAvailability::Blocked;
                }
                CommandAvailability::Available
            }
            "edit.select_all" => {
                if !self.editing.text.is_empty() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "text.clear" => {
                if self.read_only {
                    return CommandAvailability::Blocked;
                }
                if !self.editing.text.is_empty() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            _ => CommandAvailability::NotHandled,
        }
    }

    pub(crate) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        self.sync_layout_style(cx);

        let base_constraints = TextConstraints {
            max_width: Some(cx.available.width),
            wrap: TextWrap::None,
            overflow: TextOverflow::Clip,
            align: fret_core::TextAlign::Start,
            scale_factor: cx.scale_factor,
        };
        // Text inputs want stable line metrics even when the field is empty (caret/placeholder
        // alignment). Measure the actual text first, then fall back to a single space if the text
        // backend reports degenerate metrics.
        let paint_text = if self.obscure_text_enabled_for_paint() {
            self.ensure_obscure_cache();
            self.obscure_text_cache.masked.as_str()
        } else {
            self.editing.text.as_str()
        };
        let mut metrics = cx
            .services
            .text()
            .measure_str(paint_text, &self.style, base_constraints);
        if metrics.size.height.0 <= 0.01 {
            metrics = cx
                .services
                .text()
                .measure_str(" ", &self.style, base_constraints);
        }
        self.text_metrics = Some(metrics);

        let base_h = self.text_metrics.map(|m| m.size.height.0).unwrap_or(0.0);
        let chrome = &self.chrome_style;
        let border_h = chrome.border.top.0.max(0.0) + chrome.border.bottom.0.max(0.0);
        let pad_h = chrome.padding.top.0.max(0.0) + chrome.padding.bottom.0.max(0.0);
        let h = Px((base_h + pad_h + border_h).max(0.0));
        Size::new(cx.available.width, h)
    }

    pub(crate) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let font_stack_key = cx.text_font_stack_key();
        self.sync_prepared_font_stack(cx.services, font_stack_key);

        let Some(window) = cx.window else {
            return;
        };

        let theme = cx.theme().snapshot();
        self.sync_chrome_from_theme(theme.clone());
        self.sync_text_style_from_theme(theme.clone());
        let focused = cx.focus == Some(cx.node);
        let caret_blink_interval = cx
            .app
            .global::<fret_runtime::TextInteractionSettings>()
            .copied()
            .and_then(|s| {
                if !s.caret_blink {
                    return None;
                }
                let ms = u64::from(s.caret_blink_interval_ms.max(16));
                Some(Duration::from_millis(ms))
            });
        if focused
            && let Some(interval) = caret_blink_interval
            && self.caret_blink_timer.is_none()
        {
            let token = cx.app.next_timer_token();
            self.caret_blink_timer = Some(token);
            crate::elements::record_timer_target_node_in_phase(
                &mut cx.phase,
                cx.app,
                window,
                token,
                cx.node,
            );
            cx.app.push_effect(Effect::SetTimer {
                window: Some(window),
                token,
                after: interval,
                repeat: None,
            });
        } else if (!focused || caret_blink_interval.is_none()) && self.caret_blink_timer.is_some() {
            let token = self.caret_blink_timer.take().expect("checked is_some");
            crate::elements::clear_timer_target_in_phase(&mut cx.phase, cx.app, window, token);
            cx.app.push_effect(Effect::CancelTimer { token });
            self.caret_blink_visible = true;
        }
        let focus_visible = focused && crate::focus_visible::is_focus_visible(cx.app, cx.window);
        if !focused && self.is_ime_composing() {
            self.clear_ime_composition();
        }
        let border_color = if focused && (focus_visible || self.chrome_style.focus_ring.is_none()) {
            self.chrome_style.border_color_focused
        } else {
            self.chrome_style.border_color
        };

        self.prepare_text_blobs(cx.services, cx.scale_factor);

        cx.scene.push(SceneOp::Quad {
            order: DrawOrder(0),
            rect: cx.bounds,
            background: Paint::Solid(self.chrome_style.background).into(),
            border: self.chrome_style.border,
            border_paint: Paint::Solid(border_color).into(),
            corner_radii: self.chrome_style.corner_radii,
        });

        if (focus_visible || self.focus_ring_always_paint)
            && let Some(mut ring) = self.chrome_style.focus_ring
        {
            ring.corner_radii = self.chrome_style.corner_radii;
            crate::paint::paint_focus_ring(cx.scene, DrawOrder(1), cx.bounds, ring);
        }

        let settings = cx
            .app
            .global::<fret_runtime::TextInteractionSettings>()
            .copied()
            .unwrap_or_default();
        let geometry =
            self.prepare_text_geometry(cx.services, cx.bounds, cx.scale_factor, focused, settings);
        self.record_visual_geometry(&geometry, |rect| cx.visual_rect_aabb(rect));
        let TextInputGeometry {
            show_placeholder,
            inner_height,
            text_height,
            vertical_offset,
            baseline,
            text_clip_bounds,
            ..
        } = geometry;
        let padding_left = self.chrome_style.padding.left;
        let padding_top = self.chrome_style.padding.top;

        cx.scene.push(SceneOp::PushClipRect {
            rect: text_clip_bounds,
        });

        let window_focused = cx
            .app
            .global::<fret_core::WindowMetricsService>()
            .and_then(|svc| svc.focused(window))
            .unwrap_or(true);
        let selection_color = if focused || self.chrome_override {
            self.chrome_style.selection_color
        } else if !window_focused {
            theme.color_token("selection.window_inactive.background")
        } else {
            theme.color_token("selection.inactive.background")
        };
        if self.has_selection() && !self.is_ime_composing() {
            let (a, b) = self.selection_range();
            let start_x = self
                .text_blob
                .map(|blob| cx.services.caret_x(blob, self.base_to_paint_index(a)))
                .unwrap_or(Px(0.0));
            let end_x = self
                .text_blob
                .map(|blob| cx.services.caret_x(blob, self.base_to_paint_index(b)))
                .unwrap_or(Px(0.0));

            let (selection_top, selection_height) = if let Some(blob) = self.text_blob {
                crate::text::coords::compute_first_line_box_top_and_height(
                    cx.services.text(),
                    blob,
                    baseline,
                    text_height,
                )
            } else {
                (Px(0.0), text_height.max(Px(1.0)))
            };

            cx.scene.push(SceneOp::Quad {
                order: DrawOrder(0),
                rect: Rect::new(
                    fret_core::geometry::Point::new(
                        cx.bounds.origin.x + padding_left + start_x - self.offset_x,
                        cx.bounds.origin.y + padding_top + vertical_offset + selection_top,
                    ),
                    Size::new(
                        Px((end_x.0 - start_x.0).max(0.0)),
                        selection_height.min(inner_height).max(Px(1.0)),
                    ),
                ),
                background: Paint::Solid(selection_color).into(),
                border: fret_core::geometry::Edges::all(Px(0.0)),
                border_paint: Paint::Solid(Color::TRANSPARENT).into(),
                corner_radii: fret_core::geometry::Corners::all(Px(0.0)),
            });
        }
        let base_origin = fret_core::geometry::Point::new(
            cx.bounds.origin.x + padding_left - self.offset_x,
            cx.bounds.origin.y + padding_top + vertical_offset + baseline,
        );

        let mut preedit_underline: Option<(Px, Px)> = None;
        if self.editing.preedit.is_empty() {
            if show_placeholder {
                if let Some(blob) = self.placeholder_blob {
                    cx.scene.push(SceneOp::Text {
                        order: DrawOrder(0),
                        origin: base_origin,
                        text: blob,
                        paint: fret_core::scene::Paint::Solid(self.chrome_style.placeholder_color)
                            .into(),
                        outline: None,
                        shadow: None,
                    });
                }
            } else if let Some(blob) = self.text_blob {
                cx.scene.push(SceneOp::Text {
                    order: DrawOrder(0),
                    origin: base_origin,
                    text: blob,
                    paint: fret_core::scene::Paint::Solid(self.chrome_style.text_color).into(),
                    outline: None,
                    shadow: None,
                });
            }
        } else {
            let prefix_w = self
                .text_blob
                .map(|blob| {
                    cx.services
                        .caret_x(blob, self.base_to_paint_index(self.editing.caret))
                })
                .unwrap_or(Px(0.0));
            let pre_w = self
                .preedit_metrics
                .map(|m| m.size.width)
                .unwrap_or(Px(0.0));

            preedit_underline = Some((prefix_w, pre_w));

            if pre_w.0 > 0.0 {
                let (line_box_top, line_box_height) = if let Some(blob) = self
                    .text_blob
                    .or(self.preedit_blob)
                    .or(self.placeholder_blob)
                {
                    crate::text::coords::compute_first_line_box_top_and_height(
                        cx.services.text(),
                        blob,
                        baseline,
                        text_height,
                    )
                } else {
                    (Px(0.0), text_height.max(Px(1.0)))
                };
                cx.scene.push(SceneOp::Quad {
                    order: DrawOrder(0),
                    rect: Rect::new(
                        fret_core::Point::new(
                            cx.bounds.origin.x + padding_left + prefix_w - self.offset_x,
                            cx.bounds.origin.y + padding_top + vertical_offset + line_box_top,
                        ),
                        Size::new(
                            pre_w.max(Px(1.0)),
                            line_box_height.min(inner_height).max(Px(1.0)),
                        ),
                    ),
                    background: Paint::Solid(self.chrome_style.preedit_bg_color).into(),
                    border: fret_core::geometry::Edges::all(Px(0.0)),
                    border_paint: Paint::Solid(Color::TRANSPARENT).into(),
                    corner_radii: fret_core::geometry::Corners::all(Px(0.0)),
                });
            }

            if let Some(blob) = self.prefix_blob {
                cx.scene.push(SceneOp::Text {
                    order: DrawOrder(0),
                    origin: base_origin,
                    text: blob,
                    paint: fret_core::scene::Paint::Solid(self.chrome_style.text_color).into(),
                    outline: None,
                    shadow: None,
                });
            }
            if let Some(pre_blob) = self.preedit_blob {
                let pre_origin =
                    fret_core::geometry::Point::new(base_origin.x + prefix_w, base_origin.y);
                cx.scene.push(SceneOp::Text {
                    order: DrawOrder(0),
                    origin: pre_origin,
                    text: pre_blob,
                    paint: fret_core::scene::Paint::Solid(self.chrome_style.preedit_color).into(),
                    outline: None,
                    shadow: None,
                });
            }
            if let Some(suffix_blob) = self.suffix_blob {
                let suffix_origin = fret_core::geometry::Point::new(
                    base_origin.x + prefix_w + pre_w,
                    base_origin.y,
                );
                cx.scene.push(SceneOp::Text {
                    order: DrawOrder(0),
                    origin: suffix_origin,
                    text: suffix_blob,
                    paint: fret_core::scene::Paint::Solid(self.chrome_style.text_color).into(),
                    outline: None,
                    shadow: None,
                });
            }
        }

        if !focused {
            cx.scene.push(SceneOp::PopClip);
            return;
        }

        let caret_local = self.caret_rect(cx, cx.bounds, cx.scale_factor);
        let caret = Rect::new(
            fret_core::Point::new(
                cx.bounds.origin.x + caret_local.origin.x,
                cx.bounds.origin.y + caret_local.origin.y,
            ),
            caret_local.size,
        );

        if self.is_ime_composing()
            && !self.editing.preedit.is_empty()
            && let Some((prefix_w, pre_w)) = preedit_underline
            && pre_w.0 > 0.0
        {
            let hairline = Px((1.0 / cx.scale_factor.max(1.0)).max(1.0 / 8.0));
            let y = caret.origin.y.0 + caret.size.height.0 - hairline.0;
            let underline = Rect::new(
                fret_core::Point::new(
                    cx.bounds.origin.x + padding_left + prefix_w - self.offset_x,
                    Px(y),
                ),
                Size::new(Px(pre_w.0.max(hairline.0)), hairline),
            );
            cx.scene.push(SceneOp::Quad {
                order: DrawOrder(0),
                rect: underline,
                background: Paint::Solid(self.chrome_style.preedit_underline_color).into(),
                border: fret_core::geometry::Edges::all(Px(0.0)),
                border_paint: Paint::Solid(Color::TRANSPARENT).into(),
                corner_radii: self.chrome_style.corner_radii,
            });
        }

        // Anchor IME UI to the *visual* caret position (including preedit cursor offset).
        //
        // Note that render transforms (scrolling, anchored popovers, etc) do not affect layout
        // bounds. For platform IME positioning we must apply the accumulated transform so the OS
        // sees the same coordinates the user sees on screen.
        //
        // Many platform IME implementations anchor candidate UI at the *origin* of this rect. We
        // prefer anchoring to the caret *bottom* so candidate windows appear below the insertion
        // point instead of at the top-left of the caret box.
        let ime_anchor_layout = ime_anchor_rect(caret, cx.scale_factor);
        let ime_rect = cx.visual_rect_aabb(ime_anchor_layout);

        if self.last_sent_cursor != Some(ime_rect) {
            self.last_sent_cursor = Some(ime_rect);
            cx.app.push_effect(Effect::ImeSetCursorArea {
                window,
                rect: ime_rect,
            });
        }

        if focused && (caret_blink_interval.is_none() || self.caret_blink_visible) {
            cx.scene.push(SceneOp::Quad {
                order: DrawOrder(0),
                rect: caret,
                background: Paint::Solid(self.chrome_style.caret_color).into(),
                border: fret_core::geometry::Edges::all(Px(0.0)),
                border_paint: Paint::Solid(Color::TRANSPARENT).into(),
                corner_radii: fret_core::geometry::Corners::all(Px(1.0)),
            });
        }

        cx.scene.push(SceneOp::PopClip);
    }
}

impl TextInput {
    const SELECTION_AUTOSCROLL_TICK: Duration = Duration::from_millis(16);

    fn ensure_selection_autoscroll_timer(&mut self, cx: &mut EventCx<'_>) {
        if self.selection_autoscroll_timer.is_some() {
            return;
        }
        if !self.selection_dragging {
            return;
        }
        let Some(window) = cx.window else {
            return;
        };
        let token = cx.app.next_timer_token();
        self.selection_autoscroll_timer = Some(token);
        crate::elements::record_timer_target_node_in_phase(
            &mut cx.phase,
            cx.app,
            window,
            token,
            cx.node,
        );
        cx.app.push_effect(Effect::SetTimer {
            window: Some(window),
            token,
            after: Self::SELECTION_AUTOSCROLL_TICK,
            repeat: None,
        });
    }

    pub(super) fn reset_caret_blink(&mut self, cx: &mut EventCx<'_>) {
        self.caret_blink_visible = true;
        let Some(window) = cx.window else {
            return;
        };
        let Some(settings) = cx
            .app
            .global::<fret_runtime::TextInteractionSettings>()
            .copied()
        else {
            return;
        };
        if !settings.caret_blink {
            return;
        }

        if let Some(token) = self.caret_blink_timer.take() {
            crate::elements::clear_timer_target_in_phase(&mut cx.phase, cx.app, window, token);
            cx.app.push_effect(Effect::CancelTimer { token });
        }

        let interval = Duration::from_millis(u64::from(settings.caret_blink_interval_ms.max(16)));
        let token = cx.app.next_timer_token();
        self.caret_blink_timer = Some(token);
        crate::elements::record_timer_target_node_in_phase(
            &mut cx.phase,
            cx.app,
            window,
            token,
            cx.node,
        );
        cx.app.push_effect(Effect::SetTimer {
            window: Some(window),
            token,
            after: interval,
            repeat: None,
        });
    }

    fn selection_autoscroll_tick(&mut self, cx: &mut EventCx<'_>) {
        if !self.selection_dragging {
            return;
        }
        let Some(pos) = self.last_pointer_pos else {
            return;
        };

        let padding_left = self.chrome_style.padding.left;
        let padding_right = self.chrome_style.padding.right;
        let inner_left = self.last_bounds.origin.x.0 + padding_left.0;
        let inner_right =
            self.last_bounds.origin.x.0 + self.last_bounds.size.width.0 - padding_right.0;
        let inner_width = (inner_right - inner_left).max(0.0);
        if inner_width <= 0.0 {
            return;
        }

        let settings = cx
            .app
            .global::<fret_runtime::TextInteractionSettings>()
            .copied()
            .unwrap_or_default();
        let margin = (settings.horizontal_autoscroll_margin_px as f32)
            .max(0.0)
            .min(inner_width * 0.45);
        let max_step = settings.horizontal_autoscroll_max_step_px as f32;
        if max_step <= 0.0 {
            return;
        }

        let left_edge = inner_left + margin;
        let right_edge = inner_right - margin;
        let mut delta = 0.0_f32;
        if pos.x.0 < left_edge {
            let dist = (left_edge - pos.x.0).max(0.0);
            delta = -((dist / 4.0) + 1.0).min(max_step);
        } else if pos.x.0 > right_edge {
            let dist = (pos.x.0 - right_edge).max(0.0);
            delta = ((dist / 4.0) + 1.0).min(max_step);
        }
        if delta.abs() <= 0.01 {
            return;
        }

        let constraints = TextConstraints {
            max_width: None,
            wrap: TextWrap::None,
            overflow: TextOverflow::Clip,
            align: fret_core::TextAlign::Start,
            scale_factor: cx.scale_factor,
        };
        let paint_text = if self.obscure_text_enabled_for_paint() {
            self.ensure_obscure_cache();
            self.obscure_text_cache.masked.as_str()
        } else {
            self.editing.text.as_str()
        };
        let content_w = cx
            .services
            .text()
            .measure_str(paint_text, &self.style, constraints)
            .size
            .width
            .0;
        let max_offset = (content_w - inner_width).max(0.0);
        if max_offset <= 0.0 {
            return;
        }

        let next_offset = (self.offset_x.0 + delta).clamp(0.0, max_offset);
        if (next_offset - self.offset_x.0).abs() <= 0.01 {
            return;
        }
        self.offset_x = Px(next_offset);

        let local_x = Px((pos.x.0 - (self.last_bounds.origin.x.0 + padding_left.0)
            + self.offset_x.0)
            .max(0.0));
        self.editing.caret = self
            .text_blob
            .map(|blob| cx.services.hit_test_x(blob, local_x))
            .unwrap_or_else(|| self.caret_from_x(local_x));
        if self.text_blob.is_some() && self.obscure_text_enabled_for_paint() {
            self.editing.caret = self.paint_to_base_index(self.editing.caret);
        }
        self.clear_ime_composition();

        cx.invalidate_self(Invalidation::Paint);
        cx.request_redraw();
    }
}
