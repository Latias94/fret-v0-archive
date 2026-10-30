use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use fret_core::{AppWindowId, Rect, UiServices};
use fret_runtime::Application;
use fret_runtime::extension::{ExtensionCommit, ExtensionError, ExtensionId, ExtensionTransaction};
use fret_runtime::resource::{ScopeId, ScopeKey, WindowAttachmentCoordinate};
use fret_runtime::window_publication::{
    ActivatedExtensionWindowPublicationBatch, CommittedExtensionWindowPublicationBatch,
    ExtensionWindowUiParticipantPreparation, ExtensionWindowUiReconstructionBatch,
    ExtensionWindowUiReconstructionCoordinate, ExtensionWindowUiReconstructionFinalizationRequest,
    ExtensionWindowUiReconstructionFinalizationWindow, ExtensionWindowUiReconstructionRequest,
    ExtensionWindowUiRetirementCoordinate, ExtensionWindowUiRetirementFinish,
    ExtensionWindowUiRetirementProof, ExtensionWindowUiRetirementRequest,
    KernelReadyNoProofExtensionWindowPublicationBatch,
    PreparedExtensionWindowPublicationBatchAdmission,
    PreparedExtensionWindowPublicationWithUiRetention, UnpublishedWindowUiCleanupFinish,
    WindowPublicationError, WindowPublicationId,
};

use crate::authoring::{AuthoringError, CountedViewPlacementAuthoringRoute, IntoElement};
use crate::interaction_snapshot::InteractionSnapshot;

use super::{
    PreparedInteractionPatch, PreparedPlacementAuthoringRouteRelease, WindowUiPublication,
    WindowUiRuntime, build_detached_window_ui, cleanup_ui_publication_resources,
    destroy_ui_publication, retire_ui_publication_for_extension,
    validate_complete_placement_authoring_routes, validate_exclusive_placement_authoring_routes,
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum WindowUiEpochError {
    #[error(transparent)]
    Authoring(#[from] AuthoringError),
    #[error(transparent)]
    Extension(#[from] ExtensionError),
    #[error(
        "Extension Window UI publication {publication:?} failed destructive retirement and requires a supervised restart"
    )]
    RetirementRestartRequired { publication: WindowPublicationId },
    #[error(
        "inactive Extension Window UI publication {publication:?} failed sibling cleanup and requires a supervised restart"
    )]
    CandidateCleanupRestartRequired { publication: WindowPublicationId },
    #[error(
        "Extension Window UI reconstruction prepared {prepared} of {expected} required candidates"
    )]
    CandidateSetIncomplete { prepared: usize, expected: usize },
    #[error(
        "committed Extension Window UI publication {publication:?} failed source activation and requires a supervised restart"
    )]
    SourceActivationRestartRequired { publication: WindowPublicationId },
    #[error(
        "committed Extension Window UI publication {publication:?} failed kernel-ready validation and requires a supervised restart"
    )]
    KernelReadyRestartRequired { publication: WindowPublicationId },
    #[error(
        "Extension Window UI publication {publication:?} for platform Window {window:?} has an active IME preedit and requires a supervised restart before destructive retirement"
    )]
    ActiveImePreeditRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
    },
}

impl From<WindowPublicationError> for WindowUiEpochError {
    fn from(error: WindowPublicationError) -> Self {
        Self::Authoring(error.into())
    }
}

fn remember_first_epoch_error(
    first_error: &mut Option<WindowUiEpochError>,
    error: WindowUiEpochError,
) {
    if first_error.is_none() {
        *first_error = Some(error);
    }
}

struct ExtensionWindowUiRetirementRequestGuard {
    request: Option<ExtensionWindowUiRetirementRequest>,
}

impl ExtensionWindowUiRetirementRequestGuard {
    fn new(request: ExtensionWindowUiRetirementRequest) -> Self {
        Self {
            request: Some(request),
        }
    }

    fn request_mut(&mut self) -> &mut ExtensionWindowUiRetirementRequest {
        self.request
            .as_mut()
            .expect("an active Window UI retirement guard retains its request")
    }

    fn seal(mut self) -> Result<ExtensionWindowUiRetirementProof, WindowPublicationError> {
        self.request
            .take()
            .expect("an active Window UI retirement guard retains its request")
            .seal()
    }
}

impl Drop for ExtensionWindowUiRetirementRequestGuard {
    fn drop(&mut self) {
        if let Some(request) = self.request.as_ref() {
            request.fail_participant_preparation();
        }
    }
}

/// Preparation-only, all-Window input for a future Extension UI epoch reconstruction barrier.
///
/// The batch deliberately exposes no retirement target or proof capability. Dropping it fails
/// closed because this slice cannot yet rebuild and atomically publish the next Window generation.
#[must_use = "an Extension Window UI preparation must continue through a sealed reconstruction barrier"]
pub(crate) struct PreparedWindowUiEpochBatch {
    request: Option<ExtensionWindowUiRetirementRequest>,
    runtime: Option<ExtensionWindowUiParticipantPreparation>,
    windows: Vec<WindowUiEpochDescriptor>,
}

pub(crate) struct WindowUiEpochDescriptor {
    platform_window: AppWindowId,
    scope_key: ScopeKey,
    window_scope: ScopeId,
    attachment: WindowAttachmentCoordinate,
    source_publication: Option<WindowPublicationId>,
    retirement_target: bool,
    bounds: Option<Rect>,
    root_name: Option<Arc<str>>,
    interaction: Option<InteractionSnapshot>,
}

impl PreparedWindowUiEpochBatch {
    pub(crate) fn revision(&self) -> u64 {
        self.runtime().revision()
    }

    pub(crate) fn departing_extensions(&self) -> &[ExtensionId] {
        self.runtime().departing_extensions()
    }

    pub(crate) fn retained_extensions(&self) -> &[ExtensionId] {
        self.runtime().retained_extensions()
    }

    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.windows
    }

    fn request(&self) -> &ExtensionWindowUiRetirementRequest {
        self.request
            .as_ref()
            .expect("a prepared Window UI epoch batch retains its retirement request")
    }

    fn runtime(&self) -> &ExtensionWindowUiParticipantPreparation {
        self.runtime
            .as_ref()
            .expect("a prepared Window UI epoch batch retains its runtime preparation")
    }

    fn into_parts(
        mut self,
    ) -> (
        ExtensionWindowUiRetirementRequest,
        ExtensionWindowUiParticipantPreparation,
        Vec<WindowUiEpochDescriptor>,
    ) {
        let request = self
            .request
            .take()
            .expect("a prepared Window UI epoch batch retains its retirement request");
        let runtime = self
            .runtime
            .take()
            .expect("a prepared Window UI epoch batch retains its runtime preparation");
        let windows = std::mem::take(&mut self.windows);
        (request, runtime, windows)
    }
}

impl Drop for PreparedWindowUiEpochBatch {
    fn drop(&mut self) {
        if let Some(request) = self.request.take() {
            request.fail_participant_preparation();
        }
    }
}

impl WindowUiEpochDescriptor {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            platform_window: _,
            scope_key: _,
            window_scope: _,
            attachment: _,
            source_publication: _,
            retirement_target: _,
            bounds: _,
            root_name,
            interaction,
        } = self;
        let _: &Option<Arc<str>> = root_name;
        interaction
            .as_ref()
            .is_none_or(InteractionSnapshot::retained_product_is_code_free)
    }

    pub(crate) const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    pub(crate) const fn scope_key(&self) -> ScopeKey {
        self.scope_key
    }

    pub(crate) const fn window_scope(&self) -> ScopeId {
        self.window_scope
    }

    pub(crate) const fn attachment(&self) -> WindowAttachmentCoordinate {
        self.attachment
    }

    pub(crate) const fn source_publication(&self) -> Option<WindowPublicationId> {
        self.source_publication
    }

    pub(crate) const fn is_retirement_target(&self) -> bool {
        self.retirement_target
    }

    pub(crate) const fn bounds(&self) -> Option<Rect> {
        self.bounds
    }

    pub(crate) fn root_name(&self) -> Option<&str> {
        self.root_name.as_deref()
    }

    pub(crate) const fn interaction(&self) -> Option<&InteractionSnapshot> {
        self.interaction.as_ref()
    }
}

/// Code-free all-Window state retained after every exact old UI product retired successfully.
#[must_use = "bind the runtime reconstruction request or fail closed"]
pub(crate) struct RetiredWindowUiEpochBatch {
    runtime: Option<ExtensionWindowUiParticipantPreparation>,
    windows: Vec<WindowUiEpochDescriptor>,
}

impl RetiredWindowUiEpochBatch {
    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.windows
    }

    pub(crate) fn begin_reconstruction<'ui>(
        mut self,
        ui: &'ui mut WindowUiRuntime,
        app: &Application,
        request: ExtensionWindowUiReconstructionRequest,
    ) -> Result<ReconstructingWindowUiEpochBatch<'ui>, WindowUiEpochError> {
        ui.validate_retired_extension_window_ui_batch(app, &self.windows)?;
        let mut candidates = Vec::new();
        candidates
            .try_reserve_exact(request.targets().len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let runtime = self
            .runtime
            .take()
            .expect("a retired Window UI epoch batch retains its runtime preparation");
        let reconstruction = runtime
            .bind_reconstruction(request)
            .map_err(AuthoringError::from)?;
        let windows = std::mem::take(&mut self.windows);
        Ok(ReconstructingWindowUiEpochBatch {
            reconstruction,
            windows,
            candidates,
            ui,
        })
    }
}

impl Drop for RetiredWindowUiEpochBatch {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.fail_reconstruction();
        }
    }
}

struct InactiveWindowUiEpochCandidate {
    runtime: Option<PreparedExtensionWindowPublicationWithUiRetention>,
    product: Option<WindowUiPublication>,
    placement_authoring_routes: Option<
        HashMap<
            fret_runtime::window_publication::ViewPlacementId,
            CountedViewPlacementAuthoringRoute,
        >,
    >,
}

impl InactiveWindowUiEpochCandidate {
    fn publication(&self) -> WindowPublicationId {
        self.runtime
            .as_ref()
            .map(PreparedExtensionWindowPublicationWithUiRetention::id)
            .or_else(|| self.product.as_ref().map(|product| product.id))
            .expect("an inactive Window UI epoch candidate retains one paired product")
    }

    fn cleanup_in_place(&mut self) -> Result<(), WindowUiEpochError> {
        let publication = self.publication();
        drop(
            self.placement_authoring_routes
                .take()
                .expect("an inactive Window UI epoch candidate retains its placement routes"),
        );
        let mut runtime = self
            .runtime
            .take()
            .expect("an inactive Window UI epoch candidate retains its runtime product");
        let request = runtime.take_unpublished_ui_cleanup_request();
        let product = self
            .product
            .take()
            .expect("an inactive Window UI epoch candidate retains its sibling UI product");
        let retention = destroy_ui_publication(product);

        let request = match request {
            Ok(request) => request,
            Err(error) => {
                if let Ok(retention) = retention {
                    drop(retention);
                }
                drop(runtime);
                return Err(AuthoringError::from(error).into());
            }
        };
        let retention = match retention {
            Ok(retention) => retention,
            Err(_) => {
                drop(request);
                drop(runtime);
                return Err(WindowUiEpochError::CandidateCleanupRestartRequired { publication });
            }
        };
        // SAFETY: `destroy_ui_publication` returned the receipt only after consuming every
        // code-bearing field in this exact sibling product.
        let finish = unsafe { retention.release_after_unpublished_cleanup(request) };
        match finish {
            UnpublishedWindowUiCleanupFinish::Cleaned(proof) => runtime
                .abort_after_unpublished_ui_cleanup(proof)
                .map_err(AuthoringError::from)
                .map_err(Into::into),
            UnpublishedWindowUiCleanupFinish::RestartRequired => {
                drop(runtime);
                Err(WindowUiEpochError::CandidateCleanupRestartRequired { publication })
            }
        }
    }
}

impl Drop for InactiveWindowUiEpochCandidate {
    fn drop(&mut self) {
        if self.runtime.is_none()
            && self.product.is_none()
            && self.placement_authoring_routes.is_none()
        {
            return;
        }
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| {
            let _ = self.cleanup_in_place();
        })) {
            crate::elements::drop_panic_payload_isolated(payload);
        }
        if let Some(product) = self.product.take() {
            let _ = destroy_ui_publication(product);
        }
        drop(self.placement_authoring_routes.take());
        if let Some(runtime) = self.runtime.take()
            && let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(runtime)))
        {
            crate::elements::drop_panic_payload_isolated(payload);
        }
    }
}

/// Runtime-bound all-Window state that may own exact inactive sibling UI candidates.
///
/// Candidate products remain outside the active publication map. Dropping the batch destroys every
/// sibling before releasing its runtime product, then uses the request's fail-closed path. This
/// slice still exposes no publication, source activation, acknowledgement, or proof producer.
#[must_use = "the reconstruction epoch must continue through production proof acceptance"]
pub(crate) struct ReconstructingWindowUiEpochBatch<'ui> {
    reconstruction: ExtensionWindowUiReconstructionBatch,
    windows: Vec<WindowUiEpochDescriptor>,
    candidates: Vec<InactiveWindowUiEpochCandidate>,
    ui: &'ui mut WindowUiRuntime,
}

/// Complete inactive candidate set that has not crossed any publication or activation boundary.
///
/// This typestate proves only that one paired runtime/UI candidate exists for every exact
/// reconstruction target. It intentionally exposes no head installation, source activation,
/// acknowledgement, or proof producer.
#[must_use = "the complete inactive candidate set must remain owned until a later atomic operation"]
pub(crate) struct PreparedWindowUiEpochCandidateBatch<'ui> {
    reconstruction: ReconstructingWindowUiEpochBatch<'ui>,
}

/// Complete candidate set with batch-wide source and runtime publication admission.
///
/// No source has run and no replacement is visible. The only visibility operation consumes this
/// state through an exclusive runtime head reservation.
#[must_use = "publish the admitted reconstruction batch or fail closed"]
pub(crate) struct AdmittedWindowUiEpochCandidateBatch<'ui> {
    prepared: PreparedWindowUiEpochCandidateBatch<'ui>,
    runtime: PreparedExtensionWindowPublicationBatchAdmission,
}

/// Atomically visible reconstruction products before source activation or acknowledgement.
///
/// Dropping this state leaves the committed products and heads in place, aborts every unstarted
/// source, and fails reconstruction closed. It intentionally has no proof-producing operation.
#[must_use = "the published reconstruction batch cannot complete before source activation"]
pub(crate) struct PublishedWindowUiEpochBatch<'ui> {
    runtime: CommittedExtensionWindowPublicationBatch,
    reconstruction: ReconstructingWindowUiEpochBatch<'ui>,
}

/// Reconstruction products whose managed Window sources all activated successfully.
///
/// The source guard remains armed until the kernel-ready no-proof transition. No target,
/// acknowledgement, interaction transfer, host presentation, or reconstruction proof capability
/// is exposed here.
#[must_use = "the activated reconstruction batch still requires kernel-ready validation and a later proof transition"]
pub(crate) struct ActivatedWindowUiEpochBatch<'ui> {
    runtime: ActivatedExtensionWindowPublicationBatch,
    reconstruction: ReconstructingWindowUiEpochBatch<'ui>,
}

/// Kernel-ready reconstruction state that does not yet carry a reconstruction proof.
///
/// The replacement products and active sources have passed the final runtime/UI consistency gate,
/// but the exact reconstruction targets remain pending. Its consuming completion transition
/// revalidates the complete batch immediately before acknowledging those targets and retains the
/// proof behind runtime cleanup authority until the Extension transaction accepts it. Dropping this
/// state retires the new sources, releases the cleanup barriers, and fails the transaction closed.
#[must_use = "kernel-ready reconstruction still requires proof acceptance"]
pub(crate) struct KernelReadyNoProofWindowUiEpochBatch<'ui> {
    runtime: KernelReadyNoProofExtensionWindowPublicationBatch,
    reconstruction: ReconstructingWindowUiEpochBatch<'ui>,
}

/// Post-acknowledgement all-Window state that remains dispatch-closed until final validation.
///
/// This private typestate retains the complete UI descriptor set and the exclusive UI runtime
/// borrow while the runtime ledger owns source cleanup, reconstruction barriers, and liveness pins.
/// The current slice models the host-facing handoff without claiming renderer submission or
/// presentation; later host units consume the same sealed boundary.
#[must_use = "atomically finalize the exact reconstructed Window batch and its transaction"]
pub(crate) struct AwaitingWindowUiEpochFinalization<'ui> {
    request: ExtensionWindowUiReconstructionFinalizationRequest,
    reconstruction: ReconstructingWindowUiEpochBatch<'ui>,
}

impl std::fmt::Debug for AwaitingWindowUiEpochFinalization<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AwaitingWindowUiEpochFinalization")
            .field("window_count", &self.request.windows().len())
            .finish_non_exhaustive()
    }
}

impl<'ui> KernelReadyNoProofWindowUiEpochBatch<'ui> {
    pub(crate) fn publication_ids(&self) -> &[WindowPublicationId] {
        self.runtime.publication_ids()
    }

    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.reconstruction.windows
    }

    pub(crate) fn complete_reconstruction(
        self,
        app: &mut Application,
        transaction: &mut ExtensionTransaction,
    ) -> Result<AwaitingWindowUiEpochFinalization<'ui>, WindowUiEpochError> {
        let Self {
            runtime,
            mut reconstruction,
        } = self;
        let publication = runtime
            .publication_ids()
            .first()
            .copied()
            .expect("a kernel-ready reconstruction batch retains one publication");
        reconstruction
            .ui
            .validate_kernel_ready_extension_window_ui_batch(
                app,
                &reconstruction.windows,
                runtime.publication_ids(),
            )
            .map_err(|_| WindowUiEpochError::KernelReadyRestartRequired { publication })?;
        if !reconstruction.candidates.is_empty() {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        let request = runtime
            .complete_reconstruction(app, &mut reconstruction.reconstruction, transaction)
            .map_err(|_| WindowUiEpochError::KernelReadyRestartRequired { publication })?;
        Ok(AwaitingWindowUiEpochFinalization {
            request,
            reconstruction,
        })
    }
}

impl AwaitingWindowUiEpochFinalization<'_> {
    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.reconstruction.windows
    }

    pub(crate) fn finalize(
        self,
        app: &mut Application,
        transaction: &mut ExtensionTransaction,
    ) -> Result<ExtensionCommit, WindowUiEpochError> {
        let Self {
            request,
            reconstruction,
        } = self;
        let publication = request
            .windows()
            .iter()
            .find_map(|window| window.replacement_publication())
            .expect("an awaiting finalization batch retains one replacement publication");
        let publications = reconstruction
            .ui
            .validate_extension_window_ui_finalization_handoff(
                &reconstruction.windows,
                request.windows(),
            )
            .map_err(|_| WindowUiEpochError::KernelReadyRestartRequired { publication })?;
        reconstruction
            .ui
            .validate_kernel_ready_extension_window_ui_batch(
                app,
                &reconstruction.windows,
                &publications,
            )
            .map_err(|_| WindowUiEpochError::KernelReadyRestartRequired { publication })?;
        if !reconstruction.candidates.is_empty() {
            return Err(WindowUiEpochError::KernelReadyRestartRequired { publication });
        }
        // SAFETY: this private typestate exclusively retains the originating UI product store,
        // validates the exact runtime-issued Window vector and every retained product above, and
        // keeps that borrow alive through the atomic runtime commit below.
        let proof = unsafe { request.seal() };
        let committed = app.complete_extension_window_ui_reconstruction(transaction, proof);
        drop(reconstruction);
        committed.map_err(|_| WindowUiEpochError::KernelReadyRestartRequired { publication })
    }
}

impl<'ui> ReconstructingWindowUiEpochBatch<'ui> {
    pub(crate) fn revision(&self) -> u64 {
        self.reconstruction.revision()
    }

    pub(crate) fn departing_extensions(&self) -> &[ExtensionId] {
        self.reconstruction.departing_extensions()
    }

    pub(crate) fn targets(&self) -> &[ExtensionWindowUiReconstructionCoordinate] {
        self.reconstruction.targets()
    }

    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.windows
    }

    pub(crate) fn retained_extensions(&self) -> &[ExtensionId] {
        self.reconstruction.retained_extensions()
    }

    pub(crate) fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    pub(crate) fn prepare_next_candidate<R>(
        &mut self,
        app: &mut Application,
        root: R,
    ) -> Result<WindowPublicationId, WindowUiEpochError>
    where
        R: IntoElement,
    {
        let Self {
            reconstruction,
            windows,
            candidates,
            ui,
        } = self;
        let descriptor_index = windows
            .iter()
            .enumerate()
            .filter(|(_, window)| window.is_retirement_target())
            .nth(candidates.len())
            .map(|(index, _)| index)
            .ok_or(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            ))?;
        let candidate = ui.prepare_extension_window_ui_candidate(
            app,
            reconstruction,
            windows,
            descriptor_index,
            root,
        )?;
        let publication = candidate.publication();
        candidates.push(candidate);
        Ok(publication)
    }

    pub(crate) fn finish_candidate_preparation(
        self,
    ) -> Result<PreparedWindowUiEpochCandidateBatch<'ui>, WindowUiEpochError> {
        let expected = self.reconstruction.targets().len();
        let described = self
            .windows
            .iter()
            .filter(|window| window.is_retirement_target())
            .count();
        if described != expected {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        let prepared = self.candidates.len();
        if prepared != expected {
            return Err(WindowUiEpochError::CandidateSetIncomplete { prepared, expected });
        }
        Ok(PreparedWindowUiEpochCandidateBatch {
            reconstruction: self,
        })
    }

    pub(crate) fn abort(mut self) -> Result<(), WindowUiEpochError> {
        self.cleanup_candidates()
    }

    fn cleanup_candidates(&mut self) -> Result<(), WindowUiEpochError> {
        let mut first_error = None;
        for mut candidate in std::mem::take(&mut self.candidates) {
            let publication = candidate.publication();
            match catch_unwind(AssertUnwindSafe(|| candidate.cleanup_in_place())) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => remember_first_epoch_error(&mut first_error, error),
                Err(payload) => {
                    crate::elements::drop_panic_payload_isolated(payload);
                    remember_first_epoch_error(
                        &mut first_error,
                        WindowUiEpochError::CandidateCleanupRestartRequired { publication },
                    );
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl<'ui> PreparedWindowUiEpochCandidateBatch<'ui> {
    pub(crate) fn admit(
        self,
        app: &Application,
    ) -> Result<AdmittedWindowUiEpochCandidateBatch<'ui>, WindowUiEpochError> {
        self.reconstruction
            .ui
            .validate_window_attachment_coordinates(app, &self.reconstruction.windows)?;
        let mut candidates = Vec::new();
        candidates
            .try_reserve_exact(self.reconstruction.candidates.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for candidate in &self.reconstruction.candidates {
            candidates.push(
                candidate
                    .runtime
                    .as_ref()
                    .expect("a complete inactive candidate retains its runtime sibling"),
            );
        }
        let runtime = app.admit_extension_window_ui_reconstruction_publications(
            &self.reconstruction.reconstruction,
            &candidates,
        )?;
        Ok(AdmittedWindowUiEpochCandidateBatch {
            prepared: self,
            runtime,
        })
    }

    pub(crate) fn abort(self) -> Result<(), WindowUiEpochError> {
        self.reconstruction.abort()
    }
}

impl<'ui> AdmittedWindowUiEpochCandidateBatch<'ui> {
    pub(crate) fn publish(
        self,
        app: &Application,
    ) -> Result<PublishedWindowUiEpochBatch<'ui>, WindowUiEpochError> {
        let Self {
            mut prepared,
            runtime,
        } = self;
        prepared
            .reconstruction
            .ui
            .validate_window_attachment_coordinates(app, &prepared.reconstruction.windows)?;
        let candidate_count = prepared.reconstruction.candidates.len();
        let mut runtime_candidate_refs = Vec::new();
        runtime_candidate_refs
            .try_reserve_exact(candidate_count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut runtime_candidates = Vec::new();
        runtime_candidates
            .try_reserve_exact(candidate_count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut placement_route_count = 0usize;

        for (index, candidate) in prepared.reconstruction.candidates.iter().enumerate() {
            let runtime = candidate
                .runtime
                .as_ref()
                .expect("an admitted candidate retains its runtime sibling");
            let product = candidate
                .product
                .as_ref()
                .expect("an admitted candidate retains its UI sibling");
            if runtime.id() != product.id
                || prepared
                    .reconstruction
                    .ui
                    .publications
                    .contains_key(&product.id)
                || prepared.reconstruction.candidates[..index]
                    .iter()
                    .any(|prior| prior.publication() == product.id)
            {
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
            }
            let routes = candidate
                .placement_authoring_routes
                .as_ref()
                .expect("an admitted candidate retains its placement authoring routes");
            validate_exclusive_placement_authoring_routes(
                routes,
                product.id,
                product.window_scope,
                &product.placements,
            )?;
            for placement in routes.keys() {
                if prepared
                    .reconstruction
                    .ui
                    .placement_authoring_routes
                    .contains_key(placement)
                    || prepared.reconstruction.candidates[..index]
                        .iter()
                        .any(|prior| {
                            prior
                                .placement_authoring_routes
                                .as_ref()
                                .is_some_and(|routes| routes.contains_key(placement))
                        })
                {
                    return Err(WindowPublicationError::PlacementAuthoringRouteMismatch {
                        placement: *placement,
                    }
                    .into());
                }
            }
            placement_route_count = placement_route_count
                .checked_add(routes.len())
                .ok_or(AuthoringError::PublicationCapacity)?;
            runtime_candidate_refs.push(runtime);
        }
        prepared
            .reconstruction
            .ui
            .publications
            .try_reserve(candidate_count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        prepared
            .reconstruction
            .ui
            .placement_authoring_routes
            .try_reserve(placement_route_count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        // SAFETY: the complete paired candidate batch remains owned by `prepared`, and no
        // candidate operation, user callback, or return path runs while the resulting commit
        // holds the runtime publication store's exclusive borrow.
        let commit = unsafe { runtime.reserve_head_commit(app, &runtime_candidate_refs)? };
        drop(runtime_candidate_refs);

        for candidate in &mut prepared.reconstruction.candidates {
            runtime_candidates.push(
                candidate
                    .runtime
                    .take()
                    .expect("an admitted candidate retains its runtime sibling"),
            );
        }
        for candidate in &mut prepared.reconstruction.candidates {
            let product = candidate
                .product
                .take()
                .expect("an admitted candidate retains its UI sibling");
            let publication = product.id;
            let _replaced = prepared
                .reconstruction
                .ui
                .publications
                .insert(publication, product);
            let routes = candidate
                .placement_authoring_routes
                .take()
                .expect("an admitted candidate retains its placement authoring routes");
            for (placement, route) in routes {
                let replaced = prepared
                    .reconstruction
                    .ui
                    .placement_authoring_routes
                    .insert(placement, route);
                debug_assert!(
                    replaced.is_none(),
                    "an admitted reconstruction placement installs one authoring route"
                );
            }
        }
        // SAFETY: `runtime_candidate_refs` borrowed this exact ordered set for the immediately
        // preceding runtime reservation. No candidate operation runs between validation and this
        // call, every sibling product is now present in the pre-reserved UI map, and the returned
        // state retains both committed sides until the later activation or retirement path.
        let runtime = unsafe { commit.publish(runtime_candidates) };
        prepared.reconstruction.candidates.clear();
        Ok(PublishedWindowUiEpochBatch {
            runtime,
            reconstruction: prepared.reconstruction,
        })
    }
}

impl<'ui> PublishedWindowUiEpochBatch<'ui> {
    pub(crate) fn publication_ids(&self) -> &[WindowPublicationId] {
        self.runtime.publication_ids()
    }

    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.reconstruction.windows
    }

    pub(crate) fn activate(
        self,
        app: &mut Application,
    ) -> Result<ActivatedWindowUiEpochBatch<'ui>, WindowUiEpochError> {
        let Self {
            runtime,
            reconstruction,
        } = self;
        reconstruction
            .ui
            .validate_window_attachment_coordinates(app, &reconstruction.windows)?;
        let runtime = match runtime.activate_sources(app) {
            Ok(runtime) => runtime,
            Err(publication) => {
                return Err(WindowUiEpochError::SourceActivationRestartRequired { publication });
            }
        };
        Ok(ActivatedWindowUiEpochBatch {
            runtime,
            reconstruction,
        })
    }
}

impl<'ui> ActivatedWindowUiEpochBatch<'ui> {
    pub(crate) fn publication_ids(&self) -> &[WindowPublicationId] {
        self.runtime.publication_ids()
    }

    pub(crate) fn windows(&self) -> &[WindowUiEpochDescriptor] {
        &self.reconstruction.windows
    }

    pub(crate) fn finish_kernel_ready_no_proof(
        self,
        app: &Application,
    ) -> Result<KernelReadyNoProofWindowUiEpochBatch<'ui>, WindowUiEpochError> {
        let Self {
            runtime,
            reconstruction,
        } = self;
        let publication = runtime
            .publication_ids()
            .first()
            .copied()
            .expect("an activated reconstruction batch retains at least one publication");
        if reconstruction
            .ui
            .validate_kernel_ready_extension_window_ui_batch(
                app,
                &reconstruction.windows,
                runtime.publication_ids(),
            )
            .is_err()
        {
            return Err(WindowUiEpochError::KernelReadyRestartRequired { publication });
        }
        let runtime = runtime
            .finish_kernel_ready_no_proof(app)
            .map_err(
                |publication| WindowUiEpochError::KernelReadyRestartRequired { publication },
            )?;
        if reconstruction
            .ui
            .validate_kernel_ready_extension_window_ui_batch(
                app,
                &reconstruction.windows,
                runtime.publication_ids(),
            )
            .is_err()
        {
            return Err(WindowUiEpochError::KernelReadyRestartRequired { publication });
        }
        Ok(KernelReadyNoProofWindowUiEpochBatch {
            runtime,
            reconstruction,
        })
    }
}

impl Drop for ReconstructingWindowUiEpochBatch<'_> {
    fn drop(&mut self) {
        let _ = self.cleanup_candidates();
    }
}

impl WindowUiRuntime {
    fn validate_window_attachment_coordinates(
        &self,
        app: &Application,
        windows: &[WindowUiEpochDescriptor],
    ) -> Result<(), AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        for window in windows {
            authority.validate_extension_window_ui_reconstruction_coordinate(
                app,
                window.platform_window(),
                window.attachment(),
            )?;
        }
        Ok(())
    }

    fn validate_retired_extension_window_ui_batch(
        &self,
        app: &Application,
        windows: &[WindowUiEpochDescriptor],
    ) -> Result<(), AuthoringError> {
        self.validate_window_attachment_coordinates(app, windows)?;
        for window in windows {
            let head = app.window_publication_head(window.window_scope())?;
            if window.is_retirement_target() {
                if head.is_some()
                    || window.source_publication().is_none()
                    || self
                        .publications
                        .values()
                        .any(|product| product.window_scope == window.window_scope())
                    || self
                        .placement_authoring_routes
                        .values()
                        .any(|route| route.window_scope() == window.window_scope())
                {
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
                }
                continue;
            }

            match window.source_publication() {
                Some(publication) => {
                    let Some(product) = self.publications.get(&publication) else {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    };
                    if head != Some(publication)
                        || product.id != publication
                        || product.platform_window != window.platform_window()
                        || product.window_scope != window.window_scope()
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    validate_complete_placement_authoring_routes(
                        &self.placement_authoring_routes,
                        publication,
                        product.window_scope,
                        &product.placements,
                    )?;
                }
                None => {
                    if head.is_some()
                        || self
                            .publications
                            .values()
                            .any(|product| product.window_scope == window.window_scope())
                        || self
                            .placement_authoring_routes
                            .values()
                            .any(|route| route.window_scope() == window.window_scope())
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                }
            }
        }

        if self.publications.iter().any(|(publication, product)| {
            !windows.iter().any(|window| {
                !window.is_retirement_target()
                    && window.source_publication() == Some(*publication)
                    && window.platform_window() == product.platform_window
                    && window.window_scope() == product.window_scope
            })
        }) {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        Ok(())
    }

    fn prepare_extension_window_ui_candidate<R>(
        &self,
        app: &mut Application,
        reconstruction: &mut ExtensionWindowUiReconstructionBatch,
        windows: &[WindowUiEpochDescriptor],
        descriptor_index: usize,
        root: R,
    ) -> Result<InactiveWindowUiEpochCandidate, WindowUiEpochError>
    where
        R: IntoElement,
    {
        self.validate_window_attachment_coordinates(app, windows)?;
        let descriptor = windows
            .get(descriptor_index)
            .ok_or(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            ))?;
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let publication =
            descriptor
                .source_publication()
                .ok_or(AuthoringError::WindowPublication(
                    WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                ))?;
        let bounds = descriptor
            .bounds()
            .ok_or(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            ))?;
        let root_name = descriptor
            .root_name()
            .ok_or(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            ))?;
        authority.validate_extension_window_ui_reconstruction_coordinate(
            app,
            descriptor.platform_window(),
            descriptor.attachment(),
        )?;
        if !descriptor.is_retirement_target()
            || app
                .window_publication_head(descriptor.window_scope())?
                .is_some()
            || self
                .publications
                .values()
                .any(|product| product.window_scope == descriptor.window_scope())
        {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        let coordinate = reconstruction
            .targets()
            .iter()
            .copied()
            .find(|coordinate| {
                coordinate.window() == descriptor.window_scope()
                    && coordinate.source_publication() == publication
            })
            .ok_or(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            ))?;
        let target = reconstruction.take_target(coordinate)?;
        let draft = app.begin_extension_window_ui_reconstruction_publication(authority, target)?;
        let replacement = draft.id();
        let empty_placements = std::collections::HashMap::new();
        let empty_key_identities = std::collections::HashMap::new();
        let empty_virtual_window_seeds = std::collections::HashMap::new();
        let cleanup_guard = draft.sibling_cleanup_guard_for_reconstruction()?;
        let mut build = build_detached_window_ui(
            app,
            &draft,
            descriptor.platform_window(),
            descriptor.window_scope(),
            bounds,
            root_name,
            cleanup_guard,
            root,
            &empty_placements,
            &empty_key_identities,
            &empty_virtual_window_seeds,
            None,
        )?;
        let (attempts, pending_handlers, pending_subscriptions, handler_advertisements) =
            build.take_runtime_parts();
        let cleanup_guard = build.take_cleanup_guard();
        let (runtime, build, cleanup_guard) = app
            .prepare_extension_window_ui_reconstruction_publication_with_sibling_cleanup(
                authority,
                draft,
                attempts,
                pending_handlers,
                pending_subscriptions,
                build,
                cleanup_guard,
            )?;
        let mut prepared =
            super::PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
        prepared.flush_owner_reaping()?;
        {
            let (build, runtime) = prepared.split_mut();
            build
                .product_mut()
                .candidate
                .tree
                .seal_handler_bindings(handler_advertisements, runtime.handler_bindings())?;
        }
        if let Some(snapshot) = descriptor.interaction() {
            let detached = prepared.build_mut().product_mut();
            let patch = PreparedInteractionPatch::prepare(
                snapshot,
                publication,
                descriptor.platform_window(),
                descriptor.window_scope(),
                replacement,
                detached,
            )
            .ok_or(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            ))?;
            patch.apply();
        }

        let mut attribution = prepared
            .split_mut()
            .1
            .take_external_ui_product_attribution()?;
        if prepared
            .build_mut()
            .product_mut()
            .retained_field_inventory(None)
            == super::WindowUiProductInventory::Complete
        {
            // SAFETY: the same exhaustive detached-product inventory used by ordinary publication
            // covers this exact inactive sibling. Runtime origins came from its prepared product.
            unsafe { attribution.mark_complete() };
        }
        // SAFETY: this exact prepared runtime product issued the attribution, and the returned
        // receipt moves into the sibling before either candidate becomes externally reachable.
        let (build, runtime, cleanup_guard) = prepared.into_parts();
        let (runtime, retention, build, cleanup_guard) = unsafe {
            runtime.register_external_ui_retention_with_sibling_cleanup(
                attribution,
                build,
                cleanup_guard,
            )
        }?;
        let mut prepared =
            super::PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup_guard);
        prepared.flush_owner_reaping()?;
        self.validate_window_attachment_coordinates(app, windows)?;
        let placement_authoring_routes = prepared.build_mut().take_placement_authoring_routes();
        {
            let product = prepared.build_mut().product_mut();
            validate_exclusive_placement_authoring_routes(
                &placement_authoring_routes,
                replacement,
                product.window_scope,
                &product.placements,
            )?;
        }
        let product = prepared
            .build_mut()
            .take_product()
            .with_retention(retention);
        let runtime = prepared.take_runtime();
        drop(prepared);
        Ok(InactiveWindowUiEpochCandidate {
            runtime: Some(runtime),
            product: Some(product),
            placement_authoring_routes: Some(placement_authoring_routes),
        })
    }

    fn validate_extension_window_ui_finalization_handoff(
        &self,
        descriptors: &[WindowUiEpochDescriptor],
        finalization: &[ExtensionWindowUiReconstructionFinalizationWindow],
    ) -> Result<Vec<WindowPublicationId>, AuthoringError> {
        if descriptors.len() != finalization.len() {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        let target_count = descriptors
            .iter()
            .filter(|window| window.is_retirement_target())
            .count();
        let mut publications = Vec::new();
        publications
            .try_reserve_exact(target_count)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for (descriptor, finalization) in descriptors.iter().zip(finalization.iter().copied()) {
            if descriptor.scope_key() != finalization.scope_key()
                || descriptor.window_scope() != finalization.window_scope()
                || descriptor.attachment() != finalization.attachment()
                || descriptor.platform_window() != finalization.platform_window()
                || descriptor.source_publication() != finalization.source_publication()
                || descriptor.is_retirement_target() != finalization.is_retirement_target()
            {
                return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
            }
            match (
                descriptor.is_retirement_target(),
                finalization.replacement_publication(),
            ) {
                (true, Some(publication)) if !publications.contains(&publication) => {
                    publications.push(publication);
                }
                (false, None) => {}
                _ => {
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
                }
            }
        }
        if publications.len() != target_count {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        Ok(publications)
    }

    fn validate_kernel_ready_extension_window_ui_batch(
        &self,
        app: &Application,
        windows: &[WindowUiEpochDescriptor],
        publications: &[WindowPublicationId],
    ) -> Result<(), AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        self.validate_window_attachment_coordinates(app, windows)?;

        let mut target_index = 0;
        for window in windows {
            match (window.is_retirement_target(), window.source_publication()) {
                (true, Some(_source_publication)) => {
                    let Some(publication) = publications.get(target_index).copied() else {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    };
                    let Some(product) = self.publications.get(&publication) else {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    };
                    if product.id != publication
                        || product.platform_window != window.platform_window()
                        || product.window_scope != window.window_scope()
                        || Some(product.bounds) != window.bounds()
                        || Some(product.root_name.as_ref()) != window.root_name()
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    validate_complete_placement_authoring_routes(
                        &self.placement_authoring_routes,
                        publication,
                        product.window_scope,
                        &product.placements,
                    )?;
                    target_index += 1;
                }
                (false, Some(source_publication)) => {
                    let Some(product) = self.publications.get(&source_publication) else {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    };
                    if product.id != source_publication
                        || product.platform_window != window.platform_window()
                        || product.window_scope != window.window_scope()
                        || Some(product.bounds) != window.bounds()
                        || Some(product.root_name.as_ref()) != window.root_name()
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    validate_complete_placement_authoring_routes(
                        &self.placement_authoring_routes,
                        source_publication,
                        product.window_scope,
                        &product.placements,
                    )?;
                }
                (true, None) => {
                    return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
                }
                (false, None) => {
                    if self
                        .publications
                        .values()
                        .any(|product| product.window_scope == window.window_scope())
                        || self
                            .placement_authoring_routes
                            .values()
                            .any(|route| route.window_scope() == window.window_scope())
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                }
            }
        }

        if target_index != publications.len()
            || self.publications.iter().any(|(publication, product)| {
                !publications.contains(publication)
                    && !windows.iter().any(|window| {
                        !window.is_retirement_target()
                            && window.source_publication() == Some(*publication)
                            && window.platform_window() == product.platform_window
                            && window.window_scope() == product.window_scope
                    })
            })
        {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }
        Ok(())
    }

    pub(crate) fn prepare_extension_window_ui_batch(
        &self,
        app: &Application,
        mut request: ExtensionWindowUiRetirementRequest,
    ) -> Result<PreparedWindowUiEpochBatch, AuthoringError> {
        let result = self.prepare_extension_window_ui_batch_inner(app, &mut request);

        match result {
            Ok((runtime, windows)) => Ok(PreparedWindowUiEpochBatch {
                request: Some(request),
                runtime: Some(runtime),
                windows,
            }),
            Err(error) => {
                request.fail_participant_preparation();
                Err(error)
            }
        }
    }

    fn prepare_extension_window_ui_batch_inner(
        &self,
        app: &Application,
        request: &mut ExtensionWindowUiRetirementRequest,
    ) -> Result<
        (
            ExtensionWindowUiParticipantPreparation,
            Vec<WindowUiEpochDescriptor>,
        ),
        AuthoringError,
    > {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        let runtime = authority.prepare_extension_window_ui_participant(app, request)?;
        let mut windows = Vec::new();
        windows
            .try_reserve_exact(runtime.windows().len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        for participant in runtime.windows() {
            let source_publication = participant.publication();
            let (bounds, root_name, interaction) = match source_publication {
                Some(publication) => {
                    let product = self
                        .publications
                        .get(&publication)
                        .ok_or(AuthoringError::MissingWindowPublication { publication })?;
                    if product.id != publication
                        || product.platform_window != participant.platform_window()
                        || product.window_scope != participant.window_scope()
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    (
                        Some(product.bounds),
                        Some(Arc::clone(&product.root_name)),
                        Some(product.capture_interaction_snapshot(
                            participant.platform_window(),
                            participant.window_scope(),
                            publication,
                        )),
                    )
                }
                None => {
                    if self
                        .publications
                        .values()
                        .any(|product| product.window_scope == participant.window_scope())
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    (None, None, None)
                }
            };
            windows.push(WindowUiEpochDescriptor {
                platform_window: participant.platform_window(),
                scope_key: participant.scope_key(),
                window_scope: participant.window_scope(),
                attachment: participant.attachment(),
                source_publication,
                retirement_target: participant.is_retirement_target(),
                bounds,
                root_name,
                interaction,
            });
        }

        if self.publications.iter().any(|(publication, product)| {
            !runtime.windows().iter().any(|participant| {
                participant.publication() == Some(*publication)
                    && participant.platform_window() == product.platform_window
                    && participant.window_scope() == product.window_scope
            })
        }) {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }

        self.validate_window_attachment_coordinates(app, &windows)?;

        Ok((runtime, windows))
    }

    /// `services` must own the resources of every target in this legacy all-Window batch.
    pub(crate) fn retire_extension_window_ui_batch(
        &mut self,
        app: &mut Application,
        services: &mut dyn UiServices,
        transaction: &mut ExtensionTransaction,
        prepared: PreparedWindowUiEpochBatch,
    ) -> Result<RetiredWindowUiEpochBatch, WindowUiEpochError> {
        let (targets, route_releases) =
            self.preflight_extension_window_ui_retirement(app, &prepared)?;
        let (request, runtime, windows) = prepared.into_parts();
        let mut request = ExtensionWindowUiRetirementRequestGuard::new(request);
        let mut first_error = None;

        for route_release in route_releases {
            route_release.release(&mut self.placement_authoring_routes);
        }

        for coordinate in targets {
            let target = match request.request_mut().take_target(coordinate) {
                Ok(target) => target,
                Err(error) => {
                    remember_first_epoch_error(
                        &mut first_error,
                        AuthoringError::from(error).into(),
                    );
                    continue;
                }
            };
            let retired = match app.retire_extension_window_ui_publication(target) {
                Ok(retired) => retired,
                Err(error) => {
                    remember_first_epoch_error(
                        &mut first_error,
                        AuthoringError::from(error).into(),
                    );
                    continue;
                }
            };
            let Some(product) = self.publications.remove(&coordinate.publication()) else {
                remember_first_epoch_error(
                    &mut first_error,
                    AuthoringError::WindowPublication(
                        WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                    )
                    .into(),
                );
                continue;
            };
            let product = match cleanup_ui_publication_resources(product, services) {
                Ok(product) => product,
                Err(()) => {
                    remember_first_epoch_error(
                        &mut first_error,
                        WindowUiEpochError::RetirementRestartRequired {
                            publication: coordinate.publication(),
                        },
                    );
                    // The service may be poisoned. Keep every remaining target under the
                    // existing request's recovery fence without another release attempt.
                    return Err(first_error.expect("resource cleanup records a retirement fault"));
                }
            };
            match retire_ui_publication_for_extension(product, retired) {
                ExtensionWindowUiRetirementFinish::Retired(proof) => {
                    if let Err(error) = request.request_mut().accept(proof) {
                        remember_first_epoch_error(
                            &mut first_error,
                            AuthoringError::from(error).into(),
                        );
                    }
                }
                ExtensionWindowUiRetirementFinish::RestartRequired => {
                    remember_first_epoch_error(
                        &mut first_error,
                        WindowUiEpochError::RetirementRestartRequired {
                            publication: coordinate.publication(),
                        },
                    );
                }
            }
        }

        if let Some(error) = first_error {
            return Err(error);
        }

        self.validate_window_attachment_coordinates(app, &windows)?;
        let proof = request.seal().map_err(AuthoringError::from)?;
        app.accept_extension_window_ui_retirement(transaction, proof)?;
        Ok(RetiredWindowUiEpochBatch {
            runtime: Some(runtime),
            windows,
        })
    }

    fn preflight_extension_window_ui_retirement(
        &self,
        app: &Application,
        prepared: &PreparedWindowUiEpochBatch,
    ) -> Result<
        (
            Vec<ExtensionWindowUiRetirementCoordinate>,
            Vec<PreparedPlacementAuthoringRouteRelease>,
        ),
        WindowUiEpochError,
    > {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app).map_err(AuthoringError::from)?;
        self.validate_window_attachment_coordinates(app, prepared.windows())?;
        let request = prepared.request();
        let mut targets = Vec::new();
        targets
            .try_reserve_exact(request.targets().len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        for window in prepared.windows() {
            if !window.retained_product_is_code_free() {
                return Err(AuthoringError::WindowPublication(
                    WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                )
                .into());
            }
            let current = app
                .window_publication_head(window.window_scope())
                .map_err(AuthoringError::from)?;
            if current != window.source_publication() {
                return Err(AuthoringError::WindowPublication(
                    WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                )
                .into());
            }
            match window.source_publication() {
                Some(publication) => {
                    let Some(product) = self.publications.get(&publication) else {
                        return Err(AuthoringError::MissingWindowPublication { publication }.into());
                    };
                    if product.id != publication
                        || product.platform_window != window.platform_window()
                        || product.window_scope != window.window_scope()
                        || Some(product.bounds) != window.bounds()
                        || Some(product.root_name.as_ref()) != window.root_name()
                        || !window.interaction().is_some_and(|interaction| {
                            interaction.source_coordinate_matches(
                                window.platform_window(),
                                window.window_scope(),
                                publication,
                            )
                        })
                    {
                        return Err(AuthoringError::WindowPublication(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                        )
                        .into());
                    }
                    validate_complete_placement_authoring_routes(
                        &self.placement_authoring_routes,
                        publication,
                        product.window_scope,
                        &product.placements,
                    )?;
                }
                None => {
                    if window.bounds().is_some()
                        || window.root_name().is_some()
                        || window.interaction().is_some()
                        || self
                            .publications
                            .values()
                            .any(|product| product.window_scope == window.window_scope())
                    {
                        return Err(AuthoringError::WindowPublication(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                        )
                        .into());
                    }
                }
            }

            if window.is_retirement_target() {
                let Some(publication) = window.source_publication() else {
                    return Err(AuthoringError::WindowPublication(
                        WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                    )
                    .into());
                };
                let Some(coordinate) = request.targets().iter().copied().find(|coordinate| {
                    coordinate.window() == window.window_scope()
                        && coordinate.publication() == publication
                }) else {
                    return Err(AuthoringError::WindowPublication(
                        WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                    )
                    .into());
                };
                targets.push(coordinate);
            }
        }

        if targets.len() != request.targets().len()
            || request
                .targets()
                .iter()
                .any(|target| !targets.contains(target))
            || self.publications.iter().any(|(publication, product)| {
                !prepared.windows().iter().any(|window| {
                    window.source_publication() == Some(*publication)
                        && window.platform_window() == product.platform_window
                        && window.window_scope() == product.window_scope
                })
            })
        {
            return Err(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch,
            )
            .into());
        }

        for window in prepared
            .windows()
            .iter()
            .filter(|window| window.is_retirement_target())
        {
            let publication = window.source_publication().ok_or({
                AuthoringError::WindowPublication(
                    WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                )
            })?;
            let interaction = window.interaction().ok_or({
                AuthoringError::WindowPublication(
                    WindowPublicationError::ExtensionWindowUiParticipantMismatch,
                )
            })?;
            if interaction.ime_preedit_disposition().is_active() {
                return Err(WindowUiEpochError::ActiveImePreeditRestartRequired {
                    window: window.platform_window(),
                    publication,
                });
            }
        }

        let mut route_releases = Vec::new();
        route_releases
            .try_reserve_exact(targets.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        for coordinate in &targets {
            route_releases.push(PreparedPlacementAuthoringRouteRelease::prepare(
                &self.placement_authoring_routes,
                &self.publications,
                coordinate.window(),
                &[coordinate.publication()],
            )?);
        }

        Ok((targets, route_releases))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::future::Future;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::pin::Pin;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Waker};

    use fret_core::{Point, Px, Size};
    use fret_runtime::census::CodeCarrierKind;
    use fret_runtime::entity::Entity;
    use fret_runtime::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use fret_runtime::extension::{
        ExtensionManifest, ExtensionRegistrar, ExtensionReplacementPolicy, ExtensionScopeTarget,
        ExtensionVersion, LocalContributionKey,
    };
    use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeError, ScopeKey};
    use fret_runtime::subscription::SubscriptionUnregisterError;
    use fret_runtime::{ExtensionRestartReason, RuntimeEntryError, RuntimeRestartReason};
    use slotmap::KeyData;

    use crate::authoring::{ElementNode, ParentElement, pressable};
    use crate::declarative::frame::ElementInstance;
    use crate::element::{ElementKind, PressableProps, TextInputRegionProps, TextProps};
    use crate::window_subscription::{
        SourceActivationError, SourceActivationReceipt, SourceCodec, SourceDecodeError,
        SourceDriverKind, SourceKindId, SourceReceiver, SourceSubmitErrorKind,
        WindowSubscriptionActivation, WindowSubscriptionSource,
    };
    use crate::{ElementRuntime, IntoElement, View, ViewCx};

    use super::*;

    const EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_8a01);
    const CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x3444_8a02);
    const RESOURCE: Resource<u32> = Resource::transient(
        ResourceId::from_u128(0x3444_8a03),
        "tests.extension-window-ui-participant",
        ResourceScopes::APP,
    )
    .provided_by_extension(EXTENSION);

    struct ResourceView;

    struct PreservedView;

    struct RecordingResourceView {
        values: Rc<RefCell<Vec<u32>>>,
    }

    struct RecordingEntityAndResourceView {
        values: Rc<RefCell<Vec<(u32, u32)>>>,
        dependency: Entity<u32>,
    }

    struct SharedEntityDependencyView {
        dependency: Rc<RefCell<Option<Entity<u32>>>>,
    }

    struct ReapingEntityView {
        dependency: Entity<PanickingReapedEntity>,
    }

    struct PlacementFocusResourceView;

    struct PlacementScrollResourceView;

    struct ImePreeditResourceView;

    struct ReconstructionSubscriptionView {
        activations: Rc<Cell<usize>>,
    }

    struct OrderedReconstructionSubscriptionView {
        label: &'static str,
        fail: bool,
        activation_order: Rc<RefCell<Vec<&'static str>>>,
        receivers: Rc<RefCell<Vec<SourceReceiver>>>,
        unregisters: Arc<AtomicUsize>,
    }

    struct PreservedSubscriptionView {
        activation_order: Rc<RefCell<Vec<&'static str>>>,
        receivers: Rc<RefCell<Vec<SourceReceiver>>>,
        unregisters: Arc<AtomicUsize>,
    }

    const RECONSTRUCTION_ADMISSION_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_8a04);

    #[derive(Clone)]
    struct ReconstructionAdmissionSource {
        activations: Rc<Cell<usize>>,
    }

    #[derive(Clone)]
    struct OrderedReconstructionSource {
        label: &'static str,
        fail: bool,
        activation_order: Rc<RefCell<Vec<&'static str>>>,
        receivers: Rc<RefCell<Vec<SourceReceiver>>>,
        unregisters: Arc<AtomicUsize>,
    }

    impl SourceCodec for ReconstructionAdmissionSource {
        type Event = u8;
        const KIND: SourceKindId = RECONSTRUCTION_ADMISSION_SOURCE;
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            payload
                .first()
                .copied()
                .ok_or_else(|| SourceDecodeError::new("expected one reconstruction-admission byte"))
        }
    }

    unsafe impl WindowSubscriptionSource for ReconstructionAdmissionSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            activation: WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            self.activations.set(self.activations.get() + 1);
            let activated = activation
                .into_send()?
                .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
            Ok(activated.finish())
        }
    }

    impl SourceCodec for OrderedReconstructionSource {
        type Event = u8;
        const KIND: SourceKindId = RECONSTRUCTION_ADMISSION_SOURCE;
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            payload
                .first()
                .copied()
                .ok_or_else(|| SourceDecodeError::new("expected one ordered-reconstruction byte"))
        }
    }

    unsafe impl WindowSubscriptionSource for OrderedReconstructionSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from(self.label.as_bytes())
        }

        fn activate(
            self,
            activation: WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            self.activation_order.borrow_mut().push(self.label);
            if self.fail {
                return Err(SourceActivationError::new("ordered reconstruction failure"));
            }
            let unregisters = Arc::clone(&self.unregisters);
            let activated = activation
                .into_send()?
                .submit_unregister(move || async move {
                    unregisters.fetch_add(1, Ordering::SeqCst);
                    Ok::<_, SubscriptionUnregisterError>(())
                })?;
            self.receivers.borrow_mut().push(activated.receiver());
            Ok(activated.finish())
        }
    }

    impl View for ReconstructionSubscriptionView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            cx.subscribe(
                "reconstruction-admission",
                ReconstructionAdmissionSource {
                    activations: Rc::clone(&self.activations),
                },
                |_view, _event, _cx| {},
            );
            Ok(TextProps::new(format!("extension value {value}")))
        }
    }

    impl View for OrderedReconstructionSubscriptionView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            cx.subscribe(
                self.label,
                OrderedReconstructionSource {
                    label: self.label,
                    fail: self.fail,
                    activation_order: Rc::clone(&self.activation_order),
                    receivers: Rc::clone(&self.receivers),
                    unregisters: Arc::clone(&self.unregisters),
                },
                |_view, _event, _cx| {},
            );
            Ok(TextProps::new(format!("extension value {value}")))
        }
    }

    impl View for PreservedSubscriptionView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            cx.subscribe(
                "preserved",
                OrderedReconstructionSource {
                    label: "preserved",
                    fail: false,
                    activation_order: Rc::clone(&self.activation_order),
                    receivers: Rc::clone(&self.receivers),
                    unregisters: Arc::clone(&self.unregisters),
                },
                |_view, _event, _cx| {},
            );
            TextProps::new("preserved")
        }
    }

    #[derive(Default)]
    struct InlineDispatcher;

    unsafe impl Dispatcher for InlineDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {}

        fn exec_capabilities(&self) -> fret_runtime::ExecCapabilities {
            fret_runtime::ExecCapabilities::default()
        }
    }

    #[derive(Default)]
    struct AcceptingReservationSpawner {
        reservations: AtomicUsize,
    }

    unsafe impl FutureSpawner for AcceptingReservationSpawner {
        fn spawn_send(&self, _driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            self.reservations.fetch_add(1, Ordering::SeqCst);
            Ok(unsafe { SendDriverPermit::new(|_driver| {}, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct RetainingReservationState {
        reservations: usize,
        drivers: Vec<SendDriver>,
    }

    #[derive(Default)]
    struct RetainingReservationSpawner {
        state: Arc<Mutex<RetainingReservationState>>,
    }

    impl RetainingReservationSpawner {
        fn reservations(&self) -> usize {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .reservations
        }

        fn driver_count(&self) -> usize {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .drivers
                .len()
        }

        fn poll_drivers(&self) -> Vec<Poll<()>> {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut pending = Vec::new();
            let mut polls = Vec::with_capacity(state.drivers.len());
            let waker = Waker::noop();
            let mut context = Context::from_waker(waker);
            for mut driver in std::mem::take(&mut state.drivers) {
                let poll = Pin::new(&mut driver).poll(&mut context);
                if poll.is_pending() {
                    pending.push(driver);
                }
                polls.push(poll);
            }
            state.drivers = pending;
            polls
        }
    }

    unsafe impl FutureSpawner for RetainingReservationSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .drivers
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.reservations = state
                    .reservations
                    .checked_add(1)
                    .ok_or(FutureSpawnRejectReason::Unavailable)?;
            }
            let submitting = Arc::clone(&self.state);
            let abandoning = Arc::clone(&self.state);
            // SAFETY: both closures serialize through one process-lifetime test state. Submit and
            // abandon each consume exactly one reservation and never reject or panic.
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        let mut state = submitting
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        state.reservations -= 1;
                        state.drivers.push(driver);
                    },
                    move || {
                        let mut state = abandoning
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        state.reservations -= 1;
                    },
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .drivers
                .clear();
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct RejectSecondReservationSpawner {
        reservations: AtomicUsize,
    }

    unsafe impl FutureSpawner for RejectSecondReservationSpawner {
        fn spawn_send(&self, _driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let reservation = self.reservations.fetch_add(1, Ordering::SeqCst);
            if reservation == 1 {
                return Err(FutureSpawnRejectReason::Unavailable);
            }
            Ok(unsafe { SendDriverPermit::new(|_driver| {}, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    struct FieldDropProbe {
        label: &'static str,
        drops: Rc<RefCell<Vec<&'static str>>>,
        panics: bool,
    }

    struct PanickingReapedEntity {
        drops: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Drop for PanickingReapedEntity {
        fn drop(&mut self) {
            self.drops.borrow_mut().push("entity-value");
            panic!("Extension reconstruction owner-reap entity drop panic");
        }
    }

    struct EntityReleaseProbe {
        entity: Option<Entity<PanickingReapedEntity>>,
        drops: Rc<RefCell<Vec<&'static str>>>,
        release_count: Rc<Cell<usize>>,
    }

    impl Drop for EntityReleaseProbe {
        fn drop(&mut self) {
            self.drops.borrow_mut().push("entity-handle");
            self.release_count.set(self.release_count.get() + 1);
            drop(self.entity.take());
        }
    }

    impl Drop for FieldDropProbe {
        fn drop(&mut self) {
            self.drops.borrow_mut().push(self.label);
            if self.panics {
                panic!("isolated Extension Window UI field destructor panic");
            }
        }
    }

    impl View for ResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(TextProps::new(format!("extension value {value}")))
        }
    }

    impl View for PreservedView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            TextProps::new("preserved")
        }
    }

    impl View for RecordingResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            self.values.borrow_mut().push(value);
            Ok(TextProps::new(format!("extension value {value}")))
        }
    }

    impl View for RecordingEntityAndResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let entity = cx.read_entity(&self.dependency, |value| *value)?;
            let resource = cx.read_resource(RESOURCE, |value| *value)?;
            self.values.borrow_mut().push((entity, resource));
            Ok(TextProps::new(format!(
                "entity {entity}, resource {resource}"
            )))
        }
    }

    impl View for SharedEntityDependencyView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let dependency = self.dependency.borrow();
            let value = cx.read_entity(
                dependency
                    .as_ref()
                    .expect("the dependency remains live while the candidate renders"),
                |value| *value,
            )?;
            let resource = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(TextProps::new(format!(
                "entity {value}, resource {resource}"
            )))
        }
    }

    impl View for ReapingEntityView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            cx.read_entity(&self.dependency, |_| ())?;
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(TextProps::new(format!("extension value {value}")))
        }
    }

    impl View for PlacementFocusResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(pressable(PressableProps::default())
                .child(TextProps::new(format!("extension value {value}"))))
        }
    }

    impl View for PlacementScrollResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(
                ElementNode::new(ElementKind::Scroll(crate::element::ScrollProps::default()))
                    .child(TextProps::new(format!("extension value {value}"))),
            )
        }
    }

    impl View for ImePreeditResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(ElementNode::new(ElementKind::TextInputRegion(
                TextInputRegionProps {
                    a11y_value: Some(Arc::from(format!("extension value {value}"))),
                    a11y_text_selection: Some((0, 0)),
                    ..Default::default()
                },
            )))
        }
    }

    #[derive(Default)]
    struct ImeDispatchServices;

    impl fret_core::TextService for ImeDispatchServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: fret_core::TextConstraints,
        ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
            (
                fret_core::TextBlobId::default(),
                fret_core::TextMetrics {
                    size: Size::new(Px(10.0), Px(10.0)),
                    baseline: Px(8.0),
                },
            )
        }

        fn release(&mut self, _blob: fret_core::TextBlobId) {}
    }

    impl fret_core::PathService for ImeDispatchServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            (
                fret_core::PathId::default(),
                fret_core::PathMetrics::default(),
            )
        }

        fn release(&mut self, _path: fret_core::PathId) {}
    }

    impl fret_core::SvgService for ImeDispatchServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            fret_core::SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            false
        }
    }

    impl fret_core::MaterialService for ImeDispatchServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            Err(fret_core::MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            false
        }
    }

    fn extension(version: u16) -> fret_runtime::Extension {
        let mut registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "extension-window-ui-participant",
                ExtensionVersion::new(1, version, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Reset),
        )
        .unwrap();
        registrar
            .provide_resource(
                CONTRIBUTION,
                ExtensionScopeTarget::App,
                RESOURCE,
                u32::from(version) + 1,
            )
            .unwrap();
        registrar.finish()
    }

    fn begin_conditional_replace(
        app: &mut Application,
        extension: fret_runtime::Extension,
    ) -> fret_runtime::ExtensionTransaction {
        try_begin_conditional_replace(app, extension).unwrap()
    }

    fn try_begin_conditional_replace(
        app: &mut Application,
        extension: fret_runtime::Extension,
    ) -> Result<fret_runtime::ExtensionTransaction, Box<fret_runtime::RejectedExtensions>> {
        // SAFETY: these owner-crate tests never unload machine code, retain the exact sibling UI
        // and runtime authority, and consume the token immediately on the issuing Application.
        let authority = unsafe { app.assume_window_ui_reconstruction_test_authority() };
        app.begin_replace_extension_with_window_ui_reconstruction_for_test(authority, extension)
    }

    fn platform_window(raw: u64) -> AppWindowId {
        AppWindowId::from(KeyData::from_ffi(raw))
    }

    fn bounds(width: f32) -> Rect {
        Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(width), Px(180.0)),
        )
    }

    fn bind_window(
        app: &mut Application,
        raw: u64,
        name: &str,
    ) -> (AppWindowId, ScopeId, ScopeKey) {
        let platform = platform_window(raw);
        let key = ScopeKey::from_u128(raw as u128);
        let scope = app.create_window_scope(key, name, None).unwrap();
        app.bind_platform_window(platform, scope).unwrap();
        (platform, scope, key)
    }

    fn focus_text_input_region(windows: &mut WindowUiRuntime, publication: WindowPublicationId) {
        let product = windows
            .publications
            .get_mut(&publication)
            .expect("the text-input publication exists");
        let node = product
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(&record.instance, ElementInstance::TextInputRegion(_)).then_some(node)
            })
            .expect("the publication contains one TextInputRegion");
        product.candidate.tree.set_focus(Some(node));
    }

    fn dispatch_ime_event(
        windows: &mut WindowUiRuntime,
        app: &mut Application,
        window: AppWindowId,
        event: fret_core::ImeEvent,
    ) {
        try_dispatch_ime_event(windows, app, window, event).unwrap();
    }

    fn try_dispatch_ime_event(
        windows: &mut WindowUiRuntime,
        app: &mut Application,
        window: AppWindowId,
        event: fret_core::ImeEvent,
    ) -> Result<(), AuthoringError> {
        let event = fret_core::Event::Ime(event);
        let mut services = ImeDispatchServices;
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows.dispatch_window_event(app, window, &mut services, &event)
        })
    }

    fn ime_preedit_active(windows: &WindowUiRuntime, publication: WindowPublicationId) -> bool {
        windows
            .publications
            .get(&publication)
            .expect("the text-input publication exists")
            .candidate
            .tree
            .ime_preedit_active()
    }

    fn reconstruction_request_fixture(
        raw: u64,
    ) -> (
        Application,
        WindowUiRuntime,
        ExtensionTransaction,
        RetiredWindowUiEpochBatch,
        ExtensionWindowUiReconstructionRequest,
        Entity<ResourceView>,
    ) {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, _, _) = bind_window(&mut app, raw, "reconstruction request window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "reconstruction-root",
                view.clone(),
            )
            .unwrap();
        let candidate = app.new_entity(ResourceView).unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        (app, windows, transaction, retired, request, candidate)
    }

    #[test]
    fn prepare_collects_every_managed_window_without_retiring_any_product() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, affected_key) =
            bind_window(&mut app, 0x3444_8a11, "affected window");
        let (disjoint_window, disjoint_scope, disjoint_key) =
            bind_window(&mut app, 0x3444_8a12, "disjoint window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected_bounds = bounds(320.0);
        let disjoint_bounds = bounds(640.0);
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                affected_bounds,
                "affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                disjoint_bounds,
                "disjoint-root",
                TextProps::new("disjoint"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");

        let batch = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();

        assert_eq!(batch.revision(), revision + 1);
        assert_eq!(batch.departing_extensions(), &[EXTENSION]);
        assert_eq!(batch.retained_extensions(), &[EXTENSION]);
        assert_eq!(batch.windows().len(), 2);
        assert!(batch.windows()[0].scope_key() < batch.windows()[1].scope_key());
        let affected = batch
            .windows()
            .iter()
            .find(|window| window.scope_key() == affected_key)
            .unwrap();
        assert_eq!(affected.platform_window(), affected_window);
        assert_eq!(affected.window_scope(), affected_scope);
        assert_eq!(
            affected.attachment(),
            app.window_attachment_coordinate(affected_scope).unwrap()
        );
        assert_eq!(affected.source_publication(), Some(affected_publication));
        assert!(affected.is_retirement_target());
        assert_eq!(affected.bounds(), Some(affected_bounds));
        assert_eq!(affected.root_name(), Some("affected-root"));
        assert_eq!(
            affected
                .interaction()
                .expect("a current product produces a code-free snapshot")
                .source_publication(),
            affected_publication
        );
        let disjoint = batch
            .windows()
            .iter()
            .find(|window| window.scope_key() == disjoint_key)
            .unwrap();
        assert_eq!(disjoint.platform_window(), disjoint_window);
        assert_eq!(disjoint.window_scope(), disjoint_scope);
        assert_eq!(
            disjoint.attachment(),
            app.window_attachment_coordinate(disjoint_scope).unwrap()
        );
        assert_eq!(disjoint.source_publication(), Some(disjoint_publication));
        assert!(!disjoint.is_retirement_target());
        assert_eq!(disjoint.bounds(), Some(disjoint_bounds));
        assert_eq!(disjoint.root_name(), Some("disjoint-root"));
        assert_eq!(windows.publications.len(), 2);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );

        drop(batch);

        let reason = ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert_eq!(windows.publications.len(), 2);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn retirement_preflight_rejects_snapshot_from_another_source_publication() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8ab1, "snapshot source affected window");
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8ab2, "snapshot source disjoint window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "snapshot-source-affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "snapshot-source-disjoint-root",
                TextProps::new("disjoint"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let mut prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        prepared
            .windows
            .iter_mut()
            .find(|window| window.source_publication() == Some(affected_publication))
            .and_then(|window| window.interaction.as_mut())
            .expect("the affected current product retains one interaction snapshot")
            .replace_source_publication_for_test(disjoint_publication);

        let error = windows
            .preflight_extension_window_ui_retirement(&app, &prepared)
            .unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch
            ))
        ));
        assert_eq!(windows.publications.len(), 2);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        drop(prepared);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn exact_retirement_preserves_code_free_batch_until_reconstruction_request() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, affected_key) =
            bind_window(&mut app, 0x3444_8a41, "retired window");
        let (disjoint_window, disjoint_scope, disjoint_key) =
            bind_window(&mut app, 0x3444_8a42, "preserved window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "retired-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "preserved-root",
                TextProps::new("preserved"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();

        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();

        assert_eq!(windows.publications.len(), 1);
        assert!(!windows.publications.contains_key(&affected_publication));
        assert!(windows.publications.contains_key(&disjoint_publication));
        assert_eq!(app.window_publication_head(affected_scope).unwrap(), None);
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert!(!app.user_dispatch_open());
        let retired_window = retired
            .windows()
            .iter()
            .find(|window| window.scope_key() == affected_key)
            .unwrap();
        assert!(retired_window.is_retirement_target());
        assert_eq!(retired_window.root_name(), Some("retired-root"));
        assert_eq!(
            retired_window
                .interaction()
                .expect("the code-free snapshot survives old product destruction")
                .source_publication(),
            affected_publication
        );
        let preserved_window = retired
            .windows()
            .iter()
            .find(|window| window.scope_key() == disjoint_key)
            .unwrap();
        assert!(!preserved_window.is_retirement_target());
        let managed = windows
            .authority
            .as_ref()
            .unwrap()
            .managed_window_scopes(&app)
            .unwrap();
        assert_eq!(managed.len(), 2);
        assert!(managed.contains(&affected_scope));
        assert!(managed.contains(&disjoint_scope));

        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert_ne!(app.extension_graph_fingerprint(), before_graph);
        assert!(!app.user_dispatch_open());
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        assert_eq!(reconstruction.departing_extensions(), &[EXTENSION]);
        assert_eq!(reconstruction.retained_extensions(), &[EXTENSION]);
        assert_eq!(reconstruction.targets().len(), 1);
        assert_eq!(reconstruction.windows().len(), 2);
        assert_eq!(reconstruction.revision(), app.extension_graph_revision());

        drop(reconstruction);

        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn reconstruction_owns_a_complete_inactive_sibling_until_clean_abort() {
        let mut app = Application::new();
        let epoch = app.code_epoch();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a50,
            "inactive sibling reconstruction window",
        );
        let mut kernel_theme = crate::Theme::default();
        kernel_theme.name = "reconstruction kernel environment".to_owned();
        app.provide_resource(scope, crate::environment::THEME, kernel_theme)
            .unwrap();
        app.provide_resource(
            scope,
            crate::environment::TEXT_FONT_STACK,
            fret_runtime::TextFontStackKey(55),
        )
        .unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let values = Rc::new(RefCell::new(Vec::new()));
        let view = app
            .new_entity(RecordingResourceView {
                values: Rc::clone(&values),
            })
            .unwrap();
        let source = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "inactive-sibling-root",
                view.clone(),
            )
            .unwrap();
        assert_eq!(*values.borrow(), [1]);
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();

        let replacement = reconstruction
            .prepare_next_candidate(&mut app, view.clone())
            .unwrap();

        assert!(!app.user_dispatch_open());
        let environment = reconstruction.candidates[0]
            .product
            .as_ref()
            .unwrap()
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap();
        assert_eq!(environment.scope(), scope);
        assert_eq!(
            environment.theme().name,
            "reconstruction kernel environment"
        );
        assert_eq!(environment.font_stack_key(), 55);
        assert!(
            environment
                .dependencies()
                .iter()
                .all(|dependency| dependency.resolved_slot().is_some())
        );

        assert_ne!(replacement, source);
        assert_eq!(reconstruction.candidate_count(), 1);
        assert_eq!(*values.borrow(), [1, 2]);
        assert!(reconstruction.ui.publications.is_empty());
        assert_eq!(app.window_publication_head(scope).unwrap(), None);
        assert_eq!(
            reconstruction.candidates[0].product.as_ref().unwrap().id,
            replacement
        );
        let candidate_routes = reconstruction.candidates[0]
            .placement_authoring_routes
            .as_ref()
            .expect("an inactive sibling retains every counted placement route");
        assert!(!candidate_routes.is_empty());
        assert!(
            candidate_routes
                .values()
                .all(|route| route.anchor_publication() == replacement)
        );
        assert!(reconstruction.ui.placement_authoring_routes.is_empty());

        reconstruction.abort().unwrap();

        assert!(windows.placement_authoring_routes.is_empty());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        let blockers = app.check_epoch_empty(epoch).unwrap_err();
        assert!(!blockers.blockers().iter().any(|blocker| {
            blocker.kind() == CodeCarrierKind::ExternalRegistration
                && blocker.label().contains(&format!("{replacement:?}"))
        }));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(view);
    }

    #[test]
    fn partial_reconstruction_candidate_set_cannot_enter_precommit_typestate() {
        let mut app = Application::new();
        let epoch = app.code_epoch();
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut roots = Vec::new();
        for (raw, name) in [
            (0x3444_8a57, "partial candidate first window"),
            (0x3444_8a58, "partial candidate second window"),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let view = app.new_entity(ResourceView).unwrap();
            windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    view.clone(),
                )
                .unwrap();
            roots.push((scope, view));
        }

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();

        let replacement = reconstruction
            .prepare_next_candidate(&mut app, roots[0].1.clone())
            .unwrap();

        let error = match reconstruction.finish_candidate_preparation() {
            Ok(_) => panic!("a partial candidate set cannot enter the precommit typestate"),
            Err(error) => error,
        };
        assert!(matches!(
            error,
            WindowUiEpochError::CandidateSetIncomplete {
                prepared: 1,
                expected: 2,
            }
        ));
        assert!(windows.publications.is_empty());
        for (scope, _) in &roots {
            assert_eq!(app.window_publication_head(*scope).unwrap(), None);
        }
        let blockers = app.check_epoch_empty(epoch).unwrap_err();
        assert!(!blockers.blockers().iter().any(|blocker| {
            blocker.kind() == CodeCarrierKind::ExternalRegistration
                && blocker.label().contains(&format!("{replacement:?}"))
        }));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(roots);
    }

    #[test]
    fn complete_reconstruction_candidate_set_enters_precommit_without_publication() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut roots = Vec::new();
        for (raw, name) in [
            (0x3444_8a59, "complete candidate first window"),
            (0x3444_8a5a, "complete candidate second window"),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let view = app.new_entity(ResourceView).unwrap();
            let source = windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    view.clone(),
                )
                .unwrap();
            roots.push((scope, view, source));
        }
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a5b, "complete candidate disjoint window");
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "complete candidate disjoint root",
                TextProps::new("disjoint"),
            )
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let mut replacements = Vec::new();
        for (_, view, _) in &roots {
            replacements.push(
                reconstruction
                    .prepare_next_candidate(&mut app, view.clone())
                    .unwrap(),
            );
        }

        let prepared = reconstruction.finish_candidate_preparation().unwrap();

        assert_eq!(prepared.reconstruction.candidates.len(), 2);
        assert_eq!(prepared.reconstruction.reconstruction.targets().len(), 2);
        assert_eq!(prepared.reconstruction.ui.publications.len(), 1);
        assert!(
            prepared
                .reconstruction
                .ui
                .publications
                .contains_key(&disjoint_publication)
        );
        for ((scope, _, source), replacement) in roots.iter().zip(&replacements) {
            assert_ne!(replacement, source);
            assert_eq!(app.window_publication_head(*scope).unwrap(), None);
        }
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));

        prepared.abort().unwrap();
        assert_eq!(windows.publications.len(), 1);
        assert!(windows.publications.contains_key(&disjoint_publication));
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(roots);
    }

    #[test]
    fn admitted_reconstruction_batch_publishes_all_heads_and_ui_products_together() {
        let spawner = Arc::new(AcceptingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut roots = Vec::new();
        let activations = Rc::new(Cell::new(0));
        for (raw, name) in [
            (0x3444_8a5c, "atomic candidate first window"),
            (0x3444_8a5d, "atomic candidate second window"),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let source_root = app.new_entity(ResourceView).unwrap();
            let source = windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    source_root.clone(),
                )
                .unwrap();
            let candidate_root = app
                .new_entity(ReconstructionSubscriptionView {
                    activations: Rc::clone(&activations),
                })
                .unwrap();
            roots.push((scope, source_root, candidate_root, source));
        }
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a5e, "atomic candidate disjoint window");
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "atomic candidate disjoint root",
                TextProps::new("disjoint"),
            )
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let mut replacements = Vec::new();
        for (_, _, candidate_root, _) in &roots {
            replacements.push(
                reconstruction
                    .prepare_next_candidate(&mut app, candidate_root.clone())
                    .unwrap(),
            );
        }

        let admitted = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap();
        for (scope, _, _, _) in &roots {
            assert_eq!(app.window_publication_head(*scope).unwrap(), None);
        }
        assert_eq!(admitted.prepared.reconstruction.ui.publications.len(), 1);
        assert!(
            admitted
                .prepared
                .reconstruction
                .ui
                .publications
                .contains_key(&disjoint_publication)
        );

        let published = admitted.publish(&app).unwrap();
        assert_eq!(published.publication_ids(), replacements);
        assert_eq!(published.windows().len(), 3);
        assert_eq!(published.reconstruction.ui.publications.len(), 3);
        assert_eq!(spawner.reservations.load(Ordering::SeqCst), 2);
        assert_eq!(activations.get(), 0);
        for ((scope, _, _, source), replacement) in roots.iter().zip(&replacements) {
            assert_ne!(replacement, source);
            assert_eq!(
                app.window_publication_head(*scope).unwrap(),
                Some(*replacement)
            );
            assert!(
                published
                    .reconstruction
                    .ui
                    .publications
                    .contains_key(replacement)
            );
            let product = published
                .reconstruction
                .ui
                .publications
                .get(replacement)
                .expect("the replacement UI product is installed before head visibility");
            validate_complete_placement_authoring_routes(
                &published.reconstruction.ui.placement_authoring_routes,
                *replacement,
                product.window_scope,
                &product.placements,
            )
            .unwrap();
        }
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert!(
            published
                .reconstruction
                .ui
                .publications
                .contains_key(&disjoint_publication)
        );
        let disjoint_product = published
            .reconstruction
            .ui
            .publications
            .get(&disjoint_publication)
            .expect("the preserved disjoint UI product remains installed");
        validate_complete_placement_authoring_routes(
            &published.reconstruction.ui.placement_authoring_routes,
            disjoint_publication,
            disjoint_product.window_scope,
            &disjoint_product.placements,
        )
        .unwrap();
        assert!(!app.user_dispatch_open());
        assert_eq!(app.restart_reason(), None);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));

        drop(published);
        assert_eq!(activations.get(), 0);
        for ((scope, _, _, _), replacement) in roots.iter().zip(&replacements) {
            assert_eq!(
                app.window_publication_head(*scope).unwrap(),
                Some(*replacement)
            );
            assert!(windows.publications.contains_key(replacement));
        }
        assert_eq!(windows.publications.len(), 3);
        assert!(windows.publications.contains_key(&disjoint_publication));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 2,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(roots);
    }

    #[test]
    fn reconstruction_batch_enters_kernel_ready_state_without_producing_proof() {
        let spawner = Arc::new(RetainingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let activation_order = Rc::new(RefCell::new(Vec::new()));
        let receivers = Rc::new(RefCell::new(Vec::new()));
        let unregisters = Arc::new(AtomicUsize::new(0));
        let mut roots = Vec::new();
        for (raw, name, label) in [
            (
                0x3444_8a61,
                "activated reconstruction first window",
                "first",
            ),
            (
                0x3444_8a62,
                "activated reconstruction second window",
                "second",
            ),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let source_root = app.new_entity(ResourceView).unwrap();
            windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    source_root.clone(),
                )
                .unwrap();
            let candidate_root = app
                .new_entity(OrderedReconstructionSubscriptionView {
                    label,
                    fail: false,
                    activation_order: Rc::clone(&activation_order),
                    receivers: Rc::clone(&receivers),
                    unregisters: Arc::clone(&unregisters),
                })
                .unwrap();
            roots.push((scope, source_root, candidate_root));
        }

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let mut replacements = Vec::new();
        for (_, _, candidate_root) in &roots {
            replacements.push(
                reconstruction
                    .prepare_next_candidate(&mut app, candidate_root.clone())
                    .unwrap(),
            );
        }

        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();

        assert_eq!(activated.publication_ids(), replacements);
        assert_eq!(activated.windows().len(), 2);
        assert_eq!(activation_order.borrow().as_slice(), ["first", "second"]);
        assert_eq!(receivers.borrow().len(), 2);
        assert_eq!(spawner.reservations(), 0);
        assert_eq!(spawner.driver_count(), 2);
        assert_eq!(unregisters.load(Ordering::SeqCst), 0);
        assert_eq!(app.restart_reason(), None);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));

        let kernel_ready = activated.finish_kernel_ready_no_proof(&app).unwrap();
        assert_eq!(kernel_ready.publication_ids(), replacements);
        assert_eq!(kernel_ready.windows().len(), 2);
        assert_eq!(app.restart_reason(), None);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));

        drop(kernel_ready);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 2,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        for ((scope, _, _), replacement) in roots.iter().zip(&replacements) {
            assert_eq!(
                app.window_publication_head(*scope).unwrap(),
                Some(*replacement)
            );
            assert!(windows.publications.contains_key(replacement));
        }
        assert!(matches!(
            windows.shutdown(&mut app, &mut ImeDispatchServices),
            Err(AuthoringError::WindowPublication(
                WindowPublicationError::UiWindowRetirementPending { .. }
            ))
        ));
        assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(()); 2]);
        assert_eq!(unregisters.load(Ordering::SeqCst), 2);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        for receiver in receivers.borrow().iter() {
            let payload = Arc::<[u8]>::from([1_u8]);
            let error = receiver.submit(payload.clone()).unwrap_err();
            assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
            assert!(Arc::ptr_eq(&error.into_payload(), &payload));
        }
        drop(roots);
    }

    #[test]
    fn source_activation_revalidates_window_attachment_before_running_source() {
        let spawner = Arc::new(RetainingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let first = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a9b),
                "activation attachment first workspace",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a9c),
                "activation attachment second workspace",
            )
            .unwrap();
        let (window, scope, _) = bind_window(&mut app, 0x3444_8a9d, "activation attachment window");
        app.reattach_window_scope(scope, Some(first)).unwrap();
        let stale = app.window_attachment_coordinate(scope).unwrap();
        app.reattach_window_scope(scope, Some(second)).unwrap();
        app.reattach_window_scope(scope, Some(first)).unwrap();

        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "activation-attachment-source-root",
                source_root.clone(),
            )
            .unwrap();
        let activation_order = Rc::new(RefCell::new(Vec::new()));
        let receivers = Rc::new(RefCell::new(Vec::new()));
        let unregisters = Arc::new(AtomicUsize::new(0));
        let candidate_root = app
            .new_entity(OrderedReconstructionSubscriptionView {
                label: "attachment",
                fail: false,
                activation_order: Rc::clone(&activation_order),
                receivers: Rc::clone(&receivers),
                unregisters: Arc::clone(&unregisters),
            })
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let mut published = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap();
        published.reconstruction.windows[0].attachment = stale;

        let error = match published.activate(&mut app) {
            Ok(_) => panic!("attachment drift must reject source activation before author code"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::Scope(ScopeError::WindowAttachmentChanged {
                    window: changed
                })
            )) if changed == scope
        ));
        assert!(activation_order.borrow().is_empty());
        assert!(receivers.borrow().is_empty());
        assert_eq!(unregisters.load(Ordering::SeqCst), 0);
        assert_eq!(spawner.reservations(), 0);
        assert_eq!(spawner.driver_count(), 0);
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop((source_root, candidate_root));
    }

    #[test]
    fn source_free_reconstruction_activation_does_not_require_execution_ports() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a66,
            "source-free reconstruction activation window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "source-free reconstruction source",
                source_root.clone(),
            )
            .unwrap();
        let candidate_root = app.new_entity(ResourceView).unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();

        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();

        assert_eq!(activated.publication_ids(), [replacement]);
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert_eq!(app.restart_reason(), None);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));

        let kernel_ready = activated.finish_kernel_ready_no_proof(&app).unwrap();
        assert_eq!(kernel_ready.publication_ids(), [replacement]);
        assert_eq!(kernel_ready.windows().len(), 1);
        assert_eq!(app.restart_reason(), None);

        drop(kernel_ready);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(source_root);
        drop(candidate_root);
    }

    #[test]
    fn multi_window_reconstruction_proof_completes_through_production_path() {
        let spawner = Arc::new(RetainingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let activation_order = Rc::new(RefCell::new(Vec::new()));
        let receivers = Rc::new(RefCell::new(Vec::new()));
        let unregisters = Arc::new(AtomicUsize::new(0));
        let mut roots = Vec::new();
        for (raw, name, label) in [
            (0x3444_8a69, "proof completion first window", "first"),
            (0x3444_8a6f, "proof completion second window", "second"),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let source_root = app.new_entity(ResourceView).unwrap();
            windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    source_root.clone(),
                )
                .unwrap();
            let candidate_root = app
                .new_entity(OrderedReconstructionSubscriptionView {
                    label,
                    fail: false,
                    activation_order: Rc::clone(&activation_order),
                    receivers: Rc::clone(&receivers),
                    unregisters: Arc::clone(&unregisters),
                })
                .unwrap();
            roots.push((scope, source_root, candidate_root));
        }
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a70, "proof completion disjoint window");
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "proof completion disjoint root",
                TextProps::new("disjoint"),
            )
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let mut replacements = Vec::new();
        for (_, _, candidate_root) in &roots {
            replacements.push(
                reconstruction
                    .prepare_next_candidate(&mut app, candidate_root.clone())
                    .unwrap(),
            );
        }
        let kernel_ready = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap();

        let awaiting_finalization = kernel_ready
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap();
        assert_eq!(awaiting_finalization.windows().len(), 3);
        let finalization_windows = awaiting_finalization.request.windows();
        assert_eq!(
            finalization_windows
                .iter()
                .filter(|window| window.is_retirement_target())
                .count(),
            2
        );
        assert!(finalization_windows.iter().any(|window| {
            window.window_scope() == disjoint_scope
                && window.source_publication() == Some(disjoint_publication)
                && window.replacement_publication().is_none()
                && !window.is_retirement_target()
        }));
        assert!(replacements.iter().all(|replacement| {
            finalization_windows
                .iter()
                .any(|window| window.replacement_publication() == Some(*replacement))
        }));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert!(!app.user_dispatch_open());
        let commit = awaiting_finalization
            .finalize(&mut app, &mut transaction)
            .unwrap();
        assert_eq!(commit.replaced(), &[EXTENSION]);
        for ((scope, _, _), replacement) in roots.iter().zip(&replacements) {
            assert_eq!(
                app.window_publication_head(*scope).unwrap(),
                Some(*replacement)
            );
            assert!(windows.publications.contains_key(replacement));
        }
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert!(windows.publications.contains_key(&disjoint_publication));
        assert!(app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
        assert_eq!(activation_order.borrow().as_slice(), ["first", "second"]);
        assert_eq!(spawner.driver_count(), 2);
        assert_eq!(unregisters.load(Ordering::SeqCst), 0);
        assert!(matches!(
            windows.shutdown(&mut app, &mut ImeDispatchServices),
            Err(AuthoringError::WindowPublication(
                WindowPublicationError::UiWindowRetirementPending { .. }
            ))
        ));
        assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(()); 2]);
        assert_eq!(unregisters.load(Ordering::SeqCst), 2);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        assert_eq!(unregisters.load(Ordering::SeqCst), 2);
        drop(roots);
    }

    #[test]
    fn dropping_post_ack_finalization_handoff_keeps_transaction_closed() {
        let (mut app, mut windows, mut transaction, retired, request, candidate_root) =
            reconstruction_request_fixture(0x3444_8a73);
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let awaiting_finalization = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap()
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap();

        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        drop(awaiting_finalization);

        assert!(!app.user_dispatch_open());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert!(windows.publications.contains_key(&replacement));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(candidate_root);
    }

    #[test]
    fn post_ack_entity_release_fails_finalization_after_pin_reap() {
        let (mut app, mut windows, mut transaction, retired, request, candidate_root) =
            reconstruction_request_fixture(0x3444_8a74);
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let awaiting_finalization = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap()
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap();
        drop(candidate_root);

        let error = awaiting_finalization
            .finalize(&mut app, &mut transaction)
            .unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert!(!app.user_dispatch_open());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn post_ack_ui_drift_fails_finalization_before_commit() {
        let (mut app, mut windows, mut transaction, retired, request, candidate_root) =
            reconstruction_request_fixture(0x3444_8a75);
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let awaiting_finalization = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap()
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap();
        let original_window = awaiting_finalization
            .reconstruction
            .ui
            .publications
            .get(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window;
        awaiting_finalization
            .reconstruction
            .ui
            .publications
            .get_mut(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window = platform_window(0x3444_8aff);

        let error = awaiting_finalization
            .finalize(&mut app, &mut transaction)
            .unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        windows
            .publications
            .get_mut(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window = original_window;
        assert!(!app.user_dispatch_open());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(candidate_root);
    }

    #[test]
    fn post_ack_preserved_entity_release_fails_atomic_finalization() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, _, _) =
            bind_window(&mut app, 0x3444_8a76, "preserved pin affected window");
        let (preserved_window, _, _) =
            bind_window(&mut app, 0x3444_8a77, "preserved pin disjoint window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "preserved pin affected root",
                affected_root.clone(),
            )
            .unwrap();
        let preserved_root = app.new_entity(PreservedView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                preserved_window,
                bounds(320.0),
                "preserved pin disjoint root",
                preserved_root.clone(),
            )
            .unwrap();
        let candidate_root = app.new_entity(ResourceView).unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let awaiting_finalization = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap()
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap();
        drop(preserved_root);

        let error = awaiting_finalization
            .finalize(&mut app, &mut transaction)
            .unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert!(!app.user_dispatch_open());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop((affected_root, candidate_root));
    }

    #[test]
    fn post_ack_preserved_source_remains_live_through_atomic_finalization() {
        let spawner = Arc::new(RetainingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a78, "preserved source affected window");
        let (preserved_window, preserved_scope, _) =
            bind_window(&mut app, 0x3444_8a79, "preserved source disjoint window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "preserved source affected root",
                affected_root.clone(),
            )
            .unwrap();
        let activation_order = Rc::new(RefCell::new(Vec::new()));
        let receivers = Rc::new(RefCell::new(Vec::new()));
        let unregisters = Arc::new(AtomicUsize::new(0));
        let preserved_root = app
            .new_entity(PreservedSubscriptionView {
                activation_order: Rc::clone(&activation_order),
                receivers: Rc::clone(&receivers),
                unregisters: Arc::clone(&unregisters),
            })
            .unwrap();
        let preserved_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                preserved_window,
                bounds(320.0),
                "preserved source disjoint root",
                preserved_root.clone(),
            )
            .unwrap();
        assert_eq!(activation_order.borrow().as_slice(), ["preserved"]);
        assert_eq!(spawner.driver_count(), 1);
        let candidate_root = app.new_entity(ResourceView).unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let awaiting_finalization = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap()
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap();
        let commit = awaiting_finalization
            .finalize(&mut app, &mut transaction)
            .unwrap();

        assert_eq!(commit.replaced(), &[EXTENSION]);
        assert!(app.user_dispatch_open());
        assert_eq!(app.extension_restart_reason(), None);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(replacement)
        );
        assert_eq!(
            app.window_publication_head(preserved_scope).unwrap(),
            Some(preserved_publication)
        );
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(unregisters.load(Ordering::SeqCst), 0);
        assert!(matches!(
            windows.shutdown(&mut app, &mut ImeDispatchServices),
            Err(AuthoringError::WindowPublication(
                WindowPublicationError::UiWindowRetirementPending { .. }
            ))
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert_eq!(unregisters.load(Ordering::SeqCst), 1);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop((affected_root, preserved_root, candidate_root, receivers));
    }

    #[test]
    fn acknowledgement_time_ui_drift_uses_kernel_ready_recovery_classification() {
        let (mut app, mut windows, mut transaction, retired, request, candidate_root) =
            reconstruction_request_fixture(0x3444_8a72);
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let scope = reconstruction.windows()[0].window_scope();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let kernel_ready = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap();
        let original_window = kernel_ready
            .reconstruction
            .ui
            .publications
            .get(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window;
        kernel_ready
            .reconstruction
            .ui
            .publications
            .get_mut(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window = platform_window(0x3444_8afe);

        let error = kernel_ready
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        windows
            .publications
            .get_mut(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window = original_window;
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn reconstruction_proof_revalidates_entity_liveness_before_acknowledgement() {
        let (mut app, mut windows, mut transaction, retired, request, candidate_root) =
            reconstruction_request_fixture(0x3444_8a6e);
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let scope = reconstruction.windows()[0].window_scope();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let kernel_ready = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap()
            .finish_kernel_ready_no_proof(&app)
            .unwrap();
        drop(candidate_root);

        let error = kernel_ready
            .complete_reconstruction(&mut app, &mut transaction)
            .unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn kernel_ready_no_proof_requires_replacement_entity_liveness_at_checkpoint() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a6a,
            "kernel-ready independent entity liveness window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "kernel-ready independent entity liveness source",
                source_root.clone(),
            )
            .unwrap();
        let candidate_root = app.new_entity(ResourceView).unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();
        drop(candidate_root);

        let error = match activated.finish_kernel_ready_no_proof(&app) {
            Ok(_) => panic!("render pins cannot stand in for an independently live replacement"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(source_root);
    }

    #[test]
    fn kernel_ready_no_proof_requires_entity_dependency_liveness_at_checkpoint() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a6b,
            "kernel-ready entity dependency liveness window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "kernel-ready entity dependency liveness source",
                source_root.clone(),
            )
            .unwrap();
        let dependency = Rc::new(RefCell::new(Some(app.new_entity(41_u32).unwrap())));
        let candidate_root = app
            .new_entity(SharedEntityDependencyView {
                dependency: Rc::clone(&dependency),
            })
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();
        drop(
            dependency
                .borrow_mut()
                .take()
                .expect("the dependency has one independent lease"),
        );

        let error = match activated.finish_kernel_ready_no_proof(&app) {
            Ok(_) => panic!("render pins cannot stand in for a live Entity dependency"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert_eq!(candidate_root.revision(&app).unwrap(), 0);
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(source_root);
        drop(candidate_root);
    }

    #[test]
    fn kernel_ready_no_proof_accepts_primitive_only_replacement_membership() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a6c,
            "kernel-ready primitive-only replacement window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "kernel-ready primitive-only replacement source",
                source_root.clone(),
            )
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(
                &mut app,
                TextProps::new("kernel-ready primitive-only replacement"),
            )
            .unwrap();
        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();

        let kernel_ready = activated.finish_kernel_ready_no_proof(&app).unwrap();

        assert_eq!(kernel_ready.publication_ids(), [replacement]);
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert_eq!(app.restart_reason(), None);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        drop(kernel_ready);
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(source_root);
    }

    #[test]
    fn kernel_ready_no_proof_rejects_ui_product_drift_without_consuming_target() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a67,
            "kernel-ready UI product drift window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "kernel-ready UI product drift source",
                source_root.clone(),
            )
            .unwrap();
        let candidate_root = app.new_entity(ResourceView).unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();

        activated
            .reconstruction
            .ui
            .publications
            .get_mut(&replacement)
            .expect("the replacement UI product remains installed")
            .platform_window = platform_window(0x3444_8aff);
        let error = match activated.finish_kernel_ready_no_proof(&app) {
            Ok(_) => panic!("drifted UI products cannot become kernel-ready"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        windows
            .publications
            .get_mut(&replacement)
            .expect("the committed replacement UI product remains installed")
            .platform_window = window;
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(source_root);
        drop(candidate_root);
    }

    #[test]
    fn kernel_ready_no_proof_rejects_owner_reap_fault_after_releasing_pins() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a68,
            "kernel-ready owner-reap fault window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "kernel-ready owner-reap fault source",
                source_root.clone(),
            )
            .unwrap();
        let dependency = app
            .new_entity(PanickingReapedEntity {
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let dependency_origin = app.entity_origin(dependency.id()).unwrap();
        let candidate_root = app
            .new_entity(ReapingEntityView {
                dependency: dependency.clone(),
            })
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();
        drop(candidate_root);
        drop(dependency);

        let error = match activated.finish_kernel_ready_no_proof(&app) {
            Ok(_) => panic!("an owner-reap fault cannot produce kernel-ready state"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert_eq!(*drops.borrow(), ["entity-value"]);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: dependency_origin.owner(),
            })
        );
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(transaction);
        drop(source_root);
        drop(windows);
        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(shutdown.is_ok());
    }

    #[test]
    fn kernel_ready_no_proof_revalidates_active_source_owner_after_pin_reap() {
        let spawner = Arc::new(RetainingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) =
            bind_window(&mut app, 0x3444_8a69, "kernel-ready source owner window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "kernel-ready source owner source",
                source_root.clone(),
            )
            .unwrap();
        let activation_order = Rc::new(RefCell::new(Vec::new()));
        let receivers = Rc::new(RefCell::new(Vec::new()));
        let unregisters = Arc::new(AtomicUsize::new(0));
        let candidate_root = app
            .new_entity(OrderedReconstructionSubscriptionView {
                label: "owner-closing",
                fail: false,
                activation_order: Rc::clone(&activation_order),
                receivers: Rc::clone(&receivers),
                unregisters: Arc::clone(&unregisters),
            })
            .unwrap();

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, candidate_root.clone())
            .unwrap();
        let activated = reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
            .unwrap();
        assert_eq!(activation_order.borrow().as_slice(), ["owner-closing"]);
        assert_eq!(spawner.driver_count(), 1);
        drop(candidate_root);

        let error = match activated.finish_kernel_ready_no_proof(&app) {
            Ok(_) => panic!("a closing active-source owner cannot become kernel-ready"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::KernelReadyRestartRequired { publication }
                if publication == replacement
        ));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(replacement)
        );
        assert!(windows.publications.contains_key(&replacement));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(spawner.poll_drivers(), [Poll::Ready(())]);
        assert_eq!(unregisters.load(Ordering::SeqCst), 1);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        for receiver in receivers.borrow().iter() {
            let payload = Arc::<[u8]>::from([1_u8]);
            let error = receiver.submit(payload.clone()).unwrap_err();
            assert_eq!(error.kind(), SourceSubmitErrorKind::Closed);
            assert!(Arc::ptr_eq(&error.into_payload(), &payload));
        }
        drop(source_root);
    }

    #[test]
    fn middle_reconstruction_activation_failure_cancels_started_source_and_aborts_tail() {
        let spawner = Arc::new(RetainingReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let activation_order = Rc::new(RefCell::new(Vec::new()));
        let receivers = Rc::new(RefCell::new(Vec::new()));
        let unregisters = Arc::new(AtomicUsize::new(0));
        let mut roots = Vec::new();
        for (raw, name, label, fail) in [
            (
                0x3444_8a63,
                "failed reconstruction first window",
                "first",
                false,
            ),
            (
                0x3444_8a64,
                "failed reconstruction second window",
                "second",
                true,
            ),
            (
                0x3444_8a65,
                "failed reconstruction third window",
                "third",
                false,
            ),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let source_root = app.new_entity(ResourceView).unwrap();
            windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    source_root.clone(),
                )
                .unwrap();
            let candidate_root = app
                .new_entity(OrderedReconstructionSubscriptionView {
                    label,
                    fail,
                    activation_order: Rc::clone(&activation_order),
                    receivers: Rc::clone(&receivers),
                    unregisters: Arc::clone(&unregisters),
                })
                .unwrap();
            roots.push((scope, source_root, candidate_root));
        }

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("all Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let mut replacements = Vec::new();
        for (_, _, candidate_root) in &roots {
            replacements.push(
                reconstruction
                    .prepare_next_candidate(&mut app, candidate_root.clone())
                    .unwrap(),
            );
        }

        let error = match reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
            .unwrap()
            .publish(&app)
            .unwrap()
            .activate(&mut app)
        {
            Ok(_) => panic!("the middle source must fail the committed activation batch"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::SourceActivationRestartRequired { publication }
                if publication == replacements[1]
        ));
        assert_eq!(activation_order.borrow().as_slice(), ["first", "second"]);
        assert_eq!(receivers.borrow().len(), 1);
        assert_eq!(spawner.reservations(), 0);
        assert_eq!(spawner.driver_count(), 1);
        assert_eq!(unregisters.load(Ordering::SeqCst), 0);
        let receiver = receivers.borrow()[0].clone();
        let payload = Arc::<[u8]>::from([1_u8]);
        let submit_error = receiver.submit(payload.clone()).unwrap_err();
        assert_eq!(submit_error.kind(), SourceSubmitErrorKind::Closed);
        assert!(Arc::ptr_eq(&submit_error.into_payload(), &payload));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPlacementWorkFailed)
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        for ((scope, _, _), replacement) in roots.iter().zip(&replacements) {
            assert_eq!(
                app.window_publication_head(*scope).unwrap(),
                Some(*replacement)
            );
            assert!(windows.publications.contains_key(replacement));
        }
        assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
        assert_eq!(unregisters.load(Ordering::SeqCst), 1);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(roots);
    }

    #[test]
    fn reconstruction_batch_reserves_every_source_before_any_activation_or_publication() {
        let spawner = Arc::new(RejectSecondReservationSpawner::default());
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            spawner.clone(),
        );
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut roots = Vec::new();
        let activations = Rc::new(Cell::new(0));
        for (raw, name) in [
            (0x3444_8a5f, "source admission first window"),
            (0x3444_8a60, "source admission second window"),
        ] {
            let (window, scope, _) = bind_window(&mut app, raw, name);
            let source_root = app.new_entity(ResourceView).unwrap();
            windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(320.0),
                    name,
                    source_root.clone(),
                )
                .unwrap();
            let candidate_root = app
                .new_entity(ReconstructionSubscriptionView {
                    activations: Rc::clone(&activations),
                })
                .unwrap();
            roots.push((scope, source_root, candidate_root));
        }

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        for (_, _, candidate_root) in &roots {
            reconstruction
                .prepare_next_candidate(&mut app, candidate_root.clone())
                .unwrap();
        }

        let error = match reconstruction
            .finish_candidate_preparation()
            .unwrap()
            .admit(&app)
        {
            Ok(_) => panic!("a rejected batch permit must fail before publication"),
            Err(error) => error,
        };
        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::Subscription(
                    fret_runtime::subscription::SubscriptionError::ExecutionRejected {
                        reason: FutureSpawnRejectReason::Unavailable,
                    }
                )
            ))
        ));
        assert_eq!(spawner.reservations.load(Ordering::SeqCst), 2);
        assert_eq!(activations.get(), 0);
        assert!(windows.publications.is_empty());
        for (scope, _, _) in &roots {
            assert_eq!(app.window_publication_head(*scope).unwrap(), None);
        }
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 2,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(roots);
    }

    #[test]
    fn reconstruction_owner_render_can_read_an_admitted_entity_dependency() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, _scope, _) = bind_window(
            &mut app,
            0x3444_8a54,
            "inactive sibling entity dependency window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let dependency = app.new_entity(41_u32).unwrap();
        let values = Rc::new(RefCell::new(Vec::new()));
        let view = app
            .new_entity(RecordingEntityAndResourceView {
                values: Rc::clone(&values),
                dependency,
            })
            .unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "inactive-sibling-entity-root",
                view.clone(),
            )
            .unwrap();
        assert_eq!(*values.borrow(), [(41, 1)]);

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();

        reconstruction
            .prepare_next_candidate(&mut app, view.clone())
            .unwrap();

        assert_eq!(*values.borrow(), [(41, 1), (41, 2)]);
        reconstruction.abort().unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(view);
    }

    #[test]
    fn reconstruction_rebases_view_placement_focus_without_reusing_retired_placement() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) =
            bind_window(&mut app, 0x3444_8a55, "replacement placement focus window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(PlacementFocusResourceView).unwrap();
        let source = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "replacement-placement-root",
                view.clone(),
            )
            .unwrap();
        let (source_entity, source_placement, focused_element) = {
            let product = windows.publications.get_mut(&source).unwrap();
            let binding = product
                .placements
                .values()
                .next()
                .expect("the source View owns one placement");
            let (node, element) = product
                .candidate
                .frame
                .instances
                .iter()
                .find_map(|(node, record)| {
                    matches!(&record.instance, ElementInstance::Pressable(_))
                        .then_some((node, record.element))
                })
                .expect("the source View contains one focusable Pressable");
            product.candidate.tree.set_focus(Some(node));
            (binding.entity, binding.placement, element)
        };
        assert_eq!(source_entity, view.id());

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();

        reconstruction
            .prepare_next_candidate(&mut app, view.clone())
            .unwrap();

        let product = reconstruction.candidates[0].product.as_ref().unwrap();
        let replacement_binding = product
            .placements
            .values()
            .next()
            .expect("the replacement View owns one placement");
        assert_eq!(replacement_binding.entity, source_entity);
        assert_ne!(replacement_binding.placement, source_placement);
        let focused = product
            .candidate
            .tree
            .focus()
            .expect("the exact replacement occurrence must restore focus");
        let record = product.candidate.frame.instances.get(focused).unwrap();
        assert!(matches!(&record.instance, ElementInstance::Pressable(_)));
        assert_eq!(record.element, focused_element);
        assert!(reconstruction.ui.publications.is_empty());
        assert_eq!(app.window_publication_head(scope).unwrap(), None);

        reconstruction.abort().unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(view);
    }

    #[test]
    fn reconstruction_rebases_publication_owned_scroll_to_the_fresh_view_placement() {
        use crate::declarative::frame::ScrollHandleBindingRole;

        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) =
            bind_window(&mut app, 0x3444_8a5b, "replacement placement scroll window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(PlacementScrollResourceView).unwrap();
        let source = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "replacement-placement-scroll-root",
                view.clone(),
            )
            .unwrap();
        let (source_placement, source_handle) = {
            let product = windows.publications.get(&source).unwrap();
            let placement = product
                .placements
                .values()
                .next()
                .expect("the source View owns one placement")
                .placement;
            let binding = product
                .scroll_bindings
                .iter()
                .find(|binding| {
                    matches!(
                        binding.role,
                        ScrollHandleBindingRole::PublicationOwnedScroll { .. }
                    )
                })
                .expect("the source View contains one publication-owned Scroll");
            let handle = product
                ._element_state
                .scroll_handle(binding.element)
                .expect("the source Scroll has one publication-local state slot")
                .clone();
            (placement, handle)
        };
        source_handle.set_offset(Point::new(Px(0.0), Px(72.0)));

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();

        reconstruction
            .prepare_next_candidate(&mut app, view.clone())
            .unwrap();

        let product = reconstruction.candidates[0].product.as_ref().unwrap();
        let replacement_placement = product
            .placements
            .values()
            .next()
            .expect("the replacement View owns one placement")
            .placement;
        assert_ne!(replacement_placement, source_placement);
        let binding = product
            .scroll_bindings
            .iter()
            .find(|binding| {
                matches!(
                    binding.role,
                    ScrollHandleBindingRole::PublicationOwnedScroll { .. }
                )
            })
            .expect("the replacement View contains one publication-owned Scroll");
        let replacement_handle = product
            ._element_state
            .scroll_handle(binding.element)
            .expect("the replacement Scroll has one publication-local state slot");
        assert_ne!(
            replacement_handle.binding_key(),
            source_handle.binding_key()
        );
        assert_eq!(replacement_handle.offset(), Point::new(Px(0.0), Px(72.0)));
        assert!(reconstruction.ui.publications.is_empty());
        assert_eq!(app.window_publication_head(scope).unwrap(), None);

        reconstruction.abort().unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(view);
    }

    #[test]
    fn reconstruction_does_not_rebase_view_placement_across_entity_identity_change() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(
            &mut app,
            0x3444_8a56,
            "replacement placement entity mismatch window",
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let source_view = app.new_entity(PlacementFocusResourceView).unwrap();
        let replacement_view = app.new_entity(PlacementFocusResourceView).unwrap();
        let source = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "replacement-placement-entity-mismatch-root",
                source_view.clone(),
            )
            .unwrap();
        let source_placement = {
            let product = windows.publications.get_mut(&source).unwrap();
            let placement = product
                .placements
                .values()
                .next()
                .expect("the source View owns one placement")
                .placement;
            let node = product
                .candidate
                .frame
                .instances
                .iter()
                .find_map(|(node, record)| {
                    matches!(&record.instance, ElementInstance::Pressable(_)).then_some(node)
                })
                .expect("the source View contains one focusable Pressable");
            product.candidate.tree.set_focus(Some(node));
            placement
        };

        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();

        reconstruction
            .prepare_next_candidate(&mut app, replacement_view.clone())
            .unwrap();

        let product = reconstruction.candidates[0].product.as_ref().unwrap();
        let replacement_binding = product
            .placements
            .values()
            .next()
            .expect("the replacement View owns one placement");
        assert_eq!(replacement_binding.entity, replacement_view.id());
        assert_ne!(replacement_binding.entity, source_view.id());
        assert_ne!(replacement_binding.placement, source_placement);
        assert_eq!(product.candidate.tree.focus(), None);
        assert!(reconstruction.ui.publications.is_empty());
        assert_eq!(app.window_publication_head(scope).unwrap(), None);

        reconstruction.abort().unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
        drop(source_view);
        drop(replacement_view);
    }

    #[test]
    fn inactive_sibling_cleanup_preserves_later_precise_fault_and_finishes_the_batch() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let epoch = app.code_epoch();
        let _ = app.install_extension(extension(0)).unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mut roots = Vec::new();
        for (raw, name, width) in [
            (0x3444_8a51, "first inactive sibling", 320.0),
            (0x3444_8a52, "second inactive sibling", 480.0),
            (0x3444_8a53, "third inactive sibling", 640.0),
        ] {
            let (window, scope, key) = bind_window(&mut app, raw, name);
            let view = app.new_entity(ResourceView).unwrap();
            let publication = windows
                .publish_window(
                    &mut app,
                    &mut ImeDispatchServices,
                    window,
                    bounds(width),
                    name,
                    view.clone(),
                )
                .unwrap();
            roots.push((scope, key, view, publication));
        }
        assert!(roots.windows(2).all(|pair| pair[0].1 < pair[1].1));
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("all Resource-backed products must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let mut replacements = Vec::new();
        for (_, _, view, _) in &roots {
            replacements.push(
                reconstruction
                    .prepare_next_candidate(&mut app, view.clone())
                    .unwrap(),
            );
        }
        assert_eq!(reconstruction.candidate_count(), 3);
        assert!(reconstruction.ui.publications.is_empty());

        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        for (index, (label, panics)) in [(1, ("second", true)), (2, ("third", false))] {
            reconstruction.candidates[index]
                .product
                .as_mut()
                .unwrap()
                ._element_state
                .with_state_mut(
                    crate::GlobalElementId(0x3444_8a60 + index as u64),
                    kind,
                    || FieldDropProbe {
                        label,
                        drops: Rc::clone(&drops),
                        panics,
                    },
                    |_| {},
                );
        }

        let error = reconstruction.abort().unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::CandidateCleanupRestartRequired { publication }
                if publication == replacements[1]
        ));
        assert_eq!(*drops.borrow(), ["second", "third"]);
        assert!(windows.publications.is_empty());
        for (scope, _, _, _) in &roots {
            assert_eq!(app.window_publication_head(*scope).unwrap(), None);
        }
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: roots[1].0,
                publication: replacements[1],
            })
        );
        let blockers = app.check_epoch_empty(epoch).unwrap_err();
        for (index, replacement) in replacements.iter().enumerate() {
            let retained = blockers.blockers().iter().any(|blocker| {
                blocker.kind() == CodeCarrierKind::ExternalRegistration
                    && blocker.label().contains(&format!("{replacement:?}"))
            });
            assert_eq!(retained, index == 1);
        }
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(transaction);
        drop(roots);
        drop(windows);
        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(
            shutdown.is_ok(),
            "runtime shutdown must isolate the poisoned inactive sibling after restart"
        );
    }

    #[test]
    fn reconstruction_error_reaps_sibling_released_entity_before_generic_failure() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let release_count = Rc::new(Cell::new(0));
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, _, _) = bind_window(&mut app, 0x3444_8a54, "reconstruction owner-reap window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let published_root = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "reconstruction owner-reap root",
                published_root.clone(),
            )
            .unwrap();
        let root = app.new_entity(ResourceView).unwrap();
        let released = app
            .new_entity(PanickingReapedEntity {
                drops: Rc::clone(&drops),
            })
            .unwrap();
        let released_origin = app.entity_origin(released.id()).unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let replacement = reconstruction
            .prepare_next_candidate(&mut app, root.clone())
            .unwrap();
        let kind = app.legacy_element_state_kind_id::<EntityReleaseProbe>();
        reconstruction.candidates[0]
            .product
            .as_mut()
            .unwrap()
            ._element_state
            .with_state_mut(
                crate::GlobalElementId(0x3444_8a64),
                kind,
                || EntityReleaseProbe {
                    entity: Some(released),
                    drops: Rc::clone(&drops),
                    release_count: Rc::clone(&release_count),
                },
                |_| {},
            );

        let error = reconstruction.abort().unwrap_err();

        assert!(matches!(
            error,
            WindowUiEpochError::CandidateCleanupRestartRequired { publication }
                if publication == replacement
        ));
        assert_eq!(release_count.get(), 1);
        assert_eq!(*drops.borrow(), ["entity-handle", "entity-value"]);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::AsyncWorkAccounting {
                owner: released_origin.owner(),
            })
        );
        assert!(windows.publications.is_empty());
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(transaction);
        drop(root);
        drop(windows);
        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(shutdown.is_ok());
    }

    #[test]
    fn dropping_retired_batch_before_graph_apply_fails_reconstruction_closed() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(&mut app, 0x3444_8a49, "abandoned retired window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(ResourceView).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "abandoned-root",
                view.clone(),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();

        drop(retired);

        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiReconstructionIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert_eq!(app.window_publication_head(scope).unwrap(), None);
        assert!(!windows.publications.contains_key(&publication));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn reconstruction_batch_rejects_a_foreign_runtime_request() {
        let (
            mut first,
            mut first_windows,
            mut first_transaction,
            first_retired,
            first_request,
            _first_candidate,
        ) = reconstruction_request_fixture(0x3444_8a4a);
        let (
            mut second,
            mut second_windows,
            mut second_transaction,
            second_retired,
            second_request,
            _second_candidate,
        ) = reconstruction_request_fixture(0x3444_8a4b);

        let error =
            match first_retired.begin_reconstruction(&mut first_windows, &first, second_request) {
                Ok(_) => panic!("a foreign reconstruction request must not bind the retired batch"),
                Err(error) => error,
            };

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch
            ))
        ));
        let reason = ExtensionRestartReason::WindowUiReconstructionIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(first.extension_restart_reason(), Some(reason.clone()));
        assert_eq!(second.extension_restart_reason(), Some(reason));
        drop(first_request);
        drop(second_retired);
        assert!(matches!(
            first.poll_extension_transaction(&mut first_transaction),
            Poll::Ready(Err(_))
        ));
        assert!(matches!(
            second.poll_extension_transaction(&mut second_transaction),
            Poll::Ready(Err(_))
        ));
        first_windows
            .shutdown(&mut first, &mut ImeDispatchServices)
            .unwrap();
        second_windows
            .shutdown(&mut second, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn destructive_retirement_revalidates_every_window_before_first_mutation() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a43, "revalidated affected window");
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a44, "revalidated preserved window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "preserved-root",
                TextProps::new("preserved"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let held = windows
            .publications
            .remove(&disjoint_publication)
            .expect("the preserved product exists before injected drift");

        let error = match windows.retire_extension_window_ui_batch(
            &mut app,
            &mut ImeDispatchServices,
            &mut transaction,
            prepared,
        ) {
            Ok(_) => panic!("Window drift must fail before destructive retirement"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::MissingWindowPublication {
                publication
            }) if publication == disjoint_publication
        ));
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert!(windows.publications.contains_key(&affected_publication));
        windows.publications.insert(disjoint_publication, held);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn retirement_rejects_target_window_attachment_aba_before_mutation() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let first = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a90),
                "target attachment first workspace",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a91),
                "target attachment second workspace",
            )
            .unwrap();
        let (window, scope, _) = bind_window(&mut app, 0x3444_8a92, "target attachment window");
        app.reattach_window_scope(scope, Some(first)).unwrap();
        let stale = app.window_attachment_coordinate(scope).unwrap();
        app.reattach_window_scope(scope, Some(second)).unwrap();
        app.reattach_window_scope(scope, Some(first)).unwrap();
        let current = app.window_attachment_coordinate(scope).unwrap();
        assert_eq!(current.window(), stale.window());
        assert_eq!(current.window_key(), stale.window_key());
        assert_eq!(current.workspace(), stale.workspace());
        assert_eq!(current.workspace_key(), stale.workspace_key());
        assert_eq!(current.resolution_stamp(), stale.resolution_stamp() + 2);

        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(ResourceView).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "target-attachment-root",
                view.clone(),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let mut prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let target = prepared
            .windows
            .iter_mut()
            .find(|descriptor| descriptor.window_scope() == scope)
            .expect("the target Window is present in the complete participant batch");
        assert!(target.is_retirement_target());
        assert_eq!(target.attachment(), current);
        target.attachment = stale;

        let error = match windows.retire_extension_window_ui_batch(
            &mut app,
            &mut ImeDispatchServices,
            &mut transaction,
            prepared,
        ) {
            Ok(_) => panic!("attachment ABA must fail before destructive retirement"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::Scope(ScopeError::WindowAttachmentChanged {
                    window: changed
                })
            )) if changed == scope
        ));
        assert_eq!(app.window_workspace(scope).unwrap(), Some(first));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(publication)
        );
        assert!(windows.publications.contains_key(&publication));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn retirement_rejects_preserved_window_attachment_aba_before_target_mutation() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let first = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a93),
                "preserved attachment first workspace",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a94),
                "preserved attachment second workspace",
            )
            .unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a95, "attachment affected window");
        let (preserved_window, preserved_scope, _) =
            bind_window(&mut app, 0x3444_8a96, "attachment preserved window");
        app.reattach_window_scope(preserved_scope, Some(first))
            .unwrap();
        let stale = app.window_attachment_coordinate(preserved_scope).unwrap();
        app.reattach_window_scope(preserved_scope, Some(second))
            .unwrap();
        app.reattach_window_scope(preserved_scope, Some(first))
            .unwrap();
        let current = app.window_attachment_coordinate(preserved_scope).unwrap();

        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "attachment-affected-root",
                affected.clone(),
            )
            .unwrap();
        let preserved_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                preserved_window,
                bounds(640.0),
                "attachment-preserved-root",
                TextProps::new("preserved"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let mut prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let preserved = prepared
            .windows
            .iter_mut()
            .find(|descriptor| descriptor.window_scope() == preserved_scope)
            .expect("the preserved Window is present in the complete participant batch");
        assert!(!preserved.is_retirement_target());
        assert_eq!(preserved.attachment(), current);
        preserved.attachment = stale;

        let error = match windows.retire_extension_window_ui_batch(
            &mut app,
            &mut ImeDispatchServices,
            &mut transaction,
            prepared,
        ) {
            Ok(_) => panic!("preserved attachment ABA must fail before target retirement"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::Scope(ScopeError::WindowAttachmentChanged {
                    window: changed
                })
            )) if changed == preserved_scope
        ));
        assert_eq!(app.window_workspace(preserved_scope).unwrap(), Some(first));
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(preserved_scope).unwrap(),
            Some(preserved_publication)
        );
        assert!(windows.publications.contains_key(&affected_publication));
        assert!(windows.publications.contains_key(&preserved_publication));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn candidate_preparation_revalidates_preserved_window_attachment() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let first = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a97),
                "candidate attachment first workspace",
            )
            .unwrap();
        let second = app
            .create_workspace_scope(
                ScopeKey::from_u128(0x3444_8a98),
                "candidate attachment second workspace",
            )
            .unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a99, "candidate attachment target");
        let (preserved_window, preserved_scope, _) =
            bind_window(&mut app, 0x3444_8a9a, "candidate attachment preserved");
        app.reattach_window_scope(preserved_scope, Some(first))
            .unwrap();
        let stale = app.window_attachment_coordinate(preserved_scope).unwrap();
        app.reattach_window_scope(preserved_scope, Some(second))
            .unwrap();
        app.reattach_window_scope(preserved_scope, Some(first))
            .unwrap();

        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "candidate-attachment-target-root",
                affected.clone(),
            )
            .unwrap();
        let preserved_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                preserved_window,
                bounds(640.0),
                "candidate-attachment-preserved-root",
                TextProps::new("preserved"),
            )
            .unwrap();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        let retired = windows
            .retire_extension_window_ui_batch(
                &mut app,
                &mut ImeDispatchServices,
                &mut transaction,
                prepared,
            )
            .unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        let request = app
            .take_extension_window_ui_reconstruction_request(&mut transaction)
            .unwrap()
            .expect("graph apply must issue one matching reconstruction request");
        let mut reconstruction = retired
            .begin_reconstruction(&mut windows, &app, request)
            .unwrap();
        let preserved = reconstruction
            .windows
            .iter_mut()
            .find(|descriptor| descriptor.window_scope() == preserved_scope)
            .expect("the preserved Window remains in the reconstruction batch");
        assert!(!preserved.is_retirement_target());
        preserved.attachment = stale;

        let error = reconstruction
            .prepare_next_candidate(&mut app, affected.clone())
            .expect_err("candidate preparation must revalidate every managed Window");

        assert!(matches!(
            error,
            WindowUiEpochError::Authoring(AuthoringError::WindowPublication(
                WindowPublicationError::Scope(ScopeError::WindowAttachmentChanged {
                    window: changed
                })
            )) if changed == preserved_scope
        ));
        assert_eq!(reconstruction.candidate_count(), 0);
        assert_eq!(app.window_publication_head(affected_scope).unwrap(), None);
        assert_eq!(
            app.window_publication_head(preserved_scope).unwrap(),
            Some(preserved_publication)
        );
        assert_eq!(reconstruction.ui.publications.len(), 1);
        assert!(
            reconstruction
                .ui
                .publications
                .contains_key(&preserved_publication)
        );
        reconstruction.abort().unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn active_ime_preedit_product_remains_restart_only_before_retirement() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a45, "active IME affected window");
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a46, "active IME preserved window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ImePreeditResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "active-ime-affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "active-ime-preserved-root",
                TextProps::new("preserved"),
            )
            .unwrap();
        focus_text_input_region(&mut windows, affected_publication);
        dispatch_ime_event(
            &mut windows,
            &mut app,
            affected_window,
            fret_core::ImeEvent::Preedit {
                text: "x".to_string(),
                cursor: Some((0, 1)),
            },
        );
        assert!(ime_preedit_active(&windows, affected_publication));
        let before_graph = app.extension_graph_fingerprint();
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        let rejected = try_begin_conditional_replace(&mut app, extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &fret_runtime::ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(windows.publications.len(), 2);
        assert_eq!(
            windows
                .publications
                .get(&affected_publication)
                .unwrap()
                .platform_window,
            affected_window
        );
        assert_eq!(
            windows
                .publications
                .get(&disjoint_publication)
                .unwrap()
                .platform_window,
            disjoint_window
        );
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn prepared_retirement_fences_late_ime_dispatch() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(&mut app, 0x3444_8a49, "late IME affected window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(ImePreeditResourceView).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "late-ime-affected-root",
                view.clone(),
            )
            .unwrap();
        focus_text_input_region(&mut windows, publication);
        assert!(!ime_preedit_active(&windows, publication));
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();
        assert!(
            !prepared.windows()[0]
                .interaction()
                .unwrap()
                .ime_preedit_disposition()
                .is_active()
        );

        let error = try_dispatch_ime_event(
            &mut windows,
            &mut app,
            window,
            fret_core::ImeEvent::Preedit {
                text: "late".to_string(),
                cursor: Some((0, 4)),
            },
        )
        .unwrap_err();

        assert!(matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::ExtensionClosing
            ))
        ));
        assert!(!ime_preedit_active(&windows, publication));
        let (targets, route_releases) = windows
            .preflight_extension_window_ui_retirement(&app, &prepared)
            .unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(route_releases.len(), 1);
        assert_eq!(targets[0].window(), scope);
        assert_eq!(targets[0].publication(), publication);
        drop(prepared);
        assert_eq!(windows.publications.len(), 1);
        assert!(windows.publications.contains_key(&publication));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(publication)
        );
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::WindowUiRetirementIncomplete {
                departing: vec![EXTENSION],
                product_count: 1,
            })
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn resolved_ime_preedit_products_remain_restart_only_until_observation_debt_closes() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a47, "resolved IME affected window");
        let (preserved_window, preserved_scope, _) =
            bind_window(&mut app, 0x3444_8a48, "active IME preserved window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ImePreeditResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "resolved-ime-affected-root",
                affected.clone(),
            )
            .unwrap();
        let preserved_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                preserved_window,
                bounds(640.0),
                "active-ime-preserved-root",
                ElementNode::new(ElementKind::TextInputRegion(TextInputRegionProps::default())),
            )
            .unwrap();
        focus_text_input_region(&mut windows, affected_publication);
        dispatch_ime_event(
            &mut windows,
            &mut app,
            affected_window,
            fret_core::ImeEvent::Preedit {
                text: "x".to_string(),
                cursor: Some((0, 1)),
            },
        );
        dispatch_ime_event(
            &mut windows,
            &mut app,
            affected_window,
            fret_core::ImeEvent::Commit("x".to_string()),
        );
        assert!(!ime_preedit_active(&windows, affected_publication));
        focus_text_input_region(&mut windows, preserved_publication);
        dispatch_ime_event(
            &mut windows,
            &mut app,
            preserved_window,
            fret_core::ImeEvent::Preedit {
                text: "y".to_string(),
                cursor: Some((0, 1)),
            },
        );
        assert!(ime_preedit_active(&windows, preserved_publication));

        let before_graph = app.extension_graph_fingerprint();
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![EXTENSION],
            product_count: 2,
        };
        let rejected = try_begin_conditional_replace(&mut app, extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &fret_runtime::ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(rejected.into_extensions().len(), 1);
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(preserved_scope).unwrap(),
            Some(preserved_publication)
        );
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn retirement_cleanup_failure_continues_across_the_complete_target_set() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (first_window, first_scope, first_key) =
            bind_window(&mut app, 0x3444_8a45, "first cleanup window");
        let (second_window, second_scope, second_key) =
            bind_window(&mut app, 0x3444_8a46, "second cleanup window");
        assert!(first_key < second_key);
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let first_view = app.new_entity(ResourceView).unwrap();
        let first_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                first_window,
                bounds(320.0),
                "first-root",
                first_view.clone(),
            )
            .unwrap();
        let second_view = app.new_entity(ResourceView).unwrap();
        let second_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                second_window,
                bounds(640.0),
                "second-root",
                second_view.clone(),
            )
            .unwrap();
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .publications
            .get_mut(&first_publication)
            .unwrap()
            ._element_state
            .with_state_mut(
                crate::GlobalElementId(0x3444_8a47),
                kind,
                || FieldDropProbe {
                    label: "first",
                    drops: Rc::clone(&drops),
                    panics: true,
                },
                |_| {},
            );
        windows
            .publications
            .get_mut(&second_publication)
            .unwrap()
            ._element_state
            .with_state_mut(
                crate::GlobalElementId(0x3444_8a48),
                kind,
                || FieldDropProbe {
                    label: "second",
                    drops: Rc::clone(&drops),
                    panics: false,
                },
                |_| {},
            );
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("both Resource-backed products require exact retirement");
        let prepared = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();

        let error = match windows.retire_extension_window_ui_batch(
            &mut app,
            &mut ImeDispatchServices,
            &mut transaction,
            prepared,
        ) {
            Ok(_) => panic!("a destructive cleanup panic cannot produce a sealed proof"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            WindowUiEpochError::RetirementRestartRequired { publication }
                if publication == first_publication
        ));
        assert_eq!(*drops.borrow(), ["first", "second"]);
        assert!(windows.publications.is_empty());
        assert_eq!(app.window_publication_head(first_scope).unwrap(), None);
        assert_eq!(app.window_publication_head(second_scope).unwrap(), None);
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: first_scope,
                publication: first_publication,
            })
        );
        let managed = windows
            .authority
            .as_ref()
            .unwrap()
            .managed_window_scopes(&app)
            .unwrap();
        assert_eq!(managed.len(), 2);
        assert!(managed.contains(&first_scope));
        assert!(managed.contains(&second_scope));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        drop(transaction);
        drop(first_view);
        drop(second_view);
        drop(windows);
        let shutdown = catch_unwind(AssertUnwindSafe(|| drop(app)));
        assert!(
            shutdown.is_ok(),
            "runtime shutdown must isolate the poisoned Window scope after restart"
        );
    }

    #[test]
    fn missing_ui_product_fails_preparation_without_retiring_runtime_heads() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a21, "missing product window");
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a22, "preserved product window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                affected_window,
                bounds(320.0),
                "affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                disjoint_window,
                bounds(640.0),
                "disjoint-root",
                TextProps::new("disjoint"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let held = windows
            .publications
            .remove(&affected_publication)
            .expect("the affected UI product exists before the injected mismatch");

        let error = match windows.prepare_extension_window_ui_batch(&app, request) {
            Ok(_) => panic!("a missing exact UI product must fail preparation"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::MissingWindowPublication { publication }
                if publication == affected_publication
        ));
        assert_eq!(windows.publications.len(), 1);
        assert!(windows.publications.contains_key(&disjoint_publication));
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        windows.publications.insert(affected_publication, held);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert_eq!(windows.publications.len(), 2);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }

    #[test]
    fn partially_consumed_retirement_request_cannot_prepare_the_window_batch() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(&mut app, 0x3444_8a31, "consumed request window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(ResourceView).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                &mut ImeDispatchServices,
                window,
                bounds(320.0),
                "affected-root",
                view.clone(),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = begin_conditional_replace(&mut app, extension(1));
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let coordinate = request.targets()[0];
        let held_target = request.take_target(coordinate).unwrap();

        let error = match windows.prepare_extension_window_ui_batch(&app, request) {
            Ok(_) => panic!("preparation must precede every retirement-target take"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch
            )
        ));
        assert_eq!(windows.publications.len(), 1);
        assert!(windows.publications.contains_key(&publication));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(publication)
        );
        drop(held_target);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows
            .shutdown(&mut app, &mut ImeDispatchServices)
            .unwrap();
    }
}
