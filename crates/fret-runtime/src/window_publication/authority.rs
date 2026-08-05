use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use crate::application::{Application, ApplicationLifetimeAnchor, RuntimeInner};
use crate::census::{CarrierId, CodeCarrierKind};
use crate::extension::{ExtensionId, ExtensionRestartReason};
use crate::owner::{CodeOrigin, OwnerId};
use crate::resource::ScopeId;
use crate::task::dispose_panic_payload;

use super::transaction::{WindowPublicationRetirementProof, WindowPublicationRetirementRequest};
use super::{WindowPublicationError, WindowPublicationId};

/// One claimed Extension origin retained by an external Window UI product.
///
/// Registration validates the claim against the current owner generation before it becomes
/// census-visible.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowUiExtensionOrigin {
    extension: ExtensionId,
    origin: CodeOrigin,
}

impl WindowUiExtensionOrigin {
    pub const fn new(extension: ExtensionId, origin: CodeOrigin) -> Self {
        Self { extension, origin }
    }
}

/// Code-origin inventory for one sibling-owned Window UI product.
///
/// An incomplete inventory may still name origins that are known exactly, but it remains a global
/// departure blocker because an omitted origin could belong to any Extension.
#[doc(hidden)]
#[must_use = "a Window UI product attribution must be consumed by its exact registration"]
#[derive(Debug)]
pub struct WindowUiProductAttribution {
    origins: Vec<WindowUiExtensionOrigin>,
    complete: bool,
}

impl WindowUiProductAttribution {
    pub const fn incomplete() -> Self {
        Self {
            origins: Vec::new(),
            complete: false,
        }
    }

    pub fn record_extension_origin(&mut self, origin: WindowUiExtensionOrigin) {
        self.origins.push(origin);
    }

    /// Declares a product that retains no callback, vtable, user drop glue, or other Extension code.
    ///
    /// # Safety
    ///
    /// The caller must have exhaustively classified every retained field in the sibling product.
    /// Stable IDs, closed kernel DTOs, and framework-owned containers are code-free; an unclassified
    /// typed value, callback, trait object, or function pointer makes this declaration invalid.
    pub unsafe fn code_free() -> Self {
        Self {
            origins: Vec::new(),
            complete: true,
        }
    }

    /// Marks the recorded Extension-origin set as exhaustive.
    ///
    /// # Safety
    ///
    /// The caller must prove that every code-bearing field in the sibling product is represented by
    /// one recorded origin and that no code-bearing field can escape the receipt's cleanup boundary.
    /// The resulting attribution must be consumed once by the exact registration for that product.
    pub unsafe fn mark_complete(&mut self) {
        self.complete = true;
    }
}

pub(crate) struct WindowUiProductRecord {
    window: ScopeId,
    publication: WindowPublicationId,
    origins: Vec<WindowUiExtensionOrigin>,
    complete: bool,
}

#[derive(Default)]
pub(crate) struct WindowUiProductIndex {
    products: HashMap<WindowPublicationId, WindowUiProductRecord>,
}

/// Exact code-free coordinate for one external Window UI product in an Extension retirement batch.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExtensionWindowUiRetirementCoordinate {
    window: ScopeId,
    publication: WindowPublicationId,
}

impl ExtensionWindowUiRetirementCoordinate {
    pub const fn window(self) -> ScopeId {
        self.window
    }

    pub const fn publication(self) -> WindowPublicationId {
        self.publication
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedExtensionWindowUiRetirement {
    targets: Vec<ExtensionWindowUiRetirementCoordinate>,
    retained_extensions: Vec<ExtensionId>,
}

impl PreparedExtensionWindowUiRetirement {
    pub(crate) fn product_count(&self) -> usize {
        self.targets.len()
    }

    pub(crate) fn issue(
        self,
        runtime: &Rc<RuntimeInner>,
        revision: u64,
        departing: Vec<ExtensionId>,
    ) -> (
        ExtensionWindowUiRetirementRequest,
        ExtensionWindowUiRetirementExpectation,
    ) {
        let mut departing = departing;
        departing.sort_unstable();
        departing.dedup();
        let pending = self.targets.clone();
        let identity = Rc::new(ExtensionWindowUiRetirementBatchIdentity {
            runtime: Rc::downgrade(runtime),
            revision,
            departing,
            retained_extensions: self.retained_extensions,
            targets: self.targets.into_boxed_slice(),
        });
        (
            ExtensionWindowUiRetirementRequest {
                identity: Rc::clone(&identity),
                pending,
                accepted: Vec::new(),
            },
            ExtensionWindowUiRetirementExpectation { identity },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WindowUiProductDeparture {
    Incomplete { product_count: usize },
    Exact(PreparedExtensionWindowUiRetirement),
}

struct ExtensionWindowUiRetirementBatchIdentity {
    runtime: Weak<RuntimeInner>,
    revision: u64,
    departing: Vec<ExtensionId>,
    retained_extensions: Vec<ExtensionId>,
    targets: Box<[ExtensionWindowUiRetirementCoordinate]>,
}

impl ExtensionWindowUiRetirementBatchIdentity {
    fn restart_reason(&self) -> ExtensionRestartReason {
        ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: self.departing.clone(),
            product_count: self.targets.len(),
        }
    }

    fn request_restart(&self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart(self.restart_reason());
        }
    }
}

impl std::fmt::Debug for ExtensionWindowUiRetirementBatchIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionWindowUiRetirementBatchIdentity")
            .field("revision", &self.revision)
            .field("departing", &self.departing)
            .field("retained_extensions", &self.retained_extensions)
            .field("targets", &self.targets)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) struct ExtensionWindowUiRetirementExpectation {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
}

impl ExtensionWindowUiRetirementExpectation {
    pub(crate) fn matches(&self, proof: &ExtensionWindowUiRetirementProof) -> bool {
        Rc::ptr_eq(&self.identity, &proof.identity)
    }

    pub(crate) fn restart_reason(&self) -> ExtensionRestartReason {
        self.identity.restart_reason()
    }

    pub(crate) fn request_restart(&self) {
        self.identity.request_restart();
    }
}

/// Move-only request for retiring every exact Window UI product before Extension owner close.
#[doc(hidden)]
#[must_use = "every target must retire and the request must be sealed into one proof"]
#[derive(Debug)]
pub struct ExtensionWindowUiRetirementRequest {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
    pending: Vec<ExtensionWindowUiRetirementCoordinate>,
    accepted: Vec<ExtensionWindowUiRetirementCoordinate>,
}

impl ExtensionWindowUiRetirementRequest {
    pub fn revision(&self) -> u64 {
        self.identity.revision
    }

    pub fn departing_extensions(&self) -> &[ExtensionId] {
        &self.identity.departing
    }

    pub fn retained_extensions(&self) -> &[ExtensionId] {
        &self.identity.retained_extensions
    }

    pub fn targets(&self) -> &[ExtensionWindowUiRetirementCoordinate] {
        &self.identity.targets
    }

    pub fn take_target(
        &mut self,
        coordinate: ExtensionWindowUiRetirementCoordinate,
    ) -> Result<ExtensionWindowUiRetirementTarget, WindowPublicationError> {
        let Some(index) = self.pending.iter().position(|target| *target == coordinate) else {
            self.identity.request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiRetirementTargetUnavailable {
                    window: coordinate.window,
                    publication: coordinate.publication,
                },
            );
        };
        self.pending.swap_remove(index);
        Ok(ExtensionWindowUiRetirementTarget {
            identity: Rc::clone(&self.identity),
            coordinate,
        })
    }

    pub fn accept(
        &mut self,
        proof: ExtensionWindowUiRetirementItemProof,
    ) -> Result<(), WindowPublicationError> {
        let coordinate = proof.coordinate;
        let valid = Rc::ptr_eq(&self.identity, &proof.identity)
            && self.identity.targets.contains(&coordinate)
            && !self.pending.contains(&coordinate)
            && !self.accepted.contains(&coordinate);
        if !valid {
            self.identity.request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiRetirementProofMismatch {
                    window: coordinate.window,
                    publication: coordinate.publication,
                },
            );
        }
        self.accepted.push(coordinate);
        Ok(())
    }

    pub fn seal(self) -> Result<ExtensionWindowUiRetirementProof, WindowPublicationError> {
        let remaining = self
            .identity
            .targets
            .len()
            .saturating_sub(self.accepted.len());
        if !self.pending.is_empty() || remaining != 0 {
            self.identity.request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiRetirementProofIncomplete { remaining },
            );
        }
        Ok(ExtensionWindowUiRetirementProof {
            identity: self.identity,
        })
    }
}

/// Single-use capability for destroying one exact product in a pre-close retirement batch.
#[doc(hidden)]
#[must_use = "retire the exact runtime publication before destroying its external UI product"]
#[derive(Debug)]
pub struct ExtensionWindowUiRetirementTarget {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
    coordinate: ExtensionWindowUiRetirementCoordinate,
}

impl ExtensionWindowUiRetirementTarget {
    pub const fn coordinate(&self) -> ExtensionWindowUiRetirementCoordinate {
        self.coordinate
    }

    pub(crate) fn matches_runtime(&self, runtime: &Rc<RuntimeInner>) -> bool {
        self.identity
            .runtime
            .upgrade()
            .is_some_and(|expected| Rc::ptr_eq(&expected, runtime))
    }

    pub(crate) fn request_restart(&self) {
        self.identity.request_restart();
    }

    pub(crate) fn into_retired_product(self) -> ExtensionWindowUiRetiredProduct {
        ExtensionWindowUiRetiredProduct {
            identity: self.identity,
            coordinate: self.coordinate,
        }
    }
}

/// Proof that the runtime head and publication-local products were retired while preserving Window
/// management and platform binding.
#[doc(hidden)]
#[must_use = "consume this retired-product proof with the exact external retention receipt"]
#[derive(Debug)]
pub struct ExtensionWindowUiRetiredProduct {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
    coordinate: ExtensionWindowUiRetirementCoordinate,
}

impl ExtensionWindowUiRetiredProduct {
    fn matches_registration(
        &self,
        runtime: &Weak<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        Weak::ptr_eq(&self.identity.runtime, runtime)
            && self.coordinate.window == window
            && self.coordinate.publication == publication
            && self.identity.targets.contains(&self.coordinate)
    }

    fn into_proof(self) -> ExtensionWindowUiRetirementItemProof {
        ExtensionWindowUiRetirementItemProof {
            identity: self.identity,
            coordinate: self.coordinate,
        }
    }
}

/// One exact product acknowledgement collected by its originating batch request.
#[doc(hidden)]
#[must_use = "return this acknowledgement to its originating retirement request"]
#[derive(Debug)]
pub struct ExtensionWindowUiRetirementItemProof {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
    coordinate: ExtensionWindowUiRetirementCoordinate,
}

/// Sealed proof that every exact Window UI product in one Extension batch retired successfully.
#[doc(hidden)]
#[must_use = "submit this proof to the exact Extension transaction before polling owner close"]
#[derive(Debug)]
pub struct ExtensionWindowUiRetirementProof {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
}

/// Outcome of consuming one product retention receipt for Extension pre-close retirement.
#[doc(hidden)]
#[derive(Debug)]
pub enum ExtensionWindowUiRetirementFinish {
    Retired(ExtensionWindowUiRetirementItemProof),
    RestartRequired,
}

impl WindowUiProductIndex {
    pub(crate) fn reserve(
        &mut self,
        publication: WindowPublicationId,
    ) -> Result<(), WindowPublicationError> {
        if self.products.contains_key(&publication) {
            return Err(WindowPublicationError::PublicationRetentionFailed { publication });
        }
        self.products
            .try_reserve(1)
            .map_err(|_| WindowPublicationError::PublicationCapacity { publication })
    }

    pub(crate) fn insert(&mut self, record: WindowUiProductRecord) {
        let publication = record.publication;
        let replaced = self.products.insert(publication, record);
        debug_assert!(
            replaced.is_none(),
            "one Window publication must register exactly one external UI product"
        );
    }

    pub(crate) fn release(&mut self, window: ScopeId, publication: WindowPublicationId) -> bool {
        if !self
            .products
            .get(&publication)
            .is_some_and(|record| record.window == window)
        {
            return false;
        }
        self.products.remove(&publication);
        true
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn len(&self) -> usize {
        self.products.len()
    }

    pub(crate) fn departure_plan(
        &self,
        departing_owners: &HashSet<OwnerId>,
    ) -> Option<WindowUiProductDeparture> {
        let incomplete_count = self
            .products
            .values()
            .filter(|record| !record.complete)
            .count();
        if incomplete_count != 0 {
            return Some(WindowUiProductDeparture::Incomplete {
                product_count: incomplete_count,
            });
        }

        let mut retained_extensions = Vec::new();
        let mut targets = Vec::new();
        for record in self.products.values() {
            let mut retained_by_product = Vec::new();
            for origin in &record.origins {
                if departing_owners.contains(&origin.origin.owner()) {
                    retained_by_product.push(origin.extension);
                }
            }
            if retained_by_product.is_empty() {
                continue;
            }
            retained_by_product.sort_unstable();
            retained_by_product.dedup();
            retained_extensions.extend(retained_by_product);
            targets.push(ExtensionWindowUiRetirementCoordinate {
                window: record.window,
                publication: record.publication,
            });
        }
        if targets.is_empty() {
            return None;
        }
        retained_extensions.sort_unstable();
        retained_extensions.dedup();
        Some(WindowUiProductDeparture::Exact(
            PreparedExtensionWindowUiRetirement {
                targets,
                retained_extensions,
            },
        ))
    }
}

/// Exclusive integration capability for one Application's Window UI publication owner.
#[doc(hidden)]
pub struct WindowUiAuthority {
    pub(super) lease: Option<WindowUiAuthorityLease>,
}

pub(super) struct WindowUiAuthorityLease {
    pub(super) anchor: ApplicationLifetimeAnchor,
    pub(super) active: bool,
}

pub(super) struct WindowUiRetentionRegistration {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    root_carrier: CarrierId,
    extension_carriers: Vec<(CodeOrigin, CarrierId)>,
    state: Cell<WindowUiRetentionState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowUiRetentionState {
    Registered,
    Published,
    Failed,
    Released,
}

/// Linear proof that one sibling-owned Window UI product remains counted by the runtime census.
///
/// The receipt is intentionally opaque and non-cloneable. It must live inside the external UI
/// product and can release its carrier only after the runtime head was published and every field of
/// that product was destroyed. Dropping it at any other point fails closed.
#[doc(hidden)]
#[must_use = "an external Window UI product must retain this receipt until complete destruction"]
pub struct WindowUiRetention {
    registration: Option<Rc<WindowUiRetentionRegistration>>,
}

/// Outcome of consuming one external Window UI retention receipt after product cleanup.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowUiRetentionFinish {
    Released,
    RestartRequired,
}

/// Outcome of destroying an external UI product for one exact committed replacement.
#[doc(hidden)]
#[derive(Debug)]
pub enum WindowUiRetirementFinish {
    Retired(WindowPublicationRetirementProof),
    RestartRequired,
}

impl WindowUiAuthority {
    pub fn validate(&self, app: &Application) -> Result<(), WindowPublicationError> {
        let lease = self
            .lease
            .as_ref()
            .filter(|lease| lease.active)
            .ok_or(WindowPublicationError::InvalidUiAuthority)?;
        let runtime = lease.anchor.runtime();
        if !Rc::ptr_eq(runtime, app.runtime())
            || !runtime.window_publications.borrow().ui_authority_attached()
        {
            return Err(WindowPublicationError::InvalidUiAuthority);
        }
        Ok(())
    }

    pub fn managed_window_scopes(
        &self,
        app: &Application,
    ) -> Result<Vec<ScopeId>, WindowPublicationError> {
        self.validate(app)?;
        Ok(app
            .runtime()
            .window_publications
            .borrow()
            .managed_window_scopes())
    }

    /// Fence ordinary runtime work after current-head UI execution panics.
    #[doc(hidden)]
    pub fn request_execution_restart(
        &self,
        app: &Application,
        window: ScopeId,
        publication: WindowPublicationId,
        phase: crate::restart::UiWindowExecutionPhase,
    ) -> Result<(), WindowPublicationError> {
        self.validate(app)?;
        app.runtime().request_restart(
            crate::restart::RuntimeRestartReason::UiWindowExecutionPanicked {
                window,
                publication,
                phase,
            },
        );
        Ok(())
    }

    pub fn abandon(&mut self) {
        if let Some(lease) = self.lease.as_mut()
            && std::mem::replace(&mut lease.active, false)
        {
            lease.anchor.runtime().abandon_window_ui_authority();
        }
    }
}

impl WindowUiRetentionRegistration {
    /// Registers one external Window UI product before it becomes reachable from a publication
    /// head or the sibling UI product store.
    ///
    /// # Safety
    ///
    /// A complete attribution must describe the exact sibling product that will retain the
    /// returned receipt. The caller must consume that attribution only for this registration and
    /// move the receipt into the product before making either product reachable.
    pub(super) unsafe fn register(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        attribution: WindowUiProductAttribution,
    ) -> Result<(Rc<Self>, WindowUiRetention), WindowPublicationError> {
        let mut origins = Vec::with_capacity(attribution.origins.len());
        for claim in attribution.origins {
            runtime.validate_origin(claim.origin)?;
            let extension_owner = runtime
                .nearest_extension_ancestor(claim.origin.owner())?
                .ok_or(WindowPublicationError::UiProductAttributionMismatch {
                    extension: claim.extension,
                    origin: claim.origin,
                })?;
            let mapped_extension = runtime
                .extensions
                .borrow()
                .extension_for_owner(extension_owner);
            if mapped_extension != Some(claim.extension) {
                return Err(WindowPublicationError::UiProductAttributionMismatch {
                    extension: claim.extension,
                    origin: claim.origin,
                });
            }
            let normalized = WindowUiExtensionOrigin::new(
                claim.extension,
                runtime.owner_origin(extension_owner)?,
            );
            if !origins.contains(&normalized) {
                origins.push(normalized);
            }
        }
        runtime
            .window_ui_products
            .borrow_mut()
            .reserve(publication)?;
        let origin = runtime.root_origin();
        let root_carrier = runtime.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            format!(
                "external WindowUiPublication retention: window={window:?} publication={publication:?}"
            ),
        );
        let extension_carriers = origins
            .iter()
            .map(|attributed| {
                let carrier = runtime.register_carrier(
                    attributed.origin,
                    CodeCarrierKind::ExternalRegistration,
                    format!(
                        "external WindowUiPublication Extension retention: extension={} window={window:?} publication={publication:?}",
                        attributed.extension
                    ),
                );
                (attributed.origin, carrier)
            })
            .collect();
        runtime
            .window_ui_products
            .borrow_mut()
            .insert(WindowUiProductRecord {
                window,
                publication,
                origins,
                complete: attribution.complete,
            });
        let registration = Rc::new(Self {
            runtime: Rc::downgrade(runtime),
            window,
            publication,
            root_carrier,
            extension_carriers,
            state: Cell::new(WindowUiRetentionState::Registered),
        });
        Ok((
            Rc::clone(&registration),
            WindowUiRetention {
                registration: Some(registration),
            },
        ))
    }

    pub(super) fn mark_published(&self) -> Result<(), WindowPublicationError> {
        if self.state.get() == WindowUiRetentionState::Registered {
            self.state.set(WindowUiRetentionState::Published);
            return Ok(());
        }
        Err(WindowPublicationError::PublicationRetentionFailed {
            publication: self.publication,
        })
    }

    pub(super) fn fail(&self) {
        if matches!(
            self.state.get(),
            WindowUiRetentionState::Failed | WindowUiRetentionState::Released
        ) {
            return;
        }
        self.state.set(WindowUiRetentionState::Failed);
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            runtime.require_carrier_registered(self.root_carrier)
        })) {
            let _ = dispose_panic_payload(payload);
        }
        for (origin, _) in &self.extension_carriers {
            runtime.poison_owner(origin.owner());
        }
        runtime.fence_window_ui_retirement(self.window, self.publication);
    }

    fn release(&self) -> WindowUiRetentionFinish {
        if self.state.get() != WindowUiRetentionState::Published {
            self.fail();
            return WindowUiRetentionFinish::RestartRequired;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            self.state.set(WindowUiRetentionState::Released);
            return WindowUiRetentionFinish::Released;
        };
        for (_, carrier) in &self.extension_carriers {
            match catch_unwind(AssertUnwindSafe(|| runtime.unregister_carrier(*carrier))) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    self.fail();
                    return WindowUiRetentionFinish::RestartRequired;
                }
                Err(payload) => {
                    let _ = dispose_panic_payload(payload);
                    self.fail();
                    return WindowUiRetentionFinish::RestartRequired;
                }
            }
        }
        match catch_unwind(AssertUnwindSafe(|| {
            runtime.unregister_carrier(self.root_carrier)
        })) {
            Ok(Ok(())) => {
                match catch_unwind(AssertUnwindSafe(|| {
                    runtime
                        .window_ui_products
                        .borrow_mut()
                        .release(self.window, self.publication)
                })) {
                    Ok(true) => {
                        self.state.set(WindowUiRetentionState::Released);
                        WindowUiRetentionFinish::Released
                    }
                    Ok(false) => {
                        self.fail();
                        WindowUiRetentionFinish::RestartRequired
                    }
                    Err(payload) => {
                        let _ = dispose_panic_payload(payload);
                        self.fail();
                        WindowUiRetentionFinish::RestartRequired
                    }
                }
            }
            Ok(Err(_)) => {
                self.fail();
                WindowUiRetentionFinish::RestartRequired
            }
            Err(payload) => {
                let _ = dispose_panic_payload(payload);
                self.fail();
                WindowUiRetentionFinish::RestartRequired
            }
        }
    }

    fn release_for_retirement(
        &self,
        request: WindowPublicationRetirementRequest,
    ) -> WindowUiRetirementFinish {
        if !request.matches_registration(&self.runtime, self.window, self.publication) {
            self.fail();
            return WindowUiRetirementFinish::RestartRequired;
        }
        match self.release() {
            WindowUiRetentionFinish::Released => {
                WindowUiRetirementFinish::Retired(request.into_proof())
            }
            WindowUiRetentionFinish::RestartRequired => WindowUiRetirementFinish::RestartRequired,
        }
    }

    fn release_for_extension_retirement(
        &self,
        retired: ExtensionWindowUiRetiredProduct,
    ) -> ExtensionWindowUiRetirementFinish {
        if !retired.matches_registration(&self.runtime, self.window, self.publication) {
            retired.identity.request_restart();
            self.fail();
            return ExtensionWindowUiRetirementFinish::RestartRequired;
        }
        match self.release() {
            WindowUiRetentionFinish::Released => {
                ExtensionWindowUiRetirementFinish::Retired(retired.into_proof())
            }
            WindowUiRetentionFinish::RestartRequired => {
                retired.identity.request_restart();
                ExtensionWindowUiRetirementFinish::RestartRequired
            }
        }
    }
}

impl WindowUiRetention {
    /// Releases the receipt after every field in the external UI product was destroyed.
    ///
    /// # Safety
    ///
    /// The caller must have destroyed every code-bearing field associated with this receipt. If
    /// any field failed cleanup, dropping the receipt is the required fail-closed path.
    #[doc(hidden)]
    pub unsafe fn release_after_cleanup(mut self) -> WindowUiRetentionFinish {
        self.registration
            .take()
            .expect("a live Window UI retention receipt owns one registration")
            .release()
    }

    /// Releases the receipt and produces proof for one exact post-commit replacement.
    ///
    /// # Safety
    ///
    /// The caller must have destroyed every code-bearing field associated with this receipt. If
    /// any field failed cleanup, dropping the receipt is the required fail-closed path.
    #[doc(hidden)]
    pub unsafe fn release_after_cleanup_for_retirement(
        mut self,
        request: WindowPublicationRetirementRequest,
    ) -> WindowUiRetirementFinish {
        self.registration
            .take()
            .expect("a live Window UI retention receipt owns one registration")
            .release_for_retirement(request)
    }

    /// Releases the receipt and produces one exact Extension pre-close acknowledgement.
    ///
    /// # Safety
    ///
    /// The caller must have destroyed every code-bearing field associated with this receipt. If
    /// any field failed cleanup, dropping the receipt is the required fail-closed path.
    #[doc(hidden)]
    pub unsafe fn release_after_cleanup_for_extension_retirement(
        mut self,
        retired: ExtensionWindowUiRetiredProduct,
    ) -> ExtensionWindowUiRetirementFinish {
        self.registration
            .take()
            .expect("a live Window UI retention receipt owns one registration")
            .release_for_extension_retirement(retired)
    }

    #[cfg(test)]
    pub(crate) fn carrier_for_test(&self) -> CarrierId {
        self.registration
            .as_ref()
            .expect("a live Window UI retention receipt owns one registration")
            .root_carrier
    }

    #[cfg(test)]
    pub(crate) fn publication_for_test(&self) -> WindowPublicationId {
        self.registration
            .as_ref()
            .expect("a live Window UI retention receipt owns one registration")
            .publication
    }

    #[cfg(test)]
    pub(crate) fn extension_carriers_for_test(&self) -> &[(CodeOrigin, CarrierId)] {
        &self
            .registration
            .as_ref()
            .expect("a live Window UI retention receipt owns one registration")
            .extension_carriers
    }
}

impl RuntimeInner {
    pub(super) fn fence_window_ui_retirement(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        self.poison_owner(self.root_origin().owner());
        self.request_restart(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            },
        );
    }

    pub(super) fn fail_missing_window_ui_retention(
        &self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) {
        let origin = self.root_origin();
        self.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            format!(
                "missing WindowUiPublication retention accounting: window={window:?} publication={publication:?}"
            ),
        );
        self.fence_window_ui_retirement(window, publication);
    }
}

impl Drop for WindowUiRetention {
    fn drop(&mut self) {
        if let Some(registration) = self.registration.take() {
            registration.fail();
        }
    }
}

impl std::fmt::Debug for WindowUiAuthority {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WindowUiAuthority")
            .field(
                "active",
                &self.lease.as_ref().is_some_and(|lease| lease.active),
            )
            .finish_non_exhaustive()
    }
}

impl Drop for WindowUiAuthorityLease {
    fn drop(&mut self) {
        if std::mem::replace(&mut self.active, false) {
            self.anchor
                .runtime()
                .release_or_abandon_window_ui_authority();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use crate::census::EpochCensusError;
    use crate::extension::{ExtensionManifest, ExtensionRegistrar, ExtensionVersion};
    use crate::owner::{OwnerError, OwnerKind, OwnerState};
    use crate::resource::ScopeKey;
    use crate::restart::RuntimeRestartReason;

    use super::*;

    const ATTRIBUTION_EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_6f01);

    fn attribution_extension() -> crate::extension::Extension {
        ExtensionRegistrar::new(ExtensionManifest::new(
            ATTRIBUTION_EXTENSION,
            "window-ui-attribution-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap()
        .finish()
    }

    #[test]
    fn ui_authority_anchors_runtime_accounting_after_application_drop() {
        let mut app = Application::new();
        let runtime = Rc::downgrade(app.runtime());
        let authority = app.acquire_window_ui_authority().unwrap();

        drop(app);

        assert!(runtime.upgrade().is_some());
        drop(authority);
        assert!(runtime.upgrade().is_none());
    }

    #[test]
    fn published_retention_releases_only_when_its_receipt_is_consumed() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6001),
                "publication retention release",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let epoch = app.code_epoch();
        // SAFETY: this unit test registers an incomplete inventory for this exact synthetic
        // product and consumes the returned receipt once.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        registration.mark_published().unwrap();
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);

        let blocked = app.check_epoch_empty(epoch).unwrap_err();
        assert_eq!(blocked.blockers().len(), 1);
        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );

        app.check_epoch_empty(epoch).unwrap();
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn unconsumed_publication_retention_fails_closed_and_stays_blocking() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6002),
                "unconsumed publication retention",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        // SAFETY: this unit test registers an incomplete inventory for this exact synthetic
        // product and consumes the returned receipt once.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        registration.mark_published().unwrap();

        drop(retention);

        let error = app.check_epoch_empty(epoch).unwrap_err();
        assert_eq!(error.blockers().len(), 1);
        assert!(error.blockers()[0].label().contains(&format!("{window:?}")));
        assert!(
            error.blockers()[0]
                .label()
                .contains(&format!("{publication:?}"))
        );
        assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
    }

    #[test]
    fn cleanup_failure_after_carrier_loss_poisons_the_census_ledger() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6003),
                "publication accounting fault",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        // SAFETY: this unit test registers an incomplete inventory for this exact synthetic
        // product and consumes the returned receipt once.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        registration.mark_published().unwrap();
        app.runtime()
            .unregister_carrier(retention.carrier_for_test())
            .unwrap();

        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::RestartRequired
        );

        assert!(matches!(
            app.check_epoch_empty(epoch),
            Err(EpochCensusError::LedgerPoisoned { .. })
        ));
        assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
    }

    #[test]
    fn descendant_attribution_normalizes_to_the_exact_extension_root_generation() {
        let mut app = Application::new();
        let _ = app.install_extension(attribution_extension()).unwrap();
        let extension_owner = app
            .runtime()
            .extensions
            .borrow()
            .owner(ATTRIBUTION_EXTENSION)
            .unwrap();
        let extension_origin = app.owner_origin(extension_owner).unwrap();
        let descendant = app
            .create_owner_internal(OwnerKind::Entity, Some(extension_owner))
            .unwrap();
        let descendant_origin = app.owner_origin(descendant).unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6004),
                "descendant publication attribution",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let mut attribution = WindowUiProductAttribution::incomplete();
        attribution.record_extension_origin(WindowUiExtensionOrigin::new(
            ATTRIBUTION_EXTENSION,
            descendant_origin,
        ));
        // SAFETY: this runtime-only product retains only the synthetic origin recorded above.
        unsafe { attribution.mark_complete() };

        // SAFETY: this runtime-only product retains only the synthetic origin recorded above,
        // and this exact registration consumes the attribution once.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(app.runtime(), window, publication, attribution)
        }
        .unwrap();

        let products = app.runtime().window_ui_products.borrow();
        let product = products.products.get(&publication).unwrap();
        assert_eq!(
            product.origins,
            vec![WindowUiExtensionOrigin::new(
                ATTRIBUTION_EXTENSION,
                extension_origin,
            )]
        );
        drop(products);
        registration.mark_published().unwrap();
        assert_eq!(
            // SAFETY: this runtime-only product retains no sibling fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn stale_descendant_origin_is_rejected_before_any_product_registration() {
        let mut app = Application::new();
        let _ = app.install_extension(attribution_extension()).unwrap();
        let extension_owner = app
            .runtime()
            .extensions
            .borrow()
            .owner(ATTRIBUTION_EXTENSION)
            .unwrap();
        let descendant = app
            .create_owner_internal(OwnerKind::Entity, Some(extension_owner))
            .unwrap();
        let stale_origin = app.owner_origin(descendant).unwrap();
        app.begin_owner_close_internal(descendant).unwrap();
        let proof = app.poll_owner_quiescence_internal(descendant).unwrap();
        app.finish_owner_close_internal(descendant, proof).unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6005),
                "stale publication attribution",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let mut attribution = WindowUiProductAttribution::incomplete();
        attribution.record_extension_origin(WindowUiExtensionOrigin::new(
            ATTRIBUTION_EXTENSION,
            stale_origin,
        ));

        // SAFETY: this exact registration consumes the synthetic attribution once; validation must
        // reject its stale origin before any product becomes reachable.
        let error = match unsafe {
            WindowUiRetentionRegistration::register(app.runtime(), window, publication, attribution)
        } {
            Ok(_) => panic!("a stale descendant origin must not register a product"),
            Err(error) => error,
        };

        assert_eq!(
            error,
            WindowPublicationError::Owner(OwnerError::Stale { owner: descendant })
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }
}
