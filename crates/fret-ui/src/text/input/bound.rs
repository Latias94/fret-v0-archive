use fret_core::{AppWindowId, Event, KeyCode, Point, Rect, SemanticsRole, Size, TextStyle};
use fret_runtime::{Application, CommandId, Effect, ModelId, ModelUpdateError};

use super::TextInput;
use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionCx, AccessibilityActionQueryCx,
};
use crate::element::TextInputFilterSpec;
use crate::widget::{
    CommandAvailability, CommandAvailabilityCx, CommandCx, EventCx, LayoutCx, PaintCx,
    PlatformTextInputCx,
};
use crate::{Invalidation, TextInputStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModelBindingState {
    Uninitialized,
    Live(u64),
    TemporarilyUnavailable,
    Stale,
}

pub struct BoundTextInput {
    model: ModelId,
    binding_state: ModelBindingState,
    dirty_since_sync: bool,
    text_change_invalidation: Invalidation,
    submit_command: Option<CommandId>,
    cancel_command: Option<CommandId>,
    enabled: bool,
    focusable: bool,
    input: TextInput,
}

impl BoundTextInput {
    /// Creates a non-owning binding from a stable model identity.
    pub fn new(model: ModelId) -> Self {
        Self::from_model_id(model)
    }

    pub(crate) fn from_model_id(model: ModelId) -> Self {
        Self {
            model,
            binding_state: ModelBindingState::Uninitialized,
            dirty_since_sync: false,
            text_change_invalidation: Invalidation::Layout,
            submit_command: None,
            cancel_command: None,
            enabled: true,
            focusable: true,
            input: TextInput::new(),
        }
    }

    pub fn model_id(&self) -> fret_runtime::ModelId {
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

    pub fn set_text_change_invalidation(&mut self, invalidation: Invalidation) {
        self.text_change_invalidation = invalidation;
        self.input.set_text_change_invalidation(invalidation);
    }

    pub fn with_submit_command(mut self, command: CommandId) -> Self {
        self.submit_command = Some(command);
        self
    }

    pub fn with_cancel_command(mut self, command: CommandId) -> Self {
        self.cancel_command = Some(command);
        self
    }

    pub fn set_submit_command(&mut self, command: Option<CommandId>) {
        self.submit_command = command;
    }

    pub fn set_cancel_command(&mut self, command: Option<CommandId>) {
        self.cancel_command = command;
    }

    pub fn with_chrome_style(mut self, style: TextInputStyle) -> Self {
        self.input.set_chrome_style(style);
        self
    }

    pub fn with_text_style(mut self, style: TextStyle) -> Self {
        self.input.set_text_style(style);
        self
    }

    pub fn set_placeholder(&mut self, placeholder: Option<std::sync::Arc<str>>) {
        self.input.set_placeholder(placeholder);
    }

    pub fn set_chrome_style(&mut self, style: TextInputStyle) {
        self.input.set_chrome_style(style);
    }

    pub fn set_text_style(&mut self, style: TextStyle) {
        self.input.set_text_style(style);
    }

    pub fn set_a11y_role(&mut self, role: SemanticsRole) {
        self.input.set_a11y_role(role);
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
        self.input.set_read_only(read_only);
    }

    pub fn set_focus_ring_always_paint(&mut self, always_paint: bool) {
        self.input.set_focus_ring_always_paint(always_paint);
    }

    pub fn set_obscure_text(&mut self, obscure: bool) {
        self.input.set_obscure_text(obscure);
    }

    pub fn set_insert_filter(&mut self, filter: TextInputFilterSpec) {
        self.input.set_insert_filter(filter);
    }

    pub fn cleanup_resources(&mut self, services: &mut dyn fret_core::UiServices) {
        self.input.queue_release_all_text_blobs();
        self.input.flush_pending_releases(services);
        self.input.text_metrics = None;
        self.input.prefix_metrics = None;
        self.input.suffix_metrics = None;
        self.input.preedit_metrics = None;
        self.input.caret_stops.clear();
    }

    pub fn semantics(&mut self, cx: &mut crate::widget::SemanticsCx<'_>) {
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model(cx.app, cx.window, force);
        self.input.semantics(cx);
    }

    pub(crate) fn layout_with_fixed_height(
        &mut self,
        cx: &mut LayoutCx<'_>,
        height: fret_core::Px,
    ) -> Size {
        cx.observe_model_id(self.model, self.text_change_invalidation);
        if self.text_change_invalidation != Invalidation::Paint {
            cx.observe_model_id(self.model, Invalidation::Paint);
        }
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model(cx.app, cx.window, force);
        self.input.layout_with_fixed_height(cx, height)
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
                    "text_input: failed to read bound model"
                );
                self.mark_binding_stale(app, window, phase);
                return false;
            }
        };

        if force || !self.dirty_since_sync {
            self.input.set_text(text);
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
        let text = self.input.text().to_string();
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
                    "text_input: failed to update bound model"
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
        self.input.set_enabled(self.enabled && available);
        self.input.set_focusable(self.focusable && available);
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
        for token in self.input.reset_model_binding_state().into_iter().flatten() {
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
        for token in self.input.take_model_binding_timers().into_iter().flatten() {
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

    fn invalidate_after_text_change<C: super::cx::TextInputUiCx>(&self, cx: &mut C) {
        cx.invalidate_self(self.text_change_invalidation);
        if self.text_change_invalidation != Invalidation::Paint {
            cx.invalidate_self(Invalidation::Paint);
        }
        cx.request_redraw();
    }
}

impl BoundTextInput {
    pub(crate) fn is_focusable(&self) -> bool {
        TextInput::is_focusable(&self.input)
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
        TextInput::accessibility_action_capabilities(&self.input, cx)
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
        TextInput::validate_accessibility_action(&self.input, action)
    }

    pub(crate) fn accessibility_action(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &fret_core::SemanticsAction,
    ) {
        if !self.enabled || !self.sync_from_model(cx.app, Some(cx.window), false) {
            return;
        }
        let before = self.input.text().to_string();
        TextInput::accessibility_action(&mut self.input, cx, action);
        if self.input.text() != before {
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
        TextInput::platform_text_input_snapshot(&self.input)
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
        TextInput::platform_text_input_selected_range_utf16(&self.input)
    }

    pub(crate) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        if !self.has_live_binding() {
            return None;
        }
        TextInput::platform_text_input_marked_range_utf16(&self.input)
    }

    pub(crate) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        if !self.has_live_binding() {
            return None;
        }
        TextInput::platform_text_input_text_for_range_utf16(&self.input, range)
    }

    pub(crate) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        if !self.sync_from_model_in_phase(cx, false) {
            return None;
        }
        TextInput::platform_text_input_bounds_for_range_utf16(&mut self.input, cx, range)
    }

    pub(crate) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        if !self.sync_from_model_in_phase(cx, false) {
            return None;
        }
        TextInput::platform_text_input_character_index_for_point_utf16(&mut self.input, cx, point)
    }

    pub(crate) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        if self.input.read_only || !self.sync_from_model_in_phase(cx, false) {
            return false;
        }
        let before = self.input.text().to_string();
        let changed = TextInput::platform_text_input_replace_text_in_range_utf16(
            &mut self.input,
            cx,
            range,
            text,
        );
        if changed && self.input.text() != before {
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
        if self.input.read_only || !self.sync_from_model_in_phase(cx, false) {
            return false;
        }
        let before = self.input.text().to_string();
        let changed = TextInput::platform_text_input_replace_and_mark_text_in_range_utf16(
            &mut self.input,
            cx,
            range,
            text,
            marked,
            selected,
        );
        if changed && self.input.text() != before {
            self.dirty_since_sync = true;
            return self.maybe_update_model_in_phase(cx);
        }
        changed
    }

    pub(crate) fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
        if !self.enabled || !self.sync_from_model(cx.app, cx.window, false) {
            return false;
        }
        let before = self.input.text().to_string();
        let handled = TextInput::command(&mut self.input, cx, command);
        if handled && self.input.text() != before {
            self.dirty_since_sync = true;
            if !self.maybe_update_model(cx.app, cx.window) {
                return false;
            }
            self.invalidate_after_text_change(cx);
        }
        handled
    }

    pub(crate) fn command_availability(
        &self,
        cx: &mut CommandAvailabilityCx<'_>,
        command: &CommandId,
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

        match command.as_str() {
            "edit.copy" => {
                if !cx.input_ctx.caps.clipboard.text.write {
                    return CommandAvailability::Blocked;
                }
                if self.input.has_selection() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "edit.cut" => {
                if self.input.read_only || !cx.input_ctx.caps.clipboard.text.write {
                    return CommandAvailability::Blocked;
                }
                if self.input.has_selection() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "edit.paste" => {
                if self.input.read_only || !cx.input_ctx.caps.clipboard.text.read {
                    return CommandAvailability::Blocked;
                }
                CommandAvailability::Available
            }
            "edit.select_all" => {
                if !self.input.text().is_empty() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            "text.clear" => {
                if self.input.read_only {
                    return CommandAvailability::Blocked;
                }
                if !self.input.text().is_empty() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Blocked
                }
            }
            _ => CommandAvailability::NotHandled,
        }
    }
    pub(crate) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        if !self.enabled || !self.sync_from_model(cx.app, cx.window, cx.focus != Some(cx.node)) {
            return;
        }

        if cx.focus == Some(cx.node)
            && let Event::KeyDown { key, modifiers, .. } = event
            && !modifiers.shift
            && !modifiers.ctrl
            && !modifiers.alt
            && !modifiers.meta
        {
            match key {
                KeyCode::Enter => {
                    if let Some(cmd) = self.submit_command.clone() {
                        cx.dispatch_command(cmd);
                        cx.stop_propagation();
                        return;
                    }
                }
                KeyCode::Escape => {
                    if let Some(cmd) = self.cancel_command.clone() {
                        cx.dispatch_command(cmd);
                        cx.stop_propagation();
                        return;
                    }
                }
                _ => {}
            }
        }

        let before = self.input.text().to_string();
        self.input.event(cx, event);
        if self.input.text() != before {
            self.dirty_since_sync = true;
            if !self.maybe_update_model(cx.app, cx.window) {
                return;
            }
            self.invalidate_after_text_change(cx);
        }
    }

    pub(crate) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        cx.observe_model_id(self.model, self.text_change_invalidation);
        if self.text_change_invalidation != Invalidation::Paint {
            cx.observe_model_id(self.model, Invalidation::Paint);
        }
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model(cx.app, cx.window, force);
        self.input.layout(cx)
    }

    pub(crate) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        if self.text_change_invalidation == Invalidation::Paint {
            cx.observe_model_id(self.model, Invalidation::Paint);
        }
        let force = cx.focus != Some(cx.node) || !self.dirty_since_sync;
        self.sync_from_model_with_phase(cx.app, cx.window, Some(&mut cx.phase), force);
        self.input.paint(cx);
    }
}

#[cfg(test)]
mod test_behavior {
    use super::*;
    use crate::widget::TestNodeBehavior;

    impl TestNodeBehavior for BoundTextInput {
        fn is_focusable(&self) -> bool {
            BoundTextInput::is_focusable(self)
        }

        fn is_text_input(&self) -> bool {
            BoundTextInput::is_text_input(self)
        }

        fn accessibility_action_capabilities(
            &self,
            cx: &mut AccessibilityActionQueryCx<'_>,
        ) -> AccessibilityActionCapabilities {
            BoundTextInput::accessibility_action_capabilities(self, cx)
        }

        fn validate_accessibility_action(
            &self,
            action: &fret_core::SemanticsAction,
        ) -> Result<(), fret_core::SemanticsActionRejectReason> {
            BoundTextInput::validate_accessibility_action(self, action)
        }

        fn accessibility_action(
            &mut self,
            cx: &mut AccessibilityActionCx<'_>,
            action: &fret_core::SemanticsAction,
        ) {
            BoundTextInput::accessibility_action(self, cx, action);
        }

        fn platform_text_input_snapshot(&self) -> Option<fret_runtime::WindowTextInputSnapshot> {
            BoundTextInput::platform_text_input_snapshot(self)
        }

        fn platform_text_input_selected_range_utf16(&self) -> Option<fret_runtime::Utf16Range> {
            BoundTextInput::platform_text_input_selected_range_utf16(self)
        }

        fn platform_text_input_marked_range_utf16(&self) -> Option<fret_runtime::Utf16Range> {
            BoundTextInput::platform_text_input_marked_range_utf16(self)
        }

        fn platform_text_input_text_for_range_utf16(
            &self,
            range: fret_runtime::Utf16Range,
        ) -> Option<String> {
            BoundTextInput::platform_text_input_text_for_range_utf16(self, range)
        }

        fn platform_text_input_bounds_for_range_utf16(
            &mut self,
            cx: &mut PlatformTextInputCx<'_>,
            range: fret_runtime::Utf16Range,
        ) -> Option<Rect> {
            BoundTextInput::platform_text_input_bounds_for_range_utf16(self, cx, range)
        }

        fn platform_text_input_character_index_for_point_utf16(
            &mut self,
            cx: &mut PlatformTextInputCx<'_>,
            point: Point,
        ) -> Option<u32> {
            BoundTextInput::platform_text_input_character_index_for_point_utf16(self, cx, point)
        }

        fn platform_text_input_replace_text_in_range_utf16(
            &mut self,
            cx: &mut PlatformTextInputCx<'_>,
            range: fret_runtime::Utf16Range,
            text: &str,
        ) -> bool {
            BoundTextInput::platform_text_input_replace_text_in_range_utf16(self, cx, range, text)
        }

        fn platform_text_input_replace_and_mark_text_in_range_utf16(
            &mut self,
            cx: &mut PlatformTextInputCx<'_>,
            range: fret_runtime::Utf16Range,
            text: &str,
            marked: Option<fret_runtime::Utf16Range>,
            selected: Option<fret_runtime::Utf16Range>,
        ) -> bool {
            BoundTextInput::platform_text_input_replace_and_mark_text_in_range_utf16(
                self, cx, range, text, marked, selected,
            )
        }

        fn command(&mut self, cx: &mut CommandCx<'_>, command: &CommandId) -> bool {
            BoundTextInput::command(self, cx, command)
        }

        fn command_availability(
            &self,
            cx: &mut CommandAvailabilityCx<'_>,
            command: &CommandId,
        ) -> CommandAvailability {
            BoundTextInput::command_availability(self, cx, command)
        }

        fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
            BoundTextInput::event(self, cx, event);
        }

        fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
            BoundTextInput::layout(self, cx)
        }

        fn paint(&mut self, cx: &mut PaintCx<'_>) {
            BoundTextInput::paint(self, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_dirty_sync_does_not_consume_model_revision() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut input = BoundTextInput::new(model.id());

        input.sync_from_model(&mut host, None, true);
        assert_eq!(input.input.text(), "initial");

        input.dirty_since_sync = true;
        let _ = host
            .models_mut()
            .update(&model, |value| *value = String::from("external"));

        input.sync_from_model(&mut host, None, false);
        assert_eq!(input.input.text(), "initial");
        assert_ne!(
            input.binding_state,
            ModelBindingState::Live(host.models().revision(&model).expect("live model"))
        );

        input.dirty_since_sync = false;
        input.sync_from_model(&mut host, None, true);
        assert_eq!(input.input.text(), "external");
        assert_eq!(
            input.binding_state,
            ModelBindingState::Live(host.models().revision(&model).expect("live model"))
        );
    }

    #[test]
    fn forced_sync_applies_model_revision_even_when_dirty() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut input = BoundTextInput::new(model.id());

        input.sync_from_model(&mut host, None, true);
        input.dirty_since_sync = true;
        let _ = host
            .models_mut()
            .update(&model, |value| *value = String::from("external"));

        input.sync_from_model(&mut host, None, true);
        assert_eq!(input.input.text(), "external");
        assert!(!input.dirty_since_sync);
        assert_eq!(
            input.binding_state,
            ModelBindingState::Live(host.models().revision(&model).expect("live model"))
        );
    }

    #[test]
    fn model_binding_does_not_extend_model_lifetime() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let model_id = model.id();
        let input = BoundTextInput::new(model.id());

        assert_eq!(input.model_id(), model_id);
        drop(model);

        assert_eq!(host.models().revision_by_id(model_id), None);
    }

    #[test]
    fn released_binding_fails_closed_and_rebind_recovers_without_old_state() {
        let mut host = Application::new();
        let first = host.models_mut().insert(String::from("first"));
        let mut input = BoundTextInput::new(first.id());

        assert!(input.sync_from_model(&mut host, None, true));
        input.input.editing.preedit = String::from("composition");
        input.input.editing.preedit_cursor = Some((0, 11));
        drop(first);

        assert!(!input.sync_from_model(&mut host, None, true));
        assert_eq!(input.binding_state, ModelBindingState::Stale);
        assert_eq!(input.input.text(), "");
        assert!(input.input.editing.preedit.is_empty());
        assert_eq!(input.input.editing.preedit_cursor, None);
        assert!(!input.is_focusable());
        assert_eq!(input.platform_text_input_snapshot(), None);

        let second = host.models_mut().insert(String::from("second"));
        input.set_model_id(&mut host, None, second.id());
        assert_eq!(input.binding_state, ModelBindingState::Uninitialized);
        assert_eq!(input.input.text(), "");
        assert!(input.sync_from_model(&mut host, None, true));
        assert_eq!(input.input.text(), "second");
        assert!(input.is_focusable());
    }

    #[test]
    fn leased_model_is_temporarily_unavailable_and_recovers() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut input = BoundTextInput::new(model.id());

        assert!(input.sync_from_model(&mut host, None, true));
        input.binding_state = ModelBindingState::Uninitialized;
        let window = AppWindowId::default();
        let blink = host.next_timer_token();
        let autoscroll = host.next_timer_token();
        input.input.caret_blink_timer = Some(blink);
        input.input.selection_autoscroll_timer = Some(autoscroll);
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
                assert!(!input.sync_from_model(cx.app(), Some(window), true));
                assert_eq!(
                    input.binding_state,
                    ModelBindingState::TemporarilyUnavailable
                );
                assert!(!input.is_focusable());

                input.input.set_text("uncommitted");
                assert!(!input.maybe_update_model(cx.app(), Some(window)));
                assert_eq!(
                    input.binding_state,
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

        assert!(input.sync_from_model(&mut host, None, true));
        assert_eq!(input.input.text(), "initial");
        assert!(input.is_focusable());
        assert!(matches!(input.binding_state, ModelBindingState::Live(_)));
    }

    #[test]
    fn platform_phase_unavailable_models_clean_only_published_timer_state() {
        let mut host = Application::new();
        let model = host.models_mut().insert(String::from("initial"));
        let mut input = BoundTextInput::new(model.id());
        assert!(input.sync_from_model(&mut host, None, true));
        input.binding_state = ModelBindingState::Uninitialized;

        let window = AppWindowId::default();
        let scope = host
            .create_window_scope(
                fret_runtime::resource::ScopeKey::from_u128(0x3444_5014),
                "platform text input binding phase",
                None,
            )
            .unwrap();
        host.bind_platform_window(window, scope).unwrap();
        let mut windows = crate::publication::WindowUiRuntime::attach(&mut host).unwrap();
        let publication = windows
            .publish_window(
                &mut host,
                &mut super::super::tests::FakeTextService::default(),
                window,
                Rect::default(),
                "platform-text-input-binding-phase",
                crate::element::TextProps::new("binding phase"),
            )
            .unwrap();

        let blink = host.next_timer_token();
        let autoscroll = host.next_timer_token();
        input.input.caret_blink_timer = Some(blink);
        input.input.selection_autoscroll_timer = Some(autoscroll);
        let mut frame = crate::declarative::frame::WindowFrame::default();
        frame.staging_mut().environment = Some(
            crate::environment::PublishedEnvironment::capture(
                &host,
                host.window_scope_for_platform_window(window).unwrap(),
            )
            .unwrap(),
        );
        let mut element_state = crate::elements::WindowElementState::default();
        let mut dispatch_error = None;
        let mut phase = crate::window_phase::WindowUiPhase::published(
            window,
            publication,
            &frame,
            &mut element_state,
            &mut dispatch_error,
        );
        crate::elements::record_timer_target_node_in_phase(
            &mut phase,
            &mut host,
            window,
            blink,
            fret_core::NodeId::default(),
        );
        crate::elements::record_timer_target_node_in_phase(
            &mut phase,
            &mut host,
            window,
            autoscroll,
            fret_core::NodeId::default(),
        );

        model
            .update(&mut host, |_value, cx| {
                cx.app().with_global_mut_untracked(
                    crate::elements::ElementRuntime::new,
                    |_legacy, app| {
                        assert!(!input.sync_from_model_with_phase(
                            app,
                            Some(window),
                            Some(&mut phase),
                            true,
                        ));
                    },
                );
            })
            .expect("outer lease should complete");

        assert_eq!(
            input.binding_state,
            ModelBindingState::TemporarilyUnavailable
        );
        assert!(
            crate::elements::timer_target_in_phase(&mut phase, &mut host, window, blink).is_none()
        );
        assert!(
            crate::elements::timer_target_in_phase(&mut phase, &mut host, window, autoscroll)
                .is_none()
        );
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

        assert!(input.sync_from_model_with_phase(&mut host, Some(window), Some(&mut phase), true,));
        let stale_blink = host.next_timer_token();
        let stale_autoscroll = host.next_timer_token();
        input.input.caret_blink_timer = Some(stale_blink);
        input.input.selection_autoscroll_timer = Some(stale_autoscroll);
        crate::elements::record_timer_target_node_in_phase(
            &mut phase,
            &mut host,
            window,
            stale_blink,
            fret_core::NodeId::default(),
        );
        crate::elements::record_timer_target_node_in_phase(
            &mut phase,
            &mut host,
            window,
            stale_autoscroll,
            fret_core::NodeId::default(),
        );

        drop(model);
        host.with_global_mut_untracked(crate::elements::ElementRuntime::new, |_legacy, app| {
            assert!(!input.sync_from_model_with_phase(app, Some(window), Some(&mut phase), true,));
        });
        assert_eq!(input.binding_state, ModelBindingState::Stale);
        assert!(
            crate::elements::timer_target_in_phase(&mut phase, &mut host, window, stale_blink,)
                .is_none()
        );
        assert!(
            crate::elements::timer_target_in_phase(
                &mut phase,
                &mut host,
                window,
                stale_autoscroll,
            )
            .is_none()
        );
        let (effects, rejected) = host.take_effects().into_parts();
        assert!(rejected.is_empty());
        assert!(effects.iter().any(|effect| matches!(
            effect.payload(),
            Effect::CancelTimer { token } if *token == stale_blink
        )));
        assert!(effects.iter().any(|effect| matches!(
            effect.payload(),
            Effect::CancelTimer { token } if *token == stale_autoscroll
        )));
        windows
            .close_window(
                &mut host,
                &mut super::super::tests::FakeTextService::default(),
                window,
            )
            .unwrap();
    }
}
