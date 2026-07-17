use std::any::Any;
use std::sync::Arc;

use fret_ui::ElementContext;
use fret_ui::action::{
    ActionCx, ActionModelCx, CommandAvailabilityActionCx, FocusActionCx, OnActivate,
};

#[cfg(feature = "state-mutation")]
use fret_mutation::ui::MutationHandleActionExt as _;

use super::activation::action_listener;
use super::{
    AppUi, AppUiRawActionNotifyExt, LocalActionCapture, LocalState, LocalStateReadTxn,
    LocalStateTxn, RenderContextAccess,
};

/// Grouped action/effect registration helpers for the default app authoring surface.
#[doc(hidden)]
pub struct AppUiActions<'view, 'cx, 'a> {
    pub(super) cx: &'view mut AppUi<'cx, 'a>,
}

#[doc(hidden)]
pub struct AppUiActionLocal<'view, 'cx, 'a, T> {
    cx: &'view mut AppUi<'cx, 'a>,
    local: LocalState<T>,
}

/// Grouped action/effect registration helpers for extracted app-render helpers on the default app
/// surface.
#[doc(hidden)]
pub struct AppRenderActions<'cx, 'a> {
    cx: &'cx mut ElementContext<'a>,
}

#[doc(hidden)]
pub struct AppRenderActionLocal<'cx, 'a, T> {
    cx: &'cx mut ElementContext<'a>,
    local: LocalState<T>,
}

#[doc(hidden)]
pub struct AppUiLocalsWith<'view, 'cx, 'a, C> {
    cx: &'view mut AppUi<'cx, 'a>,
    captures: C,
}

#[doc(hidden)]
pub struct AppRenderLocalsWith<'cx, 'a, C> {
    cx: &'cx mut ElementContext<'a>,
    captures: C,
}

impl<'view, 'cx, 'a, C> AppUiLocalsWith<'view, 'cx, 'a, C>
where
    C: Clone + 'static,
{
    pub fn on<A>(self, f: impl for<'m> Fn(&mut LocalStateTxn<'m>, C) -> bool + 'static)
    where
        A: crate::TypedAction,
    {
        let captures = self.captures;
        self.cx.on_action_notify::<A>(move |action_cx| {
            let mut tx = LocalStateTxn::from_action(action_cx.model_context());
            f(&mut tx, captures.clone())
        });
    }

    pub fn availability<A>(
        self,
        f: impl for<'m> Fn(&mut LocalStateReadTxn<'m>, C) -> fret_ui::CommandAvailability + 'static,
    ) where
        A: crate::TypedAction,
    {
        let captures = self.captures;
        self.cx
            .register_action_availability_handler::<A>(move |action_cx| {
                let mut tx = LocalStateReadTxn::from_action(action_cx.model_read_context());
                f(&mut tx, captures.clone())
            });
    }
}

impl<'cx, 'a, C> AppRenderLocalsWith<'cx, 'a, C>
where
    C: Clone + 'static,
{
    pub fn on<A>(self, f: impl for<'m> Fn(&mut LocalStateTxn<'m>, C) -> bool + 'static)
    where
        A: crate::TypedAction,
    {
        let captures = self.captures;
        app_render_on_action_notify::<A>(self.cx, move |action_cx| {
            let mut tx = LocalStateTxn::from_action(action_cx.model_context());
            f(&mut tx, captures.clone())
        });
    }

    pub fn availability<A>(
        self,
        f: impl for<'m> Fn(&mut LocalStateReadTxn<'m>, C) -> fret_ui::CommandAvailability + 'static,
    ) where
        A: crate::TypedAction,
    {
        let captures = self.captures;
        app_render_on_action_availability::<A>(self.cx, move |action_cx| {
            let mut tx = LocalStateReadTxn::from_action(action_cx.model_read_context());
            f(&mut tx, captures.clone())
        });
    }
}

impl<'view, 'cx, 'a, T> AppUiActionLocal<'view, 'cx, 'a, T>
where
    T: Any,
{
    pub fn update<A>(self, update: impl Fn(&mut T) + 'static)
    where
        A: crate::TypedAction,
    {
        let local = self.local;
        self.cx.register_action_handler::<A>(move |action_cx| {
            local.update_action(action_cx.as_action(), |value| update(value))
        });
    }

    pub fn set<A>(self, value: T)
    where
        A: crate::TypedAction,
        T: Clone,
    {
        let local = self.local;
        self.cx.register_action_handler::<A>(move |action_cx| {
            local.set_action(action_cx.as_action(), value.clone())
        });
    }

    pub fn payload_update_if<A>(self, update: impl Fn(&mut T, A::Payload) -> bool + 'static)
    where
        A: crate::actions::TypedPayloadAction,
    {
        let local = self.local;
        self.cx
            .register_payload_action_handler::<A>(move |action_cx, payload| {
                local.update_action_if(action_cx.as_action(), |value| update(value, payload))
            });
    }
}

impl<'view, 'cx, 'a> AppUiActionLocal<'view, 'cx, 'a, bool> {
    pub fn toggle_bool<A>(self)
    where
        A: crate::TypedAction,
    {
        let local = self.local;
        self.cx.register_action_handler::<A>(move |action_cx| {
            local.update_action(action_cx.as_action(), |value| *value = !*value)
        });
    }
}

impl<'cx, 'a, T> AppRenderActionLocal<'cx, 'a, T>
where
    T: Any,
{
    pub fn update<A>(self, update: impl Fn(&mut T) + 'static)
    where
        A: crate::TypedAction,
    {
        let local = self.local;
        app_render_on_action::<A>(self.cx, move |action_cx| {
            local.update_action(action_cx.as_action(), |value| update(value))
        });
    }

    pub fn set<A>(self, value: T)
    where
        A: crate::TypedAction,
        T: Clone,
    {
        let local = self.local;
        app_render_on_action::<A>(self.cx, move |action_cx| {
            local.set_action(action_cx.as_action(), value.clone())
        });
    }

    pub fn payload_update_if<A>(self, update: impl Fn(&mut T, A::Payload) -> bool + 'static)
    where
        A: crate::actions::TypedPayloadAction,
    {
        let local = self.local;
        app_render_on_payload_action::<A>(self.cx, move |action_cx, payload| {
            local.update_action_if(action_cx.as_action(), |value| update(value, payload))
        });
    }
}

impl<'cx, 'a> AppRenderActionLocal<'cx, 'a, bool> {
    pub fn toggle_bool<A>(self)
    where
        A: crate::TypedAction,
    {
        let local = self.local;
        app_render_on_action::<A>(self.cx, move |action_cx| {
            local.update_action(action_cx.as_action(), |value| *value = !*value)
        });
    }
}

#[derive(Default)]
struct AppRenderActionHooksFrameSlot {
    frame_id: Option<fret_runtime::FrameId>,
}

struct AppRenderActionHooksOwner;

fn prepare_app_render_action_hooks(cx: &mut ElementContext<'_>) {
    let frame_id = cx.frame_id;
    let action_root = cx.root_id();
    let needs_reset = cx.root_state(AppRenderActionHooksFrameSlot::default, |slot| {
        if slot.frame_id == Some(frame_id) {
            return false;
        }
        slot.frame_id = Some(frame_id);
        true
    });
    if needs_reset {
        cx.action_clear_on_command_for_owner::<AppRenderActionHooksOwner>(action_root);
        cx.action_clear_on_command_availability_for_owner::<AppRenderActionHooksOwner>(action_root);
    }
}

fn app_render_on_action<A>(
    cx: &mut ElementContext<'_>,
    f: impl for<'action> Fn(&mut FocusActionCx<'action>) -> bool + 'static,
) where
    A: crate::TypedAction,
{
    prepare_app_render_action_hooks(cx);
    let action_root = cx.root_id();
    let action = A::action_id();
    cx.action_add_on_command_for_owner::<AppRenderActionHooksOwner>(
        action_root,
        Arc::new(move |action_cx, command| {
            if command != action {
                return false;
            }
            f(action_cx)
        }),
    );
}

fn app_render_on_action_notify<A>(
    cx: &mut ElementContext<'_>,
    f: impl for<'action> Fn(&mut FocusActionCx<'action>) -> bool + 'static,
) where
    A: crate::TypedAction,
{
    app_render_on_action::<A>(cx, move |action_cx| {
        let handled = f(action_cx);
        if handled {
            action_cx.request_redraw();
            action_cx.notify();
        }
        handled
    });
}

fn app_render_on_payload_action<A>(
    cx: &mut ElementContext<'_>,
    f: impl for<'action> Fn(&mut FocusActionCx<'action>, A::Payload) -> bool + 'static,
) where
    A: crate::actions::TypedPayloadAction,
{
    prepare_app_render_action_hooks(cx);
    let action_root = cx.root_id();
    let action = A::action_id();
    cx.action_add_on_command_for_owner::<AppRenderActionHooksOwner>(
        action_root,
        Arc::new(move |action_cx, command| {
            if command != action {
                return false;
            }
            let Some(payload_any) = action_cx.consume_pending_action_payload(&action) else {
                return false;
            };
            let Ok(payload) = payload_any.downcast::<A::Payload>() else {
                return false;
            };
            f(action_cx, *payload)
        }),
    );
}

fn app_render_on_action_availability<A>(
    cx: &mut ElementContext<'_>,
    f: impl for<'action> Fn(&CommandAvailabilityActionCx<'action>) -> fret_ui::CommandAvailability
    + 'static,
) where
    A: crate::TypedAction,
{
    prepare_app_render_action_hooks(cx);
    let action_root = cx.root_id();
    let action = A::action_id();
    cx.action_add_on_command_availability_for_command_for_owner::<AppRenderActionHooksOwner>(
        action_root,
        action.clone(),
        Arc::new(move |action_cx, command| {
            if command != action {
                return fret_ui::CommandAvailability::NotHandled;
            }
            f(action_cx)
        }),
    );
}

impl<'view, 'cx, 'a> AppUiActions<'view, 'cx, 'a> {
    /// Build a widget-local activation listener without reopening the raw `Arc<dyn Fn...>` seam.
    pub fn listen(self, f: impl for<'action> Fn(&mut ActionCx<'action>) + 'static) -> OnActivate {
        action_listener(f)
    }

    /// Bind a typed action handler against one `LocalState<T>` slot without repeating that handle
    /// on every helper family.
    pub fn local<T>(self, local: &LocalState<T>) -> AppUiActionLocal<'view, 'cx, 'a, T>
    where
        T: Any,
    {
        AppUiActionLocal {
            cx: self.cx,
            local: LocalState::clone(local),
        }
    }

    /// Coordinate shared model handles through a typed action-scoped capability.
    pub fn models<A>(self, f: impl for<'action> Fn(&mut ActionModelCx<'action>) -> bool + 'static)
    where
        A: crate::TypedAction,
    {
        self.cx.on_action_notify::<A>(move |action_cx| {
            let mut models = action_cx.model_context();
            f(&mut models)
        });
    }

    /// Register a typed action that builds a mutation input from app-local state and submits it.
    #[cfg(feature = "state-mutation")]
    pub fn mutation_submit<A, TIn, TOut>(
        self,
        handle: &fret_mutation::MutationHandle<TIn, TOut>,
        input: impl for<'m> Fn(&mut LocalStateTxn<'m>) -> Option<TIn> + 'static,
    ) where
        A: crate::TypedAction,
        TIn: Any + Send + Sync + 'static,
        TOut: Any + Send + Sync + 'static,
    {
        let handle = (*handle).clone();
        self.cx.register_action_handler::<A>(move |action_cx| {
            let input = {
                let mut tx = LocalStateTxn::from_action(action_cx.model_context());
                input(&mut tx)
            };
            let Some(input) = input else {
                return false;
            };
            handle.submit_action(action_cx.as_action(), input)
        });
    }

    /// Register a typed action that explicitly retries the last mutation input.
    #[cfg(feature = "state-mutation")]
    pub fn mutation_retry_last<A, TIn, TOut>(
        self,
        handle: &fret_mutation::MutationHandle<TIn, TOut>,
        before_retry: impl for<'m> Fn(&mut LocalStateTxn<'m>) -> bool + 'static,
    ) where
        A: crate::TypedAction,
        TIn: Any + Clone + Send + Sync + 'static,
        TOut: Any + Send + Sync + 'static,
    {
        let handle = (*handle).clone();
        self.cx.register_action_handler::<A>(move |action_cx| {
            let projected = {
                let mut tx = LocalStateTxn::from_action(action_cx.model_context());
                before_retry(&mut tx)
            };
            let retried = handle.retry_last_action(action_cx.as_action());
            if projected && !retried {
                action_cx.request_redraw();
                action_cx.notify();
            }
            retried || projected
        });
    }

    /// Coordinate shared model handles through a typed payload action.
    pub fn payload_models<A>(
        self,
        f: impl for<'action> Fn(&mut ActionModelCx<'action>, A::Payload) -> bool + 'static,
    ) where
        A: crate::actions::TypedPayloadAction,
    {
        self.cx
            .on_payload_action_notify::<A>(move |action_cx, payload| {
                let mut models = action_cx.model_context();
                f(&mut models, payload)
            });
    }

    /// Capture one or more local-state handles for a coordinated typed action.
    pub fn locals_with<C>(self, captures: C) -> AppUiLocalsWith<'view, 'cx, 'a, C::Owned>
    where
        C: LocalActionCapture,
    {
        AppUiLocalsWith {
            cx: self.cx,
            captures: captures.capture_owned(),
        }
    }

    /// Register a typed unit action against the capability-scoped action context.
    ///
    /// Capture only the typed `LocalState`, `Model`, `Entity`, or `Resource` handles the handler
    /// needs. Returning `true` requests a redraw and notifies the owning view.
    pub fn handle<A>(self, f: impl for<'action> Fn(&mut FocusActionCx<'action>) -> bool + 'static)
    where
        A: crate::TypedAction,
    {
        self.cx.on_action_notify::<A>(f);
    }

    /// Register an action whose callback owns its redraw and notification policy.
    ///
    /// This is reserved for composed operations, such as mutation helpers, that already notify
    /// when they change state. Ordinary handlers should use [`Self::handle`].
    #[doc(hidden)]
    pub fn handle_managed<A>(
        self,
        f: impl for<'action> Fn(&mut ActionCx<'action>) -> bool + 'static,
    ) where
        A: crate::TypedAction,
    {
        self.cx
            .register_action_handler::<A>(move |action_cx| f(action_cx.as_action()));
    }

    /// Register a typed payload action against the capability-scoped action context.
    ///
    /// Returning `true` requests a redraw and notifies the owning view.
    pub fn handle_payload<A>(
        self,
        f: impl for<'action> Fn(&mut FocusActionCx<'action>, A::Payload) -> bool + 'static,
    ) where
        A: crate::actions::TypedPayloadAction,
    {
        self.cx.on_payload_action_notify::<A>(f);
    }

    pub fn transient<A>(self, transient_key: u64)
    where
        A: crate::TypedAction,
    {
        self.cx.on_action_notify::<A>(move |action_cx| {
            action_cx.record_transient_event(transient_key);
            true
        });
    }

    pub fn availability<A>(
        self,
        f: impl for<'action> Fn(&CommandAvailabilityActionCx<'action>) -> fret_ui::CommandAvailability
        + 'static,
    ) where
        A: crate::TypedAction,
    {
        self.cx.register_action_availability_handler::<A>(f);
    }
}

impl<'cx, 'a> AppRenderActions<'cx, 'a> {
    /// Build a widget-local activation listener without reopening the raw `Arc<dyn Fn...>` seam.
    pub fn listen(self, f: impl for<'action> Fn(&mut ActionCx<'action>) + 'static) -> OnActivate {
        action_listener(f)
    }

    /// Bind a typed action handler against one `LocalState<T>` slot without repeating that handle
    /// on every helper family.
    pub fn local<T>(self, local: &LocalState<T>) -> AppRenderActionLocal<'cx, 'a, T>
    where
        T: Any,
    {
        AppRenderActionLocal {
            cx: self.cx,
            local: LocalState::clone(local),
        }
    }

    /// Coordinate shared model handles through a typed action-scoped capability.
    pub fn models<A>(self, f: impl for<'action> Fn(&mut ActionModelCx<'action>) -> bool + 'static)
    where
        A: crate::TypedAction,
    {
        app_render_on_action_notify::<A>(self.cx, move |action_cx| {
            let mut models = action_cx.model_context();
            f(&mut models)
        });
    }

    /// Coordinate shared model handles through a typed payload action.
    pub fn payload_models<A>(
        self,
        f: impl for<'action> Fn(&mut ActionModelCx<'action>, A::Payload) -> bool + 'static,
    ) where
        A: crate::actions::TypedPayloadAction,
    {
        app_render_on_payload_action::<A>(self.cx, move |action_cx, payload| {
            let handled = {
                let mut models = action_cx.model_context();
                f(&mut models, payload)
            };
            if handled {
                action_cx.request_redraw();
                action_cx.notify();
            }
            handled
        });
    }

    /// Capture one or more local-state handles for a coordinated typed action.
    pub fn locals_with<C>(self, captures: C) -> AppRenderLocalsWith<'cx, 'a, C::Owned>
    where
        C: LocalActionCapture,
    {
        AppRenderLocalsWith {
            cx: self.cx,
            captures: captures.capture_owned(),
        }
    }

    /// Register a typed unit action against the capability-scoped action context.
    ///
    /// Capture only the typed `LocalState`, `Model`, `Entity`, or `Resource` handles the handler
    /// needs. Returning `true` requests a redraw and notifies the owning view.
    pub fn handle<A>(self, f: impl for<'action> Fn(&mut FocusActionCx<'action>) -> bool + 'static)
    where
        A: crate::TypedAction,
    {
        app_render_on_action_notify::<A>(self.cx, f);
    }

    /// Register a typed payload action against the capability-scoped action context.
    ///
    /// Returning `true` requests a redraw and notifies the owning view.
    pub fn handle_payload<A>(
        self,
        f: impl for<'action> Fn(&mut FocusActionCx<'action>, A::Payload) -> bool + 'static,
    ) where
        A: crate::actions::TypedPayloadAction,
    {
        app_render_on_payload_action::<A>(self.cx, move |action_cx, payload| {
            let handled = f(action_cx, payload);
            if handled {
                action_cx.request_redraw();
                action_cx.notify();
            }
            handled
        });
    }

    pub fn transient<A>(self, transient_key: u64)
    where
        A: crate::TypedAction,
    {
        app_render_on_action_notify::<A>(self.cx, move |action_cx| {
            action_cx.record_transient_event(transient_key);
            true
        });
    }

    pub fn availability<A>(
        self,
        f: impl for<'action> Fn(&CommandAvailabilityActionCx<'action>) -> fret_ui::CommandAvailability
        + 'static,
    ) where
        A: crate::TypedAction,
    {
        app_render_on_action_availability::<A>(self.cx, f);
    }
}

/// Brings the grouped `actions()` namespace to extracted app-render helper functions.
pub trait AppRenderActionsExt<'a> {
    /// Discover grouped action helpers through `cx.actions()` rather than naming the carrier type
    /// directly.
    fn actions(&mut self) -> AppRenderActions<'_, 'a>;
}

impl<'a, Cx> AppRenderActionsExt<'a> for Cx
where
    Cx: RenderContextAccess<'a>,
{
    fn actions(&mut self) -> AppRenderActions<'_, 'a> {
        AppRenderActions {
            cx: self.elements(),
        }
    }
}
