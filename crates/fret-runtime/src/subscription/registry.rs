use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::sync::Arc;

use slotmap::SlotMap;

use crate::census::CarrierId;
use crate::entity::EntityWorkTarget;
use crate::extension::{ExtensionId, LocalContributionKey};
use crate::owner::{CodeOrigin, OwnerId, RuntimeId};
use crate::resource::ScopeId;
use crate::task_group::QuiescenceDeadline;

use super::entity_event::{EntitySubscriptionRoute, EntitySubscriptionState};
use super::extension_event::ExtensionSubscriptionRoute;
use super::source::{
    EntitySourceInbox, SourceDescriptor, SourceFailureDiagnostic, SourceFailurePhase,
    SourceFailureTarget,
};
use super::{
    Subscription, SubscriptionControl, SubscriptionError, SubscriptionId, SubscriptionIngress,
    SubscriptionSlot, SubscriptionTicket,
};

pub(crate) struct SubscriptionRecord {
    pub(crate) id: SubscriptionId,
    /// Origin of the executable decoder, callback, source adapter, and drop glue.
    pub(crate) origin: CodeOrigin,
    pub(crate) carrier: CarrierId,
    pub(crate) label: &'static str,
    pub(crate) reachability: SubscriptionReachability,
    pub(crate) entity: Option<EntitySubscriptionState>,
    pub(crate) extension: Option<ExtensionSubscriptionState>,
    control: Arc<SubscriptionControl>,
}

pub(crate) struct ExtensionSubscriptionState {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) scope: Option<ScopeId>,
    pub(crate) descriptor: SourceDescriptor,
    pub(crate) inbox: Arc<EntitySourceInbox>,
    pub(crate) route: Option<ExtensionSubscriptionRoute>,
}

pub(crate) struct EntitySubscriptionEventHead {
    pub(crate) origin: CodeOrigin,
    pub(crate) target: EntityWorkTarget,
    pub(crate) inbox: Arc<EntitySourceInbox>,
}

pub(crate) struct TakenEntitySubscriptionRoute {
    pub(crate) origin: CodeOrigin,
    pub(crate) ingress: SubscriptionIngress,
    pub(crate) capability: ManagedSubscriptionCapability,
    pub(crate) route: EntitySubscriptionRoute,
}

pub(crate) struct ExtensionSubscriptionEventHead {
    pub(crate) origin: CodeOrigin,
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) scope: Option<ScopeId>,
    pub(crate) inbox: Arc<EntitySourceInbox>,
}

pub(crate) struct TakenExtensionSubscriptionRoute {
    pub(crate) origin: CodeOrigin,
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) scope: Option<ScopeId>,
    pub(crate) ingress: SubscriptionIngress,
    pub(crate) capability: ManagedSubscriptionCapability,
    pub(crate) route: ExtensionSubscriptionRoute,
}

/// One atomic registration request for an Entity-owned managed source.
pub(crate) struct ManagedEntitySourceRegistration {
    pub(crate) carrier: CarrierId,
    pub(crate) label: &'static str,
    pub(crate) descriptor: SourceDescriptor,
    pub(crate) route: EntitySubscriptionRoute,
}

/// One atomic registration request for an Extension-session-owned managed source.
pub(crate) struct ManagedExtensionSourceRegistration {
    pub(crate) origin: CodeOrigin,
    pub(crate) carrier: CarrierId,
    pub(crate) label: &'static str,
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) scope: Option<ScopeId>,
    pub(crate) descriptor: SourceDescriptor,
    pub(crate) route: ExtensionSubscriptionRoute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubscriptionReachability {
    #[cfg(test)]
    Direct,
    Managed {
        capability: ManagedSubscriptionCapability,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ManagedSubscriptionCapability {
    subscription: SubscriptionId,
}

pub(crate) struct ValidatedSubscriptionIngress {
    pub(crate) origin: CodeOrigin,
    pub(crate) reachability: SubscriptionReachability,
}

impl SubscriptionRecord {
    pub(crate) fn cancel(&self) {
        self.control.request_cancel();
    }

    pub(crate) fn fail(&self) {
        self.control.fail();
    }

    pub(crate) fn record_source_failure(
        &self,
        phase: SourceFailurePhase,
        message: impl AsRef<str>,
    ) {
        self.control.record_source_failure(phase, message);
    }

    pub(crate) fn source_failure_diagnostic(&self) -> Option<SourceFailureDiagnostic> {
        let failure = self.control.source_failure()?;
        let (target, descriptor) = if let Some(entity) = self.entity.as_ref() {
            (
                SourceFailureTarget::entity(entity.target(), self.label),
                &entity.descriptor,
            )
        } else if let Some(extension) = self.extension.as_ref() {
            let target = extension.scope.map_or_else(
                || {
                    SourceFailureTarget::extension(
                        extension.extension,
                        extension.local_key,
                        self.label,
                    )
                },
                |scope| {
                    SourceFailureTarget::extension_scope(
                        extension.extension,
                        extension.local_key,
                        scope,
                        self.label,
                    )
                },
            );
            (target, &extension.descriptor)
        } else {
            return None;
        };
        Some(SourceFailureDiagnostic::new(
            self.id,
            self.origin,
            target,
            descriptor,
            failure,
        ))
    }

    pub(crate) fn is_quiescent(&self) -> bool {
        self.control.is_quiescent()
    }

    pub(crate) fn is_reapable(&self) -> bool {
        self.is_quiescent()
            && self
                .entity
                .as_ref()
                .is_none_or(|entity| entity.route.is_some())
            && self
                .extension
                .as_ref()
                .is_none_or(|extension| extension.route.is_some())
    }

    pub(crate) fn is_failed(&self) -> bool {
        self.control.is_failed()
    }

    pub(crate) fn quiescent_after_close_deadline(&self) -> bool {
        self.control.quiescent_after_close_deadline()
    }
}

pub(crate) struct SubscriptionRegistry {
    runtime: RuntimeId,
    subscriptions: SlotMap<SubscriptionSlot, SubscriptionRecord>,
    by_execution_owner: HashMap<OwnerId, HashSet<SubscriptionSlot>>,
    by_target_owner: HashMap<OwnerId, HashSet<SubscriptionSlot>>,
}

impl SubscriptionRegistry {
    pub(crate) fn new(runtime: RuntimeId) -> Self {
        Self {
            runtime,
            subscriptions: SlotMap::with_key(),
            by_execution_owner: HashMap::new(),
            by_target_owner: HashMap::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.subscriptions.len()
    }

    #[cfg(test)]
    pub(crate) fn register(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
    ) -> (Subscription, SubscriptionTicket) {
        self.register_with_reachability(origin, carrier, label, |_| {
            SubscriptionReachability::Direct
        })
    }

    pub(crate) fn register_managed(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
    ) -> (
        Subscription,
        SubscriptionTicket,
        ManagedSubscriptionCapability,
    ) {
        let (subscription, ticket) =
            self.register_with_reachability(origin, carrier, label, |subscription| {
                SubscriptionReachability::Managed {
                    capability: ManagedSubscriptionCapability { subscription },
                }
            });
        let capability = ManagedSubscriptionCapability {
            subscription: subscription.id(),
        };
        (subscription, ticket, capability)
    }

    pub(crate) fn register_managed_entity_source(
        &mut self,
        registration: ManagedEntitySourceRegistration,
        create_inbox: impl FnOnce(SubscriptionId) -> Arc<EntitySourceInbox>,
    ) -> (Subscription, SubscriptionTicket, Arc<EntitySourceInbox>) {
        let ManagedEntitySourceRegistration {
            carrier,
            label,
            descriptor,
            route,
        } = registration;
        let origin = route.execution_origin();
        let target = route.target_binding();
        let (subscription, ticket) =
            self.register_with_state(origin, carrier, label, move |subscription| {
                let capability = ManagedSubscriptionCapability { subscription };
                let inbox = create_inbox(subscription);
                (
                    SubscriptionReachability::Managed { capability },
                    Some(EntitySubscriptionState {
                        target,
                        descriptor,
                        inbox,
                        route: Some(route),
                    }),
                    None,
                )
            });
        let inbox = self
            .entity_event_head(subscription.id())
            .expect("an Entity source is present in its newly published record")
            .inbox;
        (subscription, ticket, inbox)
    }

    pub(crate) fn register_managed_extension_source(
        &mut self,
        registration: ManagedExtensionSourceRegistration,
        create_inbox: impl FnOnce(SubscriptionId) -> Arc<EntitySourceInbox>,
    ) -> (Subscription, SubscriptionTicket, Arc<EntitySourceInbox>) {
        let ManagedExtensionSourceRegistration {
            origin,
            carrier,
            label,
            extension,
            local_key,
            scope,
            descriptor,
            route,
        } = registration;
        let (subscription, ticket) =
            self.register_with_state(origin, carrier, label, move |subscription| {
                let capability = ManagedSubscriptionCapability { subscription };
                let inbox = create_inbox(subscription);
                (
                    SubscriptionReachability::Managed { capability },
                    None,
                    Some(ExtensionSubscriptionState {
                        extension,
                        local_key,
                        scope,
                        descriptor,
                        inbox,
                        route: Some(route),
                    }),
                )
            });
        let inbox = self
            .extension_event_head(subscription.id())
            .expect("an Extension source is present in its newly published record")
            .inbox;
        (subscription, ticket, inbox)
    }

    fn register_with_state(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
        state: impl FnOnce(
            SubscriptionId,
        ) -> (
            SubscriptionReachability,
            Option<EntitySubscriptionState>,
            Option<ExtensionSubscriptionState>,
        ),
    ) -> (Subscription, SubscriptionTicket) {
        let control = Arc::new(SubscriptionControl::new());
        let slot = self.subscriptions.insert_with_key(|slot| {
            let id = SubscriptionId::new(self.runtime, slot);
            let (reachability, entity, extension) = state(id);
            if let Some(inbox) = entity
                .as_ref()
                .map(|entity| &entity.inbox)
                .or_else(|| extension.as_ref().map(|extension| &extension.inbox))
            {
                assert!(
                    control.bind_entity_inbox(inbox),
                    "a new Subscription control accepts its source inbox exactly once"
                );
            }
            SubscriptionRecord {
                id,
                origin,
                carrier,
                label,
                reachability,
                entity,
                extension,
                control: control.clone(),
            }
        });
        self.by_execution_owner
            .entry(origin.owner())
            .or_default()
            .insert(slot);
        if let Some(target) = self.subscriptions.get(slot).and_then(|record| {
            record
                .entity
                .as_ref()
                .map(EntitySubscriptionState::target_binding)
        }) {
            self.by_target_owner
                .entry(target.origin().owner())
                .or_default()
                .insert(slot);
        }
        let id = SubscriptionId::new(self.runtime, slot);
        (
            Subscription {
                id,
                origin,
                control: control.clone(),
            },
            SubscriptionTicket {
                id,
                origin,
                control,
                armed: true,
                _not_send: PhantomData,
            },
        )
    }

    fn register_with_reachability(
        &mut self,
        origin: CodeOrigin,
        carrier: CarrierId,
        label: &'static str,
        reachability: impl FnOnce(SubscriptionId) -> SubscriptionReachability,
    ) -> (Subscription, SubscriptionTicket) {
        self.register_with_state(origin, carrier, label, |subscription| {
            (reachability(subscription), None, None)
        })
    }

    pub(crate) fn validate_ingress(
        &self,
        ingress: &SubscriptionIngress,
    ) -> Result<ValidatedSubscriptionIngress, SubscriptionError> {
        if ingress.id.runtime != self.runtime {
            return Err(SubscriptionError::WrongApplication);
        }
        let record = self
            .subscriptions
            .get(ingress.id.slot)
            .ok_or(SubscriptionError::Stale {
                subscription: ingress.id,
            })?;
        if record.id != ingress.id || record.origin != ingress.origin {
            return Err(SubscriptionError::Stale {
                subscription: ingress.id,
            });
        }
        Ok(ValidatedSubscriptionIngress {
            origin: record.origin,
            reachability: record.reachability,
        })
    }

    pub(crate) fn entity_event_head(
        &self,
        subscription: SubscriptionId,
    ) -> Option<EntitySubscriptionEventHead> {
        let record = self.get(subscription)?;
        let entity = record.entity.as_ref()?;
        Some(EntitySubscriptionEventHead {
            origin: record.origin,
            target: entity.target_binding(),
            inbox: entity.inbox.clone(),
        })
    }

    pub(crate) fn extension_event_head(
        &self,
        subscription: SubscriptionId,
    ) -> Option<ExtensionSubscriptionEventHead> {
        let record = self.get(subscription)?;
        let extension = record.extension.as_ref()?;
        Some(ExtensionSubscriptionEventHead {
            origin: record.origin,
            extension: extension.extension,
            local_key: extension.local_key,
            scope: extension.scope,
            inbox: extension.inbox.clone(),
        })
    }

    pub(crate) fn take_entity_route(
        &mut self,
        subscription: SubscriptionId,
    ) -> Option<TakenEntitySubscriptionRoute> {
        let record = self
            .subscriptions
            .get_mut(subscription.slot)
            .filter(|record| record.id == subscription)?;
        let capability = match record.reachability {
            SubscriptionReachability::Managed { capability } => capability,
            #[cfg(test)]
            SubscriptionReachability::Direct => return None,
        };
        let ingress = SubscriptionIngress {
            id: record.id,
            origin: record.origin,
            control: record.control.clone(),
        };
        let entity = record.entity.as_mut()?;
        Some(TakenEntitySubscriptionRoute {
            origin: record.origin,
            ingress,
            capability,
            route: entity.route.take()?,
        })
    }

    pub(crate) fn take_extension_route(
        &mut self,
        subscription: SubscriptionId,
    ) -> Option<TakenExtensionSubscriptionRoute> {
        let record = self
            .subscriptions
            .get_mut(subscription.slot)
            .filter(|record| record.id == subscription)?;
        let capability = match record.reachability {
            SubscriptionReachability::Managed { capability } => capability,
            #[cfg(test)]
            SubscriptionReachability::Direct => return None,
        };
        let ingress = SubscriptionIngress {
            id: record.id,
            origin: record.origin,
            control: record.control.clone(),
        };
        let extension = record.extension.as_mut()?;
        Some(TakenExtensionSubscriptionRoute {
            origin: record.origin,
            extension: extension.extension,
            local_key: extension.local_key,
            scope: extension.scope,
            ingress,
            capability,
            route: extension.route.take()?,
        })
    }

    pub(crate) fn restore_entity_route(
        &mut self,
        subscription: SubscriptionId,
        route: EntitySubscriptionRoute,
    ) -> Result<(), EntitySubscriptionRoute> {
        let Some(record) = self
            .subscriptions
            .get_mut(subscription.slot)
            .filter(|record| record.id == subscription)
        else {
            return Err(route);
        };
        let Some(entity) = record.entity.as_mut() else {
            return Err(route);
        };
        if entity.route.is_some() {
            return Err(route);
        }
        entity.route = Some(route);
        Ok(())
    }

    pub(crate) fn restore_extension_route(
        &mut self,
        subscription: SubscriptionId,
        route: ExtensionSubscriptionRoute,
    ) -> Result<(), ExtensionSubscriptionRoute> {
        let Some(record) = self
            .subscriptions
            .get_mut(subscription.slot)
            .filter(|record| record.id == subscription)
        else {
            return Err(route);
        };
        let Some(extension) = record.extension.as_mut() else {
            return Err(route);
        };
        if extension.route.is_some() {
            return Err(route);
        }
        extension.route = Some(route);
        Ok(())
    }

    pub(crate) fn begin_close_owners(&self, owners: &[OwnerId], deadline: QuiescenceDeadline) {
        for slot in self.slots_for_owners(owners) {
            if let Some(subscription) = self.subscriptions.get(slot) {
                subscription.control.begin_close(deadline);
            }
        }
    }

    pub(crate) fn ids_for_owners(&self, owners: &[OwnerId]) -> Vec<SubscriptionId> {
        self.slots_for_owners(owners)
            .into_iter()
            .filter_map(|slot| {
                self.subscriptions
                    .get(slot)
                    .map(|subscription| subscription.id)
            })
            .collect()
    }

    pub(crate) fn quiescent_ids(&self) -> Vec<SubscriptionId> {
        self.subscriptions
            .values()
            .filter(|subscription| subscription.is_reapable())
            .map(|subscription| subscription.id)
            .collect()
    }

    pub(crate) fn failed_ids(&self) -> Vec<SubscriptionId> {
        self.subscriptions
            .values()
            .filter(|subscription| subscription.is_failed())
            .map(|subscription| subscription.id)
            .collect()
    }

    pub(crate) fn source_failure_diagnostics(&self) -> Vec<SourceFailureDiagnostic> {
        self.subscriptions
            .values()
            .filter_map(SubscriptionRecord::source_failure_diagnostic)
            .collect()
    }

    pub(crate) fn get(&self, id: SubscriptionId) -> Option<&SubscriptionRecord> {
        (id.runtime == self.runtime)
            .then(|| self.subscriptions.get(id.slot))
            .flatten()
            .filter(|record| record.id == id)
    }

    pub(crate) fn remove(&mut self, id: SubscriptionId) -> Option<SubscriptionRecord> {
        if id.runtime != self.runtime {
            return None;
        }
        let record = self.subscriptions.remove(id.slot)?;
        let remove_execution_owner = self
            .by_execution_owner
            .get_mut(&record.origin.owner())
            .is_some_and(|slots| {
                slots.remove(&id.slot);
                slots.is_empty()
            });
        if remove_execution_owner {
            self.by_execution_owner.remove(&record.origin.owner());
        }
        if let Some(target) = record
            .entity
            .as_ref()
            .map(EntitySubscriptionState::target_binding)
        {
            let remove_target_owner = self
                .by_target_owner
                .get_mut(&target.origin().owner())
                .is_some_and(|slots| {
                    slots.remove(&id.slot);
                    slots.is_empty()
                });
            if remove_target_owner {
                self.by_target_owner.remove(&target.origin().owner());
            }
        }
        Some(record)
    }

    pub(crate) fn remove_all(&mut self) -> Vec<SubscriptionRecord> {
        self.by_execution_owner.clear();
        self.by_target_owner.clear();
        self.subscriptions
            .drain()
            .map(|(_, record)| record)
            .collect()
    }

    fn slots_for_owners(&self, owners: &[OwnerId]) -> HashSet<SubscriptionSlot> {
        let mut slots = HashSet::new();
        for owner in owners {
            if let Some(owned) = self.by_execution_owner.get(owner) {
                slots.extend(owned.iter().copied());
            }
            if let Some(targeted) = self.by_target_owner.get(owner) {
                slots.extend(targeted.iter().copied());
            }
        }
        slots
    }
}
