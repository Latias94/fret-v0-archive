use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::rc::{Rc, Weak};

use fret_core::AppWindowId;

use crate::CommandId;
use crate::census::{CarrierLedger, Census, CodeCarrierKind, CodeLease, EpochCensusError};
use crate::code_epoch::CodeEpoch;
use crate::code_registry::{CodeEntry, TakeCodeError};
use crate::commands::OriginatedCommand;
use crate::effect::{Effect, OriginatedEffect};
use crate::entity::{Entity, EntityError, EntityId, EntityStore, RemovedEntity};
use crate::handler::{
    HandlerCx, HandlerError, HandlerFn, HandlerId, HandlerRegistry, HandlerRoute, HandlerTarget,
};
use crate::origin_queue::{OriginDrain, RejectedOrigin};
use crate::owner::{CodeOrigin, OwnerArena, OwnerError, OwnerId, OwnerKind, OwnerState, RuntimeId};

#[derive(Default)]
struct ChangedEntities {
    ordered: Vec<EntityId>,
    present: HashSet<EntityId>,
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
    handlers: RefCell<HandlerRegistry>,
    entities: RefCell<EntityStore>,
    changed_entities: RefCell<ChangedEntities>,
    commands: RefCell<Vec<OriginatedCommand>>,
    effects: RefCell<Vec<OriginatedEffect>>,
    pending_owner_reaps: RefCell<Vec<OwnerId>>,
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
                handlers: RefCell::new(HandlerRegistry::default()),
                entities: RefCell::new(EntityStore::new(runtime)),
                changed_entities: RefCell::new(ChangedEntities::default()),
                commands: RefCell::new(Vec::new()),
                effects: RefCell::new(Vec::new()),
                pending_owner_reaps: RefCell::new(Vec::new()),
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

    pub(crate) fn validate_origin(&self, origin: CodeOrigin) -> Result<(), OwnerError> {
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())
    }

    pub fn create_owner(
        &mut self,
        kind: OwnerKind,
        parent: Option<OwnerId>,
    ) -> Result<OwnerId, OwnerError> {
        self.inner
            .owners
            .borrow_mut()
            .create(kind, parent, self.code_epoch())
    }

    pub fn owner_origin(&self, owner: OwnerId) -> Result<CodeOrigin, OwnerError> {
        self.inner.owners.borrow().origin(owner)
    }

    pub fn owner_kind(&self, owner: OwnerId) -> Result<OwnerKind, OwnerError> {
        self.inner.owners.borrow().kind(owner)
    }

    pub fn owner_state(&self, owner: OwnerId) -> Result<OwnerState, OwnerError> {
        self.inner.owners.borrow().state(owner)
    }

    pub fn begin_owner_close(&mut self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self.inner.owners.borrow_mut().begin_close_subtree(owner)?;
        let entries = match self.inner.handlers.borrow_mut().remove_owners(&owners) {
            Ok(entries) => entries,
            Err(_) => {
                self.inner.owners.borrow_mut().poison(owner);
                return Err(OwnerError::BusyCode { owner });
            }
        };
        self.inner.drop_handler_entries(entries);
        Ok(())
    }

    pub fn finish_owner_close(&mut self, owner: OwnerId) -> Result<(), OwnerError> {
        let owners = self
            .inner
            .owners
            .borrow()
            .closing_subtree_postorder(owner)?;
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
    ) -> Result<CodeLease, OwnerError> {
        self.enter_user_code(origin, CodeCarrierKind::FrameLocal, label)
    }

    pub(crate) fn enter_user_code(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> Result<CodeLease, OwnerError> {
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        let carrier = self
            .inner
            .census
            .borrow_mut()
            .register_static(origin, kind, label);
        Ok(CodeLease::new(
            &self.inner.census,
            carrier,
            self.inner.self_weak.clone(),
        ))
    }

    pub fn census(&self) -> Census<'_> {
        Census::new(&self.inner.census)
    }

    pub fn check_epoch_empty(&self, epoch: CodeEpoch) -> Result<(), EpochCensusError> {
        EpochCensusError::from_ledger(epoch, &self.inner.census.borrow()).map_or(Ok(()), Err)
    }

    pub fn new_entity<T: 'static>(&mut self, value: T) -> Entity<T> {
        let owner = self
            .inner
            .owners
            .borrow_mut()
            .create(OwnerKind::Entity, Some(self.owner()), self.code_epoch())
            .expect("the application root owner must be open while creating an Entity");
        let origin = CodeOrigin::new(owner, self.code_epoch());
        let carrier = self.inner.census.borrow_mut().register_static(
            origin,
            CodeCarrierKind::TypedState,
            std::any::type_name::<T>(),
        );
        let entity = self
            .inner
            .entities
            .borrow_mut()
            .insert(value, origin, carrier);
        Entity::new(Rc::downgrade(&self.inner), entity)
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
        self.inner
            .owners
            .borrow()
            .validate_user_origin(origin, self.code_epoch())?;
        self.inner.validate_handler_target(route.target())?;

        let carrier = self.inner.census.borrow_mut().register_static(
            origin,
            CodeCarrierKind::CodeRegistry,
            "handler",
        );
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
        self.inner.restore_handler(handler, entry)?;
        match result {
            Ok(()) => Ok(()),
            Err(panic) => resume_unwind(panic),
        }
    }

    pub fn unregister_handler(&mut self, handler: HandlerId) -> Result<(), HandlerError> {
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
    ) -> Result<(), OwnerError> {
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

    pub fn emit_effect(&mut self, origin: CodeOrigin, effect: Effect) -> Result<(), OwnerError> {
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
}

impl RuntimeInner {
    fn register_static_code(
        &self,
        origin: CodeOrigin,
        kind: CodeCarrierKind,
        label: &'static str,
    ) -> CodeLease {
        let carrier = self
            .census
            .borrow_mut()
            .register_static(origin, kind, label);
        CodeLease::new(&self.census, carrier, self.self_weak.clone())
    }

    pub(crate) fn retain_entity(&self, entity: EntityId) -> Result<(), EntityError> {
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
            let order = match self.owners.borrow().closing_subtree_postorder(owner) {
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
        let restored = self.handlers.borrow_mut().restore(handler.slot, value);
        if let Err(error) = restored {
            self.owners.borrow_mut().poison(origin.owner());
            let panic = self.drop_carrier_value(origin, carrier, error.into_value());
            resume_first_panic(panic);
            return Err(HandlerError::Stale { handler });
        }
        Ok(())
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
        let owners = self.owners.borrow();
        let epoch = self.epoch.get();
        let rejected = items
            .extract_if(.., |item| {
                owners.validate_user_origin(origin(item), epoch).is_err()
            })
            .map(|item| {
                let item_origin = origin(&item);
                let reason = owners
                    .validate_user_origin(item_origin, epoch)
                    .expect_err("extracted queue entries must remain rejected during one drain");
                RejectedOrigin::new(item_origin, reason, item)
            })
            .collect();
        OriginDrain::new(items, rejected)
    }

    fn shutdown(&mut self) -> Option<PanicPayload> {
        let owner_order = self.owners.get_mut().begin_shutdown();
        let mut first_panic = None;

        match self.handlers.get_mut().remove_owners(&owner_order) {
            Ok(entries) => self.collect_handler_panics(entries, &mut first_panic),
            Err(_) => self.owners.get_mut().poison(self.root_owner),
        }
        if let Ok(entries) = self.handlers.get_mut().remove_all() {
            self.collect_handler_panics(entries, &mut first_panic);
        }

        self.commands.get_mut().clear();
        self.effects.get_mut().clear();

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
    if first.is_none() {
        *first = candidate;
    }
}

fn resume_first_panic(panic: Option<PanicPayload>) {
    if let Some(panic) = panic
        && !std::thread::panicking()
    {
        resume_unwind(panic);
    }
}
