use std::sync::Arc;

use super::payload::{
    KeyDownCx, PinchGestureCx, PointerCancelCx, PointerDownCx, PointerMoveCx, PointerUpCx, WheelCx,
};
use super::{FocusActionCx, PointerActionCx};

pub type OnPointerDown =
    Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerDownCx) -> bool + 'static>;

pub type OnPointerMove =
    Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerMoveCx) -> bool + 'static>;

pub type OnWheel = Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, WheelCx) -> bool + 'static>;

pub type OnPinchGesture =
    Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, PinchGestureCx) -> bool + 'static>;

pub type OnPointerUp = Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerUpCx) -> bool + 'static>;

pub type OnPointerCancel =
    Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, PointerCancelCx) -> bool + 'static>;

#[derive(Default)]
pub(crate) struct PointerActionHooks {
    pub on_pointer_down: Option<OnPointerDown>,
    pub on_pointer_move: Option<OnPointerMove>,
    pub on_wheel: Option<OnWheel>,
    pub on_pinch_gesture: Option<OnPinchGesture>,
    pub on_pointer_up: Option<OnPointerUp>,
    pub on_pointer_cancel: Option<OnPointerCancel>,
}

pub type OnKeyDown = Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, KeyDownCx) -> bool + 'static>;

#[derive(Default)]
pub(crate) struct KeyActionHooks {
    pub on_key_down_capture: Option<OnKeyDown>,
    pub on_key_down: Option<OnKeyDown>,
    /// Key down hook that only fires when the current node is the focus target.
    ///
    /// Use this for widgets that want to handle navigation keys only when they are focused,
    /// without intercepting keys bubbling from focused descendants.
    pub on_key_down_focused: Option<OnKeyDown>,
}
