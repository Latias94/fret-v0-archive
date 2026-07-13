use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};

use fret_core::AppWindowId;

use crate::CommandId;
use crate::census::{
    CarrierId, CarrierLedger, Census, CodeCarrierKind, CodeLease, EpochCensusError,
};
use crate::code_epoch::{CodeEpoch, CodeEpochError};
use crate::code_registry::{CodeEntry, TakeCodeError};
use crate::commands::OriginatedCommand;
use crate::effect::{Effect, OriginatedEffect};
use crate::entity::{Entity, EntityError, EntityId, EntityStore, RejectedEntity, RemovedEntity};
use crate::extension::{ExtensionLedger, ExtensionRestartReason};
use crate::handler::{
    HandlerCx, HandlerError, HandlerFn, HandlerId, HandlerRegistry, HandlerRoute, HandlerTarget,
};
use crate::origin_queue::{OriginDrain, RejectedOrigin};
use crate::owner::{CodeOrigin, OwnerArena, OwnerError, OwnerId, OwnerKind, OwnerState, RuntimeId};
use crate::resource::{
    RemovedResource, ResourceDependency, ResourceDependencyGraph, ResourceError,
    ResourceObservationState, ResourceStore, ScopeArena, ScopeId,
};
use crate::restart::{RuntimeEntryError, RuntimeGate, RuntimeRestartReason, UserDispatchError};

#[derive(Default)]
struct ChangedEntities {
    ordered: Vec<EntityId>,
    present: HashSet<EntityId>,
}

#[derive(Default)]
struct RemovedOwnerEntries {
    handlers: Vec<CodeEntry<HandlerFn, HandlerRoute>>,
    resources: Vec<RemovedResource>,
}

impl ChangedEntities {
    fn mark(&mut self, entity: EntityId) {
        if self.present.insert(entity) {
            self.ordered.push(entity);
        }
    }

    fn take(&mut self, entities: &EntityStore) -> Vec<EntityId> {
        self.present.clear();
        std::mem::take(&mut self.ordered)
            .into_iter()
            .filter(|entity| entities.is_live(*entity))
            .collect()
    }
}

/// The sole vNext owner for portable application and runtime state.
pub struct Application {
    inner: Rc<RuntimeInner>,
}

pub(crate) struct RuntimeInner {
    self_weak: Weak<RuntimeInner>,
    epoch: Cell<CodeEpoch>,
    root_owner: OwnerId,
    owners: RefCell<OwnerArena>,
    census: Rc<RefCell<CarrierLedger>>,
    pub(crate) resource_scopes: RefCell<ScopeArena>,
    pub(crate) resources: RefCell<ResourceStore>,
    pub(crate) resource_dependencies: RefCell<ResourceDependencyGraph>,
    pub(crate) extensions: RefCell<ExtensionLedger>,
    handlers: RefCell<HandlerRegistry>,
    entities: RefCell<EntityStore>,
    changed_entities: RefCell<ChangedEntities>,
    commands: RefCell<Vec<OriginatedCommand>>,
    effects: RefCell<Vec<OriginatedEffect>>,
    pending_owner_reaps: RefCell<Vec<OwnerId>>,
    runtime_gate: RefCell<RuntimeGate>,
}

pub(crate) struct ExtensionCloseGuard {
    runtime: Rc<RuntimeInner>,
    opening_owners: Vec<OwnerId>,
    armed: bool,
}

impl ExtensionCloseGuard {
    fn begin(
        runtime: Rc<RuntimeInner>,
        opening_owners: Vec<OwnerId>,
    ) -> Result<Self, RuntimeEntryError> {
        runtime.begin_extension_close()?;
        Ok(Self {
            runtime,
            opening_owners,
            armed: true,
        })
    }

    pub(crate) fn finish(mut self) {
        self.runtime.finish_extension_close();
        self.armed = false;
    }
}

impl Drop for ExtensionCloseGuard {
    fn drop(&mut self) {
        if self.armed {
            for owner in &self.opening_owners {
                self.runtime.poison_owner(*owner);
            }
            self.runtime
                .request_restart(ExtensionRestartReason::CommitPanic);
        }
    }
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    pub fn new() -> Self {
        let epoch = CodeEpoch::initial();
        let runtime = RuntimeId::allocate();
        let owners = OwnerArena::new(runtime, epoch);
        let root_owner = owners.root();
        Self {
            inner: Rc::new_cyclic(|self_weak| RuntimeInner {
                self_weak: self_weak.clone(),
                epoch: Cell::new(epoch),
                root_owner,
                owners: RefCell::new(owners),
                census: Rc::new(RefCell::new(CarrierLedger::default())),
                resource_scopes: RefCell::new(ScopeArena::new(runtime, root_owner)),
                resources: RefCell::new(ResourceStore::new(runtime, epoch)),
                resource_dependencies: RefCell::new(ResourceDependencyGraph::default()),
                extensions: RefCell::new(ExtensionLedger::default()),
                handlers: RefCell::new(HandlerRegistry::default()),
                entities: RefCell::new(EntityStore::new(runtime)),
                changed_entities: RefCell::new(ChangedEntities::default()),
                commands: RefCell::new(Vec::new()),
                effects: RefCell::new(Vec::new()),
                pending_owner_reaps: RefCell::new(Vec::new()),
                runtime_gate: RefCell::new(RuntimeGate::Open),
            }),
        }
    }

    pub fn owner(&self) -> OwnerId {
        self.inner.root_owner
    }

    pub fn code_epoch(&self) -> CodeEpoch {
        self.inner.epoch.get()
    }

    pub fn origin(&self) -> CodeOrigin {
        CodeOrigin::new(self.owner(), self.code_epoch())
    }

    /// Returns whether user code and typed-state entry points may still run.
    pub fn user_dispatch_open(&self) -> bool {
        matches!(*self.inner.runtime_gate.borrow(), RuntimeGate::Open)
    }

    /// Returns the first failure that made supervised restart mandatory.
    pub fn restart_reason(&self) -> Option<RuntimeRestartReason> {
        match &*self.inner.runtime_gate.borrow() {
            RuntimeGate::RestartPending(reason) => Some(reason.clone()),
            RuntimeGate::Open | RuntimeGate::ExtensionClosing => None,
        }
    }

    pub(crate) fn require_user_dispatch_open(&self) -> Result<(), RuntimeEntryError> {
        self.inner.require_user_dispatch_open()
    }

    pub(crate) fn validate_origin(&self, origin: CodeOrigin) -> Result<(), OwnerError> {
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())
    }

    pub(crate) fn begin_extension_close_guard(
        &self,
        opening_owners: Vec<OwnerId>,
    ) -> Result<ExtensionCloseGuard, RuntimeEntryError> {
        ExtensionCloseGuard::begin(self.inner.clone(), opening_owners)
    }

    pub(crate) fn first_executing_owner_outside(
        &self,
        excluded_roots: &[OwnerId],
    ) -> Result<Option<OwnerId>, OwnerError> {
        let owners = self.inner.owners.borrow();
        let all = owners.subtree_postorder(self.owner())?;
        let excluded: HashSet<_> = owners
            .subtrees_postorder(excluded_roots)?
            .into_iter()
            .collect();
        drop(owners);
        let candidates = all
            .into_iter()
            .filter(|owner| !excluded.contains(owner))
            .collect::<Vec<_>>();
        Ok(self
            .inner
            .census
            .borrow()
            .first_executing_owner(&candidates))
    }

    pub(crate) fn create_owner_internal(
        &mut self,
        kind: OwnerKind,
        parent: Option<OwnerId>,
    ) -> Result<OwnerId, OwnerError> {
        self.inner
            .owners
            .borrow_mut()
            .create(kind, parent, self.code_epoch())
    }

    pub(crate) fn owner_origin(&self, owner: OwnerId) -> Result<CodeOrigin, OwnerError> {
        self.inner.owners.borrow().origin(owner)
    }

    pub fn owner_kind(&self, owner: OwnerId) -> Result<OwnerKind, OwnerError> {
        self.inner.owners.borrow().kind(owner)
    }

    pub fn owner_state(&self, owner: OwnerId) -> Result<OwnerState, OwnerError> {
        self.inner.owners.borrow().state(owner)
    }

    pub(crate) fn begin_owner_close_internal(&mut self, owner: OwnerId) -> Result<(), OwnerError> {
        self.inner.owners.borrow_mut().begin_close_subtree(owner)?;
        Ok(())
    }

    fn preflight_owner_teardown(
        &self,
        owner: OwnerId,
        owners: &[OwnerId],
    ) -> Result<(), OwnerError> {
        let handler_carriers = self
            .inner
            .handlers
            .borrow()
            .carrier_ids_for_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let resource_carriers = self
            .inner
            .resources
            .borrow()
            .carrier_ids_for_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let removable: HashSet<_> = handler_carriers
            .into_iter()
            .chain(resource_carriers)
            .collect();
        if let Some(owner) = self
            .inner
            .census
            .borrow()
            .first_unlisted_owner_carrier(owners, &removable)
        {
            return Err(OwnerError::ActiveCarriers { owner });
        }
        Ok(())
    }

    pub(crate) fn preflight_owner_close(&self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self
            .inner
            .owners
            .borrow()
            .closing_subtree_postorder(owner)?;
        self.preflight_owner_teardown(owner, &owners)
    }

    fn teardown_owner_entries(&self, owner: OwnerId, owners: &[OwnerId]) -> Result<(), OwnerError> {
        let handlers = self
            .inner
            .handlers
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        let resources = self
            .inner
            .resources
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode { owner })?;
        self.inner
            .invalidate_resource_dependencies_for_slots(resources.iter().map(|entry| entry.slot));
        self.inner
            .drop_owner_entries_in_order(owners, handlers, resources);
        Ok(())
    }

    pub(crate) fn finish_owner_close_internal(&mut self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self
            .inner
            .owners
            .borrow()
            .closing_subtree_postorder(owner)?;
        self.preflight_owner_teardown(owner, &owners)?;
        self.teardown_owner_entries(owner, &owners)?;
        {
            let census = self.inner.census.borrow();
            for candidate in &owners {
                if census.has_owner(*candidate) {
                    return Err(OwnerError::ActiveCarriers { owner: *candidate });
                }
            }
        }
        self.inner.owners.borrow_mut().finish_close_order(&owners)
    }

    pub fn begin_frame(
        &self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<CodeLease, UserDispatchError> {
        self.reject_extension_origin(origin)?;
        self.enter_user_code(origin, CodeCarrierKind::FrameLocal, label)
    }

    pub(crate) fn enter_user_code(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> Result<CodeLease, UserDispatchError> {
        self.require_user_dispatch_open()?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        Ok(self.inner.register_static_code(origin, kind, label))
    }

    pub fn census(&self) -> Census<'_> {
        Census::new(&self.inner.census)
    }

    pub fn check_epoch_empty(&self, epoch: CodeEpoch) -> Result<(), EpochCensusError> {
        EpochCensusError::from_ledger(epoch, &self.inner.census.borrow()).map_or(Ok(()), Err)
    }

    // U10 will replace this proof seam with a single-use patch transaction capability.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn advance_code_epoch_after_zero(&mut self) -> Result<CodeEpoch, EpochAdvanceError> {
        let current = self.code_epoch();
        self.check_epoch_empty(current)?;
        if !self.inner.resources.borrow().can_advance_epoch(current) {
            return Err(EpochAdvanceError::TypedResourcesLive { epoch: current });
        }
        if !self.inner.resource_dependencies.borrow().is_empty() {
            return Err(EpochAdvanceError::ResourceDependenciesLive { epoch: current });
        }
        self.inner
            .owners
            .borrow()
            .validate_kernel_epoch_rebase(current)?;
        let next = current.checked_next()?;

        self.inner
            .resources
            .borrow_mut()
            .advance_epoch(current, next);
        self.inner
            .owners
            .borrow_mut()
            .rebase_kernel_epoch(current, next);
        self.inner.epoch.set(next);
        Ok(next)
    }

    pub fn new_entity<T: 'static>(
        &mut self,
        value: T,
    ) -> Result<Entity<T>, Box<RejectedEntity<T>>> {
        if let Err(error) = self.require_user_dispatch_open() {
            return Err(Box::new(RejectedEntity::new(error.into(), value)));
        }
        let owner = match self.inner.owners.borrow_mut().create(
            OwnerKind::Entity,
            Some(self.owner()),
            self.code_epoch(),
        ) {
            Ok(owner) => owner,
            Err(error) => return Err(Box::new(RejectedEntity::new(error.into(), value))),
        };
        let origin = CodeOrigin::new(owner, self.code_epoch());
        let carrier = self.inner.register_static_carrier(
            origin,
            CodeCarrierKind::TypedState,
            std::any::type_name::<T>(),
        );
        let entity = self
            .inner
            .entities
            .borrow_mut()
            .insert(value, origin, carrier);
        Ok(Entity::new(Rc::downgrade(&self.inner), entity))
    }

    pub fn take_changed_entities(&mut self) -> Vec<EntityId> {
        self.inner
            .changed_entities
            .borrow_mut()
            .take(&self.inner.entities.borrow())
    }

    pub fn entity_origin(&self, entity: EntityId) -> Result<CodeOrigin, EntityError> {
        self.inner.entity_origin(entity)
    }

    pub fn register_handler(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>) + 'static,
    ) -> Result<HandlerId, HandlerError> {
        if self.owner_kind(origin.owner())? == OwnerKind::Extension {
            return Err(HandlerError::ExtensionCapabilityRequired);
        }
        self.register_handler_from(origin, route, handler)
    }

    pub(crate) fn register_handler_from(
        &mut self,
        origin: CodeOrigin,
        route: HandlerRoute,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>) + 'static,
    ) -> Result<HandlerId, HandlerError> {
        self.require_user_dispatch_open()?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        self.inner.validate_handler_target(route.target())?;

        let carrier =
            self.inner
                .register_static_carrier(origin, CodeCarrierKind::CodeRegistry, "handler");
        let slot =
            self.inner
                .handlers
                .borrow_mut()
                .insert(Box::new(handler), origin, route, carrier);
        Ok(HandlerId::new(origin, slot))
    }

    pub fn invoke_handler(
        &mut self,
        handler: HandlerId,
        route: HandlerRoute,
    ) -> Result<(), HandlerError> {
        self.require_user_dispatch_open()?;
        let origin = handler.origin();
        self.inner.validate_handler_origin(handler)?;

        let mut entry = self
            .inner
            .handlers
            .borrow_mut()
            .take(handler.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => HandlerError::Stale { handler },
                TakeCodeError::Busy => HandlerError::Busy,
            })?;
        if entry.origin != origin {
            self.inner.restore_handler(handler, entry)?;
            return Err(HandlerError::Stale { handler });
        }
        if entry.metadata.category() != route.category() {
            self.inner.restore_handler(handler, entry)?;
            return Err(HandlerError::CategoryMismatch);
        }
        if entry.metadata.target() != route.target() {
            self.inner.restore_handler(handler, entry)?;
            return Err(HandlerError::TargetMismatch);
        }
        if let Err(error) = self.inner.validate_handler_target(route.target()) {
            self.inner.restore_handler(handler, entry)?;
            return Err(error);
        }

        let active = self.inner.register_static_code(
            origin,
            CodeCarrierKind::ActiveExecution,
            "handler invocation",
        );
        let result = catch_unwind(AssertUnwindSafe(|| {
            let _active = active;
            let mut cx = HandlerCx::new(self);
            (entry.value)(&mut cx);
        }));
        let restored = catch_unwind(AssertUnwindSafe(|| {
            self.inner.restore_handler(handler, entry)
        }));
        match (result, restored) {
            (Ok(()), Ok(result)) => result,
            (Ok(()), Err(panic)) => resume_unwind(panic),
            (Err(panic), Ok(_)) => resume_unwind(panic),
            (Err(panic), Err(cleanup_panic)) => {
                // Preserve the callback panic as the primary failure. Dropping an arbitrary
                // secondary panic payload could itself panic and abort the process.
                std::mem::forget(cleanup_panic);
                resume_unwind(panic)
            }
        }
    }

    pub fn unregister_handler(&mut self, handler: HandlerId) -> Result<(), HandlerError> {
        self.require_user_dispatch_open()?;
        self.inner.validate_handler_origin(handler)?;
        if self.owner_kind(handler.origin().owner())? == OwnerKind::Extension {
            return Err(HandlerError::ExtensionCapabilityRequired);
        }
        self.unregister_handler_from(handler)?;
        Ok(())
    }

    pub(crate) fn unregister_handler_from(
        &mut self,
        handler: HandlerId,
    ) -> Result<(), HandlerError> {
        self.inner.validate_handler_origin(handler)?;
        let entry = self
            .inner
            .handlers
            .borrow_mut()
            .remove(handler.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => HandlerError::Stale { handler },
                TakeCodeError::Busy => HandlerError::Busy,
            })?;
        if entry.origin != handler.origin() {
            self.inner.discard_unrestorable_handler(handler, entry);
            return Err(HandlerError::Stale { handler });
        }
        self.inner.drop_handler_entries(std::iter::once(entry));
        Ok(())
    }

    pub fn enqueue_command(
        &mut self,
        origin: CodeOrigin,
        window: Option<AppWindowId>,
        command: CommandId,
    ) -> Result<(), UserDispatchError> {
        self.require_user_dispatch_open()?;
        self.reject_extension_origin(origin)?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        let lease = self.inner.register_static_code(
            origin,
            CodeCarrierKind::OriginQueue,
            "command queue entry",
        );
        self.inner
            .commands
            .borrow_mut()
            .push(OriginatedCommand::new(origin, window, command, lease));
        Ok(())
    }

    pub fn take_commands(&mut self) -> OriginDrain<OriginatedCommand> {
        let commands = self.inner.commands.take();
        self.inner
            .drain_originated(commands, |command| command.origin())
    }

    pub fn emit_effect(
        &mut self,
        origin: CodeOrigin,
        effect: Effect,
    ) -> Result<(), UserDispatchError> {
        self.require_user_dispatch_open()?;
        self.reject_extension_origin(origin)?;
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        let lease = self.inner.register_static_code(
            origin,
            CodeCarrierKind::OriginQueue,
            "effect queue entry",
        );
        self.inner
            .effects
            .borrow_mut()
            .push(OriginatedEffect::new(origin, effect, lease));
        Ok(())
    }

    pub fn take_effects(&mut self) -> OriginDrain<OriginatedEffect> {
        let effects = self.inner.effects.take();
        self.inner
            .drain_originated(effects, |effect| effect.origin())
    }

    pub(crate) fn runtime(&self) -> &Rc<RuntimeInner> {
        &self.inner
    }

    fn reject_extension_origin(&self, origin: CodeOrigin) -> Result<(), OwnerError> {
        if self.owner_kind(origin.owner())? == OwnerKind::Extension {
            Err(OwnerError::ExtensionCapabilityRequired {
                owner: origin.owner(),
            })
        } else {
            Ok(())
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, thiserror::Error)]
pub(crate) enum EpochAdvanceError {
    #[error(transparent)]
    Census(#[from] EpochCensusError),
    #[error(transparent)]
    Epoch(#[from] CodeEpochError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error("code epoch {epoch:?} still has typed Resource slots")]
    TypedResourcesLive { epoch: CodeEpoch },
    #[error("code epoch {epoch:?} still has committed Resource dependencies")]
    ResourceDependenciesLive { epoch: CodeEpoch },
}

impl RuntimeInner {
    pub(crate) fn require_user_dispatch_open(&self) -> Result<(), RuntimeEntryError> {
        match &*self.runtime_gate.borrow() {
            RuntimeGate::Open => Ok(()),
            RuntimeGate::ExtensionClosing => Err(RuntimeEntryError::ExtensionClosing),
            RuntimeGate::RestartPending(reason) => Err(RuntimeEntryError::RestartPending {
                reason: reason.clone(),
            }),
        }
    }

    pub(crate) fn begin_extension_close(&self) -> Result<(), RuntimeEntryError> {
        let mut gate = self.runtime_gate.borrow_mut();
        match &*gate {
            RuntimeGate::Open => {
                *gate = RuntimeGate::ExtensionClosing;
                Ok(())
            }
            RuntimeGate::ExtensionClosing => Err(RuntimeEntryError::ExtensionClosing),
            RuntimeGate::RestartPending(reason) => Err(RuntimeEntryError::RestartPending {
                reason: reason.clone(),
            }),
        }
    }

    pub(crate) fn finish_extension_close(&self) {
        let mut gate = self.runtime_gate.borrow_mut();
        if matches!(*gate, RuntimeGate::ExtensionClosing) {
            *gate = RuntimeGate::Open;
        }
    }

    pub(crate) fn request_restart(&self, reason: impl Into<RuntimeRestartReason>) {
        let mut gate = self.runtime_gate.borrow_mut();
        if !matches!(*gate, RuntimeGate::RestartPending(_)) {
            *gate = RuntimeGate::RestartPending(reason.into());
        }
    }

    pub(crate) fn register_static_carrier(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> CarrierId {
        self.census
            .borrow_mut()
            .register_static(origin, kind, label)
    }

    pub(crate) fn register_static_code(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> CodeLease {
        let carrier = self.register_static_carrier(origin, kind, label);
        CodeLease::new(&self.census, carrier, self.self_weak.clone())
    }

    pub(crate) fn poison_owner(&self, owner: OwnerId) {
        self.owners.borrow_mut().poison(owner);
    }

    pub(crate) fn first_executing_owner(&self, owners: &[OwnerId]) -> Option<OwnerId> {
        self.census.borrow().first_executing_owner(owners)
    }

    pub(crate) fn closing_owner_subtrees_postorder(
        &self,
        roots: &[OwnerId],
    ) -> Result<Vec<OwnerId>, OwnerError> {
        self.owners.borrow().closing_subtrees_postorder(roots)
    }

    pub(crate) fn mark_entity_changed(&self, entity: EntityId) {
        self.changed_entities.borrow_mut().mark(entity);
    }

    pub(crate) fn retain_entity(&self, entity: EntityId) -> Result<(), EntityError> {
        self.require_user_dispatch_open()?;
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        self.entities
            .borrow_mut()
            .retain(entity, |origin| owners.validate_user_origin(origin, epoch))
    }

    pub(crate) fn take_entity<T: 'static>(
        &self,
        entity: EntityId,
        label: &'static str,
    ) -> Result<(Box<T>, CodeOrigin, CodeLease), EntityError> {
        self.require_user_dispatch_open()?;
        let taken = {
            let owners = self.owners.borrow();
            let epoch = self.epoch.get();
            self.entities
                .borrow_mut()
                .take(entity, |origin| owners.validate_user_origin(origin, epoch))?
        };
        let active =
            self.register_static_code(taken.origin, CodeCarrierKind::ActiveExecution, label);
        Ok((taken.value, taken.origin, active))
    }

    pub(crate) fn restore_entity<T: 'static>(
        &self,
        entity: EntityId,
        origin: CodeOrigin,
        value: Box<T>,
        changed: bool,
    ) -> Result<(), EntityError> {
        let removed = match self.entities.borrow_mut().restore(entity, value, changed) {
            Ok(removed) => removed,
            Err(error) => {
                self.owners.borrow_mut().poison(origin.owner());
                return Err(error);
            }
        };
        if changed {
            self.changed_entities.borrow_mut().mark(entity);
        }
        if let Some(removed) = removed {
            self.drop_entity_value(removed);
        }
        Ok(())
    }

    pub(crate) fn entity_revision(&self, entity: EntityId) -> Result<u64, EntityError> {
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        self.entities
            .borrow()
            .revision(entity, |origin| owners.validate_user_origin(origin, epoch))
    }

    pub(crate) fn entity_origin(&self, entity: EntityId) -> Result<CodeOrigin, EntityError> {
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        self.entities
            .borrow()
            .origin(entity, |origin| owners.validate_user_origin(origin, epoch))
    }

    pub(crate) fn release_entity(&self, entity: EntityId) {
        let removed = match self.entities.borrow_mut().release(entity) {
            Ok(removed) => removed,
            Err(EntityError::Stale { .. }) => return,
            Err(error) => panic!("entity strong-count invariant failed: {error}"),
        };
        if let Some(removed) = removed {
            self.drop_entity_value(removed);
        }
    }

    fn drop_entity_value(&self, removed: RemovedEntity) {
        self.resource_dependencies.borrow_mut().remove(removed.id);
        let owner = removed.origin.owner();
        let owners = {
            let mut arena = self.owners.borrow_mut();
            match arena.state(owner) {
                Ok(OwnerState::Open) => arena.begin_close_subtree(owner),
                Ok(OwnerState::Closing | OwnerState::Poisoned) => arena.subtree_postorder(owner),
                Err(error) => Err(error),
            }
        };
        let mut first_panic = None;
        if let Ok(owners) = owners {
            match self.handlers.borrow_mut().remove_owners(&owners) {
                Ok(entries) => self.collect_handler_panics(entries, &mut first_panic),
                Err(TakeCodeError::Busy) => {
                    // The currently executing handler is temporarily taken from the registry.
                    // Keep the owner Closing and let restore_handler discard that carrier after
                    // the callback returns; poisoning here would strand the taken slot.
                }
                Err(_) => self.owners.borrow_mut().poison(owner),
            }
        }
        remember_first_panic(
            &mut first_panic,
            self.drop_carrier_value(removed.origin, removed.carrier, removed.value),
        );
        self.schedule_owner_reap(owner);
        resume_first_panic(first_panic);
    }

    fn schedule_owner_reap(&self, owner: OwnerId) {
        let mut pending = self.pending_owner_reaps.borrow_mut();
        if !pending.contains(&owner) {
            pending.push(owner);
        }
        drop(pending);
        self.reap_pending_owner_closures();
    }

    pub(crate) fn reap_pending_owner_closures(&self) {
        let pending = self.pending_owner_reaps.take();
        let mut blocked = Vec::new();
        for owner in pending {
            let closing_order = { self.owners.borrow().closing_subtree_postorder(owner) };
            let order = match closing_order {
                Ok(order) => order,
                Err(OwnerError::Stale { .. } | OwnerError::Poisoned { .. }) => continue,
                Err(_) => {
                    self.owners.borrow_mut().poison(owner);
                    continue;
                }
            };
            let has_carriers = {
                let census = self.census.borrow();
                order.iter().any(|candidate| census.has_owner(*candidate))
            };
            if has_carriers {
                blocked.push(owner);
                continue;
            }
            if self.owners.borrow_mut().finish_close_order(&order).is_err() {
                self.owners.borrow_mut().poison(owner);
            }
        }

        let mut pending = self.pending_owner_reaps.borrow_mut();
        for owner in blocked {
            if !pending.contains(&owner) {
                pending.push(owner);
            }
        }
    }

    fn validate_handler_origin(&self, handler: HandlerId) -> Result<(), HandlerError> {
        self.owners
            .borrow()
            .validate_user_origin(handler.origin(), self.epoch.get())
            .map_err(|error| match error {
                OwnerError::Stale { .. } | OwnerError::EpochMismatch { .. } => {
                    HandlerError::Stale { handler }
                }
                error => HandlerError::Owner(error),
            })
    }

    fn validate_handler_target(&self, target: HandlerTarget) -> Result<(), HandlerError> {
        match target {
            HandlerTarget::Application => Ok(()),
            HandlerTarget::Entity(entity) if self.entities.borrow().is_live(entity) => Ok(()),
            HandlerTarget::Entity(_) => Err(HandlerError::TargetStale),
        }
    }

    fn restore_handler(
        &self,
        handler: HandlerId,
        entry: CodeEntry<HandlerFn, HandlerRoute>,
    ) -> Result<(), HandlerError> {
        let CodeEntry {
            value,
            origin,
            metadata: _,
            carrier,
        } = entry;
        let owner_state = self.owners.borrow().state(origin.owner());
        match owner_state {
            Ok(OwnerState::Open) => {}
            Ok(OwnerState::Closing) => {
                return self.discard_taken_handler(
                    handler,
                    origin,
                    value,
                    carrier,
                    HandlerError::Owner(OwnerError::Closing {
                        owner: origin.owner(),
                    }),
                );
            }
            Ok(OwnerState::Poisoned) => {
                return self.discard_taken_handler(
                    handler,
                    origin,
                    value,
                    carrier,
                    HandlerError::Owner(OwnerError::Poisoned {
                        owner: origin.owner(),
                    }),
                );
            }
            Err(error) => {
                return self.discard_taken_handler(
                    handler,
                    origin,
                    value,
                    carrier,
                    HandlerError::Owner(error),
                );
            }
        }
        let restored = self.handlers.borrow_mut().restore(handler.slot, value);
        if let Err(error) = restored {
            self.owners.borrow_mut().poison(origin.owner());
            let panic = self.drop_carrier_value(origin, carrier, error.into_value());
            resume_first_panic(panic);
            return Err(HandlerError::Stale { handler });
        }
        Ok(())
    }

    fn discard_taken_handler(
        &self,
        handler: HandlerId,
        origin: CodeOrigin,
        value: HandlerFn,
        carrier: crate::census::CarrierId,
        error: HandlerError,
    ) -> Result<(), HandlerError> {
        let restored = self.handlers.borrow_mut().restore(handler.slot, value);
        if let Err(restore_error) = restored {
            self.owners.borrow_mut().poison(origin.owner());
            let panic = self.drop_carrier_value(origin, carrier, restore_error.into_value());
            resume_first_panic(panic);
            return Err(HandlerError::Stale { handler });
        }
        let removed = self
            .handlers
            .borrow_mut()
            .remove(handler.slot)
            .expect("a restored handler must be removable");
        let panic = self.drop_carrier_value(removed.origin, removed.carrier, removed.value);
        self.reap_pending_owner_closures();
        resume_first_panic(panic);
        Err(error)
    }

    fn discard_unrestorable_handler(
        &self,
        handler: HandlerId,
        entry: CodeEntry<HandlerFn, HandlerRoute>,
    ) {
        self.owners.borrow_mut().poison(handler.origin().owner());
        self.drop_handler_entries(std::iter::once(entry));
    }

    fn drop_handler_entries(
        &self,
        entries: impl IntoIterator<Item = CodeEntry<HandlerFn, HandlerRoute>>,
    ) {
        let mut first_panic = None;
        self.collect_handler_panics(entries, &mut first_panic);
        resume_first_panic(first_panic);
    }

    pub(crate) fn teardown_resource_scopes(
        &self,
        failure_owner: OwnerId,
        owners: &[OwnerId],
        scopes: &[ScopeId],
    ) -> Result<(), ResourceError> {
        self.resources
            .borrow()
            .validate_remove_scopes_and_owners(scopes, owners)?;
        let scope_owners = {
            let arena = self.resource_scopes.borrow();
            scopes
                .iter()
                .map(|scope| arena.owner(*scope).map(|owner| (*scope, owner)))
                .collect::<Result<HashMap<_, _>, _>>()?
        };
        let handlers = self
            .handlers
            .borrow_mut()
            .remove_owners(owners)
            .map_err(|_| OwnerError::BusyCode {
                owner: failure_owner,
            })?;
        let resources = {
            let mut store = self.resources.borrow_mut();
            let mut resources = match store.remove_scopes(scopes) {
                Ok(resources) => resources,
                Err(error) => {
                    drop(store);
                    self.drop_scope_entries_in_order(owners, &scope_owners, handlers, Vec::new());
                    return Err(error);
                }
            };
            match store.remove_owners(owners) {
                Ok(owned) => resources.extend(owned),
                Err(error) => {
                    drop(store);
                    self.drop_scope_entries_in_order(owners, &scope_owners, handlers, resources);
                    return Err(error);
                }
            }
            resources
        };
        self.invalidate_resource_dependencies_for_slots(resources.iter().map(|entry| entry.slot));
        self.drop_scope_entries_in_order(owners, &scope_owners, handlers, resources);
        Ok(())
    }

    fn drop_owner_entries_in_order(
        &self,
        owners: &[OwnerId],
        handlers: Vec<CodeEntry<HandlerFn, HandlerRoute>>,
        resources: Vec<RemovedResource>,
    ) {
        let mut first_panic = None;
        self.collect_owner_entry_panics(owners, None, handlers, resources, &mut first_panic);
        resume_first_panic(first_panic);
    }

    fn drop_scope_entries_in_order(
        &self,
        owners: &[OwnerId],
        scope_owners: &HashMap<ScopeId, OwnerId>,
        handlers: Vec<CodeEntry<HandlerFn, HandlerRoute>>,
        resources: Vec<RemovedResource>,
    ) {
        let mut first_panic = None;
        self.collect_owner_entry_panics(
            owners,
            Some(scope_owners),
            handlers,
            resources,
            &mut first_panic,
        );
        resume_first_panic(first_panic);
    }

    fn collect_owner_entry_panics(
        &self,
        owners: &[OwnerId],
        scope_owners: Option<&HashMap<ScopeId, OwnerId>>,
        handlers: Vec<CodeEntry<HandlerFn, HandlerRoute>>,
        resources: Vec<RemovedResource>,
        first_panic: &mut Option<PanicPayload>,
    ) {
        let positions: HashMap<_, _> = owners
            .iter()
            .copied()
            .enumerate()
            .map(|(position, owner)| (owner, position))
            .collect();
        let mut entries: Vec<RemovedOwnerEntries> = (0..owners.len())
            .map(|_| RemovedOwnerEntries::default())
            .collect();
        let mut residual_handlers = Vec::new();
        let mut residual_resources = Vec::new();

        for handler in handlers {
            if let Some(position) = positions.get(&handler.origin.owner()).copied() {
                entries[position].handlers.push(handler);
            } else {
                residual_handlers.push(handler);
            }
        }
        for resource in resources {
            let origin_position = positions.get(&resource.origin.owner()).copied();
            let scope_position = scope_owners
                .and_then(|scope_owners| scope_owners.get(&resource.scope))
                .and_then(|owner| positions.get(owner))
                .copied();
            let position = match (origin_position, scope_position) {
                (Some(origin), Some(scope)) => Some(origin.min(scope)),
                (origin, scope) => origin.or(scope),
            };
            if let Some(position) = position {
                entries[position].resources.push(resource);
            } else {
                residual_resources.push(resource);
            }
        }

        for entry in entries {
            self.collect_handler_panics(entry.handlers, first_panic);
            self.collect_resource_panics(entry.resources, first_panic);
        }
        self.collect_handler_panics(residual_handlers, first_panic);
        self.collect_resource_panics(residual_resources, first_panic);
    }

    fn collect_handler_panics(
        &self,
        entries: impl IntoIterator<Item = CodeEntry<HandlerFn, HandlerRoute>>,
        first_panic: &mut Option<PanicPayload>,
    ) {
        for entry in entries {
            remember_first_panic(
                first_panic,
                self.drop_carrier_value(entry.origin, entry.carrier, entry.value),
            );
        }
    }

    fn collect_resource_panics(
        &self,
        resources: impl IntoIterator<Item = RemovedResource>,
        first_panic: &mut Option<PanicPayload>,
    ) {
        for resource in resources {
            remember_first_panic(
                first_panic,
                self.drop_carrier_value(resource.origin, resource.carrier, resource.value),
            );
        }
    }

    pub(crate) fn drop_resource_entries(
        &self,
        resources: impl IntoIterator<Item = RemovedResource>,
    ) {
        let mut first_panic = None;
        self.collect_resource_panics(resources, &mut first_panic);
        resume_first_panic(first_panic);
    }

    pub(crate) fn drop_resource_value<T>(
        &self,
        origin: CodeOrigin,
        carrier: crate::census::CarrierId,
        value: T,
    ) {
        resume_first_panic(self.drop_carrier_value(origin, carrier, value));
    }

    fn drop_carrier_value<T>(
        &self,
        origin: CodeOrigin,
        carrier: crate::census::CarrierId,
        value: T,
    ) -> Option<PanicPayload> {
        let active =
            self.register_static_code(origin, CodeCarrierKind::ActiveExecution, "carrier teardown");
        let result = catch_unwind(AssertUnwindSafe(|| drop(value)));
        drop(active);
        match result {
            Ok(()) => {
                if self.census.borrow_mut().unregister(carrier).is_err() {
                    self.owners.borrow_mut().poison(origin.owner());
                }
                None
            }
            Err(panic) => {
                self.owners.borrow_mut().poison(origin.owner());
                Some(panic)
            }
        }
    }

    fn drain_originated<T>(
        &self,
        mut items: Vec<T>,
        origin: impl Fn(&T) -> CodeOrigin,
    ) -> OriginDrain<T> {
        let restart = self.require_user_dispatch_open().err();
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        let rejected = items
            .extract_if(.., |item| {
                restart.is_some() || owners.validate_user_origin(origin(item), epoch).is_err()
            })
            .map(|item| {
                let item_origin = origin(&item);
                let reason = restart
                    .clone()
                    .map(UserDispatchError::from)
                    .unwrap_or_else(|| {
                        owners
                            .validate_user_origin(item_origin, epoch)
                            .map_err(UserDispatchError::from)
                            .expect_err(
                                "extracted queue entries must remain rejected during one drain",
                            )
                    });
                RejectedOrigin::new(item_origin, reason, item)
            })
            .collect();
        OriginDrain::new(items, rejected)
    }

    pub(crate) fn resource_dependency_state(
        &self,
        dependency: ResourceDependency,
    ) -> Result<ResourceObservationState, ResourceError> {
        let chain = self
            .resource_scopes
            .borrow()
            .resolution_chain(dependency.request_scope())?;
        let resources = self.resources.borrow();
        let Some(slot) = resources.resolve_untyped(chain.as_slice(), dependency.resource_id())
        else {
            return Ok(ResourceObservationState::Missing);
        };
        let origin = resources.origin(slot)?;
        self.owners
            .borrow()
            .validate_user_origin(origin, self.epoch.get())?;
        Ok(ResourceObservationState::resolved(
            slot,
            resources.revision(slot)?,
        ))
    }

    pub(crate) fn invalidate_resource_dependencies_for_resources(
        &self,
        resources: impl IntoIterator<Item = crate::resource::ResourceId>,
    ) {
        let resources: HashSet<_> = resources.into_iter().collect();
        if resources.is_empty() {
            return;
        }
        let candidates = self
            .resource_dependencies
            .borrow()
            .candidates_for_resources(&resources);
        self.invalidate_resource_dependency_candidates(candidates);
    }

    pub(crate) fn invalidate_resource_dependencies_for_slots(
        &self,
        slots: impl IntoIterator<Item = crate::resource::ResourceSlotId>,
    ) {
        let slots: HashSet<_> = slots.into_iter().collect();
        if slots.is_empty() {
            return;
        }
        let candidates = self
            .resource_dependencies
            .borrow()
            .candidates_for_slots(&slots);
        self.invalidate_resource_dependency_candidates(candidates);
    }

    pub(crate) fn invalidate_resource_dependencies_for_scopes(
        &self,
        scopes: impl IntoIterator<Item = crate::resource::ScopeId>,
    ) {
        let scopes: HashSet<_> = scopes.into_iter().collect();
        if scopes.is_empty() {
            return;
        }
        let candidates = self
            .resource_dependencies
            .borrow()
            .candidates_for_scopes(&scopes);
        self.invalidate_resource_dependency_candidates(candidates);
    }

    fn invalidate_resource_dependency_candidates(
        &self,
        candidates: Vec<(EntityId, Vec<ResourceDependency>)>,
    ) {
        for (entity, dependencies) in candidates {
            if !self.entities.borrow().is_live(entity) {
                self.resource_dependencies.borrow_mut().remove(entity);
                continue;
            }
            if dependencies.iter().copied().any(|dependency| {
                self.resource_dependency_state(dependency)
                    .map_or(true, |state| state != dependency.state())
            }) {
                self.changed_entities.borrow_mut().mark(entity);
            }
        }
    }

    fn shutdown(&mut self) -> Option<PanicPayload> {
        let fallback_owner_order = self.owners.get_mut().begin_shutdown();
        let mut first_panic = None;

        let (scope_order, scope_owner_pairs) = {
            let arena = self.resource_scopes.get_mut();
            let scope_order = arena.shutdown_order();
            let scope_owner_pairs: Vec<(ScopeId, OwnerId)> = scope_order
                .iter()
                .map(|scope| {
                    (
                        *scope,
                        arena
                            .owner(*scope)
                            .expect("shutdown scopes must retain their owners"),
                    )
                })
                .collect();
            (scope_order, scope_owner_pairs)
        };
        // Scope topology is independent of owner sibling insertion order. Visit each scope owner
        // subtree first, then use the runtime root to append every remaining owner exactly once.
        let mut owner_roots: Vec<_> = scope_owner_pairs
            .iter()
            .map(|(_, owner)| *owner)
            .filter(|owner| *owner != self.root_owner)
            .collect();
        owner_roots.push(self.root_owner);
        let owner_order = match self.owners.get_mut().subtrees_postorder(&owner_roots) {
            Ok(order) => order,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                fallback_owner_order
            }
        };
        let scope_owners: HashMap<_, _> = scope_owner_pairs.into_iter().collect();

        let mut handlers = match self.handlers.get_mut().remove_owners(&owner_order) {
            Ok(entries) => entries,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                Vec::new()
            }
        };
        if let Ok(mut entries) = self.handlers.get_mut().remove_all() {
            handlers.append(&mut entries);
        }

        self.commands.get_mut().clear();
        self.effects.get_mut().clear();
        self.extensions.get_mut().live = Default::default();

        let mut resources = match self.resources.get_mut().remove_scopes(&scope_order) {
            Ok(resources) => resources,
            Err(_) => {
                self.owners.get_mut().poison(self.root_owner);
                Vec::new()
            }
        };
        let mut residual_resources = self.resources.get_mut().remove_all();
        if !residual_resources.is_empty() {
            self.owners.get_mut().poison(self.root_owner);
            resources.append(&mut residual_resources);
        }

        self.collect_owner_entry_panics(
            &owner_order,
            Some(&scope_owners),
            handlers,
            resources,
            &mut first_panic,
        );

        let entities = self.entities.get_mut().remove_all();
        for entity in entities {
            remember_first_panic(
                &mut first_panic,
                self.drop_carrier_value(entity.origin, entity.carrier, entity.value),
            );
        }
        first_panic
    }
}

impl Drop for RuntimeInner {
    fn drop(&mut self) {
        let first_panic = self.shutdown();
        resume_first_panic(first_panic);
    }
}

type PanicPayload = Box<dyn Any + Send + 'static>;

fn remember_first_panic(first: &mut Option<PanicPayload>, candidate: Option<PanicPayload>) {
    let Some(candidate) = candidate else {
        return;
    };
    if first.is_none() {
        *first = Some(candidate);
    } else {
        // Dropping a user-defined panic payload may itself panic. Its originating carrier remains
        // in the poisoned census, so retaining the payload until restart lets sibling teardown
        // finish without ever authenticating old-epoch zero.
        std::mem::forget(candidate);
    }
}

fn resume_first_panic(panic: Option<PanicPayload>) {
    if let Some(panic) = panic
        && !std::thread::panicking()
    {
        resume_unwind(panic);
    }
}
