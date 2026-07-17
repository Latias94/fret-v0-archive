use std::any::{Any, TypeId};
use std::sync::Arc;

use fret_runtime::entity::{EntityError, WeakEntity};
use fret_runtime::resource::{ResourceError, ScopeId};
use fret_runtime::{
    Application, CommandId, Entity, FrameId, Model, Resource, TimerToken, WeakModel,
};

use super::{ActionModelReadCx, FocusActionCx};

pub type OnCommand = Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, CommandId) -> bool + 'static>;

#[derive(Default)]
pub(crate) struct CommandActionHooks {
    pub on_command: Option<OnCommand>,
}

#[derive(Clone)]
pub(crate) struct ActionRouteAvailabilityHook {
    pub handler: OnCommandAvailability,
    pub interest: CommandAvailabilityInterest,
}

#[derive(Clone)]
pub(crate) struct ActionRouteOwnerHooks {
    pub owner: TypeId,
    pub on_command: Option<OnCommand>,
    pub on_command_availability: Vec<ActionRouteAvailabilityHook>,
}

/// Owner-scoped action route hooks.
///
/// This lane is separate from the legacy generic command hook slot so app-facing typed action
/// surfaces can coexist on the same element without overwriting one another.
#[derive(Default, Clone)]
pub(crate) struct ActionRouteHooks {
    owners: Vec<ActionRouteOwnerHooks>,
}

impl ActionRouteHooks {
    fn owner_mut(&mut self, owner: TypeId) -> &mut ActionRouteOwnerHooks {
        if let Some(index) = self.owners.iter().position(|hooks| hooks.owner == owner) {
            return &mut self.owners[index];
        }
        self.owners.push(ActionRouteOwnerHooks {
            owner,
            on_command: None,
            on_command_availability: Vec::new(),
        });
        self.owners
            .last_mut()
            .expect("action route owner slot must exist after insertion")
    }

    pub(crate) fn set_on_command(&mut self, owner: TypeId, handler: OnCommand) {
        self.owner_mut(owner).on_command = Some(handler);
    }

    pub(crate) fn add_on_command(&mut self, owner: TypeId, handler: OnCommand) {
        let hooks = self.owner_mut(owner);
        hooks.on_command = match hooks.on_command.clone() {
            None => Some(handler),
            Some(prev) => {
                let next = handler.clone();
                Some(Arc::new(move |cx, command| {
                    prev(cx, command.clone()) || next(cx, command)
                }))
            }
        };
    }

    pub(crate) fn clear_on_command(&mut self, owner: TypeId) {
        self.owner_mut(owner).on_command = None;
    }

    pub(crate) fn on_command_handlers(&self) -> Vec<OnCommand> {
        self.owners
            .iter()
            .filter_map(|hooks| hooks.on_command.clone())
            .collect()
    }

    pub(crate) fn set_on_command_availability(
        &mut self,
        owner: TypeId,
        handler: OnCommandAvailability,
    ) {
        self.set_on_command_availability_with_interest(
            owner,
            handler,
            CommandAvailabilityInterest::All,
        );
    }

    pub(crate) fn set_on_command_availability_for_command(
        &mut self,
        owner: TypeId,
        command: CommandId,
        handler: OnCommandAvailability,
    ) {
        self.set_on_command_availability_with_interest(
            owner,
            handler,
            CommandAvailabilityInterest::commands([command]),
        );
    }

    fn set_on_command_availability_with_interest(
        &mut self,
        owner: TypeId,
        handler: OnCommandAvailability,
        interest: CommandAvailabilityInterest,
    ) {
        let hooks = self.owner_mut(owner);
        hooks.on_command_availability = vec![ActionRouteAvailabilityHook { handler, interest }];
    }

    pub(crate) fn add_on_command_availability(
        &mut self,
        owner: TypeId,
        handler: OnCommandAvailability,
    ) {
        self.add_on_command_availability_with_interest(
            owner,
            handler,
            CommandAvailabilityInterest::All,
        );
    }

    pub(crate) fn add_on_command_availability_for_command(
        &mut self,
        owner: TypeId,
        command: CommandId,
        handler: OnCommandAvailability,
    ) {
        self.add_on_command_availability_with_interest(
            owner,
            handler,
            CommandAvailabilityInterest::commands([command]),
        );
    }

    fn add_on_command_availability_with_interest(
        &mut self,
        owner: TypeId,
        handler: OnCommandAvailability,
        interest: CommandAvailabilityInterest,
    ) {
        let hooks = self.owner_mut(owner);
        hooks
            .on_command_availability
            .push(ActionRouteAvailabilityHook { handler, interest });
    }

    pub(crate) fn clear_on_command_availability(&mut self, owner: TypeId) {
        self.owner_mut(owner).on_command_availability.clear();
    }

    pub(crate) fn on_command_availability_handlers_for(
        &self,
        command: &CommandId,
    ) -> Vec<OnCommandAvailability> {
        self.owners
            .iter()
            .flat_map(|hooks| hooks.on_command_availability.iter())
            .filter(|hook| hook.interest.matches(command))
            .map(|hook| hook.handler.clone())
            .collect()
    }

    pub(crate) fn command_availability_interest(&self) -> CommandAvailabilityInterest {
        self.owners
            .iter()
            .flat_map(|hooks| hooks.on_command_availability.iter())
            .fold(CommandAvailabilityInterest::None, |acc, hook| {
                acc.union(hook.interest.clone())
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CommandAvailabilityInterest {
    None,
    All,
    Commands(Vec<CommandId>),
}

impl CommandAvailabilityInterest {
    pub(crate) fn commands(commands: impl IntoIterator<Item = CommandId>) -> Self {
        let mut commands = commands.into_iter().collect::<Vec<_>>();
        commands.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        commands.dedup_by(|a, b| a.as_str() == b.as_str());
        if commands.is_empty() {
            Self::None
        } else {
            Self::Commands(commands)
        }
    }

    pub(crate) fn union(self, other: Self) -> Self {
        match (self, other) {
            (Self::All, _) | (_, Self::All) => Self::All,
            (Self::None, rhs) => rhs,
            (lhs, Self::None) => lhs,
            (Self::Commands(mut lhs), Self::Commands(rhs)) => {
                lhs.extend(rhs);
                lhs.sort_by(|a, b| a.as_str().cmp(b.as_str()));
                lhs.dedup_by(|a, b| a.as_str() == b.as_str());
                Self::Commands(lhs)
            }
        }
    }

    fn matches(&self, command: &CommandId) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::Commands(commands) => commands.iter().any(|id| id == command),
        }
    }
}

/// Read-only capabilities available while computing command availability.
///
/// Availability is a pure query: this context deliberately exposes no mutation, effects, focus,
/// timers, drag state, or raw application access.
pub struct CommandAvailabilityActionCx<'a> {
    app: &'a Application,
    window: fret_core::AppWindowId,
    target: crate::GlobalElementId,
    node: fret_core::NodeId,
    focus: Option<fret_core::NodeId>,
    focus_in_subtree: bool,
    input_ctx: fret_runtime::InputContext,
}

impl<'a> CommandAvailabilityActionCx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        app: &'a Application,
        window: fret_core::AppWindowId,
        target: crate::GlobalElementId,
        node: fret_core::NodeId,
        focus: Option<fret_core::NodeId>,
        focus_in_subtree: bool,
        input_ctx: fret_runtime::InputContext,
    ) -> Self {
        Self {
            app,
            window,
            target,
            node,
            focus,
            focus_in_subtree,
            input_ctx,
        }
    }

    pub fn window(&self) -> fret_core::AppWindowId {
        self.window
    }

    pub fn target(&self) -> crate::GlobalElementId {
        self.target
    }

    pub fn node(&self) -> fret_core::NodeId {
        self.node
    }

    pub fn focus(&self) -> Option<fret_core::NodeId> {
        self.focus
    }

    pub fn focus_in_subtree(&self) -> bool {
        self.focus_in_subtree
    }

    pub fn input_context(&self) -> &fret_runtime::InputContext {
        &self.input_ctx
    }

    pub fn read_entity<T: Any, R>(
        &self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        entity.read(self.app, read)
    }

    pub fn read_weak_entity<T: Any, R>(
        &self,
        entity: &WeakEntity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, EntityError> {
        let Some(entity) = entity.upgrade() else {
            return Ok(None);
        };
        entity.read(self.app, read).map(Some)
    }

    pub fn read_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        self.app.read_resource(scope, resource, read)
    }

    pub fn read_optional_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ResourceError> {
        self.app.read_optional_resource(scope, resource, read)
    }

    #[doc(hidden)]
    pub fn model_read_context(&self) -> ActionModelReadCx<'_> {
        ActionModelReadCx::new(self.app)
    }

    #[doc(hidden)]
    pub fn read_model<T: Any, R>(&self, model: &Model<T>, read: impl FnOnce(&T) -> R) -> Option<R> {
        self.app.models().read(model, read).ok()
    }

    #[doc(hidden)]
    pub fn read_weak_model<T: Any, R>(
        &self,
        model: &WeakModel<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Option<R> {
        let model = model.upgrade()?;
        self.app.models().read(&model, read).ok()
    }
}

pub type OnCommandAvailability = Arc<
    dyn for<'a> Fn(
            &CommandAvailabilityActionCx<'a>,
            CommandId,
        ) -> crate::widget::CommandAvailability
        + 'static,
>;

#[derive(Default)]
pub(crate) struct CommandAvailabilityActionHooks {
    pub on_command_availability: Option<OnCommandAvailability>,
}

pub type OnTimer = Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, TimerToken) -> bool + 'static>;

#[derive(Default)]
pub(crate) struct TimerActionHooks {
    pub on_timer: Option<OnTimer>,
    pub on_timer_frame: Option<FrameId>,
}
