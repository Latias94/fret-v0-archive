use std::rc::Rc;

use crate::application::RuntimeInner;
use crate::extension::{ExtensionError, ExtensionId, ExtensionRestartReason};
use crate::window_publication::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionExpectation,
    ExtensionWindowUiReconstructionProof, ExtensionWindowUiReconstructionRequest,
    ExtensionWindowUiRetirementExpectation, ExtensionWindowUiRetirementProof,
    ExtensionWindowUiRetirementRequest, PreparedExtensionWindowUiReconstruction,
    PreparedExtensionWindowUiRetirement,
};

pub(super) enum ExtensionWindowUiEpochState {
    NotRequired,
    RetirementRequestAvailable(PreparedExtensionWindowUiRetirement),
    AwaitingRetirementProof(ExtensionWindowUiRetirementExpectation),
    RetirementProofAccepted(ExtensionWindowUiRetirementExpectation),
    ClosingAfterRetirement(PreparedExtensionWindowUiReconstruction),
    ReconstructionRequestAvailable(PreparedExtensionWindowUiReconstruction),
    AwaitingReconstructionProof(ExtensionWindowUiReconstructionExpectation),
    ReconstructionProofAccepted(ExtensionWindowUiReconstructionExpectation),
    Complete,
}

impl ExtensionWindowUiEpochState {
    pub(super) fn matches_reconstruction_admission(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
    ) -> bool {
        matches!(
            self,
            Self::AwaitingReconstructionProof(expectation)
                if expectation.matches_admission(admission)
        )
    }

    pub(super) fn take_retirement_request(
        &mut self,
        runtime: &Rc<RuntimeInner>,
        revision: u64,
        departing: Vec<ExtensionId>,
    ) -> Result<Option<ExtensionWindowUiRetirementRequest>, ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::NotRequired => Ok(None),
            Self::RetirementRequestAvailable(plan) => {
                let (request, expectation) = plan.issue(runtime, revision, departing);
                *self = Self::AwaitingRetirementProof(expectation);
                Ok(Some(request))
            }
            Self::AwaitingRetirementProof(expectation) => {
                *self = Self::AwaitingRetirementProof(expectation);
                Err(ExtensionError::WindowUiRetirementRequestAlreadyIssued)
            }
            Self::RetirementProofAccepted(expectation) => {
                *self = Self::RetirementProofAccepted(expectation);
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::ClosingAfterRetirement(plan) => {
                *self = Self::ClosingAfterRetirement(plan);
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::ReconstructionRequestAvailable(plan) => {
                *self = Self::ReconstructionRequestAvailable(plan);
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::AwaitingReconstructionProof(expectation) => {
                *self = Self::AwaitingReconstructionProof(expectation);
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::ReconstructionProofAccepted(expectation) => {
                *self = Self::ReconstructionProofAccepted(expectation);
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::Complete => {
                *self = Self::Complete;
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
        }
    }

    pub(super) fn accept_retirement_proof(
        &mut self,
        proof: ExtensionWindowUiRetirementProof,
    ) -> Result<(), ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::AwaitingRetirementProof(expectation) if expectation.matches(&proof) => {
                *self = Self::RetirementProofAccepted(expectation);
                Ok(())
            }
            Self::AwaitingRetirementProof(expectation) => {
                let reason = expectation.restart_reason();
                expectation.request_restart();
                *self = Self::AwaitingRetirementProof(expectation);
                Err(ExtensionError::RestartRequired { reason })
            }
            Self::NotRequired => {
                *self = Self::NotRequired;
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::RetirementRequestAvailable(plan) => {
                *self = Self::RetirementRequestAvailable(plan);
                Err(ExtensionError::WindowUiRetirementNotPending)
            }
            Self::RetirementProofAccepted(expectation) => {
                *self = Self::RetirementProofAccepted(expectation);
                Err(ExtensionError::WindowUiRetirementProofMismatch)
            }
            Self::ClosingAfterRetirement(plan) => {
                *self = Self::ClosingAfterRetirement(plan);
                Err(ExtensionError::WindowUiRetirementProofMismatch)
            }
            Self::ReconstructionRequestAvailable(plan) => {
                *self = Self::ReconstructionRequestAvailable(plan);
                Err(ExtensionError::WindowUiRetirementProofMismatch)
            }
            Self::AwaitingReconstructionProof(expectation) => {
                *self = Self::AwaitingReconstructionProof(expectation);
                Err(ExtensionError::WindowUiRetirementProofMismatch)
            }
            Self::ReconstructionProofAccepted(expectation) => {
                *self = Self::ReconstructionProofAccepted(expectation);
                Err(ExtensionError::WindowUiRetirementProofMismatch)
            }
            Self::Complete => {
                *self = Self::Complete;
                Err(ExtensionError::WindowUiRetirementProofMismatch)
            }
        }
    }

    pub(super) fn take_reconstruction_request(
        &mut self,
    ) -> Result<Option<ExtensionWindowUiReconstructionRequest>, ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::NotRequired => Ok(None),
            Self::ReconstructionRequestAvailable(plan) => {
                let (request, expectation) = plan.issue();
                *self = Self::AwaitingReconstructionProof(expectation);
                Ok(Some(request))
            }
            Self::AwaitingReconstructionProof(expectation) => {
                *self = Self::AwaitingReconstructionProof(expectation);
                Err(ExtensionError::WindowUiReconstructionRequestAlreadyIssued)
            }
            Self::RetirementRequestAvailable(plan) => {
                *self = Self::RetirementRequestAvailable(plan);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::AwaitingRetirementProof(expectation) => {
                *self = Self::AwaitingRetirementProof(expectation);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::RetirementProofAccepted(expectation) => {
                *self = Self::RetirementProofAccepted(expectation);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::ClosingAfterRetirement(plan) => {
                *self = Self::ClosingAfterRetirement(plan);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::ReconstructionProofAccepted(expectation) => {
                *self = Self::ReconstructionProofAccepted(expectation);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::Complete => {
                *self = Self::Complete;
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
        }
    }

    pub(super) fn accept_reconstruction_proof(
        &mut self,
        proof: ExtensionWindowUiReconstructionProof,
    ) -> Result<(), ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::AwaitingReconstructionProof(expectation) if expectation.matches(&proof) => {
                let mut proof = proof;
                proof.disarm_after_acceptance();
                *self = Self::ReconstructionProofAccepted(expectation);
                Ok(())
            }
            Self::AwaitingReconstructionProof(expectation) => {
                let reason = expectation.restart_reason();
                expectation.request_restart();
                *self = Self::AwaitingReconstructionProof(expectation);
                Err(ExtensionError::RestartRequired { reason })
            }
            Self::NotRequired => {
                *self = Self::NotRequired;
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::RetirementRequestAvailable(plan) => {
                *self = Self::RetirementRequestAvailable(plan);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::AwaitingRetirementProof(expectation) => {
                *self = Self::AwaitingRetirementProof(expectation);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::RetirementProofAccepted(expectation) => {
                *self = Self::RetirementProofAccepted(expectation);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::ClosingAfterRetirement(plan) => {
                *self = Self::ClosingAfterRetirement(plan);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::ReconstructionRequestAvailable(plan) => {
                *self = Self::ReconstructionRequestAvailable(plan);
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
            Self::ReconstructionProofAccepted(expectation) => {
                *self = Self::ReconstructionProofAccepted(expectation);
                Err(ExtensionError::WindowUiReconstructionProofMismatch)
            }
            Self::Complete => {
                *self = Self::Complete;
                Err(ExtensionError::WindowUiReconstructionProofMismatch)
            }
        }
    }

    pub(super) fn waits_for_retirement_proof(&self) -> bool {
        matches!(
            self,
            Self::RetirementRequestAvailable(_) | Self::AwaitingRetirementProof(_)
        )
    }

    pub(super) fn waits_for_reconstruction_proof(&self) -> bool {
        matches!(
            self,
            Self::ReconstructionRequestAvailable(_) | Self::AwaitingReconstructionProof(_)
        )
    }

    pub(super) fn post_reconstruction_abandonment_reason(&self) -> Option<ExtensionRestartReason> {
        match self {
            Self::ReconstructionProofAccepted(expectation) => {
                Some(expectation.transaction_deadline_reason())
            }
            _ => None,
        }
    }

    pub(super) fn incomplete_restart_reason(
        &self,
        departing: &[ExtensionId],
    ) -> Option<ExtensionRestartReason> {
        match self {
            Self::RetirementRequestAvailable(plan) => {
                let mut departing = departing.to_vec();
                departing.sort_unstable();
                departing.dedup();
                Some(ExtensionRestartReason::WindowUiRetirementIncomplete {
                    departing,
                    product_count: plan.product_count(),
                })
            }
            Self::AwaitingRetirementProof(expectation)
            | Self::RetirementProofAccepted(expectation) => Some(expectation.restart_reason()),
            Self::ClosingAfterRetirement(plan) | Self::ReconstructionRequestAvailable(plan) => {
                Some(plan.restart_reason())
            }
            Self::AwaitingReconstructionProof(expectation) => Some(expectation.restart_reason()),
            Self::ReconstructionProofAccepted(expectation) => {
                Some(expectation.transaction_deadline_reason())
            }
            Self::NotRequired | Self::Complete => None,
        }
    }
}
