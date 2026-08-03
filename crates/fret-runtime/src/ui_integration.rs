//! Internal sibling runtime/UI integration hooks.
//!
//! Rust visibility ends at a crate boundary. This module is deliberately hidden from normal
//! rustdoc and never re-exported by a facade or prelude. These hooks let `fret-ui` complete counted
//! frame carriers and construct transitional handler contexts without widening the ordinary
//! authoring surface.

use crate::Application;
use crate::TimerToken;
use crate::census::FrameCodeCarrier;
use crate::handler::HandlerCx;
use fret_core::AppWindowId;

/// One code-free mutation requested by a UI action handler against its admitted Window product.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlerActionStateMutation {
    RecordTimerTarget {
        window: AppWindowId,
        token: TimerToken,
        target: u64,
    },
    ClearTimerTarget {
        window: AppWindowId,
        token: TimerToken,
    },
    RecordTransientEvent {
        window: AppWindowId,
        target: u64,
        key: u64,
    },
}

/// Stack-borrowed port supplied by the UI product that admitted a Window handler invocation.
#[doc(hidden)]
pub struct HandlerActionPort<'a> {
    apply: &'a mut dyn FnMut(&mut Application, HandlerActionStateMutation),
}

impl<'a> HandlerActionPort<'a> {
    pub fn new(apply: &'a mut dyn FnMut(&mut Application, HandlerActionStateMutation)) -> Self {
        Self { apply }
    }

    pub fn reborrow(&mut self) -> HandlerActionPort<'_> {
        HandlerActionPort {
            apply: &mut *self.apply,
        }
    }

    pub fn apply(&mut self, app: &mut Application, mutation: HandlerActionStateMutation) {
        (self.apply)(app, mutation);
    }
}

/// Destroys a sibling-UI frame carrier under runtime accounting.
#[doc(hidden)]
pub fn finish_frame_carrier<T>(carrier: FrameCodeCarrier<T>) {
    let _ = carrier.finish();
}

/// Runs sibling-UI action context construction with the exact admitted Window-product port.
#[doc(hidden)]
pub fn with_handler_application_and_action_port<'a, R>(
    cx: &'a mut HandlerCx<'_>,
    callback: impl FnOnce(&'a mut Application, HandlerActionPort<'a>) -> R,
) -> R {
    let action_port = cx
        .action_port
        .as_mut()
        .expect("a Window-root action handler must be invoked with an admitted action port")
        .reborrow();
    callback(&mut *cx.app, action_port)
}
