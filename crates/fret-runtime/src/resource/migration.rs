#![cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U9a migration batch substrate is wired by the next transaction slice"
    )
)]

use std::collections::{HashMap, HashSet};

use crate::code_epoch::CodeEpoch;
use crate::owner::{CodeOrigin, OwnerId};

use super::{
    OwnedResourceDescriptor, Resource, ResourceId, ResourceRetention, ResourceSchema,
    ResourceSchemaSnapshot, ResourceSlotId, ResourceSnapshot, ResourceSnapshotScope, ScopeId,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MigrationRoute {
    resource: ResourceId,
    source_name: String,
    source_version: u32,
    target_name: String,
    target_version: u32,
}

/// Code-free schema routes accepted by new-epoch Resource reconstruction code.
#[derive(Debug, Default, Clone)]
pub struct ResourceMigrationRegistry {
    routes: HashSet<MigrationRoute>,
}

impl ResourceMigrationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<To: 'static>(
        &mut self,
        source: ResourceSchema,
        target: Resource<To>,
    ) -> Result<(), ResourceMigrationError> {
        target
            .validate()
            .map_err(|_| ResourceMigrationError::InvalidDeclaration {
                resource: target.id(),
            })?;
        if source.name().trim().is_empty() || source.version() == 0 {
            return Err(ResourceMigrationError::InvalidDeclaration {
                resource: target.id(),
            });
        }
        if target.retention() != ResourceRetention::SnapshotBytes {
            return Err(ResourceMigrationError::SnapshotNotAllowed {
                resource: target.id(),
            });
        }
        self.routes.insert(MigrationRoute {
            resource: target.id(),
            source_name: source.name().to_owned(),
            source_version: source.version(),
            target_name: target.schema().name().to_owned(),
            target_version: target.schema().version(),
        });
        Ok(())
    }

    pub(crate) fn validate<T: 'static>(
        &self,
        snapshot: &ResourceSnapshot,
        target: Resource<T>,
    ) -> Result<(), ResourceMigrationError> {
        if snapshot.resource_id() != target.id() {
            return Err(ResourceMigrationError::ResourceMismatch {
                source_resource: snapshot.resource_id(),
                target_resource: target.id(),
            });
        }
        let identity = snapshot.source_schema().name() == target.schema().name()
            && snapshot.source_schema().version() == target.schema().version();
        if identity {
            return Ok(());
        }
        let route = MigrationRoute {
            resource: target.id(),
            source_name: snapshot.source_schema().name().to_owned(),
            source_version: snapshot.source_schema().version(),
            target_name: target.schema().name().to_owned(),
            target_version: target.schema().version(),
        };
        if self.routes.contains(&route) {
            Ok(())
        } else {
            Err(ResourceMigrationError::RouteMissing {
                resource: target.id(),
                source_schema: snapshot.source_schema().name().to_owned(),
                source_version: snapshot.source_schema().version(),
                target_schema: target.schema().name().to_owned(),
                target_version: target.schema().version(),
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceMigrationError {
    #[error("Resource {resource:?} has an invalid migration declaration")]
    InvalidDeclaration { resource: ResourceId },
    #[error(
        "Resource migration source {source_resource:?} does not match target {target_resource:?}"
    )]
    ResourceMismatch {
        source_resource: ResourceId,
        target_resource: ResourceId,
    },
    #[error("Resource {resource:?} is transient and cannot register a migration")]
    SnapshotNotAllowed { resource: ResourceId },
    #[error(
        "Resource {resource:?} has no migration route from {source_schema}@{source_version} to {target_schema}@{target_version}"
    )]
    RouteMissing {
        resource: ResourceId,
        source_schema: String,
        source_version: u32,
        target_schema: String,
        target_version: u32,
    },
}

/// Exact live target for one Resource entry inside an Extension replacement transaction.
///
/// This identity is intentionally runtime-local. Stable schema and scope metadata live in each
/// token, while the live `ScopeId` prevents a token from being consumed for another scope
/// generation that happens to reuse the same stable key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ResourceMigrationTarget {
    pub(crate) scope: ScopeId,
    pub(crate) resource: ResourceId,
}

impl ResourceMigrationTarget {
    pub(crate) const fn new(scope: ScopeId, resource: ResourceId) -> Self {
        Self { scope, resource }
    }
}

/// Transaction identity shared by every token in one replacement batch.
///
/// The opening owner is generational, so this tuple cannot authenticate a later replacement even
/// when the Extension graph revisions happen to match after a process restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ResourceMigrationBatchBinding {
    pub(crate) source_root: OwnerId,
    pub(crate) target_root: OwnerId,
    pub(crate) epoch: CodeEpoch,
    pub(crate) base_revision: u64,
    pub(crate) target_revision: u64,
}

/// Exact source slot admitted for one pre-close migration capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResourceMigrationSourcePlan {
    pub(crate) slot: ResourceSlotId,
    pub(crate) origin: CodeOrigin,
    pub(crate) revision: u64,
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) source_scope: ResourceSnapshotScope,
    pub(crate) target: ResourceMigrationTarget,
}

struct ResourceMigrationToken {
    binding: ResourceMigrationBatchBinding,
    target: ResourceMigrationTarget,
    source_slot: ResourceSlotId,
    source_origin: CodeOrigin,
    source_revision: u64,
    source_schema: ResourceSchemaSnapshot,
    source_scope: ResourceSnapshotScope,
    payload: Box<[u8]>,
}

/// Open, reversible capture state for one Extension replacement.
///
/// This type is deliberately move-only and private to the runtime. Captured bytes do not authorize
/// owner close until every expected target has exactly one token and the batch is sealed.
pub(crate) struct CapturingResourceMigrationBatch {
    binding: ResourceMigrationBatchBinding,
    expected: HashSet<ResourceMigrationTarget>,
    tokens: HashMap<ResourceMigrationTarget, ResourceMigrationToken>,
}

impl CapturingResourceMigrationBatch {
    pub(crate) fn new(
        binding: ResourceMigrationBatchBinding,
        expected: impl IntoIterator<Item = ResourceMigrationTarget>,
    ) -> Result<Self, ResourceMigrationBatchError> {
        if binding.source_root == binding.target_root
            || binding.target_revision <= binding.base_revision
        {
            return Err(ResourceMigrationBatchError::InvalidBinding);
        }
        let mut exact = HashSet::new();
        for target in expected {
            if !exact.insert(target) {
                return Err(ResourceMigrationBatchError::DuplicateExpectedTarget { target });
            }
        }
        Ok(Self {
            binding,
            expected: exact,
            tokens: HashMap::new(),
        })
    }

    pub(crate) fn record(
        &mut self,
        source: &ResourceMigrationSourcePlan,
        payload: Box<[u8]>,
    ) -> Result<(), ResourceMigrationBatchError> {
        if !self.expected.contains(&source.target) {
            return Err(ResourceMigrationBatchError::UnexpectedTarget {
                target: source.target,
            });
        }
        if source.origin.owner() != self.binding.source_root
            || source.origin.epoch() != self.binding.epoch
        {
            return Err(ResourceMigrationBatchError::SourceBindingMismatch {
                target: source.target,
            });
        }
        if source.descriptor.id != source.target.resource {
            return Err(ResourceMigrationBatchError::SourceDescriptorMismatch {
                target: source.target,
            });
        }
        if source.descriptor.retention != ResourceRetention::SnapshotBytes {
            return Err(ResourceMigrationBatchError::SourceNotSnapshotBytes {
                target: source.target,
            });
        }
        if self.tokens.contains_key(&source.target) {
            return Err(ResourceMigrationBatchError::DuplicateCapturedTarget {
                target: source.target,
            });
        }
        let token = ResourceMigrationToken {
            binding: self.binding,
            target: source.target,
            source_slot: source.slot,
            source_origin: source.origin,
            source_revision: source.revision,
            source_schema: ResourceSchemaSnapshot::new(
                source.descriptor.schema_name.as_ref(),
                source.descriptor.schema_version,
            ),
            source_scope: source.source_scope,
            payload,
        };
        self.tokens.insert(source.target, token);
        Ok(())
    }

    pub(crate) fn seal(self) -> Result<SealedResourceMigrationBatch, ResourceMigrationBatchError> {
        if self.tokens.len() != self.expected.len() {
            return Err(ResourceMigrationBatchError::MissingTargets {
                expected: self.expected.len(),
                captured: self.tokens.len(),
            });
        }
        Ok(SealedResourceMigrationBatch {
            binding: self.binding,
            tokens: self.tokens,
        })
    }
}

/// Code-free, single-use migration payload admitted across the destructive owner-close boundary.
pub(crate) struct SealedResourceMigrationBatch {
    binding: ResourceMigrationBatchBinding,
    tokens: HashMap<ResourceMigrationTarget, ResourceMigrationToken>,
}

impl SealedResourceMigrationBatch {
    pub(crate) fn consume(
        &mut self,
        binding: ResourceMigrationBatchBinding,
        target: ResourceMigrationTarget,
    ) -> Result<ResourceMigrationInput, ResourceMigrationBatchError> {
        if self.binding != binding {
            return Err(ResourceMigrationBatchError::TransactionMismatch);
        }
        let token = self
            .tokens
            .remove(&target)
            .ok_or(ResourceMigrationBatchError::TokenUnavailable { target })?;
        debug_assert_eq!(token.binding, binding);
        debug_assert_eq!(token.target, target);
        Ok(ResourceMigrationInput {
            binding: token.binding,
            target: token.target,
            source_slot: token.source_slot,
            source_origin: token.source_origin,
            source_revision: token.source_revision,
            source_schema: token.source_schema,
            source_scope: token.source_scope,
            payload: token.payload,
        })
    }

    pub(crate) fn finish(self) -> Result<(), ResourceMigrationBatchError> {
        if self.tokens.is_empty() {
            Ok(())
        } else {
            Err(ResourceMigrationBatchError::TokensRemaining {
                count: self.tokens.len(),
            })
        }
    }
}

/// One token removed from a sealed batch and handed to exactly one new-generation decoder.
pub(crate) struct ResourceMigrationInput {
    binding: ResourceMigrationBatchBinding,
    target: ResourceMigrationTarget,
    source_slot: ResourceSlotId,
    source_origin: CodeOrigin,
    source_revision: u64,
    source_schema: ResourceSchemaSnapshot,
    source_scope: ResourceSnapshotScope,
    payload: Box<[u8]>,
}

impl ResourceMigrationInput {
    pub(crate) fn binding(&self) -> ResourceMigrationBatchBinding {
        self.binding
    }

    pub(crate) fn target(&self) -> ResourceMigrationTarget {
        self.target
    }

    pub(crate) fn source_slot(&self) -> ResourceSlotId {
        self.source_slot
    }

    pub(crate) fn source_origin(&self) -> CodeOrigin {
        self.source_origin
    }

    pub(crate) fn source_revision(&self) -> u64 {
        self.source_revision
    }

    pub(crate) fn source_schema(&self) -> &ResourceSchemaSnapshot {
        &self.source_schema
    }

    pub(crate) fn source_scope(&self) -> ResourceSnapshotScope {
        self.source_scope
    }

    pub(crate) fn payload(&self) -> &[u8] {
        &self.payload
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ResourceMigrationBatchError {
    #[error("Resource migration batch has an invalid owner or graph-revision binding")]
    InvalidBinding,
    #[error("Resource migration target {target:?} is declared more than once")]
    DuplicateExpectedTarget { target: ResourceMigrationTarget },
    #[error("Resource migration capture produced undeclared target {target:?}")]
    UnexpectedTarget { target: ResourceMigrationTarget },
    #[error("Resource migration target {target:?} was captured more than once")]
    DuplicateCapturedTarget { target: ResourceMigrationTarget },
    #[error("Resource migration target {target:?} does not belong to the departing owner/epoch")]
    SourceBindingMismatch { target: ResourceMigrationTarget },
    #[error("Resource migration source descriptor does not match target {target:?}")]
    SourceDescriptorMismatch { target: ResourceMigrationTarget },
    #[error("Resource migration source {target:?} is not retained as snapshot bytes")]
    SourceNotSnapshotBytes { target: ResourceMigrationTarget },
    #[error(
        "Resource migration batch is incomplete: expected {expected} targets, captured {captured}"
    )]
    MissingTargets { expected: usize, captured: usize },
    #[error("Resource migration batch belongs to another Extension transaction")]
    TransactionMismatch,
    #[error("Resource migration token for {target:?} is missing or was already consumed")]
    TokenUnavailable { target: ResourceMigrationTarget },
    #[error("Resource migration batch still contains {count} unconsumed tokens")]
    TokensRemaining { count: usize },
}

#[cfg(test)]
mod tests {
    use static_assertions::assert_not_impl_any;

    use super::*;
    use crate::Application;
    use crate::owner::OwnerKind;
    use crate::resource::{ResourceScopes, ScopeKey};

    const FIRST: Resource<u32> = Resource::snapshot_bytes(
        ResourceId::from_u128(0x9a01),
        "migration-batch-first",
        1,
        ResourceScopes::APP,
    );
    const SECOND: Resource<u32> = Resource::snapshot_bytes(
        ResourceId::from_u128(0x9a02),
        "migration-batch-second",
        1,
        ResourceScopes::APP,
    );

    struct Fixture {
        app: Application,
        binding: ResourceMigrationBatchBinding,
        first: ResourceMigrationSourcePlan,
        second: ResourceMigrationSourcePlan,
    }

    fn fixture() -> Fixture {
        let mut app = Application::new();
        let scope = app.app_scope();
        let first = app.provide_resource(scope, FIRST, 11).unwrap();
        let second = app.provide_resource(scope, SECOND, 22).unwrap();
        app.take_resource_changes();
        let source_root = app.owner();
        let source_origin = app.owner_origin(source_root).unwrap();
        let target_root = app
            .create_owner_internal(OwnerKind::Extension, Some(source_root))
            .unwrap();
        let snapshot_scope = app
            .runtime()
            .resource_scopes
            .borrow()
            .snapshot_descriptor(scope)
            .unwrap();
        debug_assert_eq!(snapshot_scope.key(), ScopeKey::APP);
        let binding = ResourceMigrationBatchBinding {
            source_root,
            target_root,
            epoch: app.code_epoch(),
            base_revision: 4,
            target_revision: 5,
        };
        let first_plan = ResourceMigrationSourcePlan {
            slot: first.id(),
            origin: source_origin,
            revision: first.revision(&app).unwrap(),
            descriptor: OwnedResourceDescriptor::from_resource(FIRST),
            source_scope: snapshot_scope,
            target: ResourceMigrationTarget::new(scope, FIRST.id()),
        };
        let second_plan = ResourceMigrationSourcePlan {
            slot: second.id(),
            origin: source_origin,
            revision: second.revision(&app).unwrap(),
            descriptor: OwnedResourceDescriptor::from_resource(SECOND),
            source_scope: snapshot_scope,
            target: ResourceMigrationTarget::new(scope, SECOND.id()),
        };
        Fixture {
            app,
            binding,
            first: first_plan,
            second: second_plan,
        }
    }

    #[test]
    fn migration_batch_and_tokens_are_move_only() {
        assert_not_impl_any!(CapturingResourceMigrationBatch: Clone, Copy);
        assert_not_impl_any!(SealedResourceMigrationBatch: Clone, Copy);
        assert_not_impl_any!(ResourceMigrationInput: Clone, Copy);
    }

    #[test]
    fn migration_batch_rejects_duplicate_missing_and_unexpected_targets() {
        let fixture = fixture();
        let mut invalid_binding = fixture.binding;
        invalid_binding.target_revision = invalid_binding.base_revision;
        assert!(matches!(
            CapturingResourceMigrationBatch::new(invalid_binding, [fixture.first.target]),
            Err(ResourceMigrationBatchError::InvalidBinding)
        ));
        assert!(matches!(
            CapturingResourceMigrationBatch::new(
                fixture.binding,
                [fixture.first.target, fixture.first.target],
            ),
            Err(ResourceMigrationBatchError::DuplicateExpectedTarget { .. })
        ));

        let mut batch = CapturingResourceMigrationBatch::new(
            fixture.binding,
            [fixture.first.target, fixture.second.target],
        )
        .unwrap();
        batch
            .record(&fixture.first, vec![1, 2, 3].into_boxed_slice())
            .unwrap();
        assert!(matches!(
            batch.seal(),
            Err(ResourceMigrationBatchError::MissingTargets {
                expected: 2,
                captured: 1,
            })
        ));

        let foreign =
            ResourceMigrationTarget::new(fixture.first.target.scope, ResourceId::from_u128(0x9aff));
        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        let mut foreign_plan = fixture.first.clone();
        foreign_plan.target = foreign;
        assert!(matches!(
            batch.record(&foreign_plan, Vec::new().into_boxed_slice()),
            Err(ResourceMigrationBatchError::UnexpectedTarget { target }) if target == foreign
        ));

        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        let mut transient = fixture.first.clone();
        transient.descriptor.retention = ResourceRetention::Transient;
        assert!(matches!(
            batch.record(&transient, Vec::new().into_boxed_slice()),
            Err(ResourceMigrationBatchError::SourceNotSnapshotBytes { .. })
        ));
    }

    #[test]
    fn migration_token_rejects_foreign_transaction_without_being_consumed() {
        let fixture = fixture();
        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        batch
            .record(&fixture.first, vec![4, 5, 6].into_boxed_slice())
            .unwrap();
        assert!(matches!(
            batch.record(&fixture.first, vec![9].into_boxed_slice()),
            Err(ResourceMigrationBatchError::DuplicateCapturedTarget { .. })
        ));
        let mut batch = batch.seal().unwrap();
        let mut foreign = fixture.binding;
        foreign.target_revision += 1;

        assert!(matches!(
            batch.consume(foreign, fixture.first.target),
            Err(ResourceMigrationBatchError::TransactionMismatch)
        ));

        let input = batch
            .consume(fixture.binding, fixture.first.target)
            .unwrap();
        assert_eq!(input.binding(), fixture.binding);
        assert_eq!(input.target(), fixture.first.target);
        assert_eq!(input.source_slot(), fixture.first.slot);
        assert_eq!(input.source_origin(), fixture.first.origin);
        assert_eq!(input.source_revision(), fixture.first.revision);
        assert_eq!(input.source_schema().name(), "migration-batch-first");
        assert_eq!(input.source_schema().version(), 1);
        assert_eq!(input.source_scope(), fixture.first.source_scope);
        assert_eq!(input.payload(), &[4, 5, 6]);
        assert!(matches!(
            batch.consume(fixture.binding, fixture.first.target),
            Err(ResourceMigrationBatchError::TokenUnavailable { .. })
        ));
        batch.finish().unwrap();
    }

    #[test]
    fn erased_capture_restores_every_source_without_revision_or_change() {
        let mut fixture = fixture();
        let first_revision = fixture.first.revision;
        let second_revision = fixture.second.revision;
        let mut batch = CapturingResourceMigrationBatch::new(
            fixture.binding,
            [fixture.first.target, fixture.second.target],
        )
        .unwrap();

        let first = fixture
            .app
            .runtime()
            .resources
            .borrow_mut()
            .take_erased_for_migration(&fixture.first)
            .unwrap();
        assert_eq!(first.value.downcast_ref::<u32>(), Some(&11));
        fixture
            .app
            .runtime()
            .resources
            .borrow_mut()
            .restore_erased_after_migration(first)
            .unwrap();
        batch
            .record(&fixture.first, vec![11].into_boxed_slice())
            .unwrap();

        let second = fixture
            .app
            .runtime()
            .resources
            .borrow_mut()
            .take_erased_for_migration(&fixture.second)
            .unwrap();
        assert_eq!(second.value.downcast_ref::<u32>(), Some(&22));
        // Model the second encoder returning an ordinary error: restore the exact slot and discard
        // the still-open batch rather than crossing the owner-close boundary.
        fixture
            .app
            .runtime()
            .resources
            .borrow_mut()
            .restore_erased_after_migration(second)
            .unwrap();
        drop(batch);

        assert_eq!(
            fixture
                .app
                .read_resource(fixture.first.target.scope, FIRST, |value| *value)
                .unwrap(),
            11
        );
        assert_eq!(
            fixture
                .app
                .read_resource(fixture.second.target.scope, SECOND, |value| *value)
                .unwrap(),
            22
        );
        assert_eq!(
            fixture
                .app
                .runtime()
                .resources
                .borrow()
                .revision(fixture.first.slot)
                .unwrap(),
            first_revision
        );
        assert_eq!(
            fixture
                .app
                .runtime()
                .resources
                .borrow()
                .revision(fixture.second.slot)
                .unwrap(),
            second_revision
        );
        assert!(fixture.app.take_resource_changes().is_empty());
    }

    #[test]
    fn sealed_batch_finish_rejects_unconsumed_tokens() {
        let fixture = fixture();
        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        batch
            .record(&fixture.first, Vec::new().into_boxed_slice())
            .unwrap();
        assert!(matches!(
            batch.seal().unwrap().finish(),
            Err(ResourceMigrationBatchError::TokensRemaining { count: 1 })
        ));
    }
}
