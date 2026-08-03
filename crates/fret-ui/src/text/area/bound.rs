use fret_core::{AppWindowId, Event, Point, Px, Rect, Size, TextStyle};
use fret_runtime::{Application, Effect, ModelId, ModelUpdateError};
use std::sync::Arc;

use crate::Invalidation;
use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionCx, AccessibilityActionQueryCx,
};
use crate::widget::{
    CommandAvailability, CommandAvailabilityCx, CommandCx, EventCx, LayoutCx, PaintCx,
    PlatformTextInputCx,
};

use super::{TextArea, TextAreaStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelBindingState {
    Uninitialized,
    Live(u64),
    TemporarilyUnavailable,
    Stale,
}

pub struct BoundTextArea {
    model: ModelId,
    binding_state: ModelBindingState,
    dirty_since_sync: bool,
    enabled: bool,
    focusable: bool,
    area: TextArea,
}

impl BoundTextArea {
    /// Creates a non-owning binding from a stable model identity.
    pub fn new(model: ModelId) -> Self {
        Self::from_model_id(model)
    }

    pub(crate) fn from_model_id(model: ModelId) -> Self {
        Self {
            model,
            binding_state: ModelBindingState::Uninitialized,
            dirty_since_sync: false,
            enabled: true,
            focusable: true,
            area: TextArea::default(),
        }
    }

    pub fn cleanup_resources(&mut self, services: &mut dyn fret_core::UiServices) {
        self.area.queue_release_blob();
        self.area.queue_release_placeholder_blob();
        self.area.flush_pending_releases(services);
        self.area.metrics = None;
        self.area.prepared_key = None;
    }

    pub fn with_text_style(mut self, style: TextStyle) -> Self {
        self.area.text_style = style;
        self.area.text_style_override = true;
        self.area.last_text_style_theme_revision = None;
        self.area.text_dirty = true;
        self
    }

    pub fn set_text_style(&mut self, style: TextStyle) {
        self.area.text_style = style;
        self.area.text_style_override = true;
        self.area.last_text_style_theme_revision = None;
        self.area.text_dirty = true;
    }

    pub fn set_placeholder(&mut self, placeholder: Option<Arc<str>>) {
        self.area.set_placeholder(placeholder);
    }

    pub fn with_min_height(mut self, min_height: Px) -> Self {
        self.area.min_height = min_height;
        self
    }

    pub fn set_min_height(&mut self, min_height: Px) {
        self.area.min_height = min_height;
    }

    pub fn set_max_height(&mut self, max_height: Option<Px>) {
        self.area.max_height = max_height;
    }

    pub fn with_style(mut self, style: TextAreaStyle) -> Self {
        self.area.style = style;
        self.area.style_override = true;
        self.area.last_theme_revision = None;
        self
    }

    pub fn set_style(&mut self, style: TextAreaStyle) {
        self.area.style = style;
        self.area.style_override = true;
        self.area.last_theme_revision = None;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.apply_binding_interactivity();
    }

    pub fn set_focusable(&mut self, focusable: bool) {
        self.focusable = focusable;
        self.apply_binding_interactivity();
    }

    pub fn set_read_only(&mut self, read_only: bool) {
        self.area.set_read_only(read_only);
    }

    pub fn set_allow_tab_input(&mut self, allow: bool) {
        self.area.set_allow_tab_input(allow);
    }

    pub fn set_focus_ring_always_paint(&mut self, always_paint: bool) {
        self.area.set_focus_ring_always_paint(always_paint);
    }

    pub fn model_id(&self) -> ModelId {
        self.model
    }

    pub(crate) fn set_model_id(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        model: ModelId,
    ) {
        if self.model == model {
            return;
        }
        self.model = model;
        self.binding_state = ModelBindingState::Uninitialized;
        self.dirty_since_sync = false;
        self.reset_editor_state(app, window);
        self.apply_binding_interactivity();
    }

    fn sync_from_model(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        force: bool,
    ) -> bool {
        self.sync_from_model_with_phase(app, window, None, force)
    }

    fn sync_from_model_in_phase(&mut self, cx: &mut PlatformTextInputCx<'_>, force: bool) -> bool {
        self.sync_from_model_with_phase(cx.app, cx.window, Some(&mut cx.phase), force)
    }

    fn sync_from_model_with_phase(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
        force: bool,
    ) -> bool {
        let Some(revision) = app.models().revision_by_id(self.model) else {
            self.mark_binding_stale(app, window, phase);
            return false;
        };
        if self.binding_state == ModelBindingState::Live(revision) {
            return true;
        }

        let text = match app.models().try_get_cloned_by_id::<String>(self.model) {
            Ok(Some(text)) => text,
            Ok(None) => {
                self.mark_binding_stale(app, window, phase);
                return false;
            }
            Err(ModelUpdateError::AlreadyLeased) => {
                self.mark_binding_temporarily_unavailable(app, window, phase);
                return false;
            }
            Err(err) => {
                #[cfg(debug_assertions)]
                tracing::warn!(
                    err = ?err,
                    model_id = ?self.model,
                    "text_area: failed to read bound model"
                );
                self.mark_binding_stale(app, window, phase);
                return false;
            }
        };

        if force || !self.dirty_since_sync {
            self.area.set_text(text);
            self.dirty_since_sync = false;
            self.binding_state = ModelBindingState::Live(revision);
            self.apply_binding_interactivity();
        }
        true
    }

    fn maybe_update_model(&mut self, app: &mut Application, window: Option<AppWindowId>) -> bool {
        self.maybe_update_model_with_phase(app, window, None)
    }

    fn maybe_update_model_in_phase(&mut self, cx: &mut PlatformTextInputCx<'_>) -> bool {
        self.maybe_update_model_with_phase(cx.app, cx.window, Some(&mut cx.phase))
    }

    fn maybe_update_model_with_phase(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
    ) -> bool {
        let text = self.area.text.clone();
        match app
            .models_mut()
            .update_by_id::<String, _>(self.model, move |v| *v = text)
        {
            Ok(()) => {
                let Some(revision) = app.models().revision_by_id(self.model) else {
                    self.mark_binding_stale(app, window, phase);
                    return false;
                };
                self.dirty_since_sync = false;
                self.binding_state = ModelBindingState::Live(revision);
                true
            }
            Err(ModelUpdateError::AlreadyLeased) => {
                self.mark_binding_temporarily_unavailable(app, window, phase);
                false
            }
            Err(err) => {
                #[cfg(debug_assertions)]
                tracing::warn!(
                    err = ?err,
                    model_id = ?self.model,
                    "text_area: failed to update bound model"
                );
                self.mark_binding_stale(app, window, phase);
                false
            }
        }
    }

    fn has_live_binding(&self) -> bool {
        matches!(self.binding_state, ModelBindingState::Live(_))
    }

    fn apply_binding_interactivity(&mut self) {
        let available = !matches!(
            self.binding_state,
            ModelBindingState::TemporarilyUnavailable | ModelBindingState::Stale
        );
        self.area.set_enabled(self.enabled && available);
        self.area.set_focusable(self.focusable && available);
    }

    fn mark_binding_temporarily_unavailable(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
    ) {
        self.cancel_model_binding_timers_with_phase(app, window, phase);
        self.binding_state = ModelBindingState::TemporarilyUnavailable;
        self.dirty_since_sync = false;
        self.apply_binding_interactivity();
    }

    fn mark_binding_stale(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
    ) {
        if self.binding_state != ModelBindingState::Stale {
            self.reset_editor_state_with_phase(app, window, phase);
        }
        self.binding_state = ModelBindingState::Stale;
        self.dirty_since_sync = false;
        self.apply_binding_interactivity();
    }

    fn reset_editor_state(&mut self, app: &mut Application, window: Option<AppWindowId>) {
        self.reset_editor_state_with_phase(app, window, None);
    }

    fn reset_editor_state_with_phase(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        mut phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
    ) {
        for token in self.area.reset_model_binding_state().into_iter().flatten() {
            if let Some(window) = window {
                crate::text::clear_model_binding_timer_target(
                    phase.as_deref_mut(),
                    app,
                    window,
                    token,
                );
            }
            app.push_effect(Effect::CancelTimer { token });
        }
    }

    fn cancel_model_binding_timers_with_phase(
        &mut self,
        app: &mut Application,
        window: Option<AppWindowId>,
        mut phase: Option<&mut crate::window_phase::WindowUiPhase<'_>>,
    ) {
        for token in self.area.take_model_binding_timers().into_iter().flatten() {
            if let Some(window) = window {
                crate::text::clear_model_binding_timer_target(
                    phase.as_deref_mut(),
                    app,
                    window,
                    token,
                );
            }
            app.push_effect(Effect::CancelTimer { token });
        }
    }
}

impl BoundTextArea {
    pub(crate) fn is_focusable(&self) -> bool {
        TextArea::is_focusable(&self.area)
    }

    pub(crate) fn is_text_input(&self) -> bool {
        true
    }

    pub(crate) fn accessibility_action_capabilities(
        &self,
        cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        if cx.app.models().revision_by_id(self.model).is_none() {
            return AccessibilityActionCapabilities::default();
        }
        TextArea::accessibility_action_capabilities(&self.area, cx)
    }

    pub(crate) fn validate_accessibility_action(
        &self,
        action: &fret_core::SemanticsAction,
    ) -> Result<(), fret_core::SemanticsActionRejectReason> {
        if matches!(
            self.binding_state,
            ModelBindingState::TemporarilyUnavailable | ModelBindingState::Stale
        ) {
            return Err(fret_core::SemanticsActionRejectReason::Disabled);
        }
        TextArea::validate_accessibility_action(&self.area, action)
    }

    pub(crate) fn accessibility_action(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &fret_core::SemanticsAction,
    ) {
        if !self.enabled || !self.sync_from_model(cx.app, Some(cx.window), false) {
            return;
        }
        let before = self.area.text.clone();
        TextArea::accessibility_action(&mut self.area, cx, action);
        if self.area.text != before {
            self.dirty_since_sync = true;
            self.maybe_update_model(cx.app, Some(cx.window));
        }
    }

    pub(crate) fn platform_text_input_snapshot(
        &self,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        if !self.has_live_binding() {
            return None;
        }
        TextArea::platform_text_input_snapshot(&self.area)
    }

    pub(crate) fn sync_platform_text_input_binding(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
    ) -> bool {
        self.sync_from_model_in_phase(cx, false)
    }

    pub(crate) fn platform_text_input_selected_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        if !self.has_live_binding() {
            return None;
        }
        TextArea::platform_text_input_selected_range_utf16(&self.area)
    }

    pub(crate) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        if !self.has_live_binding() {
            return None;
        }
        TextArea::platform_text_input_marked_range_utf16(&self.area)
    }

    pub(crate) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        if !self.has_live_binding() {
            return None;
        }
        TextArea::platform_text_input_text_for_range_utf16(&self.area, range)
    }

    pub(crate) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        if !self.sync_from_model_in_phase(cx, false) {
            return None;
        }
        TextArea::platform_text_input_bounds_for_range_utf16(&mut self.area, cx, range)
    }

    pub(crate) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        if !self.sync_from_model_in_phase(cx, false) {
            return None;
        }
        TextArea::platform_text_input_character_index_for_point_utf16(&mut self.area, cx, point)
    }

    pub(crate) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        if self.area.read_only || !self.sync_from_model_in_phase(cx, false) {
            return false;
        }
        let before = self.area.text.clone();
        let changed = TextArea::platform_text_input_replace_text_in_range_utf16(
            &mut self.area,
            cx,
            range,
            text,
        );
        if changed && self.area.text != before {
            self.dirty_since_sync = true;
            return self.maybe_update_model_in_phase(cx);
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
        if self.area.read_only || !self.sync_from_model_in_phase(cx, false) {
            return false;
        }
        let before = self.area.text.clone();
        let changed = TextArea::platform_text_input_replace_and_mark_text_in_range_utf16(
            &mut self.area,
            cx,
            range,
            text,
            marked,
            selected,
        );
        if changed && self.area.text != before {
            self.dirty_since_sync = true;
            return self.maybe_update_model_in_phase(cx);
        }
        changed
    }

    pub(crate) fn command(
        &mut self,
        cx: &mut CommandCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> bool {
        if !self.enabled || !self.sync_from_model(cx.app, cx.window, false) {
            return false;
        }
        let before = self.area.text.clone();
        let handled = TextArea::command(&mut self.area, cx, command);
        if handled && self.area.text != before {
            self.dirty_since_sync = true;
            if !self.maybe_update_model(cx.app, cx.window) {
                return false;
            }
            cx.invalidate_self(Invalidation::Layout);
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
        }
        handled
    }

    pub(crate) fn command_availability(
        &self,
        cx: &mut CommandAvailabilityCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> CommandAvailability {
        if !self.enabled
            || matches!(
                self.binding_state,
                ModelBindingState::TemporarilyUnavailable | ModelBindingState::Stale
            )
            || cx.app.models().revision_by_id(self.model).is_none()
        {
            return CommandAvailability::NotHandled;
        }
        if cx.focus != Some(cx.node) {
            return CommandAvailability::NotHandled;
        }

        let (start, end) = self.area.selection_range();
        let has_selection = start != end;

        match command.as_str() {
            "edit.copy" => {
                if !cx.input_ctx.caps.clipboard.text.write {
                    return CommandAvailability::Blocked;
                }
                if has_selection {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "edit.cut" => {
                if self.area.read_only || !cx.input_ctx.caps.clipboard.text.write {
                    return CommandAvailability::Blocked;
                }
                if has_selection {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "edit.paste" => {
                if self.area.read_only || !cx.input_ctx.caps.clipboard.text.read {
                    return CommandAvailability::Blocked;
                }
                CommandAvailability::Available
            }
            "edit.select_all" => {
                if !self.area.text().is_empty() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "text.clear" => {
                if self.area.read_only {
                    return CommandAvailability::Blocked;
                }
                if !self.area.text().is_empty() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            _ => CommandAvailability::NotHandled,
        }
    }
    pub(crate) fn semantics(&mut self, cx: &mut crate::widget::SemanticsCx<'_>) {
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model(cx.app, cx.window, force);
        self.area.semantics(cx);
    }

    pub(crate) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        if !self.enabled || !self.sync_from_model(cx.app, cx.window, cx.focus != Some(cx.node)) {
            return;
        }

        let before = self.area.text.clone();
        self.area.event(cx, event);
        if self.area.text != before {
            self.dirty_since_sync = true;
            if !self.maybe_update_model(cx.app, cx.window) {
                return;
            }
            cx.invalidate_self(Invalidation::Layout);
            cx.invalidate_self(Invalidation::Paint);
            cx.request_redraw();
        }
    }

    pub(crate) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        cx.observe_model_id(self.model, Invalidation::Layout);
        cx.observe_model_id(self.model, Invalidation::Paint);
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model(cx.app, cx.window, force);
        self.area.layout(cx)
    }

    pub(crate) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model_with_phase(cx.app, cx.window, Some(&mut cx.phase), force);
        self.area.paint(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_dirty_sync_does_not_consume_model_revision() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut area = BoundTextArea::new(model.id());

        area.sync_from_model(&mut host, None, true);
        assert_eq!(area.area.text(), "initial");

        area.dirty_since_sync = true;
        let _ = host
            .models_mut()
            .update(&model, |value| *value = String::from("external"));

        area.sync_from_model(&mut host, None, false);
        assert_eq!(area.area.text(), "initial");
        assert_ne!(
            area.binding_state,
            ModelBindingState::Live(host.models().revision(&model).expect("live model"))
        );

        area.dirty_since_sync = false;
        area.sync_from_model(&mut host, None, true);
        assert_eq!(area.area.text(), "external");
        assert_eq!(
            area.binding_state,
            ModelBindingState::Live(host.models().revision(&model).expect("live model"))
        );
    }

    #[test]
    fn forced_sync_applies_model_revision_even_when_dirty() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut area = BoundTextArea::new(model.id());

        area.sync_from_model(&mut host, None, true);
        area.dirty_since_sync = true;
        let _ = host
            .models_mut()
            .update(&model, |value| *value = String::from("external"));

        area.sync_from_model(&mut host, None, true);
        assert_eq!(area.area.text(), "external");
        assert!(!area.dirty_since_sync);
        assert_eq!(
            area.binding_state,
            ModelBindingState::Live(host.models().revision(&model).expect("live model"))
        );
    }

    #[test]
    fn model_binding_does_not_extend_model_lifetime() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let model_id = model.id();
        let area = BoundTextArea::new(model.id());

        assert_eq!(area.model_id(), model_id);
        drop(model);

        assert_eq!(host.models().revision_by_id(model_id), None);
    }

    #[test]
    fn released_binding_fails_closed_and_rebind_recovers_without_old_state() {
        let mut host = Application::new();
        let first = host.models_mut().insert(String::from("first"));
        let mut area = BoundTextArea::new(first.id());

        assert!(area.sync_from_model(&mut host, None, true));
        area.area.preedit = String::from("composition");
        area.area.preedit_cursor = Some((0, 11));
        area.area.offset_y = Px(24.0);
        drop(first);

        assert!(!area.sync_from_model(&mut host, None, true));
        assert_eq!(area.binding_state, ModelBindingState::Stale);
        assert_eq!(area.area.text(), "");
        assert!(area.area.preedit.is_empty());
        assert_eq!(area.area.preedit_cursor, None);
        assert_eq!(area.area.offset_y, Px(0.0));
        assert!(!area.is_focusable());
        assert_eq!(area.platform_text_input_snapshot(), None);

        let second = host.models_mut().insert(String::from("second"));
        area.set_model_id(&mut host, None, second.id());
        assert_eq!(area.binding_state, ModelBindingState::Uninitialized);
        assert_eq!(area.area.text(), "");
        assert!(area.sync_from_model(&mut host, None, true));
        assert_eq!(area.area.text(), "second");
        assert!(area.is_focusable());
    }

    #[test]
    fn rebinding_cancels_existing_text_area_timers() {
        let mut host = Application::new();
        let first = host.models_mut().insert(String::from("first"));
        let second = host.models_mut().insert(String::from("second"));
        let mut area = BoundTextArea::new(first.id());
        let blink = host.next_timer_token();
        let autoscroll = host.next_timer_token();
        area.area.caret_blink_timer = Some(blink);
        area.area.selection_autoscroll_timer = Some(autoscroll);

        area.set_model_id(&mut host, None, second.id());

        let (effects, rejected) = host.take_effects().into_parts();
        assert!(rejected.is_empty());
        assert!(effects.iter().any(|effect| matches!(
            effect.payload(),
            Effect::CancelTimer { token } if *token == blink
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect.payload(),
            Effect::CancelTimer { token } if *token == autoscroll
        )));
    }

    #[test]
    fn leased_model_is_temporarily_unavailable_and_recovers() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut area = BoundTextArea::new(model.id());

        assert!(area.sync_from_model(&mut host, None, true));
        area.binding_state = ModelBindingState::Uninitialized;
        let window = AppWindowId::default();
        let blink = host.next_timer_token();
        let autoscroll = host.next_timer_token();
        area.area.caret_blink_timer = Some(blink);
        area.area.selection_autoscroll_timer = Some(autoscroll);
        crate::elements::record_timer_target_node(
            &mut host,
            window,
            blink,
            fret_core::NodeId::default(),
        );
        crate::elements::record_timer_target_node(
            &mut host,
            window,
            autoscroll,
            fret_core::NodeId::default(),
        );

        model
            .update(&mut host, |_value, cx| {
                assert!(!area.sync_from_model(cx.app(), Some(window), true));
                assert_eq!(
                    area.binding_state,
                    ModelBindingState::TemporarilyUnavailable
                );
                assert!(!area.is_focusable());

                area.area.set_text("uncommitted".to_string());
                assert!(!area.maybe_update_model(cx.app(), Some(window)));
                assert_eq!(
                    area.binding_state,
                    ModelBindingState::TemporarilyUnavailable
                );
            })
            .expect("outer lease should complete");

        let (effects, rejected) = host.take_effects().into_parts();
        assert!(rejected.is_empty());
        assert!(effects.iter().any(|effect| matches!(
            effect.payload(),
            Effect::CancelTimer { token } if *token == blink
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect.payload(),
            Effect::CancelTimer { token } if *token == autoscroll
        )));
        assert!(crate::elements::timer_target(&mut host, window, blink).is_none());
        assert!(crate::elements::timer_target(&mut host, window, autoscroll).is_none());

        assert!(area.sync_from_model(&mut host, None, true));
        assert_eq!(area.area.text(), "initial");
        assert!(area.is_focusable());
        assert!(matches!(area.binding_state, ModelBindingState::Live(_)));
    }
}
