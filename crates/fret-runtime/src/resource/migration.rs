use std::any::{Any, TypeId};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::application::RuntimeInner;
use crate::census::{CarrierId, TransferableCodeCarrier};
use crate::code_epoch::CodeEpoch;
use crate::code_registry::{CodeEntry, CodeRegistry, CodeSlotId, RestoreCodeError, TakeCodeError};
use crate::owner::{CodeOrigin, OwnerId};

use super::{
    OwnedResourceDescriptor, Resource, ResourceCodecError, ResourceId, ResourceProviderAuthority,
    ResourceRetention, ResourceSchema, ResourceSchemaSnapshot, ResourceSlotId, ResourceSnapshot,
    ResourceSnapshotScope, ScopeId,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MigrationRoute {
    resource: ResourceId,
    provider: ResourceProviderAuthority,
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
            provider: target.provider_authority(),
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
        if snapshot.provider_authority() != target.provider_authority() {
            return Err(ResourceMigrationError::ProviderAuthorityMismatch {
                resource: target.id(),
                expected: target.provider_authority(),
                actual: snapshot.provider_authority(),
            });
        }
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
            provider: target.provider_authority(),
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

/// Typed, caller-owned migration code before an Extension transaction admits it.
///
/// This is runtime-private mechanism. The final third-party spelling belongs to U8a's focused
/// `fret::resource` author surface rather than the low-level registrar.
type TypedResourceMigrationEncode<T> = dyn Fn(&T) -> Result<Vec<u8>, ResourceCodecError>;
type TypedResourceMigrationDecode<T> =
    dyn Fn(&ResourceSchemaSnapshot, &[u8]) -> Result<T, ResourceCodecError>;

/// Move-only typed Resource migration code captured by an inert Extension builder.
///
/// The accepted source schemas are code-free route declarations. Encoder and decoder code remains
/// an unadmitted author value until an Extension install or replacement transaction binds it to
/// the exact opening owner generation.
#[must_use = "pass the Resource migration to ExtensionBuilder::provide_migratable_app_resource"]
pub struct ResourceMigration<T> {
    codec: TypedResourceMigrationCodec<T>,
}

impl<T: 'static> ResourceMigration<T> {
    /// Declare the exact source schemas accepted by one target Resource generation.
    ///
    /// Every generation that may later be used as a migration source must also declare an
    /// encoder. The target Resource schema is accepted implicitly; `accepted_sources` adds exact
    /// older schema routes that this decoder understands.
    pub fn new(
        accepted_sources: impl IntoIterator<Item = ResourceSchema>,
        encode: impl Fn(&T) -> Result<Vec<u8>, ResourceCodecError> + 'static,
        decode: impl Fn(&ResourceSchemaSnapshot, &[u8]) -> Result<T, ResourceCodecError> + 'static,
    ) -> Self {
        Self {
            codec: TypedResourceMigrationCodec::new(accepted_sources, encode, decode),
        }
    }

    pub(crate) fn into_codec(self) -> TypedResourceMigrationCodec<T> {
        self.codec
    }

    pub(crate) fn from_codec(codec: TypedResourceMigrationCodec<T>) -> Self {
        Self { codec }
    }
}

impl<T> std::fmt::Debug for ResourceMigration<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ResourceMigration")
            .field("accepted_source_count", &self.codec.accepted_sources.len())
            .field("value_type", &std::any::type_name::<T>())
            .finish_non_exhaustive()
    }
}

pub(crate) struct TypedResourceMigrationCodec<T> {
    accepted_sources: Vec<ResourceSchema>,
    encode: Box<TypedResourceMigrationEncode<T>>,
    decode: Box<TypedResourceMigrationDecode<T>>,
}

impl<T: 'static> TypedResourceMigrationCodec<T> {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a still owns the production third-party migration-codec builder"
        )
    )]
    pub(crate) fn new(
        accepted_sources: impl IntoIterator<Item = ResourceSchema>,
        encode: impl Fn(&T) -> Result<Vec<u8>, ResourceCodecError> + 'static,
        decode: impl Fn(&ResourceSchemaSnapshot, &[u8]) -> Result<T, ResourceCodecError> + 'static,
    ) -> Self {
        Self {
            accepted_sources: accepted_sources.into_iter().collect(),
            encode: Box::new(encode),
            decode: Box::new(decode),
        }
    }

    pub(crate) fn validate(&self, target: Resource<T>) -> Result<(), ResourceMigrationError> {
        target
            .validate()
            .map_err(|_| ResourceMigrationError::InvalidDeclaration {
                resource: target.id(),
            })?;
        if target.retention() != ResourceRetention::SnapshotBytes {
            return Err(ResourceMigrationError::SnapshotNotAllowed {
                resource: target.id(),
            });
        }
        if self
            .accepted_sources
            .iter()
            .any(|source| source.name().trim().is_empty() || source.version() == 0)
        {
            return Err(ResourceMigrationError::InvalidDeclaration {
                resource: target.id(),
            });
        }
        Ok(())
    }

    pub(crate) fn erase(
        self,
        target: Resource<T>,
    ) -> Result<ErasedResourceMigrationCodec, ResourceMigrationError> {
        self.validate(target)?;
        let mut accepted_sources = self
            .accepted_sources
            .into_iter()
            .map(|source| ResourceSchemaSnapshot::new(source.name(), source.version()))
            .collect::<Vec<_>>();
        accepted_sources.sort_by(|left, right| {
            (left.name(), left.version()).cmp(&(right.name(), right.version()))
        });
        accepted_sources.dedup_by(|left, right| {
            left.name() == right.name() && left.version() == right.version()
        });
        let descriptor = OwnedResourceMigrationCodecDescriptor {
            resource: target.id(),
            provider: target.provider_authority(),
            target_schema: ResourceSchemaSnapshot::new(
                target.schema().name(),
                target.schema().version(),
            ),
            accepted_sources: Arc::from(accepted_sources),
        };
        let resource = target.id();
        let encode = self.encode;
        let decode = self.decode;
        Ok(ErasedResourceMigrationCodec {
            descriptor,
            target_type: TypeId::of::<T>(),
            encode: Box::new(move |value| {
                let value = value
                    .downcast_ref::<T>()
                    .ok_or(ResourceMigrationCodecInvokeError::TypeMismatch { resource })?;
                let encoded = encode(value).map_err(ResourceMigrationCodecInvokeError::Codec)?;
                let payload = encoded.as_slice().to_vec().into_boxed_slice();
                drop(encoded);
                Ok(payload)
            }),
            decode: Box::new(move |input| {
                let value = decode(input.source_schema(), input.payload())
                    .map_err(ResourceMigrationCodecInvokeError::Codec)?;
                Ok(Box::new(value))
            }),
        })
    }
}

/// Owned, code-free route metadata retained outside the codec registry entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnedResourceMigrationCodecDescriptor {
    resource: ResourceId,
    provider: ResourceProviderAuthority,
    target_schema: ResourceSchemaSnapshot,
    accepted_sources: Arc<[ResourceSchemaSnapshot]>,
}

impl OwnedResourceMigrationCodecDescriptor {
    pub(crate) fn resource(&self) -> ResourceId {
        self.resource
    }

    pub(crate) fn provider(&self) -> ResourceProviderAuthority {
        self.provider
    }

    pub(crate) fn target_schema(&self) -> &ResourceSchemaSnapshot {
        &self.target_schema
    }

    #[cfg(test)]
    pub(crate) fn accepted_sources(&self) -> &[ResourceSchemaSnapshot] {
        &self.accepted_sources
    }

    pub(crate) fn accepts(&self, source: &ResourceSchemaSnapshot) -> bool {
        (self.target_schema.name() == source.name()
            && self.target_schema.version() == source.version())
            || self.accepted_sources.iter().any(|accepted| {
                accepted.name() == source.name() && accepted.version() == source.version()
            })
    }
}

type ErasedResourceMigrationEncode =
    dyn Fn(&dyn Any) -> Result<Box<[u8]>, ResourceMigrationCodecInvokeError>;
type ErasedResourceMigrationDecode =
    dyn Fn(ResourceMigrationInput) -> Result<Box<dyn Any>, ResourceMigrationCodecInvokeError>;

/// Owner-bound executable codec stored only in the runtime code registry.
pub(crate) struct ErasedResourceMigrationCodec {
    descriptor: OwnedResourceMigrationCodecDescriptor,
    target_type: TypeId,
    encode: Box<ErasedResourceMigrationEncode>,
    decode: Box<ErasedResourceMigrationDecode>,
}

impl ErasedResourceMigrationCodec {
    pub(crate) fn descriptor(&self) -> &OwnedResourceMigrationCodecDescriptor {
        &self.descriptor
    }

    pub(crate) fn target_type(&self) -> TypeId {
        self.target_type
    }

    pub(crate) fn encode(
        &self,
        value: &dyn Any,
    ) -> Result<Box<[u8]>, ResourceMigrationCodecInvokeError> {
        (self.encode)(value)
    }

    pub(crate) fn decode(
        &self,
        input: ResourceMigrationInput,
    ) -> Result<Box<dyn Any>, ResourceMigrationCodecInvokeError> {
        if input.target().resource != self.descriptor.resource {
            return Err(ResourceMigrationCodecInvokeError::TargetMismatch {
                expected: self.descriptor.resource,
                actual: input.target().resource,
            });
        }
        if !self.descriptor.accepts(input.source_schema()) {
            return Err(ResourceMigrationCodecInvokeError::RouteMissing {
                resource: self.descriptor.resource,
                source_schema: input.source_schema().name().to_owned(),
                source_version: input.source_schema().version(),
                target_schema: self.descriptor.target_schema.name().to_owned(),
                target_version: self.descriptor.target_schema.version(),
            });
        }
        (self.decode)(input)
    }
}

impl std::fmt::Debug for ErasedResourceMigrationCodec {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ErasedResourceMigrationCodec")
            .field("descriptor", &self.descriptor)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ResourceMigrationCodecInvokeError {
    #[error("Resource migration codec expected typed value for {resource:?}")]
    TypeMismatch { resource: ResourceId },
    #[error("Resource migration codec target mismatch: expected {expected:?}, got {actual:?}")]
    TargetMismatch {
        expected: ResourceId,
        actual: ResourceId,
    },
    #[error(
        "Resource {resource:?} has no codec route from {source_schema}@{source_version} to {target_schema}@{target_version}"
    )]
    RouteMissing {
        resource: ResourceId,
        source_schema: String,
        source_version: u32,
        target_schema: String,
        target_version: u32,
    },
    #[error("Resource migration codec failed: {0}")]
    Codec(ResourceCodecError),
}

impl ResourceMigrationCodecInvokeError {
    pub(crate) fn into_migration_error(self, resource: ResourceId) -> ResourceMigrationError {
        match self {
            Self::TypeMismatch { .. } => ResourceMigrationError::CodecTypeMismatch { resource },
            Self::TargetMismatch { actual, .. } => ResourceMigrationError::ResourceMismatch {
                source_resource: actual,
                target_resource: resource,
            },
            Self::RouteMissing {
                source_schema,
                source_version,
                target_schema,
                target_version,
                ..
            } => ResourceMigrationError::RouteMissing {
                resource,
                source_schema,
                source_version,
                target_schema,
                target_version,
            },
            Self::Codec(error) => ResourceMigrationError::Codec { resource, error },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ResourceMigrationCodecId {
    origin: CodeOrigin,
    slot: CodeSlotId,
}

#[derive(Debug, Clone)]
struct ResourceMigrationCodecRegistration {
    id: ResourceMigrationCodecId,
    type_id: TypeId,
    descriptor: OwnedResourceMigrationCodecDescriptor,
}

pub(crate) type ResourceMigrationCodecEntry =
    CodeEntry<ErasedResourceMigrationCodec, ResourceMigrationTarget>;

/// One exact encoder temporarily removed while its departing Resource is captured.
///
/// The registry slot and carrier registration remain live. Callers must restore this value before
/// returning from the reversible capture boundary or quarantine it behind a restart-only census
/// blocker.
pub(crate) struct TakenResourceMigrationCodec {
    id: ResourceMigrationCodecId,
    target: ResourceMigrationTarget,
    type_id: TypeId,
    descriptor: OwnedResourceMigrationCodecDescriptor,
    entry: ResourceMigrationCodecEntry,
}

impl TakenResourceMigrationCodec {
    pub(crate) fn origin(&self) -> CodeOrigin {
        self.entry.origin
    }

    pub(crate) fn value(&self) -> &ErasedResourceMigrationCodec {
        &self.entry.value
    }
}

pub(crate) struct RestoreResourceMigrationCodecError {
    pub(crate) error: ResourceMigrationError,
    pub(crate) taken: TakenResourceMigrationCodec,
}

impl std::fmt::Debug for RestoreResourceMigrationCodecError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RestoreResourceMigrationCodecError")
            .field("error", &self.error)
            .field("target", &self.taken.target)
            .finish_non_exhaustive()
    }
}

#[derive(Default)]
pub(crate) struct ResourceMigrationCodecRegistry {
    entries: CodeRegistry<ErasedResourceMigrationCodec, ResourceMigrationTarget>,
    registrations: HashMap<ResourceMigrationTarget, ResourceMigrationCodecRegistration>,
}

impl ResourceMigrationCodecRegistry {
    pub(crate) fn insert(
        &mut self,
        runtime: &RuntimeInner,
        target: ResourceMigrationTarget,
        expected_origin: CodeOrigin,
        expected_type: TypeId,
        carrier: TransferableCodeCarrier<ErasedResourceMigrationCodec>,
    ) -> Result<ResourceMigrationCodecId, Box<ResourceMigrationCodecInsertFailure>> {
        let error = if self.registrations.contains_key(&target) {
            Some(ResourceMigrationCodecRegistryError::DuplicateTarget { target })
        } else if !carrier.belongs_to(runtime) {
            Some(ResourceMigrationCodecRegistryError::ForeignRuntime { target })
        } else if carrier.origin() != expected_origin {
            Some(ResourceMigrationCodecRegistryError::OriginMismatch { target })
        } else if carrier.value_ref().descriptor().resource() != target.resource {
            Some(ResourceMigrationCodecRegistryError::DescriptorMismatch { target })
        } else if carrier.value_ref().target_type() != expected_type {
            Some(ResourceMigrationCodecRegistryError::TypeMismatch { target })
        } else {
            None
        };
        if let Some(error) = error {
            return Err(Box::new(ResourceMigrationCodecInsertFailure {
                error,
                carrier,
            }));
        }

        let descriptor = carrier.value_ref().descriptor().clone();
        let (origin, raw_carrier, codec) = carrier.into_registered_parts(runtime);
        let slot = self.entries.insert(codec, origin, target, raw_carrier);
        let id = ResourceMigrationCodecId { origin, slot };
        let previous = self.registrations.insert(
            target,
            ResourceMigrationCodecRegistration {
                id,
                type_id: expected_type,
                descriptor,
            },
        );
        debug_assert!(previous.is_none());
        Ok(id)
    }

    pub(crate) fn descriptor(
        &self,
        target: ResourceMigrationTarget,
    ) -> Option<&OwnedResourceMigrationCodecDescriptor> {
        self.registrations
            .get(&target)
            .map(|registration| &registration.descriptor)
    }

    #[cfg(test)]
    pub(crate) fn registration_origin(
        &self,
        target: ResourceMigrationTarget,
    ) -> Option<CodeOrigin> {
        self.registrations
            .get(&target)
            .map(|registration| registration.id.origin)
    }

    #[cfg(test)]
    pub(crate) fn registration_type(&self, target: ResourceMigrationTarget) -> Option<TypeId> {
        self.registrations
            .get(&target)
            .map(|registration| registration.type_id)
    }

    pub(crate) fn validate_for_invocation(
        &self,
        target: ResourceMigrationTarget,
        expected_origin: CodeOrigin,
        expected_type: TypeId,
    ) -> Result<(), ResourceMigrationError> {
        let registration =
            self.registrations
                .get(&target)
                .ok_or(ResourceMigrationError::CodecMissing {
                    resource: target.resource,
                })?;
        if registration.id.origin != expected_origin {
            return Err(ResourceMigrationError::CodecOriginMismatch {
                resource: target.resource,
            });
        }
        if registration.type_id != expected_type {
            return Err(ResourceMigrationError::CodecTypeMismatch {
                resource: target.resource,
            });
        }
        let (origin, metadata) = self
            .entries
            .resolve(registration.id.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => ResourceMigrationError::CodecMissing {
                    resource: target.resource,
                },
                TakeCodeError::Busy => ResourceMigrationError::CodecBusy {
                    resource: target.resource,
                },
            })?;
        if origin != expected_origin || metadata != target {
            return Err(ResourceMigrationError::CodecOriginMismatch {
                resource: target.resource,
            });
        }
        Ok(())
    }

    pub(crate) fn take_for_invocation(
        &mut self,
        target: ResourceMigrationTarget,
        expected_origin: CodeOrigin,
        expected_type: TypeId,
    ) -> Result<TakenResourceMigrationCodec, ResourceMigrationError> {
        self.validate_for_invocation(target, expected_origin, expected_type)?;
        let registration = self
            .registrations
            .get(&target)
            .cloned()
            .expect("a validated migration codec retains one registration");
        let entry = self
            .entries
            .take(registration.id.slot)
            .map_err(|error| match error {
                TakeCodeError::Stale => ResourceMigrationError::CodecMissing {
                    resource: target.resource,
                },
                TakeCodeError::Busy => ResourceMigrationError::CodecBusy {
                    resource: target.resource,
                },
            })?;
        debug_assert_eq!(entry.origin, expected_origin);
        debug_assert_eq!(entry.metadata, target);
        Ok(TakenResourceMigrationCodec {
            id: registration.id,
            target,
            type_id: registration.type_id,
            descriptor: registration.descriptor,
            entry,
        })
    }

    pub(crate) fn restore_after_invocation(
        &mut self,
        taken: TakenResourceMigrationCodec,
    ) -> Result<(), Box<RestoreResourceMigrationCodecError>> {
        let Some(registration) = self.registrations.get(&taken.target) else {
            return Err(Box::new(RestoreResourceMigrationCodecError {
                error: ResourceMigrationError::CodecMissing {
                    resource: taken.target.resource,
                },
                taken,
            }));
        };
        if registration.id != taken.id
            || registration.type_id != taken.type_id
            || registration.descriptor != taken.descriptor
            || taken.entry.origin != taken.id.origin
            || taken.entry.metadata != taken.target
        {
            return Err(Box::new(RestoreResourceMigrationCodecError {
                error: ResourceMigrationError::CodecOriginMismatch {
                    resource: taken.target.resource,
                },
                taken,
            }));
        }
        let slot = taken.id.slot;
        let value = taken.entry.value;
        self.entries.restore(slot, value).map_err(|error| {
            let (error, value) = match error {
                RestoreCodeError::Stale(value) => (
                    ResourceMigrationError::CodecMissing {
                        resource: taken.target.resource,
                    },
                    value,
                ),
                RestoreCodeError::Busy(value) => (
                    ResourceMigrationError::CodecBusy {
                        resource: taken.target.resource,
                    },
                    value,
                ),
            };
            Box::new(RestoreResourceMigrationCodecError {
                error,
                taken: TakenResourceMigrationCodec {
                    entry: ResourceMigrationCodecEntry {
                        value,
                        origin: taken.entry.origin,
                        metadata: taken.entry.metadata,
                        carrier: taken.entry.carrier,
                    },
                    ..taken
                },
            })
        })
    }

    pub(crate) fn carrier_ids_for_owners(
        &self,
        owners: &[OwnerId],
    ) -> Result<Vec<CarrierId>, TakeCodeError> {
        self.entries.carrier_ids_for_owners(owners)
    }

    pub(crate) fn validate_remove_scopes_and_owners(
        &self,
        scopes: &[ScopeId],
        owners: &[OwnerId],
    ) -> Result<(), TakeCodeError> {
        self.selected_slots(scopes, owners).map(|_| ())
    }

    pub(crate) fn remove_scopes_and_owners(
        &mut self,
        scopes: &[ScopeId],
        owners: &[OwnerId],
    ) -> Result<Vec<ResourceMigrationCodecEntry>, TakeCodeError> {
        let slots = self.selected_slots(scopes, owners)?;
        let mut removed = Vec::with_capacity(slots.len());
        for slot in slots {
            let entry = self.entries.remove(slot)?;
            let registration = self.registrations.remove(&entry.metadata);
            debug_assert!(registration.is_some());
            removed.push(entry);
        }
        Ok(removed)
    }

    pub(crate) fn remove_owners(
        &mut self,
        owners: &[OwnerId],
    ) -> Result<Vec<ResourceMigrationCodecEntry>, TakeCodeError> {
        let entries = self.entries.remove_owners(owners)?;
        for entry in &entries {
            let registration = self.registrations.remove(&entry.metadata);
            debug_assert!(registration.is_some());
        }
        Ok(entries)
    }

    pub(crate) fn remove_all(&mut self) -> Result<Vec<ResourceMigrationCodecEntry>, TakeCodeError> {
        let entries = self.entries.remove_all()?;
        self.registrations.clear();
        Ok(entries)
    }

    fn selected_slots(
        &self,
        scopes: &[ScopeId],
        owners: &[OwnerId],
    ) -> Result<BTreeSet<CodeSlotId>, TakeCodeError> {
        let scopes: HashSet<_> = scopes.iter().copied().collect();
        let owners: HashSet<_> = owners.iter().copied().collect();
        let mut slots = BTreeSet::new();
        for (target, registration) in &self.registrations {
            if !scopes.contains(&target.scope) && !owners.contains(&registration.id.origin.owner())
            {
                continue;
            }
            let (origin, metadata) = self.entries.resolve(registration.id.slot)?;
            if origin != registration.id.origin || metadata != *target {
                return Err(TakeCodeError::Stale);
            }
            slots.insert(registration.id.slot);
        }
        Ok(slots)
    }
}

pub(crate) struct ResourceMigrationCodecInsertFailure {
    error: ResourceMigrationCodecRegistryError,
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the rejected carrier must remain owned until the failure is dropped"
        )
    )]
    carrier: TransferableCodeCarrier<ErasedResourceMigrationCodec>,
}

impl ResourceMigrationCodecInsertFailure {
    #[cfg(test)]
    pub(crate) fn error(&self) -> &ResourceMigrationCodecRegistryError {
        &self.error
    }

    #[cfg(test)]
    pub(crate) fn into_carrier(self) -> TransferableCodeCarrier<ErasedResourceMigrationCodec> {
        self.carrier
    }
}

impl std::fmt::Debug for ResourceMigrationCodecInsertFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ResourceMigrationCodecInsertFailure")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ResourceMigrationCodecRegistryError {
    #[error("Resource migration codec target {target:?} already has a live registration")]
    DuplicateTarget { target: ResourceMigrationTarget },
    #[error("Resource migration codec target {target:?} belongs to another runtime")]
    ForeignRuntime { target: ResourceMigrationTarget },
    #[error("Resource migration codec target {target:?} belongs to another owner or epoch")]
    OriginMismatch { target: ResourceMigrationTarget },
    #[error("Resource migration codec descriptor does not match target {target:?}")]
    DescriptorMismatch { target: ResourceMigrationTarget },
    #[error("Resource migration codec typed value does not match target {target:?}")]
    TypeMismatch { target: ResourceMigrationTarget },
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
    #[error(
        "Resource {resource:?} migration requires provider {expected:?}, but the source is bound to {actual:?}"
    )]
    ProviderAuthorityMismatch {
        resource: ResourceId,
        expected: ResourceProviderAuthority,
        actual: ResourceProviderAuthority,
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
    #[error("Resource {resource:?} has no live migration codec")]
    CodecMissing { resource: ResourceId },
    #[error("Resource {resource:?} migration codec is already being invoked")]
    CodecBusy { resource: ResourceId },
    #[error("Resource {resource:?} migration codec belongs to another owner or epoch")]
    CodecOriginMismatch { resource: ResourceId },
    #[error("Resource {resource:?} migration codec descriptor does not match the live graph")]
    CodecDescriptorMismatch { resource: ResourceId },
    #[error("Resource {resource:?} migration codec has a different Rust target type")]
    CodecTypeMismatch { resource: ResourceId },
    #[error("Resource {resource:?} migration codec failed: {error}")]
    Codec {
        resource: ResourceId,
        error: ResourceCodecError,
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
    pub(crate) provider: ResourceProviderAuthority,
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
    pub(crate) type_id: TypeId,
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
            || !binding.provider.is_valid()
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
        if source.descriptor.provider != self.binding.provider {
            return Err(ResourceMigrationBatchError::SourceProviderMismatch {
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
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "exact source metadata remains bound to the move-only migration input for U10b diagnostics"
    )
)]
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
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U10b decoder will inspect the exact migration-batch binding"
        )
    )]
    pub(crate) fn binding(&self) -> ResourceMigrationBatchBinding {
        self.binding
    }

    pub(crate) fn target(&self) -> ResourceMigrationTarget {
        self.target
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U10b decoder will diagnose the exact source Resource slot"
        )
    )]
    pub(crate) fn source_slot(&self) -> ResourceSlotId {
        self.source_slot
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U10b decoder will diagnose the exact source code origin"
        )
    )]
    pub(crate) fn source_origin(&self) -> CodeOrigin {
        self.source_origin
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U10b decoder will diagnose the exact source Resource revision"
        )
    )]
    pub(crate) fn source_revision(&self) -> u64 {
        self.source_revision
    }

    pub(crate) fn source_schema(&self) -> &ResourceSchemaSnapshot {
        &self.source_schema
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U10b decoder will diagnose the exact source Resource scope"
        )
    )]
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
    #[error("Resource migration source provider does not match target {target:?}")]
    SourceProviderMismatch { target: ResourceMigrationTarget },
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
    use std::cell::Cell;
    use std::rc::Rc;

    use static_assertions::assert_not_impl_any;

    use super::*;
    use crate::Application;
    use crate::census::{CodeCarrierKind, TransferableCodeCarrierRelease};
    use crate::extension::ExtensionId;
    use crate::owner::OwnerKind;
    use crate::resource::{ResourceScopes, ScopeKey, WorkspaceClosePolicy};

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
    const FIRST_V2: Resource<u32> = Resource::snapshot_bytes(
        ResourceId::from_u128(0x9a01),
        "migration-batch-first",
        2,
        ResourceScopes::APP,
    );
    const SECOND_V2: Resource<u32> = Resource::snapshot_bytes(
        ResourceId::from_u128(0x9a02),
        "migration-batch-second",
        2,
        ResourceScopes::ALL,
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
            provider: ResourceProviderAuthority::Runtime,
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
            type_id: TypeId::of::<u32>(),
            source_scope: snapshot_scope,
            target: ResourceMigrationTarget::new(scope, FIRST.id()),
        };
        let second_plan = ResourceMigrationSourcePlan {
            slot: second.id(),
            origin: source_origin,
            revision: second.revision(&app).unwrap(),
            descriptor: OwnedResourceDescriptor::from_resource(SECOND),
            type_id: TypeId::of::<u32>(),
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
    fn typed_codec_erases_exact_types_and_checks_routes_before_user_decode() {
        let fixture = fixture();
        let decode_calls = Rc::new(Cell::new(0));
        let counted_decode = Rc::clone(&decode_calls);
        let codec = TypedResourceMigrationCodec::new(
            [FIRST.schema()],
            |value: &u32| Ok(value.to_le_bytes().to_vec()),
            move |_, payload| {
                counted_decode.set(counted_decode.get() + 1);
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four bytes"))?;
                Ok(u32::from_le_bytes(bytes))
            },
        )
        .erase(FIRST_V2)
        .unwrap();

        assert_eq!(codec.descriptor().resource(), FIRST.id());
        assert_eq!(codec.descriptor().target_schema().version(), 2);
        assert_eq!(codec.descriptor().accepted_sources().len(), 1);
        assert_eq!(codec.target_type(), TypeId::of::<u32>());
        assert_eq!(
            codec.encode(&41_u32).unwrap().as_ref(),
            41_u32.to_le_bytes()
        );
        assert!(matches!(
            codec.encode(&String::from("wrong type")),
            Err(ResourceMigrationCodecInvokeError::TypeMismatch { resource })
                if resource == FIRST.id()
        ));

        let mut valid =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        valid
            .record(
                &fixture.first,
                42_u32.to_le_bytes().to_vec().into_boxed_slice(),
            )
            .unwrap();
        let input = valid
            .seal()
            .unwrap()
            .consume(fixture.binding, fixture.first.target)
            .unwrap();
        let decoded = codec.decode(input).unwrap();
        assert_eq!(decoded.downcast_ref::<u32>(), Some(&42));
        assert_eq!(decode_calls.get(), 1);

        let mut missing_route = fixture.first.clone();
        missing_route.descriptor.schema_version = 99;
        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        batch
            .record(&missing_route, Vec::new().into_boxed_slice())
            .unwrap();
        let input = batch
            .seal()
            .unwrap()
            .consume(fixture.binding, fixture.first.target)
            .unwrap();
        assert!(matches!(
            codec.decode(input),
            Err(ResourceMigrationCodecInvokeError::RouteMissing {
                source_version: 99,
                ..
            })
        ));
        assert_eq!(decode_calls.get(), 1);

        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.second.target]).unwrap();
        batch
            .record(&fixture.second, Vec::new().into_boxed_slice())
            .unwrap();
        let input = batch
            .seal()
            .unwrap()
            .consume(fixture.binding, fixture.second.target)
            .unwrap();
        assert!(matches!(
            codec.decode(input),
            Err(ResourceMigrationCodecInvokeError::TargetMismatch { expected, actual })
                if expected == FIRST.id() && actual == SECOND.id()
        ));
        assert_eq!(decode_calls.get(), 1);
    }

    #[test]
    fn codec_registry_rejects_foreign_carriers_and_removes_scope_or_owner_entries() {
        let mut app = Application::new();
        let app_scope = app.app_scope();
        let workspace = app
            .create_workspace_scope(ScopeKey::from_u128(0x9a10), "migration codec workspace")
            .unwrap();
        let first_owner = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let second_owner = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let first_origin = app.owner_origin(first_owner).unwrap();
        let second_origin = app.owner_origin(second_owner).unwrap();
        let mut registry = ResourceMigrationCodecRegistry::default();

        let rejected_lease = app.runtime().register_code_carrier(
            first_origin,
            CodeCarrierKind::CodeRegistry,
            "rejected migration codec",
        );
        let rejected = TransferableCodeCarrier::new(
            rejected_lease,
            TypedResourceMigrationCodec::new(
                [FIRST.schema()],
                |value: &u32| Ok(value.to_le_bytes().to_vec()),
                |_, _| Ok(0),
            )
            .erase(FIRST_V2)
            .unwrap(),
        );
        let rejected_carrier = rejected.carrier_id();
        let failure = registry
            .insert(
                app.runtime(),
                ResourceMigrationTarget::new(app_scope, FIRST.id()),
                second_origin,
                TypeId::of::<u32>(),
                rejected,
            )
            .unwrap_err();
        assert!(matches!(
            failure.error(),
            ResourceMigrationCodecRegistryError::OriginMismatch { .. }
        ));
        let rejected = failure.into_carrier();
        assert_eq!(rejected.carrier_id(), rejected_carrier);
        assert!(matches!(
            rejected.release_value_without_reap(),
            TransferableCodeCarrierRelease::Released(_)
        ));

        let first_target = ResourceMigrationTarget::new(app_scope, FIRST.id());
        let first_lease = app.runtime().register_code_carrier(
            first_origin,
            CodeCarrierKind::CodeRegistry,
            "first migration codec",
        );
        registry
            .insert(
                app.runtime(),
                first_target,
                first_origin,
                TypeId::of::<u32>(),
                TransferableCodeCarrier::new(
                    first_lease,
                    TypedResourceMigrationCodec::new(
                        [FIRST.schema()],
                        |value: &u32| Ok(value.to_le_bytes().to_vec()),
                        |_, _| Ok(0),
                    )
                    .erase(FIRST_V2)
                    .unwrap(),
                ),
            )
            .unwrap();

        let second_target = ResourceMigrationTarget::new(workspace, SECOND.id());
        let second_lease = app.runtime().register_code_carrier(
            second_origin,
            CodeCarrierKind::CodeRegistry,
            "second migration codec",
        );
        registry
            .insert(
                app.runtime(),
                second_target,
                second_origin,
                TypeId::of::<u32>(),
                TransferableCodeCarrier::new(
                    second_lease,
                    TypedResourceMigrationCodec::new(
                        [SECOND.schema()],
                        |value: &u32| Ok(value.to_le_bytes().to_vec()),
                        |_, _| Ok(0),
                    )
                    .erase(SECOND_V2)
                    .unwrap(),
                ),
            )
            .unwrap();

        assert_eq!(
            registry.registration_origin(first_target),
            Some(first_origin)
        );
        assert_eq!(
            registry.registration_type(first_target),
            Some(TypeId::of::<u32>())
        );
        assert_eq!(
            registry
                .descriptor(second_target)
                .unwrap()
                .target_schema()
                .version(),
            2
        );
        registry
            .validate_remove_scopes_and_owners(&[workspace], &[first_owner])
            .unwrap();
        let removed = registry
            .remove_scopes_and_owners(&[workspace], &[first_owner])
            .unwrap();
        assert_eq!(removed.len(), 2);
        assert!(registry.descriptor(first_target).is_none());
        assert!(registry.descriptor(second_target).is_none());
        for entry in removed {
            drop(entry.value);
            app.runtime().unregister_carrier(entry.carrier).unwrap();
        }
        assert_eq!(
            app.census()
                .count(first_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        assert_eq!(
            app.census()
                .count(second_origin, CodeCarrierKind::CodeRegistry),
            0
        );

        let mut foreign_app = Application::new();
        let foreign_owner = foreign_app
            .create_owner_internal(OwnerKind::Extension, Some(foreign_app.owner()))
            .unwrap();
        let foreign_origin = foreign_app.owner_origin(foreign_owner).unwrap();
        let foreign_lease = foreign_app.runtime().register_code_carrier(
            foreign_origin,
            CodeCarrierKind::CodeRegistry,
            "foreign migration codec",
        );
        let foreign = TransferableCodeCarrier::new(
            foreign_lease,
            TypedResourceMigrationCodec::new(
                [FIRST.schema()],
                |value: &u32| Ok(value.to_le_bytes().to_vec()),
                |_, _| Ok(0),
            )
            .erase(FIRST_V2)
            .unwrap(),
        );
        let failure = registry
            .insert(
                app.runtime(),
                first_target,
                foreign_origin,
                TypeId::of::<u32>(),
                foreign,
            )
            .unwrap_err();
        assert!(matches!(
            failure.error(),
            ResourceMigrationCodecRegistryError::ForeignRuntime { .. }
        ));
        assert!(matches!(
            failure.into_carrier().release_value_without_reap(),
            TransferableCodeCarrierRelease::Released(_)
        ));
    }

    #[test]
    fn workspace_close_destroys_the_scope_codec_through_runtime_teardown() {
        struct CodecDrop(Rc<Cell<usize>>);

        impl Drop for CodecDrop {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }

        let drops = Rc::new(Cell::new(0));
        let probe = CodecDrop(Rc::clone(&drops));
        let mut app = Application::new();
        let workspace = app
            .create_workspace_scope(ScopeKey::from_u128(0x9a20), "codec teardown workspace")
            .unwrap();
        let slot = app.provide_resource(workspace, SECOND_V2, 7_u32).unwrap();
        let origin = app.owner_origin(app.owner()).unwrap();
        let target = ResourceMigrationTarget::new(workspace, SECOND.id());
        let codec = TypedResourceMigrationCodec::new(
            [SECOND.schema()],
            move |value: &u32| {
                let _retain_probe = &probe;
                Ok(value.to_le_bytes().to_vec())
            },
            |_, _| Ok(0_u32),
        )
        .erase(SECOND_V2)
        .unwrap();
        let lease = app.runtime().register_code_carrier(
            origin,
            CodeCarrierKind::CodeRegistry,
            "workspace migration codec",
        );
        app.runtime()
            .resource_migration_codecs
            .borrow_mut()
            .insert(
                app.runtime(),
                target,
                origin,
                TypeId::of::<u32>(),
                TransferableCodeCarrier::new(lease, codec),
            )
            .unwrap();

        app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
            .unwrap();

        assert!(!slot.is_live(&app));
        assert!(
            app.runtime()
                .resource_migration_codecs
                .borrow()
                .descriptor(target)
                .is_none()
        );
        assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
        assert_eq!(drops.get(), 1);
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
    fn migration_batch_rejects_source_provider_mismatch_before_capture() {
        let fixture = fixture();
        let mut batch =
            CapturingResourceMigrationBatch::new(fixture.binding, [fixture.first.target]).unwrap();
        let mut wrong_provider = fixture.first.clone();
        wrong_provider.descriptor.provider =
            ResourceProviderAuthority::Extension(ExtensionId::from_u128(0x9afe));

        assert!(matches!(
            batch.record(&wrong_provider, Vec::new().into_boxed_slice()),
            Err(ResourceMigrationBatchError::SourceProviderMismatch { target })
                if target == fixture.first.target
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
