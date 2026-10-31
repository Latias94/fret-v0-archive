use super::WindowFrameData;
use crate::publication::WindowUiConstructionWork;
use fret_core::NodeId;
use std::ops::Deref;

/// The seal and the actual data move together. No caller can construct a sealed owner.
pub(crate) struct WindowFrame {
    data: WindowFrameData,
    seal: DataSeal,
}

enum DataSeal {
    Unproven,
    Stable,
}

impl Default for WindowFrame {
    fn default() -> Self {
        Self::from_staging(WindowFrameData::default())
    }
}

impl WindowFrame {
    pub(crate) fn from_staging(data: WindowFrameData) -> Self {
        Self {
            data,
            seal: DataSeal::Unproven,
        }
    }

    /// Revoke before exposing any mutable field, including a borrow that performs no write.
    pub(crate) fn staging_mut(&mut self) -> &mut WindowFrameData {
        self.seal = DataSeal::Unproven;
        &mut self.data
    }

    /// This is data classification only, never Window, head, geometry or execution authority.
    /// Conservative ineligibility leaves the existing full audit and fault disposition intact.
    pub(crate) fn seal_for_normal_phases(
        &mut self,
        synthetic_root: NodeId,
        mut work: Option<&mut WindowUiConstructionWork>,
    ) {
        self.seal = DataSeal::Unproven;
        if let Some(work) = work.as_deref_mut() {
            work.frame_data_seal_attempts = work.frame_data_seal_attempts.saturating_add(1);
        }
        let WindowFrameData {
            frame_id,
            revision,
            environment,
            instances,
            children,
            accessibility_hook_stamps,
        } = &self.data;
        // These exact metadata fields have no shared mutable payload. New fields must be
        // classified here independently of their one-time full retained-product audit.
        let _ = (frame_id, revision, children, accessibility_hook_stamps);
        // The raw-handle eligibility walk also checks every retained block tail and index
        // before the original predicates dereference handles. Other Owned shapes stay dynamic.
        if environment.is_none()
            || !instances.supports_stable_frame_data(
                synthetic_root,
                work.as_deref_mut()
                    .map(|work| &mut work.frame_data_seal_stable_records),
            )
            || self.data.contains_legacy_model_binding(
                work.as_deref_mut()
                    .map(|work| &mut work.frame_data_seal_legacy_binding_records),
            )
            || self.data.contains_unattributed_static_pointer(
                work.as_deref_mut()
                    .map(|work| &mut work.frame_data_seal_static_pointer_records),
            )
            || !self.data.retained_product_is_code_free(
                work.as_deref_mut()
                    .map(|work| &mut work.frame_data_seal_code_free_records),
            )
        {
            return;
        }
        self.seal = DataSeal::Stable;
        if let Some(work) = work {
            work.frame_data_seals = work.frame_data_seals.saturating_add(1);
        }
    }

    pub(crate) fn data_proof(&self) -> Option<FrameDataProof<'_>> {
        match self.seal {
            DataSeal::Unproven => None,
            DataSeal::Stable => Some(FrameDataProof { owner: self }),
        }
    }

    /// Destructive lifecycle and explicit diagnostics always execute the real full audit.
    pub(crate) fn retained_product_is_code_free(&self, record_visits: Option<&mut u64>) -> bool {
        let Self { data, seal } = self;
        match seal {
            DataSeal::Unproven | DataSeal::Stable => {}
        }
        data.retained_product_is_code_free(record_visits)
    }
}

impl Deref for WindowFrame {
    type Target = WindowFrameData;

    fn deref(&self) -> &Self::Target {
        &self.data
    }
}

/// A short immutable borrow of this exact owner. It is neither Clone nor Copy and is not
/// stored inside the owner; after an owning move callers must borrow a fresh proof.
pub(crate) struct FrameDataProof<'a> {
    owner: &'a WindowFrame,
}

impl FrameDataProof<'_> {
    pub(crate) fn matches(&self, frame: &WindowFrame) -> bool {
        std::ptr::eq(self.owner, frame)
    }
}

#[cfg(test)]
#[path = "sealed_owner_tests.rs"]
mod tests;
