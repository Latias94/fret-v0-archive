use std::rc::Rc;

use crate::application::RuntimeInner;
use crate::extension::{ExtensionError, ExtensionId, ExtensionRestartReason};
use crate::window_publication::{
    ExtensionWindowUiReconstructionAdmission, ExtensionWindowUiReconstructionExpectation,
    ExtensionWindowUiReconstructionFinalizationExpectation,
    ExtensionWindowUiReconstructionFinalizationGuard,
    ExtensionWindowUiReconstructionFinalizationProof,
    ExtensionWindowUiReconstructionFinalizationRequest, ExtensionWindowUiReconstructionProof,
    ExtensionWindowUiReconstructionRequest, ExtensionWindowUiRetirementExpectation,
    ExtensionWindowUiRetirementProof, ExtensionWindowUiRetirementRequest,
    PreparedExtensionWindowUiReconstruction, PreparedExtensionWindowUiRetirement,
};

pub(super) struct AwaitingExtensionWindowUiFinalization {
    reconstruction: ExtensionWindowUiReconstructionExpectation,
    finalization: ExtensionWindowUiReconstructionFinalizationExpectation,
    guard: ExtensionWindowUiReconstructionFinalizationGuard,
}

pub(super) struct AcceptedExtensionWindowUiFinalization {
    reconstruction: ExtensionWindowUiReconstructionExpectation,
    finalization: ExtensionWindowUiReconstructionFinalizationExpectation,
    pub(super) guard: ExtensionWindowUiReconstructionFinalizationGuard,
}

impl AcceptedExtensionWindowUiFinalization {
    pub(super) fn prepare_commit(
        &mut self,
        runtime: &RuntimeInner,
    ) -> Result<(), ExtensionRestartReason> {
        self.guard
            .prepare_commit(runtime, &self.reconstruction, &self.finalization)
            .map_err(|_| self.reconstruction.restart_reason())
    }
}

pub(super) enum ExtensionWindowUiEpochState {
    NotRequired,
    RetirementRequestAvailable(PreparedExtensionWindowUiRetirement),
    AwaitingRetirementProof(ExtensionWindowUiRetirementExpectation),
    RetirementProofAccepted(ExtensionWindowUiRetirementExpectation),
    ClosingAfterRetirement(PreparedExtensionWindowUiReconstruction),
    ReconstructionRequestAvailable(PreparedExtensionWindowUiReconstruction),
    AwaitingReconstructionProof(ExtensionWindowUiReconstructionExpectation),
    AwaitingFinalization(AwaitingExtensionWindowUiFinalization),
    FinalizationAccepted(AcceptedExtensionWindowUiFinalization),
    #[cfg(test)]
    ReconstructionProofAcceptedForTest(ExtensionWindowUiReconstructionExpectation),
    Complete,
}

impl ExtensionWindowUiEpochState {
    pub(super) fn matches_reconstruction_admission(
        &self,
        admission: &ExtensionWindowUiReconstructionAdmission,
    ) -> bool {
        match self {
            Self::AwaitingReconstructionProof(expectation) => {
                expectation.matches_admission(admission)
            }
            Self::AwaitingFinalization(pending) => {
                pending.reconstruction.matches_admission(admission)
            }
            Self::FinalizationAccepted(accepted) => {
                accepted.reconstruction.matches_admission(admission)
            }
            #[cfg(test)]
            Self::ReconstructionProofAcceptedForTest(expectation) => {
                expectation.matches_admission(admission)
            }
            _ => false,
        }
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
            other => {
                *self = other;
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
            other => {
                let mismatch = !matches!(
                    &other,
                    Self::NotRequired | Self::RetirementRequestAvailable(_)
                );
                *self = other;
                Err(if mismatch {
                    ExtensionError::WindowUiRetirementProofMismatch
                } else {
                    ExtensionError::WindowUiRetirementNotPending
                })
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
            other => {
                *self = other;
                Err(ExtensionError::WindowUiReconstructionNotPending)
            }
        }
    }

    pub(super) fn accept_reconstruction_proof(
        &mut self,
        mut proof: ExtensionWindowUiReconstructionProof,
        finalization: ExtensionWindowUiReconstructionFinalizationExpectation,
        guard: ExtensionWindowUiReconstructionFinalizationGuard,
    ) -> Result<ExtensionWindowUiReconstructionFinalizationRequest, ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::AwaitingReconstructionProof(expectation)
                if expectation.matches(&proof)
                    && finalization.matches_reconstruction(&expectation)
                    && guard.matches_reconstruction_expectation(&expectation) =>
            {
                let request = finalization.request();
                proof.disarm_after_acceptance();
                *self = Self::AwaitingFinalization(AwaitingExtensionWindowUiFinalization {
                    reconstruction: expectation,
                    finalization,
                    guard,
                });
                Ok(request)
            }
            Self::AwaitingReconstructionProof(expectation) => {
                let reason = expectation.restart_reason();
                expectation.request_restart();
                *self = Self::AwaitingReconstructionProof(expectation);
                Err(ExtensionError::RestartRequired { reason })
            }
            other => {
                let mismatch = !matches!(
                    &other,
                    Self::NotRequired | Self::ReconstructionRequestAvailable(_)
                );
                *self = other;
                Err(if mismatch {
                    ExtensionError::WindowUiReconstructionProofMismatch
                } else {
                    ExtensionError::WindowUiReconstructionNotPending
                })
            }
        }
    }

    #[cfg(test)]
    pub(super) fn accept_reconstruction_proof_for_test(
        &mut self,
        mut proof: ExtensionWindowUiReconstructionProof,
    ) -> Result<(), ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::AwaitingReconstructionProof(expectation) if expectation.matches(&proof) => {
                proof.disarm_after_acceptance();
                *self = Self::ReconstructionProofAcceptedForTest(expectation);
                Ok(())
            }
            Self::AwaitingReconstructionProof(expectation) => {
                let reason = expectation.restart_reason();
                expectation.request_restart();
                *self = Self::AwaitingReconstructionProof(expectation);
                Err(ExtensionError::RestartRequired { reason })
            }
            other => {
                *self = other;
                Err(ExtensionError::WindowUiReconstructionProofMismatch)
            }
        }
    }

    pub(super) fn accept_finalization_proof(
        &mut self,
        runtime: &RuntimeInner,
        mut proof: ExtensionWindowUiReconstructionFinalizationProof,
    ) -> Result<(), ExtensionError> {
        let current = std::mem::replace(self, Self::NotRequired);
        match current {
            Self::AwaitingFinalization(mut pending) if pending.finalization.matches(&proof) => {
                let accepted = pending.guard.accept_finalization(
                    runtime,
                    &pending.reconstruction,
                    &pending.finalization,
                );
                match accepted {
                    Ok(()) => {
                        proof.disarm_after_acceptance();
                        *self = Self::FinalizationAccepted(AcceptedExtensionWindowUiFinalization {
                            reconstruction: pending.reconstruction,
                            finalization: pending.finalization,
                            guard: pending.guard,
                        });
                        Ok(())
                    }
                    Err(_) => {
                        let reason = pending.reconstruction.restart_reason();
                        pending.finalization.request_restart();
                        *self = Self::AwaitingFinalization(pending);
                        Err(ExtensionError::RestartRequired { reason })
                    }
                }
            }
            Self::AwaitingFinalization(pending) => {
                let reason = pending.reconstruction.restart_reason();
                pending.finalization.request_restart();
                *self = Self::AwaitingFinalization(pending);
                Err(ExtensionError::RestartRequired { reason })
            }
            other => {
                *self = other;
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
            Self::ReconstructionRequestAvailable(_)
                | Self::AwaitingReconstructionProof(_)
                | Self::AwaitingFinalization(_)
        )
    }

    pub(super) fn post_reconstruction_abandonment_reason(&self) -> Option<ExtensionRestartReason> {
        match self {
            Self::AwaitingFinalization(pending) => {
                Some(pending.reconstruction.transaction_deadline_reason())
            }
            Self::FinalizationAccepted(accepted) => {
                Some(accepted.reconstruction.transaction_deadline_reason())
            }
            #[cfg(test)]
            Self::ReconstructionProofAcceptedForTest(expectation) => {
                Some(expectation.transaction_deadline_reason())
            }
            _ => None,
        }
    }

    pub(super) fn shutdown(&mut self, runtime: &RuntimeInner) {
        match self {
            Self::AwaitingFinalization(pending) => pending.guard.shutdown(runtime),
            Self::FinalizationAccepted(accepted) => accepted.guard.shutdown(runtime),
            _ => {}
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
            Self::AwaitingFinalization(pending) => {
                Some(pending.reconstruction.transaction_deadline_reason())
            }
            Self::FinalizationAccepted(accepted) => {
                Some(accepted.reconstruction.transaction_deadline_reason())
            }
            #[cfg(test)]
            Self::ReconstructionProofAcceptedForTest(expectation) => {
                Some(expectation.transaction_deadline_reason())
            }
            Self::NotRequired | Self::Complete => None,
        }
    }
}
