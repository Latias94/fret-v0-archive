use std::sync::Arc;

use fret_core::{Event, SemanticsRole, Size};

use super::{TextInput, proposal::EditProposal};
use crate::Invalidation;
use crate::authoring::{AuthoringError, TextEdit, UiHandlerBinding};
use crate::element::TextInputProps;
use crate::widget::{CommandCx, EventCx, LayoutCx, PaintCx, SemanticsCx};

mod accessibility;
mod clipboard;
mod platform;

/// One concrete controlled editor. Callable code remains in the runtime handler registry.
pub(crate) struct ControlledTextInput {
    input: TextInput,
    authored: Arc<str>,
    handler: Option<UiHandlerBinding>,
    initialized: bool,
}

impl ControlledTextInput {
    pub(crate) fn base_text(&self) -> &str {
        self.input.text()
    }
    pub(crate) fn revision(&self) -> u64 {
        self.input.editing.base_text_revision
    }
    pub(crate) fn composing(&self) -> bool {
        self.input.is_ime_composing()
    }
    pub(crate) fn timers(&self) -> [Option<fret_runtime::TimerToken>; 2] {
        [
            self.input.caret_blink_timer,
            self.input.selection_autoscroll_timer,
        ]
    }
    pub(crate) fn can_continue(&self) -> bool {
        self.initialized && !self.input.selection_dragging
    }
    pub(crate) fn clipboard_tokens(&self) -> [Option<fret_runtime::ClipboardToken>; 2] {
        [
            self.input.pending_clipboard_token,
            self.input.pending_primary_selection_token,
        ]
    }
    pub(crate) fn is_cold_staging(&self) -> bool {
        !self.initialized
            && self.input.text_blob.is_none()
            && self.input.pending_release.is_empty()
            && self.timers().iter().all(Option::is_none)
            && self.input.pending_clipboard_token.is_none()
            && self.input.pending_primary_selection_token.is_none()
    }
    pub(crate) fn pending_release_count(&self) -> usize {
        self.input.pending_release.len()
    }
    pub(crate) fn continue_with(
        &mut self,
        props: TextInputProps,
        binding: Option<UiHandlerBinding>,
        mut releases: Vec<fret_core::TextBlobId>,
    ) {
        releases.append(&mut self.input.pending_release);
        self.input.pending_release = releases;
        self.input.queue_release_all_text_blobs();
        self.input.last_bounds = fret_core::Rect::default();
        self.input.last_sent_cursor = None;
        self.input.last_visual_snapshot = None;
        self.input.last_font_stack_key = None;
        self.input.last_text_style_theme_revision = None;
        self.input.last_theme_revision = None;
        self.handler = binding;
        self.authored = props
            .controlled_value()
            .expect("prepared controlled value")
            .clone();
        // These values were allocated in prepare. Move vector-bearing text style after the swap.
        self.input.set_enabled(props.enabled);
        self.input.set_focusable(props.focusable);
        self.input.set_read_only(props.read_only);
        self.input
            .set_a11y_role(props.a11y_role.unwrap_or(SemanticsRole::TextField));
        self.input.set_chrome_style(props.chrome);
        self.input.set_text_style(props.text_style);
        self.input.set_placeholder(props.placeholder);
        self.input.set_obscure_text(props.obscure_text);
        self.input.set_insert_filter(props.insert_filter);
        self.input
            .set_focus_ring_always_paint(props.focus_ring_always_paint);
    }

    pub(crate) fn new(value: Arc<str>) -> Self {
        Self {
            input: TextInput::new().with_text(value.as_ref()),
            authored: value,
            handler: None,
            initialized: true,
        }
    }

    pub(crate) fn staged(binding: Option<UiHandlerBinding>) -> Self {
        Self {
            input: TextInput::new(),
            authored: Arc::from(""),
            handler: binding,
            initialized: false,
        }
    }

    pub(crate) fn set_handler(&mut self, binding: UiHandlerBinding) {
        self.handler = Some(binding);
    }

    pub(crate) fn configure(&mut self, props: &TextInputProps) {
        // Ordinary republication installs a new owner or an authenticated custody plan.
        // Repeated reads of the same publication must not overwrite accepted working bytes.
        debug_assert!(props.controlled_value().is_some());
        if !self.initialized {
            let value = props.controlled_value().expect("controlled props");
            self.input.set_text(value.as_ref());
            self.authored = value.clone();
            self.initialized = true;
        }
        self.input.set_enabled(props.enabled);
        self.input.set_focusable(props.focusable);
        self.input.set_read_only(props.read_only);
        self.input
            .set_a11y_role(props.a11y_role.unwrap_or(SemanticsRole::TextField));
        self.input.set_chrome_style(props.chrome.clone());
        self.input.set_text_style(props.text_style.clone());
        self.input.set_placeholder(props.placeholder.clone());
        self.input.set_obscure_text(props.obscure_text);
        self.input.set_insert_filter(props.insert_filter);
        self.input
            .set_focus_ring_always_paint(props.focus_ring_always_paint);
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            input,
            authored,
            handler,
            initialized: _,
        } = self;
        let _: &Arc<str> = authored;
        input.retained_product_is_code_free()
            && handler
                .as_ref()
                .is_none_or(UiHandlerBinding::retained_product_is_code_free)
    }

    fn accept(
        &mut self,
        app: &mut fret_runtime::Application,
        phase: crate::window_phase::WindowUiPhase<'_>,
        window: fret_core::AppWindowId,
        proposal: &EditProposal,
    ) -> Result<(), AuthoringError> {
        if !proposal.base_changed {
            return Ok(());
        }
        let Some(binding) = self.handler else {
            return Err(AuthoringError::HandlerBindingMismatch);
        };
        binding.invoke_text_edit_in_phase(
            app,
            phase,
            window,
            binding.target(),
            TextEdit {
                previous: Arc::from(self.input.editing.text.as_str()),
                value: proposal.next.text.clone(),
            },
        )
    }

    fn install(&mut self, proposal: EditProposal) -> (bool, bool, bool) {
        let EditProposal {
            next,
            invalidate_layout,
            invalidate_paint,
            handled,
            ..
        } = proposal;
        self.input.editing = next;
        if invalidate_layout {
            self.input.mark_text_blobs_dirty();
        }
        (invalidate_layout, invalidate_paint, handled)
    }

    pub(crate) fn event(&mut self, cx: &mut EventCx<'_>, event: &Event) {
        if self.clipboard_event(cx, event) {
            return;
        }
        if !self.input.enabled {
            return;
        }
        if cx.focus == Some(cx.node) {
            let selection_only = matches!(event, Event::SetTextSelection { .. })
                || matches!(
                    event,
                    Event::KeyDown {
                        key: fret_core::KeyCode::ArrowLeft
                            | fret_core::KeyCode::ArrowRight
                            | fret_core::KeyCode::Home
                            | fret_core::KeyCode::End,
                        ..
                    }
                );
            if (!self.input.read_only || selection_only)
                && let Some(proposal) = self.input.editing.propose_event(
                    event,
                    cx.app.tick_id(),
                    cx.input_ctx.text_boundary_mode,
                    self.input.insert_filter,
                )
            {
                let Some(window) = cx.window else {
                    return;
                };
                if let Err(error) = self.accept(cx.app, cx.phase.reborrow(), window, &proposal) {
                    cx.phase.reject_dispatch(error);
                    cx.stop_propagation();
                    return;
                }
                let (layout, paint, handled) = self.install(proposal);
                if layout || paint {
                    self.input.reset_caret_blink(cx);
                    cx.invalidate_self(if layout {
                        Invalidation::Layout
                    } else {
                        Invalidation::Paint
                    });
                    cx.request_redraw();
                }
                if handled {
                    cx.stop_propagation();
                }
                return;
            }
        }
        // Pointer focus/selection and owned timer delivery do not commit base-buffer changes.
        if matches!(
            event,
            Event::Pointer(_) | Event::PointerCancel(_) | Event::Timer { .. }
        ) {
            self.input.event(cx, event);
        }
    }

    pub(crate) fn command(
        &mut self,
        cx: &mut CommandCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> bool {
        if !self.input.enabled || cx.focus != Some(cx.node) {
            return false;
        }
        if self.input.read_only
            && matches!(command.as_str(), "text.clear" | "edit.cut" | "edit.paste")
        {
            return true;
        }
        if let Some(handled) = self.clipboard_command(cx, command) {
            return handled;
        }
        let command_name = if self.input.is_ime_composing() {
            command.as_str()
        } else {
            match command.as_str() {
                "text.move_up" => "text.move_home",
                "text.move_down" => "text.move_end",
                "text.select_up" => "text.select_home",
                "text.select_down" => "text.select_end",
                command => command,
            }
        };
        let Some(proposal) = self
            .input
            .editing
            .propose_command(command_name, cx.input_ctx.text_boundary_mode)
        else {
            return false;
        };
        if self.input.read_only && proposal.base_changed {
            return true;
        }
        let Some(window) = cx.window else {
            return false;
        };
        if let Err(error) = self.accept(cx.app, cx.phase.reborrow(), window, &proposal) {
            cx.phase.reject_dispatch(error);
            cx.stop_propagation();
            return true;
        }
        let (layout, paint, _) = self.install(proposal);
        if layout || paint {
            cx.invalidate_self(if layout {
                Invalidation::Layout
            } else {
                Invalidation::Paint
            });
            cx.request_redraw();
        }
        true
    }

    pub(crate) fn command_availability(
        &self,
        cx: &mut crate::widget::CommandAvailabilityCx<'_>,
        command: &fret_runtime::CommandId,
    ) -> crate::widget::CommandAvailability {
        self.input.command_availability(cx, command)
    }

    pub(crate) fn layout(&mut self, cx: &mut LayoutCx<'_>) -> Size {
        self.input.layout(cx)
    }

    pub(crate) fn prepare_geometry(
        &mut self,
        cx: &mut LayoutCx<'_>,
        visual_rect_aabb: impl Fn(fret_core::Rect) -> fret_core::Rect,
    ) {
        self.input
            .prepare_layout_text_geometry(cx, visual_rect_aabb);
    }
    pub(crate) fn layout_with_fixed_height(
        &mut self,
        cx: &mut LayoutCx<'_>,
        height: fret_core::Px,
    ) -> Size {
        self.input.layout_with_fixed_height(cx, height)
    }
    pub(crate) fn paint(&mut self, cx: &mut PaintCx<'_>) {
        self.input.paint(cx);
    }
    pub(crate) fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        self.input.semantics(cx);
    }
    pub(crate) fn cleanup_resources(&mut self, services: &mut dyn fret_core::UiServices) {
        self.input.cleanup_resources(services);
    }
    pub(crate) fn input(&self) -> &TextInput {
        &self.input
    }
    pub(crate) fn input_mut(&mut self) -> &mut TextInput {
        &mut self.input
    }
}
