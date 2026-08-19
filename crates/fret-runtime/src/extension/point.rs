use std::marker::PhantomData;
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Weak;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::application::RuntimeInner;
use crate::census::{CodeCarrierKind, CodeLease};
use crate::owner::CodeOrigin;
use crate::resource::{ResourceScopes, ScopeError, ScopeId, ScopeKind};
use crate::restart::{RuntimeRestartReason, UserDispatchError};
use crate::task::dispose_panic_payload;

use super::{ExtensionId, ExtensionPointId, ExtensionRestartReason, LocalContributionKey};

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

enum ExtensionPointValueDecodeError {
    Point(ExtensionPointError),
    Payload(serde_json::Error),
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
    /// A custom deserializer panic poisons the exact provider and resumes only after runtime
    /// recovery is recorded. Dropping the returned wrapper isolates a decoded-value destructor
    /// panic before releasing the provider lease.
    pub fn decode(
        &self,
        app: &crate::Application,
    ) -> Result<DecodedExtensionPoint<T>, ExtensionPointDecodeError>
    where
        T: DeserializeOwned,
    {
        app.ensure_scope_open(self.scope)?;
        let runtime = app.runtime();
        runtime.validate_extension_point_entry(self)?;
        let active = app.enter_user_code(
            self.origin,
            CodeCarrierKind::ActiveExecution,
            "ExtensionPoint decode",
        )?;
        runtime
            .decode_extension_point_with_active(
                self,
                active,
                RuntimeRestartReason::CarrierValueDropPanicked {
                    owner: self.origin.owner(),
                },
            )
            .map_err(|error| match error {
                ExtensionPointValueDecodeError::Point(error) => error.into(),
                ExtensionPointValueDecodeError::Payload(error) => error.into(),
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
    value: Option<T>,
    lease: Option<CodeLease>,
    runtime: Weak<RuntimeInner>,
    origin: CodeOrigin,
}

impl<T> DecodedExtensionPoint<T> {
    fn new(value: T, lease: CodeLease, runtime: Weak<RuntimeInner>) -> Self {
        let origin = lease.origin();
        Self {
            value: Some(value),
            lease: Some(lease),
            runtime,
            origin,
        }
    }

    pub(crate) fn into_parts(mut self) -> (T, CodeLease) {
        let value = self
            .value
            .take()
            .expect("a decoded ExtensionPoint retains one value until transfer");
        let lease = self
            .lease
            .take()
            .expect("a decoded ExtensionPoint retains one provider lease until transfer");
        (value, lease)
    }
}

impl<T> AsRef<T> for DecodedExtensionPoint<T> {
    fn as_ref(&self) -> &T {
        self.value
            .as_ref()
            .expect("a live decoded ExtensionPoint retains one value")
    }
}

impl<T> Deref for DecodedExtensionPoint<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.as_ref()
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for DecodedExtensionPoint<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("DecodedExtensionPoint")
            .field(&self.as_ref())
            .finish()
    }
}

impl<T> Drop for DecodedExtensionPoint<T> {
    fn drop(&mut self) {
        drop_extension_point_value_and_lease(
            &self.runtime,
            self.origin,
            &mut self.value,
            &mut self.lease,
            RuntimeRestartReason::CarrierValueDropPanicked {
                owner: self.origin.owner(),
            },
        );
    }
}

pub(crate) fn drop_extension_point_value_and_lease<T>(
    runtime: &Weak<RuntimeInner>,
    origin: CodeOrigin,
    value: &mut Option<T>,
    lease: &mut Option<CodeLease>,
    value_drop_reason: RuntimeRestartReason,
) {
    let value_panic = value
        .take()
        .and_then(|value| catch_unwind(AssertUnwindSafe(|| drop(value))).err());
    if let Some(runtime) = runtime.upgrade() {
        if value_panic.is_some() {
            runtime.request_restart_no_unwind(value_drop_reason);
            if let Err(poison_panic) =
                catch_unwind(AssertUnwindSafe(|| runtime.poison_owner(origin.owner())))
            {
                let _ = dispose_panic_payload(poison_panic);
            }
        }
        if let Some(lease) = lease.take()
            && let Err(lease_panic) = catch_unwind(AssertUnwindSafe(|| drop(lease)))
        {
            runtime.request_restart_no_unwind(RuntimeRestartReason::AsyncWorkAccounting {
                owner: origin.owner(),
            });
            let _ = dispose_panic_payload(lease_panic);
        }
    } else if let Some(lease) = lease.take()
        && let Err(lease_panic) = catch_unwind(AssertUnwindSafe(|| drop(lease)))
    {
        let _ = dispose_panic_payload(lease_panic);
    }
    if let Some(panic) = value_panic {
        let _ = dispose_panic_payload(panic);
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
        self.validate_extension_point_entry(entry)
            .map_err(ExtensionPointViewDecodeError::Point)?;
        let lease = self.register_static_code(
            entry.origin,
            CodeCarrierKind::ActiveExecution,
            "View ExtensionPoint decode",
        );
        self.decode_extension_point_with_active(
            entry,
            lease,
            RuntimeRestartReason::UiFrameCarrierDropPanicked {
                owner: entry.origin.owner(),
            },
        )
        .map_err(|error| match error {
            ExtensionPointValueDecodeError::Point(error) => {
                ExtensionPointViewDecodeError::Point(error)
            }
            ExtensionPointValueDecodeError::Payload(_) => ExtensionPointViewDecodeError::Payload {
                point: entry.point_id(),
                provider: entry.provider(),
                local_key: entry.local_key(),
            },
        })
    }

    fn decode_extension_point_with_active<T>(
        &self,
        entry: &ExtensionPointEntry<T>,
        lease: CodeLease,
        value_drop_reason: RuntimeRestartReason,
    ) -> Result<DecodedExtensionPoint<T>, ExtensionPointValueDecodeError>
    where
        T: DeserializeOwned,
    {
        debug_assert!(lease.belongs_to(self));
        debug_assert_eq!(lease.origin(), entry.origin);
        let reap_deferral = self.defer_owner_reaping();
        let decoded = catch_unwind(AssertUnwindSafe(|| serde_json::from_slice(&entry.payload)));
        let value = match decoded {
            Ok(Ok(value)) => value,
            Ok(Err(error)) => {
                drop(reap_deferral);
                self.finish_compound_execution(lease, true, None);
                return Err(ExtensionPointValueDecodeError::Payload(error));
            }
            Err(panic) => {
                self.commit_innermost_unwind_first_fault_reservation();
                self.request_restart_no_unwind(
                    ExtensionRestartReason::ExtensionPointDecodePanicked {
                        extension: entry.provider,
                        local_key: entry.local_key,
                    }
                    .into(),
                );
                if let Err(poison_panic) =
                    catch_unwind(AssertUnwindSafe(|| self.poison_owner(entry.origin.owner())))
                {
                    let _ = dispose_panic_payload(poison_panic);
                }
                drop(reap_deferral);
                self.finish_compound_execution(lease, false, Some(panic));
                unreachable!("a captured ExtensionPoint decode panic must resume")
            }
        };
        if let Err(error) = self.validate_extension_point_entry(entry) {
            let value_panic = catch_unwind(AssertUnwindSafe(|| drop(value))).err();
            if value_panic.is_some() {
                self.request_restart_no_unwind(value_drop_reason);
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
            return Err(ExtensionPointValueDecodeError::Point(error));
        }
        drop(reap_deferral);
        Ok(DecodedExtensionPoint::new(value, lease, self.weak_self()))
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

    fn validate_extension_point_entry<T>(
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
        ledger.live.snapshot.validate_retained_point_entry(
            entry,
            scope_kind,
            scope_key,
            &ledger.live.owners,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use crate::extension::{
        ExtensionManifest, ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion,
    };
    use crate::owner::{OwnerId, OwnerState};

    use super::*;

    const PROVIDER: ExtensionId = ExtensionId::from_u128(0x5040);
    const POINT_OWNER: LocalContributionKey = LocalContributionKey::from_u128(0x5041);
    const ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x5042);
    const POINT: ExtensionPoint<RevalidationDropDescriptor> = ExtensionPoint::new(
        ExtensionPointId::from_u128(0x5043),
        "tests.revalidation-drop",
        1,
        ResourceScopes::APP,
        ExtensionPointCardinality::Multiple,
    );

    thread_local! {
        static REVALIDATION_POISON: RefCell<Option<(Weak<RuntimeInner>, OwnerId)>> = const {
            RefCell::new(None)
        };
        static PANIC_ON_DROP: Cell<bool> = const { Cell::new(false) };
    }

    #[derive(Serialize)]
    struct RevalidationDropDescriptor {
        name: String,
    }

    #[derive(Deserialize)]
    struct RevalidationDropWire {
        name: String,
    }

    impl<'de> Deserialize<'de> for RevalidationDropDescriptor {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            let wire = RevalidationDropWire::deserialize(deserializer)?;
            REVALIDATION_POISON.with(|poison| {
                if let Some((runtime, owner)) = poison.borrow_mut().take()
                    && let Some(runtime) = runtime.upgrade()
                {
                    runtime.poison_owner(owner);
                }
            });
            Ok(Self { name: wire.name })
        }
    }

    impl Drop for RevalidationDropDescriptor {
        fn drop(&mut self) {
            if PANIC_ON_DROP.with(Cell::get) {
                panic!("intentional second-validation value drop panic");
            }
        }
    }

    #[test]
    fn second_validation_failure_isolates_decoded_value_drop_panic() {
        let mut app = crate::Application::new();
        let manifest = ExtensionManifest::new(
            PROVIDER,
            "revalidation-drop-provider",
            ExtensionVersion::new(1, 0, 0),
        );
        let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
        registrar.extension_point(POINT_OWNER, POINT).unwrap();
        let contribution = RevalidationDropDescriptor {
            name: "panel".to_owned(),
        };
        registrar
            .contribute(
                ENTRY,
                ExtensionScopeTarget::App,
                POINT,
                0,
                ContributionMode::Multiple,
                &contribution,
            )
            .unwrap();
        drop(contribution);
        let _ = app.install_extension(registrar.finish()).unwrap();
        let entry = app
            .extension_point_contributions(app.app_scope(), POINT)
            .unwrap()
            .pop()
            .unwrap();
        let origin = entry.origin();
        REVALIDATION_POISON.with(|poison| {
            *poison.borrow_mut() = Some((app.runtime().weak_self(), origin.owner()));
        });
        PANIC_ON_DROP.set(true);

        let decoded = entry.decode(&app);

        PANIC_ON_DROP.set(false);
        assert!(matches!(
            decoded,
            Err(ExtensionPointDecodeError::Point(
                ExtensionPointError::EntryUnavailable {
                    point,
                    provider,
                    local_key,
                }
            )) if point == POINT.id() && provider == PROVIDER && local_key == ENTRY
        ));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::CarrierValueDropPanicked {
                owner: origin.owner(),
            })
        );
        assert_eq!(
            app.owner_state(origin.owner()).unwrap(),
            OwnerState::Poisoned
        );
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
    }

    #[test]
    fn malformed_payload_remains_an_author_error_without_starting_recovery() {
        let mut app = crate::Application::new();
        let manifest = ExtensionManifest::new(
            PROVIDER,
            "malformed-payload-provider",
            ExtensionVersion::new(1, 0, 0),
        );
        let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
        registrar.extension_point(POINT_OWNER, POINT).unwrap();
        registrar
            .contribute(
                ENTRY,
                ExtensionScopeTarget::App,
                POINT,
                0,
                ContributionMode::Multiple,
                &RevalidationDropDescriptor {
                    name: "panel".to_owned(),
                },
            )
            .unwrap();
        let _ = app.install_extension(registrar.finish()).unwrap();
        let mut entry = app
            .extension_point_contributions(app.app_scope(), POINT)
            .unwrap()
            .pop()
            .unwrap();
        let origin = entry.origin();
        entry.payload = Arc::from(&b"{"[..]);

        let decoded = entry.decode(&app);

        assert!(matches!(decoded, Err(ExtensionPointDecodeError::Json(_))));
        assert_eq!(app.restart_reason(), None);
        assert_eq!(app.owner_state(origin.owner()).unwrap(), OwnerState::Open);
        assert_eq!(
            app.census().count(origin, CodeCarrierKind::ActiveExecution),
            0
        );
    }
}
