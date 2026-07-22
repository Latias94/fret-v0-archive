use fret_core::{InternalDragKind, KeyCode, Modifiers, MouseButton, Point, PointerId, PointerType};
use fret_runtime::TickId;

/// Result of a component-owned `Pressable` pointer down hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressablePointerDownResult {
    /// Continue with the default `Pressable` pointer down behavior (focus, capture, pressed state).
    Continue,
    /// Skip the default behavior but allow the event to keep propagating.
    SkipDefault,
    /// Skip the default behavior and stop propagation at this pressable.
    SkipDefaultAndStopPropagation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressablePointerUpResult {
    /// Continue with the default `Pressable` pointer-up behavior (activate when pressed+hovered).
    Continue,
    /// Skip the activation step (but still run default cleanup like releasing capture).
    SkipActivate,
}

/// Why an overlay is requesting dismissal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerInteractionReason {
    Escape,
    OutsidePress {
        pointer: Option<OutsidePressCx>,
    },
    /// Focus moved outside the dismissable layer subtree (Radix `onFocusOutside` outcome).
    FocusOutside,
    /// The trigger (or another registered subtree) was scrolled.
    ///
    /// This is used for Radix-aligned tooltip semantics: a tooltip should close when its trigger
    /// is inside the scroll target that received a wheel/scroll gesture.
    Scroll,
}

/// Context passed to overlay dismissal handlers.
///
/// This mirrors the DOM/Radix contract where `onInteractOutside` / `onPointerDownOutside` /
/// `onFocusOutside` may "prevent default" to keep the overlay open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerInteractionRequestCx {
    pub reason: LayerInteractionReason,
    default_prevented: bool,
}

impl LayerInteractionRequestCx {
    pub fn new(reason: LayerInteractionReason) -> Self {
        Self {
            reason,
            default_prevented: false,
        }
    }

    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LayerInteractionLastRequest {
    pub tick_id: TickId,
    pub reason: Option<LayerInteractionReason>,
    pub default_prevented: bool,
}

impl Default for LayerInteractionLastRequest {
    fn default() -> Self {
        Self {
            tick_id: TickId(0),
            reason: None,
            default_prevented: false,
        }
    }
}

/// Context passed to focus handoff handlers.
///
/// The runtime only models the prevent-default handoff mechanism. Component layers may expose this
/// as Radix-style auto-focus policy through their own aliases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusHandoffRequestCx {
    default_prevented: bool,
}

impl FocusHandoffRequestCx {
    pub fn new() -> Self {
        Self {
            default_prevented: false,
        }
    }

    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    pub fn default_prevented(&self) -> bool {
        self.default_prevented
    }
}

impl Default for FocusHandoffRequestCx {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutsidePressCx {
    pub pointer_id: PointerId,
    pub pointer_type: PointerType,
    pub button: MouseButton,
    pub modifiers: Modifiers,
    pub click_count: u8,
}

/// Pointer down payload for component-owned pointer handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerDownCx {
    pub pointer_id: PointerId,
    /// Pointer position in the target widget's untransformed layout space (ADR 0238).
    pub position: Point,
    /// Pointer position in the target element's local coordinate space (origin at `(0, 0)`).
    ///
    /// This is derived as `position - host.bounds().origin` (ADR 0238).
    pub position_local: Point,
    /// Pointer position in window-local logical pixels (pre-mapping).
    ///
    /// This is best-effort: events may arrive before the runtime has recorded a window snapshot.
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    /// Pixels-per-point (a.k.a. window scale factor) for `position`.
    ///
    /// This is required for DPI-stable interactions (e.g. viewport tools, gizmos).
    pub pixels_per_point: f32,
    pub button: MouseButton,
    pub modifiers: Modifiers,
    /// See `PointerEvent::{Down,Up}.click_count` for normalization rules.
    pub click_count: u8,
    pub pointer_type: PointerType,
    /// `true` when the pointer-down hit-test target is (or is inside) a text input element subtree
    /// (`TextInput`, `TextArea`, or `TextInputRegion`).
    ///
    /// This is a mechanism-provided classification intended for component policy decisions like
    /// Embla-style "do not arm drag when interacting with focus nodes".
    pub hit_is_text_input: bool,
    /// `true` when the pointer-down hit-test target is (or is inside) a pressable element subtree
    /// (`Pressable`).
    ///
    /// This is a mechanism-provided classification intended for policy-level decisions like
    /// "click-to-focus unless interacting with an embedded button".
    pub hit_is_pressable: bool,
    /// The deepest pressable element in the pointer-down hit-test chain (if any).
    ///
    /// This can be used by composite widgets to implement DOM-style policies like
    /// "click-to-focus unless the event target is inside a button" without requiring selector
    /// mechanisms in the component layer.
    pub hit_pressable_target: Option<crate::GlobalElementId>,
    /// `true` when `hit_pressable_target` is a strict descendant of the current action target.
    ///
    /// This excludes ambient ancestor pressables and the current target itself, so wrapper
    /// policies can suppress forwarding only for genuinely nested interactive descendants.
    pub hit_pressable_target_in_descendant_subtree: bool,
}

/// Pointer move payload for component-owned pointer handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerMoveCx {
    pub pointer_id: PointerId,
    /// Pointer position in the target widget's untransformed layout space (ADR 0238).
    pub position: Point,
    /// Pointer position in the target element's local coordinate space (origin at `(0, 0)`).
    ///
    /// This is derived as `position - host.bounds().origin` (ADR 0238).
    pub position_local: Point,
    /// Pointer position in window-local logical pixels (pre-mapping).
    ///
    /// This is best-effort: events may arrive before the runtime has recorded a window snapshot.
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    /// Pixels-per-point (a.k.a. window scale factor) for `position`.
    pub pixels_per_point: f32,
    /// Best-effort pointer velocity snapshot in window-local logical pixels per second (ADR 0243).
    ///
    /// Notes:
    /// - This is derived from the UI runtime's pointer motion snapshots, not from per-element
    ///   state. It may be `None` when monotonic timestamps are unavailable.
    /// - Components that need deterministic velocity for tests should treat `None` as "unknown"
    ///   and fall back to policy defaults.
    pub velocity_window: Option<Point>,
    pub buttons: fret_core::MouseButtons,
    pub modifiers: Modifiers,
    pub pointer_type: PointerType,
}

/// Wheel payload for component-owned wheel handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelCx {
    pub pointer_id: PointerId,
    /// Pointer position in the target widget's untransformed layout space (ADR 0238).
    pub position: Point,
    /// Pointer position in the target element's local coordinate space (origin at `(0, 0)`).
    ///
    /// This is derived as `position - host.bounds().origin` (ADR 0238).
    pub position_local: Point,
    /// Pointer position in window-local logical pixels (pre-mapping).
    ///
    /// This is best-effort: events may arrive before the runtime has recorded a window snapshot.
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    /// Pixels-per-point (a.k.a. window scale factor) for `position`.
    pub pixels_per_point: f32,
    /// Wheel delta mapped into the target widget's untransformed layout space (ADR 0238).
    pub delta: Point,
    /// Wheel delta in window-local logical pixels (pre-mapping).
    pub delta_window: Option<Point>,
    pub modifiers: Modifiers,
    pub pointer_type: PointerType,
}

/// Pinch (magnify) gesture payload for component-owned pinch handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinchGestureCx {
    pub pointer_id: PointerId,
    /// Pointer position in the target widget's untransformed layout space (ADR 0238).
    pub position: Point,
    /// Pointer position in the target element's local coordinate space (origin at `(0, 0)`).
    ///
    /// This is derived as `position - host.bounds().origin` (ADR 0238).
    pub position_local: Point,
    /// Pointer position in window-local logical pixels (pre-mapping).
    ///
    /// This is best-effort: events may arrive before the runtime has recorded a window snapshot.
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    /// Pixels-per-point (a.k.a. window scale factor) for `position`.
    pub pixels_per_point: f32,
    /// Positive for magnification (zoom in) and negative for shrinking (zoom out).
    ///
    /// This may be NaN depending on the platform backend; callers should guard accordingly.
    pub delta: f32,
    pub modifiers: Modifiers,
    pub pointer_type: PointerType,
}

/// Pointer cancel payload for component-owned pointer handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerCancelCx {
    pub pointer_id: PointerId,
    /// When provided by the platform, this is the last known pointer position (logical pixels).
    pub position: Option<Point>,
    /// When provided by the platform, this is the last known pointer position in element-local
    /// logical pixels.
    ///
    /// Derived as `position - host.bounds().origin` (ADR 0238).
    pub position_local: Option<Point>,
    /// When provided by the platform, this is the last known pointer position in window-local
    /// logical pixels (pre-mapping).
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    /// Pixels-per-point (a.k.a. window scale factor) for `position`.
    pub pixels_per_point: f32,
    pub buttons: fret_core::MouseButtons,
    pub modifiers: Modifiers,
    pub pointer_type: PointerType,
    pub reason: fret_core::PointerCancelReason,
}

/// Pointer up payload for component-owned pointer handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerUpCx {
    pub pointer_id: PointerId,
    /// Pointer position in the target widget's untransformed layout space (ADR 0238).
    pub position: Point,
    /// Pointer position in the target element's local coordinate space (origin at `(0, 0)`).
    ///
    /// This is derived as `position - host.bounds().origin` (ADR 0238).
    pub position_local: Point,
    /// Pointer position in window-local logical pixels (pre-mapping).
    ///
    /// This is best-effort: events may arrive before the runtime has recorded a window snapshot.
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    /// Pixels-per-point (a.k.a. window scale factor) for `position`.
    pub pixels_per_point: f32,
    /// Best-effort pointer velocity snapshot in window-local logical pixels per second (ADR 0243).
    pub velocity_window: Option<Point>,
    pub button: MouseButton,
    pub modifiers: Modifiers,
    /// Whether this pointer-up completes a "true click" (press + release without exceeding click
    /// slop).
    ///
    /// See `PointerEvent::Up.is_click` for normalization rules.
    pub is_click: bool,
    /// See `PointerEvent::{Down,Up}.click_count` for normalization rules.
    pub click_count: u8,
    pub pointer_type: PointerType,
    /// The deepest pressable element in the pointer-down hit-test chain (if any).
    ///
    /// This is populated from the runtime-managed active gesture snapshot matched by exact
    /// `(pointer_id, button, action target)` ownership. It is `None` when no matching active
    /// pointer-down snapshot exists. It is intended for policy decisions like suppressing row
    /// selection when the click started inside a nested button.
    pub down_hit_pressable_target: Option<crate::GlobalElementId>,
    /// `true` when `down_hit_pressable_target` was a strict descendant of the current action
    /// target on pointer down. This is `false` when no matching active pointer-down snapshot
    /// exists.
    pub down_hit_pressable_target_in_descendant_subtree: bool,
    /// `true` when the pointer-down hit a text input subtree; `false` when no matching active
    /// pointer-down snapshot exists.
    pub down_hit_is_text_input: bool,
    /// `true` when the pointer-down hit a pressable subtree; `false` when no matching active
    /// pointer-down snapshot exists.
    pub down_hit_is_pressable: bool,
}

/// Key down payload for component-owned key handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyDownCx {
    pub key: KeyCode,
    pub modifiers: Modifiers,
    pub repeat: bool,
    /// Whether the focused text input is currently in an active IME composition session.
    ///
    /// When `true`, components should generally avoid treating key presses as command/selection
    /// navigation shortcuts (see `cmdk`'s `isComposing` guard).
    pub ime_composing: bool,
}

/// Internal drag event payload for component-owned internal drag handlers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InternalDragCx {
    pub pointer_id: PointerId,
    pub position: Point,
    /// Pointer position in window-local logical pixels (pre-mapping).
    ///
    /// This is best-effort: events may arrive before the runtime has recorded a window snapshot.
    pub position_window: Option<Point>,
    pub tick_id: TickId,
    pub kind: InternalDragKind,
    pub modifiers: Modifiers,
}
