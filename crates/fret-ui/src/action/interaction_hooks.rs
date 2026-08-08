use std::sync::Arc;

use super::payload::{
    FocusHandoffRequestCx, InternalDragCx, LayerInteractionRequestCx, PointerDownCx, PointerMoveCx,
    PointerUpCx, PressablePointerDownResult, PressablePointerUpResult,
};
use super::{
    ActionCx, ActivateReason, DragActionCx, ExternalDragActionCx, FocusActionCx, PointerActionCx,
};

pub type OnInternalDrag =
    Arc<dyn for<'a> Fn(&mut DragActionCx<'a>, InternalDragCx) -> bool + 'static>;

#[derive(Default)]
pub(crate) struct InternalDragActionHooks {
    pub on_internal_drag: Option<OnInternalDrag>,
}

pub type OnExternalDrag = Arc<
    dyn for<'a> Fn(&mut ExternalDragActionCx<'a>, &fret_core::ExternalDragEvent) -> bool + 'static,
>;

#[derive(Default)]
pub(crate) struct ExternalDragActionHooks {
    pub on_external_drag: Option<OnExternalDrag>,
}

pub type OnActivate = Arc<dyn for<'a> Fn(&mut ActionCx<'a>, ActivateReason) + 'static>;
pub type OnActivateFocus = Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, ActivateReason) + 'static>;

/// Direct numeric replacement advertised through a semantics publication.
pub type OnAccessibilitySetNumericValue =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, fret_core::SemanticsNumericValue) + 'static>;

/// Direct one-step numeric adjustment advertised through a semantics publication.
pub type OnAccessibilityNumericStep = Arc<dyn for<'a> Fn(&mut ActionCx<'a>) + 'static>;

#[derive(Default)]
pub(crate) struct AccessibilityActionHooks {
    pub on_set_numeric_value: Option<OnAccessibilitySetNumericValue>,
    pub on_increment: Option<OnAccessibilityNumericStep>,
    pub on_decrement: Option<OnAccessibilityNumericStep>,
}

/// Span activation payload for `SelectableText` interactive spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectableTextSpanActivation {
    pub tag: Arc<str>,
    pub range: std::ops::Range<usize>,
}

impl SelectableTextSpanActivation {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self { tag, range: _ } = self;
        let _: &Arc<str> = tag;
        true
    }
}

pub type OnSelectableTextActivateSpan =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, ActivateReason, SelectableTextSpanActivation) + 'static>;

#[derive(Default)]
pub(crate) struct SelectableTextActionHooks {
    pub on_activate_span: Option<OnSelectableTextActivateSpan>,
}
pub type OnPressablePointerDown = Arc<
    dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerDownCx) -> PressablePointerDownResult + 'static,
>;
pub type OnPressablePointerMove =
    Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerMoveCx) -> bool + 'static>;
pub type OnPressablePointerUp = Arc<
    dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerUpCx) -> PressablePointerUpResult + 'static,
>;
pub type OnPressableClipboardWriteCompleted = Arc<
    dyn for<'a> Fn(
            &mut ActionCx<'a>,
            fret_core::ClipboardToken,
            &fret_core::ClipboardWriteOutcome,
        ) -> bool
        + 'static,
>;

#[derive(Default)]
pub(crate) struct PressableActionHooks {
    pub on_activate: Option<OnActivate>,
    pub on_activate_focus: Option<OnActivateFocus>,
    pub on_pointer_down: Option<OnPressablePointerDown>,
    pub on_pointer_move: Option<OnPressablePointerMove>,
    pub on_pointer_up: Option<OnPressablePointerUp>,
    pub on_clipboard_write_completed: Option<OnPressableClipboardWriteCompleted>,
}

pub type OnHoverChange = Arc<dyn for<'a> Fn(&mut ActionCx<'a>, bool) + 'static>;

#[derive(Default)]
pub(crate) struct PressableHoverActionHooks {
    pub on_hover_change: Option<OnHoverChange>,
}

pub type OnLayerInteractionRequest =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, &mut LayerInteractionRequestCx) + 'static>;

pub type OnOpenFocusHandoff =
    Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, &mut FocusHandoffRequestCx) + 'static>;

pub type OnCloseFocusHandoff =
    Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, &mut FocusHandoffRequestCx) + 'static>;

/// Pointer move observer hook for `LayerInteractionRoot`.
///
/// This uses the base action context so layer interaction roots can observe pointer movement
/// without participating in hit-testing or capture.
pub type OnLayerInteractionPointerMove =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, PointerMoveCx) -> bool + 'static>;

#[derive(Default)]
pub(crate) struct LayerInteractionActionHooks {
    pub on_request: Option<OnLayerInteractionRequest>,
    pub on_pointer_move: Option<OnLayerInteractionPointerMove>,
}
