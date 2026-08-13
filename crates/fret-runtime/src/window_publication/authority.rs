use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};

use fret_core::AppWindowId;

use crate::application::{Application, ApplicationLifetimeAnchor, RuntimeInner};
use crate::census::{CarrierId, CodeCarrierKind};
use crate::extension::{ExtensionId, ExtensionRestartReason};
use crate::owner::{CodeOrigin, OwnerId};
use crate::resource::{ScopeId, ScopeKey, WindowAttachmentCoordinate};
use crate::task::dispose_panic_payload;

use super::transaction::{
    WindowPublicationRetirementProof, WindowPublicationRetirementRequest,
    WindowPublicationSiblingPreCleanup,
};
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
    runtime: Option<Weak<RuntimeInner>>,
    window: Option<ScopeId>,
    publication: Option<WindowPublicationId>,
    origins: Vec<WindowUiExtensionOrigin>,
    complete: bool,
}

impl WindowUiProductAttribution {
    pub const fn incomplete() -> Self {
        Self {
            runtime: None,
            window: None,
            publication: None,
            origins: Vec::new(),
            complete: false,
        }
    }

    pub(crate) fn from_runtime_origins(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        origins: impl IntoIterator<Item = CodeOrigin>,
    ) -> Result<Self, WindowPublicationError> {
        let mut attribution = Self {
            runtime: Some(Rc::downgrade(runtime)),
            window: Some(window),
            publication: Some(publication),
            origins: Vec::new(),
            complete: false,
        };
        for origin in origins {
            attribution.record_runtime_origin(runtime, origin)?;
        }
        Ok(attribution)
    }

    pub fn record_extension_origin(&mut self, origin: WindowUiExtensionOrigin) {
        self.origins.push(origin);
    }

    fn record_runtime_origin(
        &mut self,
        runtime: &Rc<RuntimeInner>,
        origin: CodeOrigin,
    ) -> Result<(), WindowPublicationError> {
        runtime.validate_origin(origin)?;
        let Some(extension_owner) = runtime.nearest_extension_ancestor(origin.owner())? else {
            return Ok(());
        };
        let extension = runtime
            .extensions
            .borrow()
            .extension_for_owner(extension_owner)
            .ok_or(WindowPublicationError::UiProductAttributionOwnerMissing { origin })?;
        let extension_origin = runtime.owner_origin(extension_owner)?;
        let claim = WindowUiExtensionOrigin::new(extension, extension_origin);
        if !self.origins.contains(&claim) {
            self.origins.push(claim);
        }
        Ok(())
    }

    pub(crate) fn matches_registration(
        &self,
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        match (&self.runtime, self.window, self.publication) {
            (Some(expected), Some(expected_window), Some(expected_publication)) => {
                expected
                    .upgrade()
                    .is_some_and(|actual| Rc::ptr_eq(&actual, runtime))
                    && expected_window == window
                    && expected_publication == publication
            }
            // The unbound constructor is retained only for hidden test/fixture probes that
            // exercise the unsafe attribution seam itself. Production code obtains a bound
            // inventory from `PreparedWindowPublication`.
            (None, None, None) => true,
            _ => false,
        }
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
            runtime: None,
            window: None,
            publication: None,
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
            reconstruction: RefCell::new(Weak::new()),
        });
        (
            ExtensionWindowUiRetirementRequest {
                identity: Rc::clone(&identity),
                pending,
                accepted: Vec::with_capacity(identity.targets.len()),
                participant_prepared: false,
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
    reconstruction: RefCell<Weak<ExtensionWindowUiReconstructionBatchIdentity>>,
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

    fn reconstruction_restart_reason(&self) -> ExtensionRestartReason {
        ExtensionRestartReason::WindowUiReconstructionIncomplete {
            departing: self.departing.clone(),
            product_count: self.targets.len(),
        }
    }

    fn request_reconstruction_restart(&self) {
        let reconstruction = self.reconstruction.borrow().upgrade();
        if let Some(reconstruction) = reconstruction {
            reconstruction.request_restart();
            return;
        }
        self.emit_reconstruction_restart_isolated();
    }

    fn emit_reconstruction_restart_isolated(&self) {
        let restart = catch_unwind(AssertUnwindSafe(|| self.emit_reconstruction_restart()));
        if let Err(panic) = restart {
            let _ = dispose_panic_payload(panic);
        }
    }

    fn emit_reconstruction_restart(&self) {
        if let Some(runtime) = self.runtime.upgrade() {
            runtime.request_restart(self.reconstruction_restart_reason());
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

    pub(crate) fn into_reconstruction(self) -> PreparedExtensionWindowUiReconstruction {
        PreparedExtensionWindowUiReconstruction {
            retirement_identity: self.identity,
        }
    }
}

#[derive(Debug)]
pub(crate) struct PreparedExtensionWindowUiReconstruction {
    retirement_identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
}

impl PreparedExtensionWindowUiReconstruction {
    pub(crate) fn restart_reason(&self) -> ExtensionRestartReason {
        self.retirement_identity.reconstruction_restart_reason()
    }

    pub(crate) fn issue(
        self,
    ) -> (
        ExtensionWindowUiReconstructionRequest,
        ExtensionWindowUiReconstructionExpectation,
    ) {
        let targets = self
            .retirement_identity
            .targets
            .iter()
            .copied()
            .map(ExtensionWindowUiReconstructionCoordinate::from_retirement)
            .collect::<Vec<_>>();
        let pending = targets.clone();
        let retirement = self.retirement_identity;
        let identity = Rc::new(ExtensionWindowUiReconstructionBatchIdentity {
            retirement: Rc::clone(&retirement),
            targets: targets.into_boxed_slice(),
            checked_out_targets: Cell::new(0),
            generic_failure_pending: Cell::new(false),
        });
        let previous = retirement.reconstruction.replace(Rc::downgrade(&identity));
        debug_assert!(
            previous.upgrade().is_none(),
            "one retirement batch can issue only one live reconstruction batch"
        );
        (
            ExtensionWindowUiReconstructionRequest {
                identity: Some(Rc::clone(&identity)),
                pending,
                accepted: Vec::with_capacity(identity.targets.len()),
            },
            ExtensionWindowUiReconstructionExpectation { identity },
        )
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
    participant_prepared: bool,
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

    fn matches_runtime(&self, runtime: &Rc<RuntimeInner>) -> bool {
        self.identity
            .runtime
            .upgrade()
            .is_some_and(|expected| Rc::ptr_eq(&expected, runtime))
    }

    fn is_pristine_for_participant_preparation(&self) -> bool {
        !self.participant_prepared
            && self.accepted.is_empty()
            && self.pending.as_slice() == self.identity.targets.as_ref()
    }

    fn mark_participant_prepared(&mut self) {
        debug_assert!(
            self.is_pristine_for_participant_preparation(),
            "one retirement request can issue only one pristine UI participant"
        );
        self.participant_prepared = true;
    }

    /// Fail closed when the external Window UI participant cannot prepare the complete batch.
    #[doc(hidden)]
    pub fn fail_participant_preparation(&self) {
        self.identity.request_restart();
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

/// Code-free description of one Window included in Extension UI epoch preparation.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtensionWindowUiParticipantWindow {
    scope_key: ScopeKey,
    window: ScopeId,
    attachment: WindowAttachmentCoordinate,
    platform_window: AppWindowId,
    publication: Option<WindowPublicationId>,
    retirement_target: bool,
}

impl ExtensionWindowUiParticipantWindow {
    pub const fn scope_key(self) -> ScopeKey {
        self.scope_key
    }

    pub const fn window_scope(self) -> ScopeId {
        self.window
    }

    pub const fn attachment(self) -> WindowAttachmentCoordinate {
        self.attachment
    }

    pub const fn platform_window(self) -> AppWindowId {
        self.platform_window
    }

    pub const fn publication(self) -> Option<WindowPublicationId> {
        self.publication
    }

    pub const fn is_retirement_target(self) -> bool {
        self.retirement_target
    }
}

/// Move-only, preparation-only description of every Window managed by one UI authority.
#[doc(hidden)]
#[must_use = "validate and retain the complete Window participant set until UI preparation finishes"]
#[derive(Debug)]
pub struct ExtensionWindowUiParticipantPreparation {
    identity: Rc<ExtensionWindowUiRetirementBatchIdentity>,
    windows: Box<[ExtensionWindowUiParticipantWindow]>,
}

impl ExtensionWindowUiParticipantPreparation {
    pub fn revision(&self) -> u64 {
        self.identity.revision
    }

    pub fn departing_extensions(&self) -> &[ExtensionId] {
        &self.identity.departing
    }

    pub fn retained_extensions(&self) -> &[ExtensionId] {
        &self.identity.retained_extensions
    }

    pub fn windows(&self) -> &[ExtensionWindowUiParticipantWindow] {
        &self.windows
    }

    /// Bind this unique all-Window participant to its exact runtime reconstruction request.
    ///
    /// The returned batch is the only production capability that can seal a reconstruction proof.
    /// Consuming the participant here prevents a successful transaction from leaving a stale
    /// failure capability alive after the replacement commits.
    #[doc(hidden)]
    pub fn bind_reconstruction(
        self,
        request: ExtensionWindowUiReconstructionRequest,
    ) -> Result<ExtensionWindowUiReconstructionBatch, WindowPublicationError> {
        let Self { identity, windows } = self;
        if !Rc::ptr_eq(&identity, &request.identity().retirement) {
            request.fail_reconstruction();
            identity.request_reconstruction_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        Ok(ExtensionWindowUiReconstructionBatch {
            request: Some(request),
            participant: Some(identity),
            windows: Some(windows),
        })
    }

    /// Fail closed when the prepared UI participant cannot continue through reconstruction.
    #[doc(hidden)]
    pub fn fail_reconstruction(self) {
        self.identity.request_reconstruction_restart();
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

/// Code-free source coordinate for one Window that must publish a replacement after Extension
/// owner close.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExtensionWindowUiReconstructionCoordinate {
    window: ScopeId,
    source_publication: WindowPublicationId,
}

impl ExtensionWindowUiReconstructionCoordinate {
    fn from_retirement(coordinate: ExtensionWindowUiRetirementCoordinate) -> Self {
        Self {
            window: coordinate.window,
            source_publication: coordinate.publication,
        }
    }

    pub const fn window(self) -> ScopeId {
        self.window
    }

    pub const fn source_publication(self) -> WindowPublicationId {
        self.source_publication
    }
}

struct ExtensionWindowUiReconstructionBatchIdentity {
    retirement: Rc<ExtensionWindowUiRetirementBatchIdentity>,
    targets: Box<[ExtensionWindowUiReconstructionCoordinate]>,
    checked_out_targets: Cell<usize>,
    generic_failure_pending: Cell<bool>,
}

/// Cloneable runtime-internal view of one move-only reconstruction target.
///
/// The move-only target remains the publication completion capability. This projection exists only
/// so every draft operation and render observation can validate the same transaction identity.
#[derive(Debug, Clone)]
pub(crate) struct ExtensionWindowUiReconstructionAdmission {
    identity: Rc<ExtensionWindowUiReconstructionBatchIdentity>,
    coordinate: ExtensionWindowUiReconstructionCoordinate,
}

impl ExtensionWindowUiReconstructionAdmission {
    pub(crate) fn coordinate(&self) -> ExtensionWindowUiReconstructionCoordinate {
        self.coordinate
    }

    pub(crate) fn revision(&self) -> u64 {
        self.identity.retirement.revision
    }

    pub(crate) fn matches_runtime(&self, runtime: &RuntimeInner) -> bool {
        Weak::ptr_eq(&self.identity.retirement.runtime, &runtime.weak_self())
    }

    pub(crate) fn matches_expectation(
        &self,
        expectation: &ExtensionWindowUiReconstructionExpectation,
    ) -> bool {
        Rc::ptr_eq(&self.identity, &expectation.identity)
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.identity, &other.identity) && self.coordinate == other.coordinate
    }

    pub(crate) fn request_restart(&self) {
        self.identity.request_restart();
    }
}

impl ExtensionWindowUiReconstructionBatchIdentity {
    fn restart_reason(&self) -> ExtensionRestartReason {
        self.retirement.reconstruction_restart_reason()
    }

    fn request_restart(&self) {
        self.generic_failure_pending.set(true);
        self.flush_pending_restart();
    }

    fn checkout_target(&self) -> bool {
        if self.generic_failure_pending.get() {
            return false;
        }
        self.checked_out_targets.set(
            self.checked_out_targets
                .get()
                .checked_add(1)
                .expect("one reconstruction request cannot check out more than usize::MAX targets"),
        );
        true
    }

    fn finish_checked_out_target(&self, failed: bool) {
        let checked_out = self.checked_out_targets.get();
        debug_assert!(
            checked_out > 0,
            "a reconstruction target can finish only once"
        );
        self.checked_out_targets.set(checked_out.saturating_sub(1));
        if failed {
            self.generic_failure_pending.set(true);
        }
        self.flush_pending_restart();
    }

    fn flush_pending_restart(&self) {
        if self.generic_failure_pending.get() && self.checked_out_targets.get() == 0 {
            self.retirement.emit_reconstruction_restart_isolated();
        }
    }

    fn admission_open(&self) -> bool {
        !self.generic_failure_pending.get()
    }
}

impl std::fmt::Debug for ExtensionWindowUiReconstructionBatchIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionWindowUiReconstructionBatchIdentity")
            .field("revision", &self.retirement.revision)
            .field("departing", &self.retirement.departing)
            .field("targets", &self.targets)
            .field("checked_out_targets", &self.checked_out_targets.get())
            .field(
                "generic_failure_pending",
                &self.generic_failure_pending.get(),
            )
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub(crate) struct ExtensionWindowUiReconstructionExpectation {
    identity: Rc<ExtensionWindowUiReconstructionBatchIdentity>,
}

impl ExtensionWindowUiReconstructionExpectation {
    pub(crate) fn matches(&self, proof: &ExtensionWindowUiReconstructionProof) -> bool {
        proof
            .identity
            .as_ref()
            .is_some_and(|identity| Rc::ptr_eq(&self.identity, identity))
            && self.identity.admission_open()
    }

    pub(crate) fn matches_admission(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
    ) -> bool {
        admission.matches_expectation(self) && self.identity.admission_open()
    }

    pub(crate) fn restart_reason(&self) -> ExtensionRestartReason {
        self.identity.restart_reason()
    }

    pub(crate) fn request_restart(&self) {
        self.identity.request_restart();
    }

    pub(crate) fn transaction_deadline_reason(&self) -> ExtensionRestartReason {
        ExtensionRestartReason::TransactionDeadlineExceeded {
            departing: self.identity.retirement.departing.clone(),
        }
    }
}

/// Move-only request for proving one new publication for every Window retired by an Extension
/// transaction.
#[doc(hidden)]
#[must_use = "every retired Window must publish a replacement and seal one reconstruction proof"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionRequest {
    identity: Option<Rc<ExtensionWindowUiReconstructionBatchIdentity>>,
    pending: Vec<ExtensionWindowUiReconstructionCoordinate>,
    accepted: Vec<(
        ExtensionWindowUiReconstructionCoordinate,
        WindowPublicationId,
    )>,
}

impl ExtensionWindowUiReconstructionRequest {
    fn identity(&self) -> &Rc<ExtensionWindowUiReconstructionBatchIdentity> {
        self.identity
            .as_ref()
            .expect("an unsealed reconstruction request retains its batch identity")
    }

    pub fn revision(&self) -> u64 {
        self.identity().retirement.revision
    }

    pub fn departing_extensions(&self) -> &[ExtensionId] {
        &self.identity().retirement.departing
    }

    pub fn targets(&self) -> &[ExtensionWindowUiReconstructionCoordinate] {
        &self.identity().targets
    }

    pub fn take_target(
        &mut self,
        coordinate: ExtensionWindowUiReconstructionCoordinate,
    ) -> Result<ExtensionWindowUiReconstructionTarget, WindowPublicationError> {
        let Some(index) = self.pending.iter().position(|target| *target == coordinate) else {
            self.identity().request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                    window: coordinate.window,
                    source_publication: coordinate.source_publication,
                },
            );
        };
        if !self.identity().checkout_target() {
            return Err(
                WindowPublicationError::ExtensionWindowUiReconstructionTargetUnavailable {
                    window: coordinate.window,
                    source_publication: coordinate.source_publication,
                },
            );
        }
        self.pending.swap_remove(index);
        Ok(ExtensionWindowUiReconstructionTarget {
            identity: Some(Rc::clone(self.identity())),
            coordinate,
        })
    }

    pub fn accept(
        &mut self,
        proof: ExtensionWindowUiReconstructionItemProof,
    ) -> Result<(), WindowPublicationError> {
        if !self.identity().admission_open() {
            self.identity().request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
        }
        let coordinate = proof.coordinate;
        let valid = Rc::ptr_eq(self.identity(), &proof.identity)
            && self.identity().targets.contains(&coordinate)
            && !self.pending.contains(&coordinate)
            && !self.accepted.iter().any(|(accepted, replacement)| {
                *accepted == coordinate || *replacement == proof.replacement_publication
            });
        if !valid {
            self.identity().request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiReconstructionProofMismatch {
                    window: coordinate.window,
                    source_publication: coordinate.source_publication,
                    replacement_publication: proof.replacement_publication,
                },
            );
        }
        self.accepted
            .push((coordinate, proof.replacement_publication));
        Ok(())
    }

    pub fn fail_reconstruction(mut self) {
        let identity = self
            .identity
            .take()
            .expect("an unsealed reconstruction request retains its batch identity");
        identity.request_restart();
    }

    fn seal_with_participant(
        mut self,
        participant: Rc<ExtensionWindowUiRetirementBatchIdentity>,
        windows: Box<[ExtensionWindowUiParticipantWindow]>,
    ) -> Result<ExtensionWindowUiReconstructionProof, WindowPublicationError> {
        let identity = self
            .identity
            .take()
            .expect("an unsealed reconstruction request retains its batch identity");
        if !Rc::ptr_eq(&participant, &identity.retirement) {
            identity.request_restart();
            participant.request_reconstruction_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        self.seal_identity(identity, Some(windows))
    }

    #[cfg(test)]
    pub(crate) fn seal_for_test(
        mut self,
    ) -> Result<ExtensionWindowUiReconstructionProof, WindowPublicationError> {
        let identity = self
            .identity
            .take()
            .expect("an unsealed reconstruction request retains its batch identity");
        self.seal_identity(identity, None)
    }

    fn seal_identity(
        self,
        identity: Rc<ExtensionWindowUiReconstructionBatchIdentity>,
        windows: Option<Box<[ExtensionWindowUiParticipantWindow]>>,
    ) -> Result<ExtensionWindowUiReconstructionProof, WindowPublicationError> {
        if !identity.admission_open() {
            identity.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiReconstructionFailed);
        }
        let remaining = identity.targets.len().saturating_sub(self.accepted.len());
        if !self.pending.is_empty() || remaining != 0 {
            identity.request_restart();
            return Err(
                WindowPublicationError::ExtensionWindowUiReconstructionProofIncomplete {
                    remaining,
                },
            );
        }
        Ok(ExtensionWindowUiReconstructionProof {
            identity: Some(identity),
            windows,
        })
    }
}

impl Drop for ExtensionWindowUiReconstructionRequest {
    fn drop(&mut self) {
        if let Some(identity) = self.identity.as_ref() {
            identity.request_restart();
        }
    }
}

/// One unique all-Window participant bound to its exact runtime reconstruction request.
///
/// Dropping this batch fails reconstruction through the request's checked-out-target coordinator.
/// Successful sealing consumes both the request and the participant, so no stale participant can
/// later overwrite a successful transaction with a generic reconstruction fault.
#[doc(hidden)]
#[must_use = "finish or fail the exact all-Window reconstruction batch"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionBatch {
    request: Option<ExtensionWindowUiReconstructionRequest>,
    participant: Option<Rc<ExtensionWindowUiRetirementBatchIdentity>>,
    windows: Option<Box<[ExtensionWindowUiParticipantWindow]>>,
}

impl ExtensionWindowUiReconstructionBatch {
    fn request(&self) -> &ExtensionWindowUiReconstructionRequest {
        self.request
            .as_ref()
            .expect("an unsealed reconstruction batch retains its runtime request")
    }

    fn request_mut(&mut self) -> &mut ExtensionWindowUiReconstructionRequest {
        self.request
            .as_mut()
            .expect("an unsealed reconstruction batch retains its runtime request")
    }

    pub fn revision(&self) -> u64 {
        self.request().revision()
    }

    pub fn departing_extensions(&self) -> &[ExtensionId] {
        self.request().departing_extensions()
    }

    pub fn retained_extensions(&self) -> &[ExtensionId] {
        &self
            .participant
            .as_ref()
            .expect("an unsealed reconstruction batch retains its UI participant")
            .retained_extensions
    }

    pub fn targets(&self) -> &[ExtensionWindowUiReconstructionCoordinate] {
        self.request().targets()
    }

    pub fn take_target(
        &mut self,
        coordinate: ExtensionWindowUiReconstructionCoordinate,
    ) -> Result<ExtensionWindowUiReconstructionTarget, WindowPublicationError> {
        self.request_mut().take_target(coordinate)
    }

    pub(crate) fn admits(&self, admission: &ExtensionWindowUiReconstructionAdmission) -> bool {
        Rc::ptr_eq(self.request().identity(), &admission.identity)
            && self.targets().contains(&admission.coordinate)
    }

    pub fn accept(
        &mut self,
        proof: ExtensionWindowUiReconstructionItemProof,
    ) -> Result<(), WindowPublicationError> {
        self.request_mut().accept(proof)
    }

    #[cfg(test)]
    pub(crate) fn seal(
        mut self,
    ) -> Result<ExtensionWindowUiReconstructionProof, WindowPublicationError> {
        self.seal_in_place()
    }

    pub(crate) fn seal_in_place(
        &mut self,
    ) -> Result<ExtensionWindowUiReconstructionProof, WindowPublicationError> {
        let request = self
            .request
            .take()
            .expect("an unsealed reconstruction batch retains its runtime request");
        let participant = self
            .participant
            .take()
            .expect("an unsealed reconstruction batch retains its UI participant");
        let windows = self
            .windows
            .take()
            .expect("an unsealed reconstruction batch retains its complete Window set");
        request.seal_with_participant(participant, windows)
    }
}

/// Single-use capability for binding one retired source publication to its replacement.
#[doc(hidden)]
#[must_use = "publish the replacement before returning its acknowledgement to the batch"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionTarget {
    identity: Option<Rc<ExtensionWindowUiReconstructionBatchIdentity>>,
    coordinate: ExtensionWindowUiReconstructionCoordinate,
}

impl ExtensionWindowUiReconstructionTarget {
    fn identity(&self) -> &Rc<ExtensionWindowUiReconstructionBatchIdentity> {
        self.identity
            .as_ref()
            .expect("an unfinished reconstruction target retains its batch identity")
    }

    pub const fn coordinate(&self) -> ExtensionWindowUiReconstructionCoordinate {
        self.coordinate
    }

    pub fn revision(&self) -> u64 {
        self.identity().retirement.revision
    }

    pub fn departing_extensions(&self) -> &[ExtensionId] {
        &self.identity().retirement.departing
    }

    pub(crate) fn admission(&self) -> ExtensionWindowUiReconstructionAdmission {
        ExtensionWindowUiReconstructionAdmission {
            identity: Rc::clone(self.identity()),
            coordinate: self.coordinate,
        }
    }

    pub(crate) fn fail_reconstruction(mut self) {
        let identity = self
            .identity
            .take()
            .expect("a reconstruction target can fail only once");
        identity.finish_checked_out_target(true);
    }

    pub(crate) fn acknowledge_replacement(
        mut self,
        replacement_publication: WindowPublicationId,
    ) -> ExtensionWindowUiReconstructionItemProof {
        let identity = self
            .identity
            .take()
            .expect("a reconstruction target can acknowledge only once");
        identity.finish_checked_out_target(false);
        ExtensionWindowUiReconstructionItemProof {
            identity,
            coordinate: self.coordinate,
            replacement_publication,
        }
    }

    #[cfg(test)]
    pub(crate) fn acknowledge_for_test(self) -> ExtensionWindowUiReconstructionItemProof {
        let replacement_publication = self.coordinate.source_publication;
        self.acknowledge_replacement(replacement_publication)
    }

    #[cfg(test)]
    pub(crate) fn acknowledge_replacement_for_test(
        self,
        replacement_publication: WindowPublicationId,
    ) -> ExtensionWindowUiReconstructionItemProof {
        self.acknowledge_replacement(replacement_publication)
    }
}

impl Drop for ExtensionWindowUiReconstructionTarget {
    fn drop(&mut self) {
        if let Some(identity) = self.identity.take() {
            identity.finish_checked_out_target(true);
        }
    }
}

/// One runtime-produced acknowledgement that an exact retired Window has a replacement
/// publication candidate.
#[doc(hidden)]
#[must_use = "return this acknowledgement to its originating reconstruction request"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionItemProof {
    identity: Rc<ExtensionWindowUiReconstructionBatchIdentity>,
    coordinate: ExtensionWindowUiReconstructionCoordinate,
    replacement_publication: WindowPublicationId,
}

/// Sealed proof that every retired Window in one Extension transaction has a replacement
/// publication.
#[doc(hidden)]
#[must_use = "submit this proof before the Extension transaction may reopen ordinary dispatch"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionProof {
    identity: Option<Rc<ExtensionWindowUiReconstructionBatchIdentity>>,
    windows: Option<Box<[ExtensionWindowUiParticipantWindow]>>,
}

/// One exact managed Window in the post-acknowledgement finalization handoff.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtensionWindowUiReconstructionFinalizationWindow {
    scope_key: ScopeKey,
    window: ScopeId,
    attachment: WindowAttachmentCoordinate,
    platform_window: AppWindowId,
    source_publication: Option<WindowPublicationId>,
    replacement_publication: Option<WindowPublicationId>,
    retirement_target: bool,
}

impl ExtensionWindowUiReconstructionFinalizationWindow {
    pub const fn scope_key(self) -> ScopeKey {
        self.scope_key
    }

    pub const fn window_scope(self) -> ScopeId {
        self.window
    }

    pub const fn attachment(self) -> WindowAttachmentCoordinate {
        self.attachment
    }

    pub const fn platform_window(self) -> AppWindowId {
        self.platform_window
    }

    pub const fn source_publication(self) -> Option<WindowPublicationId> {
        self.source_publication
    }

    pub const fn replacement_publication(self) -> Option<WindowPublicationId> {
        self.replacement_publication
    }

    pub const fn is_retirement_target(self) -> bool {
        self.retirement_target
    }
}

#[derive(Debug)]
struct ExtensionWindowUiReconstructionFinalizationIdentity {
    reconstruction: Rc<ExtensionWindowUiReconstructionBatchIdentity>,
    windows: Box<[ExtensionWindowUiReconstructionFinalizationWindow]>,
}

#[derive(Clone)]
pub(crate) struct ExtensionWindowUiReconstructionFinalizationExpectation {
    identity: Rc<ExtensionWindowUiReconstructionFinalizationIdentity>,
}

impl ExtensionWindowUiReconstructionFinalizationExpectation {
    fn new(identity: ExtensionWindowUiReconstructionFinalizationIdentity) -> Self {
        Self {
            identity: Rc::new(identity),
        }
    }

    pub(crate) fn request(&self) -> ExtensionWindowUiReconstructionFinalizationRequest {
        ExtensionWindowUiReconstructionFinalizationRequest {
            identity: Some(Rc::clone(&self.identity)),
        }
    }

    pub(crate) fn windows(&self) -> &[ExtensionWindowUiReconstructionFinalizationWindow] {
        &self.identity.windows
    }

    pub(crate) fn reconstruction_expectation(&self) -> ExtensionWindowUiReconstructionExpectation {
        ExtensionWindowUiReconstructionExpectation {
            identity: Rc::clone(&self.identity.reconstruction),
        }
    }

    pub(crate) fn matches(&self, proof: &ExtensionWindowUiReconstructionFinalizationProof) -> bool {
        proof
            .identity
            .as_ref()
            .is_some_and(|identity| Rc::ptr_eq(&self.identity, identity))
    }

    pub(crate) fn matches_reconstruction(
        &self,
        expectation: &ExtensionWindowUiReconstructionExpectation,
    ) -> bool {
        Rc::ptr_eq(&self.identity.reconstruction, &expectation.identity)
    }

    pub(crate) fn request_restart(&self) {
        self.identity.reconstruction.request_restart();
    }
}

/// Single-use runtime request for the post-acknowledgement Window UI finalization boundary.
///
/// The Extension transaction ledger retains the active-source witness, cleanup barriers, and
/// finalization/liveness Entity pins while this request is outstanding. The UI participant may
/// seal it only after its host-facing handoff completes and the complete Window batch is revalidated.
#[doc(hidden)]
#[must_use = "seal and submit the finalization proof before the Extension transaction may reopen ordinary dispatch"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionFinalizationRequest {
    identity: Option<Rc<ExtensionWindowUiReconstructionFinalizationIdentity>>,
}

impl ExtensionWindowUiReconstructionFinalizationRequest {
    pub fn windows(&self) -> &[ExtensionWindowUiReconstructionFinalizationWindow] {
        &self
            .identity
            .as_ref()
            .expect("an unsealed finalization request retains its exact identity")
            .windows
    }

    /// Seal the exact all-Window handoff after the external UI participant validates it.
    ///
    /// # Safety
    ///
    /// The caller must retain exclusive access to the originating UI product store and establish
    /// an exact bijection between that store and [`Self::windows`]: every affected or preserved
    /// Window has exactly its declared product, every absent Window has no product, and the store
    /// has no extra product or mismatched publication identity. The caller must also validate the
    /// complete scope, attachment, platform, source, replacement, and target coordinates against
    /// the current runtime, then submit the proof through the originating transaction before
    /// releasing that access. Runtime validation cannot inspect a sibling crate's retained UI
    /// products.
    pub unsafe fn seal(mut self) -> ExtensionWindowUiReconstructionFinalizationProof {
        ExtensionWindowUiReconstructionFinalizationProof {
            identity: self.identity.take(),
        }
    }
}

impl Drop for ExtensionWindowUiReconstructionFinalizationRequest {
    fn drop(&mut self) {
        if let Some(identity) = self.identity.as_ref() {
            identity.reconstruction.request_restart();
        }
    }
}

/// Sealed acknowledgement that the exact reconstructed Window set crossed its finalization
/// handoff and remained valid immediately before transaction completion.
#[doc(hidden)]
#[must_use = "submit this proof before the Extension transaction may reopen ordinary dispatch"]
#[derive(Debug)]
pub struct ExtensionWindowUiReconstructionFinalizationProof {
    identity: Option<Rc<ExtensionWindowUiReconstructionFinalizationIdentity>>,
}

impl ExtensionWindowUiReconstructionFinalizationProof {
    pub(crate) fn disarm_after_acceptance(&mut self) {
        self.identity = None;
    }
}

impl Drop for ExtensionWindowUiReconstructionFinalizationProof {
    fn drop(&mut self) {
        if let Some(identity) = self.identity.as_ref() {
            identity.reconstruction.request_restart();
        }
    }
}

impl ExtensionWindowUiReconstructionProof {
    pub(crate) fn prepare_finalization_expectation(
        &self,
        replacements: &[(
            ExtensionWindowUiReconstructionCoordinate,
            WindowPublicationId,
        )],
    ) -> Result<ExtensionWindowUiReconstructionFinalizationExpectation, WindowPublicationError>
    {
        let identity = self
            .identity
            .as_ref()
            .expect("an unaccepted reconstruction proof retains its exact identity");
        let participant_windows = self
            .windows
            .as_ref()
            .ok_or(WindowPublicationError::ExtensionWindowUiParticipantMismatch)?;
        if replacements.len() != identity.targets.len() {
            identity.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }

        let mut windows = Vec::new();
        windows
            .try_reserve_exact(participant_windows.len())
            .map_err(|_| {
                identity.request_restart();
                WindowPublicationError::ExtensionWindowUiParticipantCapacity {
                    window_count: participant_windows.len(),
                }
            })?;
        let mut matched_replacements = 0;
        for participant in participant_windows.iter().copied() {
            let replacement_publication = if participant.retirement_target {
                let Some(source_publication) = participant.publication else {
                    identity.request_restart();
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                };
                let coordinate = ExtensionWindowUiReconstructionCoordinate {
                    window: participant.window,
                    source_publication,
                };
                let mut matches = replacements
                    .iter()
                    .filter(|(candidate, _)| *candidate == coordinate);
                let Some((_, replacement)) = matches.next() else {
                    identity.request_restart();
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                };
                if matches.next().is_some() {
                    identity.request_restart();
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                }
                matched_replacements += 1;
                Some(*replacement)
            } else {
                if replacements
                    .iter()
                    .any(|(candidate, _)| candidate.window == participant.window)
                {
                    identity.request_restart();
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                }
                None
            };
            windows.push(ExtensionWindowUiReconstructionFinalizationWindow {
                scope_key: participant.scope_key,
                window: participant.window,
                attachment: participant.attachment,
                platform_window: participant.platform_window,
                source_publication: participant.publication,
                replacement_publication,
                retirement_target: participant.retirement_target,
            });
        }
        if matched_replacements != replacements.len() {
            identity.request_restart();
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }

        Ok(ExtensionWindowUiReconstructionFinalizationExpectation::new(
            ExtensionWindowUiReconstructionFinalizationIdentity {
                reconstruction: Rc::clone(identity),
                windows: windows.into_boxed_slice(),
            },
        ))
    }

    pub(crate) fn disarm_after_acceptance(&mut self) {
        self.identity = None;
        self.windows = None;
    }

    pub(crate) fn request_restart(&self) {
        if let Some(identity) = &self.identity {
            identity.request_restart();
        }
    }
}

impl Drop for ExtensionWindowUiReconstructionProof {
    fn drop(&mut self) {
        self.request_restart();
    }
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

    pub(crate) fn mark_incomplete(
        &mut self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> bool {
        let Some(record) = self.products.get_mut(&publication) else {
            return false;
        };
        if record.window != window {
            return false;
        }
        record.complete = false;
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
    #[cfg(test)]
    pub(super) skip_runtime_release_on_drop: bool,
}

pub(super) struct WindowUiRetentionRegistration {
    runtime: Weak<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    root_carrier: CarrierId,
    extension_carriers: Vec<(CodeOrigin, CarrierId)>,
    state: Cell<WindowUiRetentionState>,
    unpublished_cleanup_request_issued: Cell<bool>,
}

struct WindowUiRetentionRegistrationStaging {
    runtime: Rc<RuntimeInner>,
    window: ScopeId,
    publication: WindowPublicationId,
    root_carrier: Option<CarrierId>,
    extension_carriers: Vec<(CodeOrigin, CarrierId)>,
    product_inserted: bool,
    active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowUiRetentionRegistrationFaultPoint {
    AfterRootCarrier,
    AfterProductInsert,
}

impl WindowUiRetentionRegistrationStaging {
    fn new(
        runtime: Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        extension_count: usize,
    ) -> Self {
        Self {
            runtime,
            window,
            publication,
            root_carrier: None,
            extension_carriers: Vec::with_capacity(extension_count),
            product_inserted: false,
            active: true,
        }
    }

    fn disarm(&mut self) {
        self.active = false;
    }
}

impl Drop for WindowUiRetentionRegistrationStaging {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let mut failed = false;
        if self.product_inserted {
            match catch_unwind(AssertUnwindSafe(|| {
                self.runtime
                    .window_ui_products
                    .borrow_mut()
                    .release(self.window, self.publication)
            })) {
                Ok(true) => {}
                Ok(false) => failed = true,
                Err(payload) => {
                    let _ = dispose_panic_payload(payload);
                    failed = true;
                }
            }
        }
        while let Some((origin, carrier)) = self.extension_carriers.pop() {
            match catch_unwind(AssertUnwindSafe(|| {
                self.runtime.unregister_carrier(carrier)
            })) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    self.runtime.poison_owner(origin.owner());
                    failed = true;
                }
                Err(payload) => {
                    let _ = dispose_panic_payload(payload);
                    self.runtime.poison_owner(origin.owner());
                    failed = true;
                }
            }
        }
        if let Some(carrier) = self.root_carrier.take() {
            match catch_unwind(AssertUnwindSafe(|| {
                self.runtime.unregister_carrier(carrier)
            })) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => failed = true,
                Err(payload) => {
                    let _ = dispose_panic_payload(payload);
                    failed = true;
                }
            }
        }
        if failed {
            self.runtime
                .poison_owner(self.runtime.root_origin().owner());
            self.runtime.request_restart(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window: self.window,
                    publication: self.publication,
                },
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WindowUiRetentionState {
    Registered,
    Published,
    Failed,
    Retired,
    Aborted,
}

/// Linear proof that one sibling-owned Window UI product remains counted by the runtime census.
///
/// The receipt is intentionally opaque and non-cloneable. It must live inside the external UI
/// product. A published product may release it only after every field was destroyed. A registered
/// reconstruction sibling that never became visible may release it only with the exact cleanup
/// request issued by its inactive runtime candidate. Dropping it at any other point fails closed.
#[doc(hidden)]
#[must_use = "an external Window UI product must retain this receipt until complete destruction"]
pub struct WindowUiRetention {
    registration: Option<Rc<WindowUiRetentionRegistration>>,
}

/// Single-use request authorizing cleanup of one registered but unpublished reconstruction
/// candidate UI product.
#[doc(hidden)]
#[must_use = "the inactive sibling UI product must consume this cleanup request"]
pub struct ExtensionWindowUiReconstructionCandidateCleanupRequest {
    registration: Option<Rc<WindowUiRetentionRegistration>>,
}

/// Proof that one registered but unpublished reconstruction candidate UI product was fully
/// destroyed and removed from runtime retention accounting.
#[doc(hidden)]
#[must_use = "return this proof to the exact inactive runtime candidate"]
pub struct ExtensionWindowUiReconstructionCandidateCleanupProof {
    registration: Rc<WindowUiRetentionRegistration>,
}

/// Outcome of consuming one inactive reconstruction candidate's sibling UI retention receipt.
#[doc(hidden)]
#[must_use = "inspect whether inactive sibling cleanup produced an exact proof"]
#[derive(Debug)]
pub enum ExtensionWindowUiReconstructionCandidateCleanupFinish {
    Cleaned(ExtensionWindowUiReconstructionCandidateCleanupProof),
    RestartRequired,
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
    #[cfg(test)]
    pub(crate) fn skip_runtime_release_on_drop_for_test(&mut self) {
        self.lease
            .as_mut()
            .expect("an active test authority retains its lease")
            .skip_runtime_release_on_drop = true;
    }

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

    /// Issues the exact first-fault reservation for one managed current Window publication.
    ///
    /// The caller cannot construct or relabel the reservation after this validation. Holding the
    /// returned value across the complete execution boundary keeps nested cleanup attributed to
    /// this exact Window, publication, and phase.
    #[doc(hidden)]
    pub fn begin_current_head_execution_first_fault(
        &self,
        app: &Application,
        window: ScopeId,
        publication: WindowPublicationId,
        phase: crate::restart::UiWindowExecutionPhase,
    ) -> Result<crate::application::UnwindFirstFaultReservation, WindowPublicationError> {
        self.validate(app)?;
        let store = app.runtime().window_publications.borrow();
        if !store.is_ui_managed(window) || store.head(window) != Some(publication) {
            return Err(WindowPublicationError::StalePublication { publication });
        }
        drop(store);
        Ok(app.begin_unwind_first_fault_reservation(
            crate::restart::RuntimeRestartReason::UiWindowExecutionPanicked {
                window,
                publication,
                phase,
            },
        ))
    }

    /// Validates one managed Window coordinate while ordinary dispatch remains closed for
    /// Extension reconstruction.
    #[doc(hidden)]
    pub fn validate_extension_window_ui_reconstruction_coordinate(
        &self,
        app: &Application,
        platform_window: AppWindowId,
        attachment: WindowAttachmentCoordinate,
    ) -> Result<(), WindowPublicationError> {
        self.validate(app)?;
        app.validate_window_attachment_coordinate(attachment)?;
        let window = attachment.window();
        let store = app.runtime().window_publications.borrow();
        if !store.managed_window_scopes().contains(&window)
            || store.scope_for_platform_window(platform_window)? != window
            || store.platform_window_for_scope(window)? != platform_window
        {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
        }
        Ok(())
    }

    /// Prepare one code-free description of every managed Window without changing any head.
    ///
    /// This capability is valid while an Extension transaction has closed ordinary dispatch. The
    /// returned set includes disjoint Windows so a later epoch coordinator cannot expose mixed
    /// generations by rebuilding only the exact retirement subset.
    #[doc(hidden)]
    pub fn prepare_extension_window_ui_participant(
        &self,
        app: &Application,
        request: &mut ExtensionWindowUiRetirementRequest,
    ) -> Result<ExtensionWindowUiParticipantPreparation, WindowPublicationError> {
        let result = (|| {
            self.validate(app)?;
            let runtime = app.runtime();
            if !request.matches_runtime(runtime)
                || !request.is_pristine_for_participant_preparation()
            {
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
            }

            let store = runtime.window_publications.borrow();
            let managed_windows = store.managed_window_scopes();
            let mut windows = Vec::new();
            windows
                .try_reserve_exact(managed_windows.len())
                .map_err(
                    |_| WindowPublicationError::ExtensionWindowUiParticipantCapacity {
                        window_count: managed_windows.len(),
                    },
                )?;

            for window in managed_windows {
                let scope_key = app.scope_key(window)?;
                let attachment = app.window_attachment_coordinate(window)?;
                let platform_window = store.platform_window_for_scope(window)?;
                let publication = store.head(window);
                let retirement_target = publication.is_some_and(|publication| {
                    request
                        .targets()
                        .contains(&ExtensionWindowUiRetirementCoordinate {
                            window,
                            publication,
                        })
                });
                windows.push(ExtensionWindowUiParticipantWindow {
                    scope_key,
                    window,
                    attachment,
                    platform_window,
                    publication,
                    retirement_target,
                });
            }
            windows.sort_unstable_by_key(|window| window.scope_key);
            if windows
                .windows(2)
                .any(|pair| pair[0].scope_key == pair[1].scope_key)
            {
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
            }

            for (index, target) in request.targets().iter().enumerate() {
                if request.targets()[..index].contains(target)
                    || windows
                        .iter()
                        .filter(|window| {
                            window.window == target.window
                                && window.publication == Some(target.publication)
                                && window.retirement_target
                        })
                        .count()
                        != 1
                {
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch);
                }
            }

            request.mark_participant_prepared();
            Ok(ExtensionWindowUiParticipantPreparation {
                identity: Rc::clone(&request.identity),
                windows: windows.into_boxed_slice(),
            })
        })();
        if result.is_err() {
            request.fail_participant_preparation();
        }
        result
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
        Self::register_inner::<()>(runtime, window, publication, attribution, None)
    }

    /// Register a retention record while a caller-owned sibling remains available for
    /// UI-first rollback on every fallible or unwinding path after runtime mutation begins.
    pub(super) unsafe fn register_with_sibling_cleanup<S>(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        attribution: WindowUiProductAttribution,
        sibling: Rc<RefCell<Option<S>>>,
    ) -> Result<(Rc<Self>, WindowUiRetention), WindowPublicationError> {
        Self::register_inner(runtime, window, publication, attribution, Some(sibling))
    }

    fn register_inner<S>(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        attribution: WindowUiProductAttribution,
        sibling: Option<Rc<RefCell<Option<S>>>>,
    ) -> Result<(Rc<Self>, WindowUiRetention), WindowPublicationError> {
        Self::register_inner_with_fault(
            runtime,
            window,
            publication,
            attribution,
            sibling,
            |_, _| {},
        )
    }

    fn register_inner_with_fault<S, F>(
        runtime: &Rc<RuntimeInner>,
        window: ScopeId,
        publication: WindowPublicationId,
        attribution: WindowUiProductAttribution,
        sibling: Option<Rc<RefCell<Option<S>>>>,
        mut fault: F,
    ) -> Result<(Rc<Self>, WindowUiRetention), WindowPublicationError>
    where
        F: FnMut(WindowUiRetentionRegistrationFaultPoint, &WindowUiRetentionRegistrationStaging),
    {
        if !attribution.matches_registration(runtime, window, publication) {
            return Err(
                WindowPublicationError::UiProductAttributionPublicationMismatch { publication },
            );
        }
        let complete = attribution.complete;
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
        let mut staging = WindowUiRetentionRegistrationStaging::new(
            Rc::clone(runtime),
            window,
            publication,
            origins.len(),
        );
        // Declare this guard after staging so it drops first during an error or unwind. That
        // makes the external UI sibling disappear before any carrier or product rollback runs.
        let mut sibling_cleanup = WindowPublicationSiblingPreCleanup::new(sibling);
        let origin = runtime.root_origin();
        staging.root_carrier = Some(runtime.register_carrier(
            origin,
            CodeCarrierKind::ExternalRegistration,
            format!(
                "external WindowUiPublication retention: window={window:?} publication={publication:?}"
            ),
        ));
        fault(
            WindowUiRetentionRegistrationFaultPoint::AfterRootCarrier,
            &staging,
        );
        for attributed in &origins {
            let carrier = runtime.register_carrier(
                attributed.origin,
                CodeCarrierKind::ExternalRegistration,
                format!(
                    "external WindowUiPublication Extension retention: extension={} window={window:?} publication={publication:?}",
                    attributed.extension
                ),
            );
            staging
                .extension_carriers
                .push((attributed.origin, carrier));
        }
        let registration = Rc::new(Self {
            runtime: Rc::downgrade(runtime),
            window,
            publication,
            root_carrier: staging
                .root_carrier
                .expect("retention registration stages its root carrier before construction"),
            extension_carriers: staging.extension_carriers.clone(),
            state: Cell::new(WindowUiRetentionState::Registered),
            unpublished_cleanup_request_issued: Cell::new(false),
        });
        runtime
            .window_ui_products
            .borrow_mut()
            .insert(WindowUiProductRecord {
                window,
                publication,
                origins,
                complete,
            });
        staging.product_inserted = true;
        fault(
            WindowUiRetentionRegistrationFaultPoint::AfterProductInsert,
            &staging,
        );
        sibling_cleanup.disarm();
        staging.disarm();
        Ok((
            Rc::clone(&registration),
            WindowUiRetention {
                registration: Some(registration),
            },
        ))
    }

    pub(super) fn mark_published(&self) -> Result<(), WindowPublicationError> {
        if self.can_mark_published() {
            self.state.set(WindowUiRetentionState::Published);
            return Ok(());
        }
        Err(WindowPublicationError::PublicationRetentionFailed {
            publication: self.publication,
        })
    }

    fn mark_incomplete(&self) -> Result<(), WindowPublicationError> {
        if !matches!(
            self.state.get(),
            WindowUiRetentionState::Registered | WindowUiRetentionState::Published
        ) {
            self.fail_isolated();
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: self.publication,
            });
        }
        let Some(runtime) = self.runtime.upgrade() else {
            return Ok(());
        };
        match catch_unwind(AssertUnwindSafe(|| {
            runtime
                .window_ui_products
                .borrow_mut()
                .mark_incomplete(self.window, self.publication)
        })) {
            Ok(true) => Ok(()),
            Ok(false) | Err(_) => {
                self.fail_isolated();
                Err(WindowPublicationError::PublicationRetentionFailed {
                    publication: self.publication,
                })
            }
        }
    }

    pub(super) fn can_mark_published(&self) -> bool {
        self.state.get() == WindowUiRetentionState::Registered
            && !self.unpublished_cleanup_request_issued.get()
    }

    pub(super) fn mark_published_after_batch_admission(&self) {
        // The batch admission owns the candidate from the final validation boundary through
        // publication, so no public operation can issue an unpublished-cleanup request here.
        self.state.set(WindowUiRetentionState::Published);
    }

    pub(super) fn unpublished_reconstruction_cleanup_request(
        registration: &Rc<Self>,
    ) -> Result<ExtensionWindowUiReconstructionCandidateCleanupRequest, WindowPublicationError>
    {
        if registration.state.get() != WindowUiRetentionState::Registered
            || registration
                .unpublished_cleanup_request_issued
                .replace(true)
        {
            registration.fail_isolated();
            return Err(WindowPublicationError::PublicationRetentionFailed {
                publication: registration.publication,
            });
        }
        Ok(ExtensionWindowUiReconstructionCandidateCleanupRequest {
            registration: Some(Rc::clone(registration)),
        })
    }

    pub(super) fn fail(&self) {
        if matches!(
            self.state.get(),
            WindowUiRetentionState::Retired | WindowUiRetentionState::Aborted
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

    pub(super) fn fail_isolated(&self) {
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| self.fail())) {
            let _ = dispose_panic_payload(payload);
        }
    }

    fn release_from_state(
        &self,
        expected: WindowUiRetentionState,
        released: WindowUiRetentionState,
    ) -> WindowUiRetentionFinish {
        if self.state.get() != expected {
            self.fail_isolated();
            return WindowUiRetentionFinish::RestartRequired;
        }
        let Some(runtime) = self.runtime.upgrade() else {
            self.state.set(released);
            return WindowUiRetentionFinish::Released;
        };
        for (_, carrier) in &self.extension_carriers {
            match catch_unwind(AssertUnwindSafe(|| runtime.unregister_carrier(*carrier))) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    self.fail_isolated();
                    return WindowUiRetentionFinish::RestartRequired;
                }
                Err(payload) => {
                    let _ = dispose_panic_payload(payload);
                    self.fail_isolated();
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
                        self.state.set(released);
                        WindowUiRetentionFinish::Released
                    }
                    Ok(false) => {
                        self.fail_isolated();
                        WindowUiRetentionFinish::RestartRequired
                    }
                    Err(payload) => {
                        let _ = dispose_panic_payload(payload);
                        self.fail_isolated();
                        WindowUiRetentionFinish::RestartRequired
                    }
                }
            }
            Ok(Err(_)) => {
                self.fail_isolated();
                WindowUiRetentionFinish::RestartRequired
            }
            Err(payload) => {
                let _ = dispose_panic_payload(payload);
                self.fail_isolated();
                WindowUiRetentionFinish::RestartRequired
            }
        }
    }

    fn release(&self) -> WindowUiRetentionFinish {
        self.release_from_state(
            WindowUiRetentionState::Published,
            WindowUiRetentionState::Retired,
        )
    }

    fn release_unpublished_reconstruction_candidate(
        &self,
        mut request: ExtensionWindowUiReconstructionCandidateCleanupRequest,
    ) -> ExtensionWindowUiReconstructionCandidateCleanupFinish {
        let request_registration = request
            .registration
            .take()
            .expect("an unused reconstruction candidate cleanup request retains its registration");
        if !std::ptr::eq(self, Rc::as_ptr(&request_registration)) {
            request_registration.fail_isolated();
            self.fail_isolated();
            return ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired;
        }
        match self.release_from_state(
            WindowUiRetentionState::Registered,
            WindowUiRetentionState::Aborted,
        ) {
            WindowUiRetentionFinish::Released => {
                ExtensionWindowUiReconstructionCandidateCleanupFinish::Cleaned(
                    ExtensionWindowUiReconstructionCandidateCleanupProof {
                        registration: request_registration,
                    },
                )
            }
            WindowUiRetentionFinish::RestartRequired => {
                ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired
            }
        }
    }

    fn release_for_retirement(
        &self,
        request: WindowPublicationRetirementRequest,
    ) -> WindowUiRetirementFinish {
        if !request.matches_registration(&self.runtime, self.window, self.publication) {
            self.fail_isolated();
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
            self.fail_isolated();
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
    /// Conservatively downgrades this exact product when a later phase retains an unclassified
    /// field.
    ///
    /// This transition is monotonic and idempotent. It cannot promote a product or widen its
    /// Extension attribution, and a coordinate mismatch fails closed.
    #[doc(hidden)]
    pub fn mark_incomplete(&self) -> Result<(), WindowPublicationError> {
        self.registration
            .as_ref()
            .expect("a live Window UI retention receipt owns one registration")
            .mark_incomplete()
    }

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

    /// Releases one registered sibling product that never became publication-visible.
    ///
    /// # Safety
    ///
    /// The caller must have destroyed every code-bearing field associated with this receipt. The
    /// request must come from the exact inactive reconstruction candidate paired with that product.
    #[doc(hidden)]
    pub unsafe fn release_after_unpublished_reconstruction_cleanup(
        mut self,
        request: ExtensionWindowUiReconstructionCandidateCleanupRequest,
    ) -> ExtensionWindowUiReconstructionCandidateCleanupFinish {
        self.registration
            .take()
            .expect("a live Window UI retention receipt owns one registration")
            .release_unpublished_reconstruction_candidate(request)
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
            registration.fail_isolated();
        }
    }
}

impl ExtensionWindowUiReconstructionCandidateCleanupProof {
    pub(super) fn matches_registration(
        &self,
        registration: &Rc<WindowUiRetentionRegistration>,
    ) -> bool {
        Rc::ptr_eq(&self.registration, registration)
            && registration.state.get() == WindowUiRetentionState::Aborted
    }
}

impl std::fmt::Debug for ExtensionWindowUiReconstructionCandidateCleanupRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionWindowUiReconstructionCandidateCleanupRequest")
            .field(
                "publication",
                &self
                    .registration
                    .as_ref()
                    .map(|registration| registration.publication),
            )
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for ExtensionWindowUiReconstructionCandidateCleanupProof {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionWindowUiReconstructionCandidateCleanupProof")
            .field("publication", &self.registration.publication)
            .finish_non_exhaustive()
    }
}

impl Drop for ExtensionWindowUiReconstructionCandidateCleanupRequest {
    fn drop(&mut self) {
        if let Some(registration) = self.registration.take() {
            registration.fail_isolated();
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
            #[cfg(test)]
            if self.skip_runtime_release_on_drop {
                return;
            }
            self.anchor
                .runtime()
                .release_or_abandon_window_ui_authority();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::rc::{Rc, Weak};

    use crate::census::CarrierId;
    use crate::census::EpochCensusError;
    use crate::extension::{
        ExtensionManifest, ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion,
        LocalContributionKey,
    };
    use crate::owner::{OwnerError, OwnerKind, OwnerState};
    use crate::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
    use crate::restart::RuntimeRestartReason;

    use super::*;

    const ATTRIBUTION_EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_6f01);
    const ATTRIBUTION_RESOURCE: Resource<u32> = Resource::transient(
        ResourceId::from_u128(0x3444_6f02),
        "tests.window-ui-attribution-resource",
        ResourceScopes::APP,
    )
    .provided_by_extension(ATTRIBUTION_EXTENSION);

    fn attribution_extension() -> crate::extension::Extension {
        ExtensionRegistrar::new(ExtensionManifest::new(
            ATTRIBUTION_EXTENSION,
            "window-ui-attribution-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap()
        .finish()
    }

    fn attribution_extension_with_resource() -> crate::extension::Extension {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            ATTRIBUTION_EXTENSION,
            "window-ui-attribution-resource-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        registrar
            .provide_resource(
                LocalContributionKey::from_u128(0x3444_6f03),
                ExtensionScopeTarget::App,
                ATTRIBUTION_RESOURCE,
                7_u32,
            )
            .unwrap();
        registrar.finish()
    }

    struct RegistrationRollbackSibling {
        runtime: Weak<RuntimeInner>,
        root_carrier: Rc<Cell<Option<CarrierId>>>,
        observed: Rc<RefCell<Vec<(bool, usize)>>>,
    }

    impl Drop for RegistrationRollbackSibling {
        fn drop(&mut self) {
            let Some(runtime) = self.runtime.upgrade() else {
                return;
            };
            let carrier_live = self
                .root_carrier
                .get()
                .is_some_and(|carrier| runtime.require_carrier_registered(carrier).is_ok());
            self.observed
                .borrow_mut()
                .push((carrier_live, runtime.outstanding_window_ui_product_count()));
        }
    }

    fn registration_mutation_after_fault_is_ui_first(
        point: WindowUiRetentionRegistrationFaultPoint,
        expected_product_count_during_sibling_drop: usize,
    ) {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(
                    0x3444_6fb0 + expected_product_count_during_sibling_drop as u128,
                ),
                "registration mutation-after fault",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let root_carrier = Rc::new(Cell::new(None));
        let observed = Rc::new(RefCell::new(Vec::new()));
        let sibling = Rc::new(RefCell::new(Some(RegistrationRollbackSibling {
            runtime: Rc::downgrade(app.runtime()),
            root_carrier: Rc::clone(&root_carrier),
            observed: Rc::clone(&observed),
        })));
        let result = catch_unwind(AssertUnwindSafe(|| {
            WindowUiRetentionRegistration::register_inner_with_fault(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
                Some(Rc::clone(&sibling)),
                |hit, staging| {
                    if hit == point {
                        root_carrier.set(staging.root_carrier);
                        panic!("injected Window UI retention mutation-after fault");
                    }
                },
            )
        }));

        assert!(result.is_err());
        assert_eq!(
            observed.borrow().as_slice(),
            &[(true, expected_product_count_during_sibling_drop)]
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert!(
            root_carrier
                .get()
                .is_some_and(|carrier| app.runtime().require_carrier_registered(carrier).is_err())
        );
        assert_eq!(app.restart_reason(), None);
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
    }

    #[test]
    fn registration_fault_after_root_carrier_drops_sibling_before_rollback() {
        registration_mutation_after_fault_is_ui_first(
            WindowUiRetentionRegistrationFaultPoint::AfterRootCarrier,
            0,
        );
    }

    #[test]
    fn registration_fault_after_product_insert_drops_sibling_before_rollback() {
        registration_mutation_after_fault_is_ui_first(
            WindowUiRetentionRegistrationFaultPoint::AfterProductInsert,
            1,
        );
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
    fn published_complete_retention_can_only_downgrade_to_incomplete() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_6006),
                "publication retention downgrade",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        // SAFETY: this synthetic product retains no sibling fields.
        let attribution = unsafe { WindowUiProductAttribution::code_free() };
        // SAFETY: this exact registration consumes the synthetic attribution once.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(app.runtime(), window, publication, attribution)
        }
        .unwrap();
        registration.mark_published().unwrap();

        assert!(
            app.runtime()
                .window_ui_products
                .borrow()
                .departure_plan(&HashSet::new())
                .is_none()
        );
        retention.mark_incomplete().unwrap();
        retention.mark_incomplete().unwrap();
        assert_eq!(
            app.runtime()
                .window_ui_products
                .borrow()
                .departure_plan(&HashSet::new()),
            Some(WindowUiProductDeparture::Incomplete { product_count: 1 })
        );

        assert_eq!(
            // SAFETY: this synthetic product retained no sibling fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        app.close_window_scope(window).unwrap();
        drop(authority);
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
    fn unpublished_candidate_retention_rejects_a_foreign_cleanup_request() {
        let mut app = Application::new();
        let first_window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a3),
                "first unpublished candidate retention",
                None,
            )
            .unwrap();
        let second_window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a4),
                "second unpublished candidate retention",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_publication = app
            .begin_window_publication(&authority, first_window)
            .unwrap()
            .id();
        let second_publication = app
            .begin_window_publication(&authority, second_window)
            .unwrap()
            .id();
        // SAFETY: these synthetic products retain only their exact receipts.
        let (first_registration, first_retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                first_window,
                first_publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        // SAFETY: these synthetic products retain only their exact receipts.
        let (_second_registration, second_retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                second_window,
                second_publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let request = WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
            &first_registration,
        )
        .unwrap();

        assert!(matches!(
            // SAFETY: the synthetic second product has no retained fields, but the request is
            // intentionally foreign and must fail both registrations closed.
            unsafe { second_retention.release_after_unpublished_reconstruction_cleanup(request) },
            ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired
        ));

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 2);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: first_window,
                publication: first_publication,
            })
        );
        drop(first_retention);
    }

    #[test]
    fn unpublished_candidate_retention_issues_only_one_cleanup_request() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a5),
                "single unpublished candidate cleanup request",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        // SAFETY: this synthetic product retains only its exact receipt.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let request = WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
            &registration,
        )
        .unwrap();

        assert!(matches!(
            WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
                &registration,
            ),
            Err(WindowPublicationError::PublicationRetentionFailed {
                publication: failed
            }) if failed == publication
        ));
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
        drop(request);
        drop(retention);
    }

    #[test]
    fn unpublished_candidate_cleanup_failure_after_carrier_loss_keeps_the_blocker() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a6),
                "unpublished candidate accounting fault",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        // SAFETY: this synthetic product retains only its exact receipt.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let request = WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
            &registration,
        )
        .unwrap();
        app.runtime()
            .unregister_carrier(retention.carrier_for_test())
            .unwrap();

        assert!(matches!(
            // SAFETY: this synthetic product has no retained fields; the missing carrier forces
            // the accounting boundary down its fail-closed path.
            unsafe { retention.release_after_unpublished_reconstruction_cleanup(request) },
            ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired
        ));

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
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
    fn unpublished_cleanup_request_drop_persists_restart_across_a_borrowed_gate() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a7),
                "unpublished cleanup request drop isolation",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        // SAFETY: this synthetic product retains only its exact receipt.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let request = WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
            &registration,
        )
        .unwrap();

        let dropped = app.runtime().with_runtime_gate_borrowed_for_test(|| {
            catch_unwind(AssertUnwindSafe(|| drop(request)))
        });

        assert!(dropped.is_ok());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            })
        );
        drop(retention);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
    }

    #[test]
    fn unpublished_candidate_cleanup_proof_is_bound_to_its_exact_registration() {
        let mut app = Application::new();
        let first_window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a8),
                "first unpublished cleanup proof",
                None,
            )
            .unwrap();
        let second_window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60a9),
                "second unpublished cleanup proof",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_publication = app
            .begin_window_publication(&authority, first_window)
            .unwrap()
            .id();
        let second_publication = app
            .begin_window_publication(&authority, second_window)
            .unwrap()
            .id();
        // SAFETY: these synthetic products retain only their exact receipts.
        let (first_registration, first_retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                first_window,
                first_publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        // SAFETY: these synthetic products retain only their exact receipts.
        let (second_registration, second_retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                second_window,
                second_publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let first_request =
            WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
                &first_registration,
            )
            .unwrap();
        let second_request =
            WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
                &second_registration,
            )
            .unwrap();

        let first_proof = match unsafe {
            first_retention.release_after_unpublished_reconstruction_cleanup(first_request)
        } {
            ExtensionWindowUiReconstructionCandidateCleanupFinish::Cleaned(proof) => proof,
            ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired => {
                panic!("the first synthetic sibling must cleanly release")
            }
        };
        let second_proof = match unsafe {
            second_retention.release_after_unpublished_reconstruction_cleanup(second_request)
        } {
            ExtensionWindowUiReconstructionCandidateCleanupFinish::Cleaned(proof) => proof,
            ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired => {
                panic!("the second synthetic sibling must cleanly release")
            }
        };

        assert!(first_proof.matches_registration(&first_registration));
        assert!(!first_proof.matches_registration(&second_registration));
        assert!(second_proof.matches_registration(&second_registration));
        assert!(!second_proof.matches_registration(&first_registration));
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn unpublished_candidate_cleanup_proof_loss_does_not_recreate_a_retention_blocker() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60aa),
                "lost unpublished cleanup proof",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        // SAFETY: this synthetic product retains only its exact receipt.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let request = WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
            &registration,
        )
        .unwrap();
        let proof =
            match unsafe { retention.release_after_unpublished_reconstruction_cleanup(request) } {
                ExtensionWindowUiReconstructionCandidateCleanupFinish::Cleaned(proof) => proof,
                ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired => {
                    panic!("the synthetic sibling must cleanly release")
                }
            };

        drop(proof);
        registration.fail_isolated();

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        assert_eq!(app.restart_reason(), None);
        app.check_epoch_empty(epoch).unwrap();
    }

    #[test]
    fn unpublished_candidate_index_borrow_failure_cannot_produce_cleanup_proof() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_60ab),
                "unpublished candidate index fault",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let publication = app
            .begin_window_publication(&authority, window)
            .unwrap()
            .id();
        let epoch = app.code_epoch();
        // SAFETY: this synthetic product retains only its exact receipt.
        let (registration, retention) = unsafe {
            WindowUiRetentionRegistration::register(
                app.runtime(),
                window,
                publication,
                WindowUiProductAttribution::incomplete(),
            )
        }
        .unwrap();
        let request = WindowUiRetentionRegistration::unpublished_reconstruction_cleanup_request(
            &registration,
        )
        .unwrap();
        let products = app.runtime().window_ui_products.borrow_mut();

        assert!(matches!(
            // SAFETY: this synthetic product has no retained fields; the held index borrow forces
            // the final accounting boundary down its panic-isolated fail-closed path.
            unsafe { retention.release_after_unpublished_reconstruction_cleanup(request) },
            ExtensionWindowUiReconstructionCandidateCleanupFinish::RestartRequired
        ));
        drop(products);

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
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
    fn prepared_attribution_cannot_cross_runtimes() {
        let mut first = Application::new();
        let first_window = first
            .create_window_scope(
                ScopeKey::from_u128(0x3444_600a),
                "first bound attribution",
                None,
            )
            .unwrap();
        let first_authority = first.acquire_window_ui_authority().unwrap();
        let first_draft = first
            .begin_window_publication(&first_authority, first_window)
            .unwrap();
        let mut first_prepared = first
            .prepare_window_publication(&first_authority, first_draft, Vec::new())
            .unwrap();
        let attribution = first_prepared
            .take_external_ui_product_attribution()
            .unwrap();

        let mut second = Application::new();
        let second_window = second
            .create_window_scope(
                ScopeKey::from_u128(0x3444_600a),
                "second bound attribution",
                None,
            )
            .unwrap();
        let second_authority = second.acquire_window_ui_authority().unwrap();
        let second_draft = second
            .begin_window_publication(&second_authority, second_window)
            .unwrap();
        let second_publication = second_draft.id();
        let second_prepared = second
            .prepare_window_publication(&second_authority, second_draft, Vec::new())
            .unwrap();
        // SAFETY: this deliberately submits a foreign bound inventory to prove that registration
        // rejects it before creating any external retention.
        let error = match unsafe {
            second_prepared.register_external_ui_retention_with_attribution(attribution)
        } {
            Ok(_) => panic!("a bound attribution must not cross runtimes"),
            Err(error) => error,
        };
        assert_eq!(
            error,
            WindowPublicationError::UiProductAttributionPublicationMismatch {
                publication: second_publication,
            }
        );
        assert_eq!(second.runtime().outstanding_window_ui_product_count(), 0);
    }

    #[test]
    fn prepared_attribution_cannot_cross_publications_in_one_runtime() {
        let mut app = Application::new();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_600b),
                "publication-bound attribution",
                None,
            )
            .unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_draft = app.begin_window_publication(&authority, window).unwrap();
        let first_publication = first_draft.id();
        let mut first_prepared = app
            .prepare_window_publication(&authority, first_draft, Vec::new())
            .unwrap();
        let attribution = first_prepared
            .take_external_ui_product_attribution()
            .unwrap();
        drop(first_prepared);

        let second_draft = app.begin_window_publication(&authority, window).unwrap();
        let second_publication = second_draft.id();
        assert_ne!(first_publication, second_publication);
        let second_prepared = app
            .prepare_window_publication(&authority, second_draft, Vec::new())
            .unwrap();

        // SAFETY: this deliberately submits an inventory bound to an aborted predecessor so the
        // exact publication coordinate is checked before registration.
        let error = match unsafe {
            second_prepared.register_external_ui_retention_with_attribution(attribution)
        } {
            Ok(_) => panic!("a bound attribution must not cross publications"),
            Err(error) => error,
        };
        assert_eq!(
            error,
            WindowPublicationError::UiProductAttributionPublicationMismatch {
                publication: second_publication,
            }
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
    }

    #[test]
    fn prepared_attribution_collects_the_exact_extension_resource_origin() {
        let mut app = Application::new();
        let _ = app
            .install_extension(attribution_extension_with_resource())
            .unwrap();
        let extension_owner = app
            .runtime()
            .extensions
            .borrow()
            .owner(ATTRIBUTION_EXTENSION)
            .unwrap();
        let extension_origin = app.owner_origin(extension_owner).unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_600c),
                "resource-origin publication attribution",
                None,
            )
            .unwrap();
        let entity = app.new_entity(()).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let mut attempt = app.begin_view_render(&draft, placement).unwrap();
        assert_eq!(
            attempt
                .read_resource(ATTRIBUTION_RESOURCE, |value| *value)
                .unwrap(),
            7
        );
        let mut prepared = app
            .prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap();

        let attribution = prepared.take_external_ui_product_attribution().unwrap();

        assert_eq!(
            attribution.origins,
            vec![WindowUiExtensionOrigin::new(
                ATTRIBUTION_EXTENSION,
                extension_origin,
            )]
        );
        assert!(!attribution.complete);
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
        app.close_window_scope(window).unwrap();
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
        app.close_window_scope(window).unwrap();
        drop(authority);
    }
}
