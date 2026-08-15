use std::marker::PhantomData;
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::application::RuntimeInner;
use crate::census::{CodeCarrierKind, CodeLease};
use crate::owner::CodeOrigin;
use crate::resource::{ResourceScopes, ScopeError, ScopeId, ScopeKind};
use crate::restart::{RuntimeRestartReason, UserDispatchError};
use crate::task::dispose_panic_payload;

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

/// Code-free stamp for one placement-scoped ExtensionPoint observation.
///
/// The exact ordered entry set includes the provider generation, provider-local key, payload
/// digest, contribution scope, and the Window resolution stamp. It intentionally retains neither
/// decoded values nor provider code leases across frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtensionPointDependency {
    request_scope: ScopeId,
    resolution_stamp: u64,
    point: ExtensionPointDescriptor,
    entries: Vec<ExtensionPointEntryStamp>,
}

impl ExtensionPointDependency {
    pub(crate) const fn request_scope(&self) -> ScopeId {
        self.request_scope
    }

    pub(crate) const fn point_id(&self) -> ExtensionPointId {
        self.point.id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExtensionPointEntryStamp {
    scope: ScopeId,
    provider: ExtensionId,
    origin: CodeOrigin,
    local_key: LocalContributionKey,
    payload_digest: [u8; 32],
}

pub(crate) struct ExtensionPointObservation<T> {
    dependency: ExtensionPointDependency,
    entries: Vec<ExtensionPointEntry<T>>,
}

impl<T> ExtensionPointObservation<T> {
    pub(crate) fn into_parts(self) -> (ExtensionPointDependency, Vec<ExtensionPointEntry<T>>) {
        (self.dependency, self.entries)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExtensionPointViewDecodeError {
    Point(ExtensionPointError),
    Payload {
        point: ExtensionPointId,
        provider: ExtensionId,
        local_key: LocalContributionKey,
    },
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

    fn stamp(&self) -> ExtensionPointEntryStamp {
        ExtensionPointEntryStamp {
            scope: self.scope,
            provider: self.provider,
            origin: self.origin,
            local_key: self.local_key,
            payload_digest: *blake3::hash(&self.payload).as_bytes(),
        }
    }
}

/// A decoded ExtensionPoint value that remains attributed to its provider generation.
pub struct DecodedExtensionPoint<T> {
    value: T,
    _lease: CodeLease,
}

impl<T> DecodedExtensionPoint<T> {
    fn new(value: T, lease: CodeLease) -> Self {
        Self {
            value,
            _lease: lease,
        }
    }

    pub(crate) fn into_parts(self) -> (T, CodeLease) {
        (self.value, self._lease)
    }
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

impl RuntimeInner {
    pub(crate) fn observe_extension_point<T>(
        &self,
        request_scope: ScopeId,
        point: ExtensionPoint<T>,
    ) -> Result<ExtensionPointObservation<T>, ExtensionPointError> {
        let point = point.descriptor();
        let entries = self.resolve_extension_point_entries(request_scope, &point)?;
        let dependency =
            self.extension_point_dependency_from_entries(request_scope, point, &entries)?;
        Ok(ExtensionPointObservation {
            dependency,
            entries,
        })
    }

    pub(crate) fn extension_point_dependency_is_current(
        &self,
        dependency: &ExtensionPointDependency,
    ) -> bool {
        self.resolve_extension_point_entries::<()>(dependency.request_scope, &dependency.point)
            .and_then(|entries| {
                self.extension_point_dependency_from_entries(
                    dependency.request_scope,
                    dependency.point.clone(),
                    &entries,
                )
            })
            .is_ok_and(|current| current == *dependency)
    }

    pub(crate) fn decode_extension_point_for_view<T>(
        &self,
        entry: &ExtensionPointEntry<T>,
    ) -> Result<DecodedExtensionPoint<T>, ExtensionPointViewDecodeError>
    where
        T: DeserializeOwned,
    {
        self.validate_extension_point_entry_for_view(entry)
            .map_err(ExtensionPointViewDecodeError::Point)?;
        let lease = self.register_static_code(
            entry.origin,
            CodeCarrierKind::ActiveExecution,
            "View ExtensionPoint decode",
        );
        let reap_deferral = self.defer_owner_reaping();
        let decoded = catch_unwind(AssertUnwindSafe(|| serde_json::from_slice(&entry.payload)));
        let value = match decoded {
            Ok(Ok(value)) => value,
            Ok(Err(_)) => {
                drop(reap_deferral);
                self.finish_compound_execution(lease, true, None);
                return Err(ExtensionPointViewDecodeError::Payload {
                    point: entry.point_id(),
                    provider: entry.provider(),
                    local_key: entry.local_key(),
                });
            }
            Err(panic) => {
                self.commit_innermost_unwind_first_fault_reservation();
                self.request_restart_no_unwind(RuntimeRestartReason::UiPlacementWorkFailed);
                if let Err(poison_panic) =
                    catch_unwind(AssertUnwindSafe(|| self.poison_owner(entry.origin.owner())))
                {
                    let _ = dispose_panic_payload(poison_panic);
                }
                drop(reap_deferral);
                self.finish_compound_execution(lease, false, Some(panic));
                unreachable!("a captured View ExtensionPoint decode panic must resume")
            }
        };
        if let Err(error) = self.validate_extension_point_entry_for_view(entry) {
            let value_panic = catch_unwind(AssertUnwindSafe(|| drop(value))).err();
            if value_panic.is_some() {
                self.request_restart_no_unwind(RuntimeRestartReason::UiFrameCarrierDropPanicked {
                    owner: entry.origin.owner(),
                });
                if let Err(poison_panic) =
                    catch_unwind(AssertUnwindSafe(|| self.poison_owner(entry.origin.owner())))
                {
                    let _ = dispose_panic_payload(poison_panic);
                }
            }
            drop(reap_deferral);
            self.finish_compound_execution(lease, value_panic.is_none(), None);
            if let Some(panic) = value_panic {
                let _ = dispose_panic_payload(panic);
            }
            return Err(ExtensionPointViewDecodeError::Point(error));
        }
        drop(reap_deferral);
        Ok(DecodedExtensionPoint::new(value, lease))
    }

    fn resolve_extension_point_entries<T>(
        &self,
        request_scope: ScopeId,
        point: &ExtensionPointDescriptor,
    ) -> Result<Vec<ExtensionPointEntry<T>>, ExtensionPointError> {
        let scope_coordinates = {
            let scopes = self.resource_scopes.borrow();
            let chain = scopes.resolution_chain(request_scope)?;
            chain
                .as_slice()
                .iter()
                .map(|scope| Ok((*scope, scopes.kind(*scope)?, scopes.key(*scope)?)))
                .collect::<Result<Vec<_>, ScopeError>>()?
        };
        let ledger = self.extensions.borrow();
        ledger.live.snapshot.validate_point_descriptor(point)?;
        let mut entries = Vec::new();
        for (scope, scope_kind, scope_key) in scope_coordinates {
            if !point.allows(scope_kind) {
                continue;
            }
            let scoped = ledger.live.snapshot.point_entries_for_descriptor(
                scope,
                scope_kind,
                scope_key,
                point,
                &ledger.live.owners,
                self.code_epoch(),
            )?;
            if point.cardinality == ExtensionPointCardinality::Exclusive {
                if let Some(entry) = scoped.into_iter().next() {
                    entries.push(entry);
                    break;
                }
            } else {
                entries.extend(scoped);
            }
        }
        Ok(entries)
    }

    fn extension_point_dependency_from_entries<T>(
        &self,
        request_scope: ScopeId,
        point: ExtensionPointDescriptor,
        entries: &[ExtensionPointEntry<T>],
    ) -> Result<ExtensionPointDependency, ExtensionPointError> {
        let resolution_stamp = self
            .resource_scopes
            .borrow()
            .window_resolution_stamp(request_scope)?;
        Ok(ExtensionPointDependency {
            request_scope,
            resolution_stamp,
            point,
            entries: entries.iter().map(ExtensionPointEntry::stamp).collect(),
        })
    }

    fn validate_extension_point_entry_for_view<T>(
        &self,
        entry: &ExtensionPointEntry<T>,
    ) -> Result<(), ExtensionPointError> {
        let (scope_kind, scope_key) = {
            let scopes = self.resource_scopes.borrow();
            scopes.ensure_open(entry.scope)?;
            (scopes.kind(entry.scope)?, scopes.key(entry.scope)?)
        };
        let unavailable = || ExtensionPointError::EntryUnavailable {
            point: entry.point_id(),
            provider: entry.provider(),
            local_key: entry.local_key(),
        };
        self.validate_origin(entry.origin)
            .map_err(|_| unavailable())?;
        let ledger = self.extensions.borrow();
        ledger
            .validate_session_admission(entry.origin.owner())
            .map_err(|_| unavailable())?;
        ledger.live.snapshot.validate_retained_point_entry(
            entry,
            scope_kind,
            scope_key,
            &ledger.live.owners,
        )
    }
}
