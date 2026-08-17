mod application;
mod dependency;
mod id;
mod migration;
mod observe;
mod scope;
mod snapshot;
mod store;

use std::marker::PhantomData;

use crate::extension::{ExtensionId, LocalContributionKey};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, OwnerKind};
use crate::restart::RuntimeEntryError;

pub(crate) use dependency::{ResourceDependencyConsumer, ResourceDependencyGraph};
pub use id::ResourceId;
pub(crate) use migration::{
    CapturingResourceMigrationBatch, ErasedResourceMigrationCodec,
    OwnedResourceMigrationCodecDescriptor, ResourceMigrationBatchBinding,
    ResourceMigrationCodecEntry, ResourceMigrationCodecRegistry, ResourceMigrationSourcePlan,
    ResourceMigrationTarget, SealedResourceMigrationBatch, TypedResourceMigrationCodec,
};
pub use migration::{ResourceMigration, ResourceMigrationError, ResourceMigrationRegistry};
pub(crate) use observe::ResourceObservationState;
pub use observe::{
    ResourceChange, ResourceDependency, ResourceDependencyError, ResourceObservation, ResourceSlot,
};
pub(crate) use scope::{
    PreparedScopeCommit, PreparedScopeOpen, RejectedPreparedScopeOpen, ScopeArena, ScopeClosePlan,
};
pub use scope::{
    ResourceSnapshotScope, ScopeError, ScopeId, ScopeKey, ScopeKind, WindowAttachmentCoordinate,
    WorkspaceClosePolicy,
};
pub use snapshot::{
    ResourceCodecError, ResourceRestoreError, ResourceSchemaSnapshot, ResourceSnapshot,
    ResourceSnapshotError, ResourceSnapshotWireError,
};
pub use store::ResourceSlotId;
pub(crate) use store::{
    ErasedResourceDeclaration, ErasedResourceInsert, OwnedResourceDescriptor, RemovedResource,
    ResourceRestoreDisposition, ResourceStore, RestoreResourceError, TakenResource,
};

/// Stable schema metadata for one Resource declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResourceSchema {
    name: &'static str,
    version: u32,
}

impl ResourceSchema {
    pub const fn new(name: &'static str, version: u32) -> Self {
        Self { name, version }
    }

    pub const fn name(self) -> &'static str {
        self.name
    }

    pub const fn version(self) -> u32 {
        self.version
    }
}

/// Scope kinds in which one Resource declaration may be provided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResourceScopes(u8);

impl ResourceScopes {
    pub const APP: Self = Self(1 << 0);
    pub const WORKSPACE: Self = Self(1 << 1);
    pub const WINDOW: Self = Self(1 << 2);
    pub const ALL: Self = Self(Self::APP.0 | Self::WORKSPACE.0 | Self::WINDOW.0);

    pub const fn new(app: bool, workspace: bool, window: bool) -> Self {
        Self((app as u8) | ((workspace as u8) << 1) | ((window as u8) << 2))
    }

    pub const fn allows(self, kind: ScopeKind) -> bool {
        let bit = match kind {
            ScopeKind::App => Self::APP.0,
            ScopeKind::Workspace => Self::WORKSPACE.0,
            ScopeKind::Window => Self::WINDOW.0,
        };
        self.0 & bit != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Whether one Resource may cross a code epoch as versioned bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ResourceRetention {
    Transient,
    SnapshotBytes,
}

/// Exact authority permitted to provide one Resource declaration.
///
/// A Resource is either owned by the Runtime root or by one stable Extension identity. Services
/// intentionally supplied by multiple Extensions use an ExtensionPoint instead of a wildcard
/// Resource provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ResourceProviderAuthority {
    Runtime,
    Extension(ExtensionId),
}

impl ResourceProviderAuthority {
    const fn is_valid(self) -> bool {
        match self {
            Self::Runtime => true,
            Self::Extension(extension) => !extension.is_nil(),
        }
    }
}

/// A stable typed Resource declaration, not an owning value handle.
pub struct Resource<T> {
    id: ResourceId,
    diagnostic_name: &'static str,
    schema: ResourceSchema,
    scopes: ResourceScopes,
    retention: ResourceRetention,
    provider: ResourceProviderAuthority,
    _type: PhantomData<fn() -> T>,
}

impl<T> Resource<T> {
    /// Declare a Resource provided only by the Runtime root.
    pub const fn new(
        id: ResourceId,
        diagnostic_name: &'static str,
        schema: ResourceSchema,
        scopes: ResourceScopes,
        retention: ResourceRetention,
    ) -> Self {
        Self {
            id,
            diagnostic_name,
            schema,
            scopes,
            retention,
            provider: ResourceProviderAuthority::Runtime,
            _type: PhantomData,
        }
    }

    pub const fn transient(id: ResourceId, name: &'static str, scopes: ResourceScopes) -> Self {
        Self::new(
            id,
            name,
            ResourceSchema::new(name, 1),
            scopes,
            ResourceRetention::Transient,
        )
    }

    pub const fn snapshot_bytes(
        id: ResourceId,
        name: &'static str,
        version: u32,
        scopes: ResourceScopes,
    ) -> Self {
        Self::new(
            id,
            name,
            ResourceSchema::new(name, version),
            scopes,
            ResourceRetention::SnapshotBytes,
        )
    }

    /// Bind this declaration to one exact Extension identity.
    ///
    /// The runtime still verifies that the installing owner generation belongs to this Extension;
    /// knowing the Extension ID does not grant provider authority to another Extension.
    pub const fn provided_by_extension(mut self, extension: ExtensionId) -> Self {
        self.provider = ResourceProviderAuthority::Extension(extension);
        self
    }

    pub const fn id(self) -> ResourceId {
        self.id
    }

    pub const fn diagnostic_name(self) -> &'static str {
        self.diagnostic_name
    }

    pub const fn schema(self) -> ResourceSchema {
        self.schema
    }

    pub const fn scopes(self) -> ResourceScopes {
        self.scopes
    }

    pub const fn retention(self) -> ResourceRetention {
        self.retention
    }

    pub const fn provider_authority(self) -> ResourceProviderAuthority {
        self.provider
    }

    pub(crate) fn validate_provider_authority(
        self,
        actual: ResourceProviderAuthority,
    ) -> Result<(), ResourceError> {
        if self.provider == actual {
            Ok(())
        } else {
            Err(ResourceError::ProviderAuthorityMismatch {
                resource: self.id,
                expected: self.provider,
                actual,
            })
        }
    }

    pub(crate) fn validate(self) -> Result<(), ResourceError> {
        if self.id.is_nil()
            || self.diagnostic_name.trim().is_empty()
            || self.schema.name.trim().is_empty()
            || self.schema.version == 0
            || self.scopes.is_empty()
            || !self.provider.is_valid()
        {
            return Err(ResourceError::InvalidDeclaration { resource: self.id });
        }
        Ok(())
    }
}

impl<T> Clone for Resource<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Resource<T> {}

impl<T> std::fmt::Debug for Resource<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Resource")
            .field("id", &self.id)
            .field("diagnostic_name", &self.diagnostic_name)
            .field("schema", &self.schema)
            .field("scopes", &self.scopes)
            .field("retention", &self.retention)
            .field("provider", &self.provider)
            .finish()
    }
}

impl<T> PartialEq for Resource<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.diagnostic_name == other.diagnostic_name
            && self.schema == other.schema
            && self.scopes == other.scopes
            && self.retention == other.retention
            && self.provider == other.provider
    }
}

impl<T> Eq for Resource<T> {}

/// A code-free, provider-defined operation for one exact scoped Resource factory.
///
/// The token carries only stable contribution coordinates and the checked Resource declaration.
/// It does not retain a callback, owner, scope ID, registry slot, or runtime authority. The
/// provider must declare the matching operation in its Extension builder; runtime invocation then
/// resolves the current factory generation and child session before executing provider code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceMutation<T> {
    local_key: LocalContributionKey,
    factory_local_key: LocalContributionKey,
    resource: Resource<T>,
    _type: PhantomData<fn() -> T>,
}

impl<T> ResourceMutation<T> {
    /// Create a stable operation token for one provider-local mutation declaration.
    pub const fn new(
        local_key: LocalContributionKey,
        factory_local_key: LocalContributionKey,
        resource: Resource<T>,
    ) -> Self {
        Self {
            local_key,
            factory_local_key,
            resource,
            _type: PhantomData,
        }
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub const fn factory_local_key(&self) -> LocalContributionKey {
        self.factory_local_key
    }

    pub const fn resource(&self) -> Resource<T> {
        self.resource
    }
}

/// A checked Resource operation failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error("Resource {resource:?} has an invalid declaration")]
    InvalidDeclaration { resource: ResourceId },
    #[error(transparent)]
    Scope(#[from] ScopeError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error(
        "owner {owner:?} of kind {kind:?} cannot provide Resources; expected a Runtime or Extension owner"
    )]
    InvalidProviderOwner { owner: OwnerId, kind: OwnerKind },
    #[error(
        "Resource {resource:?} requires provider {expected:?}, but the operation was authorized as {actual:?}"
    )]
    ProviderAuthorityMismatch {
        resource: ResourceId,
        expected: ResourceProviderAuthority,
        actual: ResourceProviderAuthority,
    },
    #[error("Extension owner {owner:?} has no exact live Extension identity")]
    UnattributedExtensionProvider { owner: OwnerId },
    #[error(
        "Resource {resource:?} is managed by an Extension and must be removed by its transaction"
    )]
    ExtensionOwned { resource: ResourceId },
    #[error("scope {scope:?} still has Extension contributions; uninstall them before closing")]
    ExtensionContributions { scope: ScopeId },
    #[error("scope {scope:?} still has an Extension child session close in progress")]
    ExtensionChildSessionClose { scope: ScopeId },
    #[error(
        "Window scope {window:?} is managed by WindowUiRuntime and must be closed through that owner"
    )]
    UiManagedWindow { window: ScopeId },
    #[error("Resource {resource:?} is not provided for lookup from scope {scope:?}")]
    Missing {
        resource: ResourceId,
        scope: ScopeId,
    },
    #[error("Resource {resource:?} is not provided at exact scope {scope:?}")]
    NotProvided {
        resource: ResourceId,
        scope: ScopeId,
    },
    #[error("Resource {resource:?} already has a provider at scope {scope:?}")]
    DuplicateProvider {
        resource: ResourceId,
        scope: ScopeId,
    },
    #[error("Resource {resource:?} does not allow providers at {kind:?} scope {scope:?}")]
    ScopeNotAllowed {
        resource: ResourceId,
        scope: ScopeId,
        kind: ScopeKind,
    },
    #[error("Resource {resource:?} conflicts with its active-epoch declaration")]
    DeclarationConflict { resource: ResourceId },
    #[error(
        "Resource {resource:?} provider owner {provider:?} cannot be mutated from shorter or unrelated execution owner {execution:?}"
    )]
    MutationExecutionOriginMismatch {
        resource: ResourceId,
        provider: OwnerId,
        execution: OwnerId,
    },
    #[error("Resource {resource:?} was requested through a different Rust type in this epoch")]
    TypeMismatch { resource: ResourceId },
    #[error("Resource slot {slot:?} is already being read, updated, or snapshotted")]
    Busy { slot: ResourceSlotId },
    #[error("Resource slot {slot:?} is stale")]
    StaleSlot { slot: ResourceSlotId },
    #[error("Resource handle belongs to another Application")]
    WrongApplication,
    #[error("Resource slot {slot:?} is poisoned and requires a controlled restart")]
    PoisonedSlot { slot: ResourceSlotId },
    #[error("Resource slot {slot:?} revision overflow requires a controlled restart")]
    RevisionOverflow { slot: ResourceSlotId },
    #[error("Resource {resource:?} is transient and cannot be snapshotted")]
    SnapshotNotAllowed { resource: ResourceId },
    #[error("Resource snapshot scope does not match target scope {scope:?}")]
    SnapshotScopeMismatch { scope: ScopeId },
}

/// A checked provider-defined scoped Resource operation failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceMutationError {
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(transparent)]
    Provider(#[from] crate::extension::ExtensionFailure),
    #[error("Resource {resource:?} is not owned by an Extension provider")]
    InvalidProvider { resource: ResourceId },
    #[error("Resource mutation {local_key} is unavailable for Extension {extension}")]
    Unavailable {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Resource mutation {local_key} has a stale committed descriptor")]
    DescriptorMismatch { local_key: LocalContributionKey },
    #[error("Resource mutation {local_key} is already executing")]
    Busy { local_key: LocalContributionKey },
}

/// A Resource value that the runtime rejected before taking ownership.
///
/// Validation failures never run the value's destructor inside the runtime. The caller can inspect
/// the reason and recover the original value, or deliberately drop it under its own policy.
pub struct RejectedResource<T> {
    origin: CodeOrigin,
    scope: ScopeId,
    resource: ResourceId,
    reason: ResourceError,
    value: T,
}

impl<T> RejectedResource<T> {
    pub(crate) fn new(
        origin: CodeOrigin,
        scope: ScopeId,
        resource: ResourceId,
        reason: ResourceError,
        value: T,
    ) -> Self {
        Self {
            origin,
            scope,
            resource,
            reason,
            value,
        }
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn scope(&self) -> ScopeId {
        self.scope
    }

    pub fn resource(&self) -> ResourceId {
        self.resource
    }

    pub fn reason(&self) -> &ResourceError {
        &self.reason
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn into_value(self) -> T {
        self.value
    }

    pub fn into_parts(self) -> (ResourceError, T) {
        (self.reason, self.value)
    }
}

impl<T> std::fmt::Debug for RejectedResource<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedResource")
            .field("origin", &self.origin)
            .field("scope", &self.scope)
            .field("resource", &self.resource)
            .field("reason", &self.reason)
            .field("value_type", &std::any::type_name::<T>())
            .finish_non_exhaustive()
    }
}

impl<T> std::fmt::Display for RejectedResource<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Resource {:?} was rejected at scope {:?}: {}",
            self.resource, self.scope, self.reason
        )
    }
}

impl<T> std::error::Error for RejectedResource<T> {}

/// Capabilities available during one checked Resource update.
pub struct ResourceUpdateCx<'a> {
    app: &'a mut crate::application::Application,
    execution_origin: CodeOrigin,
}

impl<'a> ResourceUpdateCx<'a> {
    pub(crate) fn new(
        app: &'a mut crate::application::Application,
        execution_origin: CodeOrigin,
    ) -> Self {
        Self {
            app,
            execution_origin,
        }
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

    pub fn update_resource<T: 'static, R>(
        &mut self,
        scope: ScopeId,
        resource: Resource<T>,
        update: impl FnOnce(&mut T, &mut ResourceUpdateCx<'_>) -> R,
    ) -> Result<R, ResourceError> {
        self.app
            .update_resource_from_origin(self.execution_origin, scope, resource, update)
    }
}
