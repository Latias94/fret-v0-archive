use std::marker::PhantomData;
use std::ops::Deref;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::census::{CodeCarrierKind, CodeLease};
use crate::owner::CodeOrigin;
use crate::resource::{ResourceScopes, ScopeError, ScopeId, ScopeKind};
use crate::restart::UserDispatchError;

use super::{ExtensionId, ExtensionPointId, LocalContributionKey};

/// Visibility policy for an exclusive or multi-provider contribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ContributionMode {
    Exclusive,
    Override { provider: ExtensionId },
    Multiple,
}

/// Cardinality contract for one ExtensionPoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExtensionPointCardinality {
    Exclusive,
    Multiple,
}

/// Deterministic total ordering used by multi-provider points. Providers are ordered by dependency
/// topology, manifest priority, and ExtensionId; entries within one provider are ordered by
/// contribution priority and LocalContributionKey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExtensionPointOrdering {
    DependencyThenPriorityThenExtensionId,
}

/// Stable typed declaration for a code-free Extension contribution family.
pub struct ExtensionPoint<T> {
    id: ExtensionPointId,
    diagnostic_name: &'static str,
    schema_version: u32,
    scopes: ResourceScopes,
    cardinality: ExtensionPointCardinality,
    ordering: ExtensionPointOrdering,
    _type: PhantomData<fn() -> T>,
}

impl<T> ExtensionPoint<T> {
    pub const fn new(
        id: ExtensionPointId,
        diagnostic_name: &'static str,
        schema_version: u32,
        scopes: ResourceScopes,
        cardinality: ExtensionPointCardinality,
    ) -> Self {
        Self {
            id,
            diagnostic_name,
            schema_version,
            scopes,
            cardinality,
            ordering: ExtensionPointOrdering::DependencyThenPriorityThenExtensionId,
            _type: PhantomData,
        }
    }

    pub const fn id(self) -> ExtensionPointId {
        self.id
    }

    pub const fn diagnostic_name(self) -> &'static str {
        self.diagnostic_name
    }

    pub const fn schema_version(self) -> u32 {
        self.schema_version
    }

    pub const fn scopes(self) -> ResourceScopes {
        self.scopes
    }

    pub const fn cardinality(self) -> ExtensionPointCardinality {
        self.cardinality
    }

    pub const fn ordering(self) -> ExtensionPointOrdering {
        self.ordering
    }

    pub(crate) fn descriptor(self) -> ExtensionPointDescriptor {
        ExtensionPointDescriptor {
            id: self.id,
            diagnostic_name: Arc::from(self.diagnostic_name),
            schema_version: self.schema_version,
            scopes: self.scopes,
            cardinality: self.cardinality,
            ordering: self.ordering,
        }
    }
}

impl<T> Clone for ExtensionPoint<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for ExtensionPoint<T> {}

impl<T> std::fmt::Debug for ExtensionPoint<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionPoint")
            .field("id", &self.id)
            .field("diagnostic_name", &self.diagnostic_name)
            .field("schema_version", &self.schema_version)
            .field("scopes", &self.scopes)
            .field("cardinality", &self.cardinality)
            .field("ordering", &self.ordering)
            .finish()
    }
}

impl<T> PartialEq for ExtensionPoint<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.diagnostic_name == other.diagnostic_name
            && self.schema_version == other.schema_version
            && self.scopes == other.scopes
            && self.cardinality == other.cardinality
            && self.ordering == other.ordering
    }
}

impl<T> Eq for ExtensionPoint<T> {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtensionPointDescriptor {
    pub(crate) id: ExtensionPointId,
    pub(crate) diagnostic_name: Arc<str>,
    pub(crate) schema_version: u32,
    pub(crate) scopes: ResourceScopes,
    pub(crate) cardinality: ExtensionPointCardinality,
    pub(crate) ordering: ExtensionPointOrdering,
}

impl ExtensionPointDescriptor {
    pub(crate) fn validate(&self) -> Result<(), ExtensionPointError> {
        if self.id.is_nil()
            || self.diagnostic_name.trim().is_empty()
            || self.schema_version == 0
            || self.scopes.is_empty()
        {
            return Err(ExtensionPointError::InvalidDeclaration { point: self.id });
        }
        Ok(())
    }

    pub(crate) fn allows(&self, kind: ScopeKind) -> bool {
        self.scopes.allows(kind)
    }
}

/// One live, code-free payload returned through a typed ExtensionPoint.
#[derive(Clone)]
pub struct ExtensionPointEntry<T> {
    point: ExtensionPointDescriptor,
    provider: ExtensionId,
    origin: CodeOrigin,
    local_key: LocalContributionKey,
    scope: ScopeId,
    payload: Arc<[u8]>,
    _type: PhantomData<fn() -> T>,
}

impl<T> ExtensionPointEntry<T> {
    pub(crate) fn new(
        point: ExtensionPointDescriptor,
        provider: ExtensionId,
        origin: CodeOrigin,
        local_key: LocalContributionKey,
        scope: ScopeId,
        payload: Arc<[u8]>,
    ) -> Self {
        Self {
            point,
            provider,
            origin,
            local_key,
            scope,
            payload,
            _type: PhantomData,
        }
    }

    pub const fn provider(&self) -> ExtensionId {
        self.provider
    }

    pub const fn point_id(&self) -> ExtensionPointId {
        self.point.id
    }

    pub const fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub const fn scope(&self) -> ScopeId {
        self.scope
    }

    /// Number of encoded bytes retained by this entry.
    pub fn payload_len(&self) -> usize {
        self.payload.len()
    }

    /// Decode the payload while retaining the provider execution lease.
    ///
    /// The wrapper keeps the provider's code lease alive for as long as the decoded value is
    /// retained. The entry, provider origin, descriptor, and scope are revalidated before
    /// decoding, so a retained entry fails closed after replacement, uninstall, or scope teardown.
    pub fn decode(
        &self,
        app: &crate::Application,
    ) -> Result<DecodedExtensionPoint<T>, ExtensionPointDecodeError>
    where
        T: DeserializeOwned,
    {
        app.ensure_scope_open(self.scope)?;
        app.validate_retained_extension_point(self)?;
        let active = app.enter_user_code(
            self.origin,
            CodeCarrierKind::ActiveExecution,
            "ExtensionPoint decode",
        )?;
        let value = match serde_json::from_slice(&self.payload) {
            Ok(value) => value,
            Err(error) => {
                drop(active);
                return Err(error.into());
            }
        };
        app.ensure_scope_open(self.scope)?;
        app.validate_retained_extension_point(self)?;
        Ok(DecodedExtensionPoint {
            value,
            _lease: active,
        })
    }

    pub(crate) fn descriptor(&self) -> &ExtensionPointDescriptor {
        &self.point
    }
}

/// A decoded ExtensionPoint value that remains attributed to its provider generation.
pub struct DecodedExtensionPoint<T> {
    value: T,
    _lease: CodeLease,
}

impl<T> AsRef<T> for DecodedExtensionPoint<T> {
    fn as_ref(&self) -> &T {
        &self.value
    }
}

impl<T> Deref for DecodedExtensionPoint<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.value
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for DecodedExtensionPoint<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("DecodedExtensionPoint")
            .field(&self.value)
            .finish()
    }
}

impl<T> std::fmt::Debug for ExtensionPointEntry<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionPointEntry")
            .field("provider", &self.provider)
            .field("local_key", &self.local_key)
            .field("scope", &self.scope)
            .field("payload_len", &self.payload.len())
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExtensionPointDecodeError {
    #[error(transparent)]
    Dispatch(#[from] UserDispatchError),
    #[error(transparent)]
    Scope(#[from] ScopeError),
    #[error(transparent)]
    Point(#[from] ExtensionPointError),
    #[error("ExtensionPoint payload is not valid for the requested descriptor: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionPointError {
    #[error(transparent)]
    Scope(#[from] ScopeError),
    #[error("ExtensionPoint {point} has an invalid declaration")]
    InvalidDeclaration { point: ExtensionPointId },
    #[error("ExtensionPoint {point} is not installed")]
    Missing { point: ExtensionPointId },
    #[error("ExtensionPoint {point} declaration conflicts with the active graph")]
    DeclarationConflict { point: ExtensionPointId },
    #[error("ExtensionPoint provider {provider} has no live owner generation")]
    ProviderUnavailable { provider: ExtensionId },
    #[error(
        "ExtensionPoint {point} local contribution key {local_key} from provider {provider} is no longer live"
    )]
    EntryUnavailable {
        point: ExtensionPointId,
        provider: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("ExtensionPoint {point} does not allow contributions in {kind:?} scope {scope:?}")]
    ScopeNotAllowed {
        point: ExtensionPointId,
        scope: ScopeId,
        kind: ScopeKind,
    },
}

impl crate::Application {
    pub(crate) fn validate_retained_extension_point<T>(
        &self,
        entry: &ExtensionPointEntry<T>,
    ) -> Result<(), ExtensionPointError> {
        let scope_kind = self.scope_kind(entry.scope)?;
        let scope_key = self.scope_key(entry.scope)?;
        let ledger = self.runtime().extensions.borrow();
        ledger.live.snapshot.validate_retained_point_entry(
            entry,
            scope_kind,
            scope_key,
            &ledger.live.owners,
        )
    }
}
