use std::sync::Arc;

use fret_ui::action::{ActionCx, ActivateReason, OnActivate};

/// Build an `OnActivate` handler from a closure.
#[inline]
pub fn on_activate(f: impl for<'a> Fn(&mut ActionCx<'a>, ActivateReason) + 'static) -> OnActivate {
    Arc::new(f)
}

/// Build an `OnActivate` handler that requests a redraw after the mutation.
#[inline]
pub fn on_activate_request_redraw(f: impl for<'a> Fn(&mut ActionCx<'a>) + 'static) -> OnActivate {
    Arc::new(move |action_cx, _reason| {
        f(action_cx);
        action_cx.request_redraw();
    })
}

/// Build an `OnActivate` handler that notifies after the mutation.
#[inline]
pub fn on_activate_notify(f: impl for<'a> Fn(&mut ActionCx<'a>) + 'static) -> OnActivate {
    Arc::new(move |action_cx, _reason| {
        f(action_cx);
        action_cx.notify();
    })
}

/// Build an `OnActivate` handler that requests a redraw and notifies after the mutation.
#[inline]
pub fn on_activate_request_redraw_notify(
    f: impl for<'a> Fn(&mut ActionCx<'a>) + 'static,
) -> OnActivate {
    Arc::new(move |action_cx, _reason| {
        f(action_cx);
        action_cx.request_redraw();
        action_cx.notify();
    })
}
