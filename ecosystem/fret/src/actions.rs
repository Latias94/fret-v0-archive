//! Typed action authoring sugar for the `fret` golden path.
//!
//! Per ADR 0307, `ActionId` shares command identity so keymaps, menus, and typed dispatch use one
//! registry. Unit and payload marker types are both supported by the same dispatch path.
//!
//! Payload actions follow ADR 0312 and use a transient pending payload store keyed by
//! `(window, ActionId)`.

pub use fret_runtime::{ActionId, CommandId, TypedAction};
pub use fret_ui_kit::command::ElementCommandGatingExt;

use std::any::Any;

type OnAction =
    std::sync::Arc<dyn for<'a> Fn(&mut fret_ui::action::FocusActionCx<'a>) -> bool + 'static>;

type OnPayloadAction = std::sync::Arc<
    dyn for<'a> Fn(&mut fret_ui::action::FocusActionCx<'a>, Box<dyn Any + Send + Sync>) -> bool
        + 'static,
>;

type OnActionAvailability = std::sync::Arc<
    dyn for<'a> Fn(
            &fret_ui::action::CommandAvailabilityActionCx<'a>,
        ) -> fret_ui::CommandAvailability
        + 'static,
>;

fn resolve_action_availability(
    explicit: Option<fret_ui::CommandAvailability>,
    has_default_handler: bool,
) -> fret_ui::CommandAvailability {
    if let Some(explicit) = explicit
        && explicit != fret_ui::CommandAvailability::NotHandled
    {
        return explicit;
    }
    if has_default_handler {
        fret_ui::CommandAvailability::Available
    } else {
        fret_ui::CommandAvailability::NotHandled
    }
}

/// Typed payload action marker type.
///
/// Payload actions are pointer/programmatic-only:
/// - keymap/palette/menus remain unit-action surfaces (no payload schema changes),
/// - payload is stored transiently via the UI host (ADR 0312).
pub trait TypedPayloadAction: TypedAction {
    type Payload: Any + Send + Sync + 'static;
}

/// Minimal handler table that dispatches stable [`ActionId`]s through the existing command hooks.
///
/// `ActionId` shares `CommandId` identity, so this is implemented as a thin adapter over
/// `OnCommand` / `OnCommandAvailability`.
#[derive(Default)]
pub(crate) struct ActionHandlerTable {
    on_action: std::collections::HashMap<ActionId, OnAction>,
    on_payload_action: std::collections::HashMap<ActionId, OnPayloadAction>,
    on_action_availability: std::collections::HashMap<ActionId, OnActionAvailability>,
}

impl ActionHandlerTable {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn on<A: TypedAction>(
        mut self,
        f: impl for<'a> Fn(&mut fret_ui::action::FocusActionCx<'a>) -> bool + 'static,
    ) -> Self {
        self.on_action
            .insert(A::action_id(), std::sync::Arc::new(f));
        self
    }

    pub(crate) fn on_payload<A: TypedPayloadAction>(
        mut self,
        f: impl for<'a> Fn(&mut fret_ui::action::FocusActionCx<'a>, A::Payload) -> bool + 'static,
    ) -> Self {
        let action = A::action_id();
        self.on_payload_action.insert(
            action.clone(),
            std::sync::Arc::new(move |acx, payload_any| {
                let Ok(payload) = payload_any.downcast::<A::Payload>() else {
                    return false;
                };
                f(acx, *payload)
            }),
        );
        self
    }

    pub(crate) fn availability<A: TypedAction>(
        mut self,
        f: impl for<'a> Fn(
            &fret_ui::action::CommandAvailabilityActionCx<'a>,
        ) -> fret_ui::CommandAvailability
        + 'static,
    ) -> Self {
        self.on_action_availability
            .insert(A::action_id(), std::sync::Arc::new(f));
        self
    }

    pub(crate) fn build(
        self,
    ) -> (
        fret_ui::action::OnCommand,
        fret_ui::action::OnCommandAvailability,
    ) {
        let on_action = self.on_action;
        let on_payload_action = self.on_payload_action;
        let on_action_availability = self.on_action_availability;
        let default_available_actions: std::collections::HashSet<ActionId> =
            on_action.keys().cloned().collect();

        let on_command: fret_ui::action::OnCommand = std::sync::Arc::new(move |acx, command| {
            if let Some(payload_handler) = on_payload_action.get(&command) {
                let Some(payload) = acx.consume_pending_action_payload(&command) else {
                    return false;
                };
                return payload_handler(acx, payload);
            }
            let Some(handler) = on_action.get(&command) else {
                return false;
            };
            handler(acx)
        });

        let on_command_availability: fret_ui::action::OnCommandAvailability =
            std::sync::Arc::new(move |acx, command| {
                let explicit = on_action_availability
                    .get(&command)
                    .map(|handler| handler(acx));
                resolve_action_availability(explicit, default_available_actions.contains(&command))
            });

        (on_command, on_command_availability)
    }
}

#[cfg(test)]
mod action_handler_table_tests {
    use super::*;

    #[test]
    fn unit_action_handler_is_available_by_default() {
        assert_eq!(
            resolve_action_availability(None, true),
            fret_ui::CommandAvailability::Available
        );
    }

    #[test]
    fn explicit_action_availability_overrides_default_available_handler() {
        assert_eq!(
            resolve_action_availability(Some(fret_ui::CommandAvailability::Blocked), true),
            fret_ui::CommandAvailability::Blocked
        );
    }
}

/// Define typed unit actions with stable IDs.
///
/// This macro intentionally requires explicit action ID strings to keep the mapping predictable
/// for diagnostics and data-driven frontends.
///
/// Example:
///
/// ```rust,ignore
/// mod act {
///     fret::actions!(fret, [
///         EditorSave = "app.editor.save.v1",
///         WorkspaceTabClose = "workspace.tabs.close.v1",
///     ]);
/// }
///
/// // Works anywhere a `CommandId`/`ActionId` is expected:
/// shadcn::Button::new("Save").action(act::EditorSave);
/// ```
#[macro_export]
macro_rules! actions {
    ([ $( $name:ident = $id:literal ),+ $(,)? ]) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name;

            impl $name {
                pub const ID_STR: &'static str = $id;
            }

            impl $crate::TypedAction for $name {
                fn action_id() -> $crate::ActionId {
                    static ID: ::std::sync::OnceLock<$crate::ActionId> = ::std::sync::OnceLock::new();
                    ID.get_or_init(|| $crate::ActionId::from(Self::ID_STR)).clone()
                }
            }

            impl ::core::convert::From<$name> for $crate::CommandId {
                fn from(_: $name) -> $crate::CommandId {
                    <$name as $crate::TypedAction>::action_id()
                }
            }
        )+
    };

    ($fret:ident, [ $( $name:ident = $id:literal ),+ $(,)? ]) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name;

            impl $name {
                pub const ID_STR: &'static str = $id;
            }

            impl $fret::TypedAction for $name {
                fn action_id() -> $fret::ActionId {
                    static ID: ::std::sync::OnceLock<$fret::ActionId> = ::std::sync::OnceLock::new();
                    ID.get_or_init(|| $fret::ActionId::from(Self::ID_STR)).clone()
                }
            }

            impl ::core::convert::From<$name> for $fret::CommandId {
                fn from(_: $name) -> $fret::CommandId {
                    <$name as $fret::TypedAction>::action_id()
                }
            }
        )+
    };
}

/// Define typed payload actions with stable IDs.
///
/// This macro is intentionally additive: it does not change `actions!` and keeps explicit stable
/// IDs to avoid refactor drift.
///
/// Example:
///
/// ```rust,ignore
/// mod act {
///     fret::payload_actions!([
///         TodoRemove(u64) = "todo.remove.v2",
///     ]);
/// }
///
/// // Bind in UI:
/// shadcn::Button::new("Remove").action(act::TodoRemove).into_element(cx);
///
/// // Provide payload before dispatch:
/// host.record_pending_action_payload(acx, &act::TodoRemove::action_id(), Box::new(42u64));
/// ```
#[macro_export]
macro_rules! payload_actions {
    ([ $( $name:ident ( $payload:ty ) = $id:literal ),+ $(,)? ]) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name;

            impl $name {
                pub const ID_STR: &'static str = $id;
            }

            impl $crate::TypedAction for $name {
                fn action_id() -> $crate::ActionId {
                    static ID: ::std::sync::OnceLock<$crate::ActionId> = ::std::sync::OnceLock::new();
                    ID.get_or_init(|| $crate::ActionId::from(Self::ID_STR)).clone()
                }
            }

            impl $crate::actions::TypedPayloadAction for $name {
                type Payload = $payload;
            }

            impl ::core::convert::From<$name> for $crate::CommandId {
                fn from(_: $name) -> $crate::CommandId {
                    <$name as $crate::TypedAction>::action_id()
                }
            }
        )+
    };

    ($fret:ident, [ $( $name:ident ( $payload:ty ) = $id:literal ),+ $(,)? ]) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
            pub struct $name;

            impl $name {
                pub const ID_STR: &'static str = $id;
            }

            impl $fret::TypedAction for $name {
                fn action_id() -> $fret::ActionId {
                    static ID: ::std::sync::OnceLock<$fret::ActionId> = ::std::sync::OnceLock::new();
                    ID.get_or_init(|| $fret::ActionId::from(Self::ID_STR)).clone()
                }
            }

            impl $fret::actions::TypedPayloadAction for $name {
                type Payload = $payload;
            }

            impl ::core::convert::From<$name> for $fret::CommandId {
                fn from(_: $name) -> $fret::CommandId {
                    <$name as $fret::TypedAction>::action_id()
                }
            }
        )+
    };
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use fret_core::AppWindowId;
    use fret_ui::UiTree;

    mod act {
        crate::actions!([
            EditorSave = "app.editor.save.v1",
            WorkspaceTabClose = "workspace.tabs.close.v1",
        ]);

        crate::payload_actions!([TodoRemove(u64) = "todo.remove.v2"]);
    }

    #[test]
    fn typed_actions_convert_to_command_id() {
        let save: crate::CommandId = act::EditorSave.into();
        assert_eq!(save.as_str(), "app.editor.save.v1");

        let close: crate::CommandId = act::WorkspaceTabClose.into();
        assert_eq!(close.as_str(), "workspace.tabs.close.v1");

        let remove: crate::CommandId = act::TodoRemove.into();
        assert_eq!(remove.as_str(), "todo.remove.v2");
    }

    #[test]
    fn payload_actions_consume_pending_payload_when_dispatched() {
        let called_with = Arc::new(Mutex::new(Vec::<u64>::new()));
        let called_with_for_handler = called_with.clone();

        let handlers = crate::actions::ActionHandlerTable::new().on_payload::<act::TodoRemove>(
            move |_acx, id| {
                called_with_for_handler.lock().unwrap().push(id);
                true
            },
        );

        let (on_command, _on_avail) = handlers.build();

        let mut app = fret_runtime::Application::new();
        let mut ui = UiTree::new();
        let window = AppWindowId::default();
        let target = fret_ui::GlobalElementId(1);
        ui.set_window(window);
        let action_id = <act::TodoRemove as crate::TypedAction>::action_id();

        ui.invoke_action(&mut app, window, target, |cx| {
            assert!(cx.record_pending_action_payload(&action_id, Box::new(42u64)));
        });
        let handled = ui.invoke_focus_action(&mut app, window, target, |cx| {
            on_command(cx, action_id.clone())
        });

        assert!(handled);
        assert_eq!(&*called_with.lock().unwrap(), &[42u64]);
    }
}
