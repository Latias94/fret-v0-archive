use std::collections::VecDeque;
use std::sync::Arc;

use crate::entity::EntityId;
use crate::extension::{ExtensionId, LocalContributionKey};
use crate::owner::CodeOrigin;
use crate::resource::ScopeId;
use crate::window_publication::ViewPlacementId;

use super::{SourceDescriptor, SourceDriverKind, SourceFingerprint, SourceKindId};
use crate::subscription::SubscriptionId;

const SOURCE_FAILURE_MESSAGE_MAX_BYTES: usize = 512;
const SOURCE_FAILURE_LABEL_MAX_BYTES: usize = 128;
const RETIRED_SOURCE_FAILURE_CAPACITY: usize = 64;

/// Lifecycle phase that produced the latest failure for one Subscription source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SourceFailurePhase {
    Activation,
    Decode,
    Callback,
    Driver,
    Unregister,
    Accounting,
}

/// Bounded, code-free failure fact retained by a Subscription control block.
///
/// Adapter-supplied text must not include secrets, payload bytes, or canonical configuration.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceFailure {
    phase: SourceFailurePhase,
    message: Arc<str>,
}

impl SourceFailure {
    pub const fn phase(&self) -> SourceFailurePhase {
        self.phase
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn new(phase: SourceFailurePhase, message: impl AsRef<str>) -> Self {
        Self {
            phase,
            message: bounded_arc_str(message.as_ref(), SOURCE_FAILURE_MESSAGE_MAX_BYTES),
        }
    }
}

/// Redacted descriptor metadata suitable for persistent diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceDescriptorSummary {
    kind: SourceKindId,
    schema: u32,
    driver_kind: SourceDriverKind,
    fingerprint: SourceFingerprint,
    canonical_config_len: usize,
}

impl SourceDescriptorSummary {
    pub const fn kind(&self) -> SourceKindId {
        self.kind
    }

    pub const fn schema(&self) -> u32 {
        self.schema
    }

    pub const fn driver_kind(&self) -> SourceDriverKind {
        self.driver_kind
    }

    pub const fn fingerprint(&self) -> SourceFingerprint {
        self.fingerprint
    }

    pub const fn canonical_config_len(&self) -> usize {
        self.canonical_config_len
    }

    pub(crate) fn from_descriptor(descriptor: &SourceDescriptor) -> Self {
        Self {
            kind: descriptor.kind(),
            schema: descriptor.schema(),
            driver_kind: descriptor.driver_kind(),
            fingerprint: descriptor.fingerprint(),
            canonical_config_len: descriptor.canonical_config.len(),
        }
    }
}

/// Exact runtime target attributed to one source failure.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SourceFailureTarget {
    Entity {
        entity: EntityId,
        label: Arc<str>,
    },
    Window {
        window: ScopeId,
        placement: ViewPlacementId,
        key: Arc<str>,
    },
    Extension {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: Option<ScopeId>,
        label: Arc<str>,
    },
}

impl SourceFailureTarget {
    pub(crate) fn entity(entity: EntityId, label: &str) -> Self {
        Self::Entity {
            entity,
            label: bounded_arc_str(label, SOURCE_FAILURE_LABEL_MAX_BYTES),
        }
    }

    pub(crate) fn window(window: ScopeId, placement: ViewPlacementId, key: &str) -> Self {
        Self::Window {
            window,
            placement,
            key: bounded_arc_str(key, SOURCE_FAILURE_LABEL_MAX_BYTES),
        }
    }

    pub(crate) fn extension(
        extension: ExtensionId,
        local_key: LocalContributionKey,
        label: &str,
    ) -> Self {
        Self::Extension {
            extension,
            local_key,
            scope: None,
            label: bounded_arc_str(label, SOURCE_FAILURE_LABEL_MAX_BYTES),
        }
    }

    pub(crate) fn extension_scope(
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
        label: &str,
    ) -> Self {
        Self::Extension {
            extension,
            local_key,
            scope: Some(scope),
            label: bounded_arc_str(label, SOURCE_FAILURE_LABEL_MAX_BYTES),
        }
    }
}

/// Persistent, bounded attribution for one failed Subscription source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SourceFailureDiagnostic {
    subscription: SubscriptionId,
    origin: CodeOrigin,
    target: SourceFailureTarget,
    descriptor: SourceDescriptorSummary,
    failure: SourceFailure,
}

impl SourceFailureDiagnostic {
    pub fn subscription(&self) -> SubscriptionId {
        self.subscription
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub const fn target(&self) -> &SourceFailureTarget {
        &self.target
    }

    pub const fn descriptor(&self) -> SourceDescriptorSummary {
        self.descriptor
    }

    pub const fn failure(&self) -> &SourceFailure {
        &self.failure
    }

    pub(crate) fn new(
        subscription: SubscriptionId,
        origin: CodeOrigin,
        target: SourceFailureTarget,
        descriptor: &SourceDescriptor,
        failure: SourceFailure,
    ) -> Self {
        Self {
            subscription,
            origin,
            target,
            descriptor: SourceDescriptorSummary::from_descriptor(descriptor),
            failure,
        }
    }
}

/// Point-in-time view of live and recently retired source failures.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceFailureDiagnosticsSnapshot {
    live: Vec<SourceFailureDiagnostic>,
    recent: Vec<SourceFailureDiagnostic>,
    evicted: u64,
}

impl SourceFailureDiagnosticsSnapshot {
    pub fn live(&self) -> &[SourceFailureDiagnostic] {
        &self.live
    }

    pub fn recent(&self) -> &[SourceFailureDiagnostic] {
        &self.recent
    }

    pub const fn evicted(&self) -> u64 {
        self.evicted
    }
}

pub(crate) struct SourceFailureDiagnosticsStore {
    recent: VecDeque<SourceFailureDiagnostic>,
    evicted: u64,
}

impl SourceFailureDiagnosticsStore {
    pub(crate) fn new() -> Self {
        Self {
            recent: VecDeque::with_capacity(RETIRED_SOURCE_FAILURE_CAPACITY),
            evicted: 0,
        }
    }

    pub(crate) fn push(&mut self, diagnostic: SourceFailureDiagnostic) {
        if self.recent.len() == RETIRED_SOURCE_FAILURE_CAPACITY {
            self.recent.pop_front();
            self.evicted = self.evicted.saturating_add(1);
        }
        self.recent.push_back(diagnostic);
    }

    pub(crate) fn snapshot(
        &self,
        live: Vec<SourceFailureDiagnostic>,
    ) -> SourceFailureDiagnosticsSnapshot {
        SourceFailureDiagnosticsSnapshot {
            live,
            recent: self.recent.iter().cloned().collect(),
            evicted: self.evicted,
        }
    }
}

fn bounded_arc_str(value: &str, max_bytes: usize) -> Arc<str> {
    if value.len() <= max_bytes {
        return Arc::from(value);
    }
    let end = value.floor_char_boundary(max_bytes);
    Arc::from(&value[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_messages_are_utf8_safe_and_bounded() {
        let message = "x".repeat(SOURCE_FAILURE_MESSAGE_MAX_BYTES - 1) + "界";
        let failure = SourceFailure::new(SourceFailurePhase::Decode, message);

        assert!(failure.message().len() <= SOURCE_FAILURE_MESSAGE_MAX_BYTES);
        assert!(failure.message().is_char_boundary(failure.message().len()));
    }
}
