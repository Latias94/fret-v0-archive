use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

use crate::CommandId;
use crate::application::{Application, PendingExtensionScopeClose};
use crate::code_epoch::CodeEpoch;
use crate::commands::CommandMeta;
use crate::handler::{HandlerCategory, HandlerId};
use crate::keymap::{Binding, KeymapBindingSignature};
use crate::menu::{Menu, MenuRole};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, OwnerKind};
use crate::resource::{
    OwnedResourceDescriptor, OwnedResourceMigrationCodecDescriptor, PreparedScopeOpen,
    ResourceError, ResourceId, ResourceMigrationError, ScopeError, ScopeId, ScopeKind,
};
use crate::restart::RuntimeEntryError;
use crate::subscription::{RuntimeSubscriptionRetention, SubscriptionId};
use crate::task::{RuntimeTaskRetention, TaskId};
use fret_core::time::{Duration, Instant};

use super::ExtensionContributionIdentity;
use super::activation::CurrentExtensionChildSessionAdmission;
use super::registrar::{
    CapabilityContribution, CommandContribution, KeymapContribution, MenuContribution,
    PointContribution, PointDeclaration, StagedContribution,
};
use super::scope_factory::OpeningScopeFactoryInvocation;
use super::{
    ActiveScopeFactory, Extension, ExtensionFailure, ExtensionId, ExtensionManifest,
    ExtensionPoint, ExtensionPointEntry, ExtensionPointError, ExtensionPointId,
    ExtensionScopeTarget, LocalContributionKey, ScopeFactoryId,
};

const DEFAULT_EXTENSION_ACTIVATION_TIMEOUT: Duration = Duration::from_secs(1);

#[cfg(test)]
static NEXT_TEST_EXTENSION_COORDINATE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResourceContributionRecord {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) target: ExtensionScopeTarget,
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) migration: Option<OwnedResourceMigrationCodecDescriptor>,
}

pub(crate) struct ActiveScopeResourceMutationQuery {
    pub(crate) extension: ExtensionId,
    pub(crate) local_key: LocalContributionKey,
    pub(crate) factory_local_key: LocalContributionKey,
    pub(crate) resource: OwnedResourceDescriptor,
    pub(crate) scope: ScopeId,
    pub(crate) origin: CodeOrigin,
    pub(crate) type_id: std::any::TypeId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtensionRecord {
    pub(crate) manifest: ExtensionManifest,
    pub(crate) resources: Vec<ResourceContributionRecord>,
    pub(crate) commands: Vec<CommandContribution>,
    pub(crate) keymaps: Vec<KeymapContribution>,
    pub(crate) menus: Vec<MenuContribution>,
    pub(crate) point_declarations: Vec<PointDeclaration>,
    pub(crate) point_entries: Vec<PointContribution>,
    pub(crate) capabilities: Vec<CapabilityContribution>,
}

impl ExtensionRecord {
    pub(crate) fn from_extension(extension: &Extension) -> Self {
        let mut record = Self {
            manifest: extension.manifest.clone(),
            resources: Vec::new(),
            commands: Vec::new(),
            keymaps: Vec::new(),
            menus: Vec::new(),
            point_declarations: Vec::new(),
            point_entries: Vec::new(),
            capabilities: Vec::new(),
        };
        for contribution in &extension.contributions {
            match contribution {
                StagedContribution::Resource(resource) => {
                    record.resources.push(ResourceContributionRecord {
                        local_key: resource.local_key,
                        target: resource.target,
                        descriptor: resource.descriptor.clone(),
                        migration: resource.migration_descriptor().cloned(),
                    });
                }
                StagedContribution::Command(command) => record.commands.push(command.clone()),
                StagedContribution::Keymap(keymap) => record.keymaps.push(keymap.clone()),
                StagedContribution::Menu(menu) => record.menus.push(menu.clone()),
                StagedContribution::PointDeclaration(point) => {
                    record.point_declarations.push(point.clone());
                }
                StagedContribution::PointEntry(entry) => {
                    record.point_entries.push(entry.clone());
                }
                StagedContribution::Capability(capability) => {
                    record.capabilities.push(capability.clone());
                }
            }
        }
        record.sort_contributions();
        record
    }

    fn sort_contributions(&mut self) {
        self.resources.sort_by_key(|value| value.local_key);
        self.commands.sort_by_key(|value| value.local_key);
        self.keymaps.sort_by_key(|value| value.local_key);
        self.menus.sort_by_key(|value| value.local_key);
        self.point_declarations.sort_by_key(|value| value.local_key);
        self.point_entries.sort_by_key(|value| value.local_key);
        self.capabilities.sort_by_key(|value| value.local_key());
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ExtensionSnapshot {
    pub(crate) extensions: BTreeMap<ExtensionId, ExtensionRecord>,
    pub(crate) topology: Vec<ExtensionId>,
}

impl ExtensionSnapshot {
    pub(crate) fn command(&self, command: &CommandId) -> Option<ExtensionCommand> {
        self.topology
            .iter()
            .filter_map(|extension| {
                self.extensions.get(extension).and_then(|record| {
                    record
                        .commands
                        .iter()
                        .rfind(|entry| &entry.command == command)
                        .map(|entry| ExtensionCommand {
                            provider: *extension,
                            local_key: entry.local_key,
                            command: entry.command.clone(),
                            metadata: entry.metadata.clone(),
                        })
                })
            })
            .next_back()
    }

    pub(crate) fn point_entries<T>(
        &self,
        scope: ScopeId,
        scope_kind: crate::resource::ScopeKind,
        scope_key: crate::resource::ScopeKey,
        point: ExtensionPoint<T>,
        owners: &BTreeMap<ExtensionId, Option<OwnerId>>,
        epoch: CodeEpoch,
    ) -> Result<Vec<ExtensionPointEntry<T>>, ExtensionPointError> {
        let expected = point.descriptor();
        self.point_entries_for_descriptor(scope, scope_kind, scope_key, &expected, owners, epoch)
    }

    pub(crate) fn validate_point_descriptor(
        &self,
        expected: &super::ExtensionPointDescriptor,
    ) -> Result<(), ExtensionPointError> {
        let declaration = self.extensions.values().find_map(|record| {
            record
                .point_declarations
                .iter()
                .find(|declaration| declaration.descriptor.id == expected.id)
        });
        let Some(declaration) = declaration else {
            return Err(ExtensionPointError::Missing { point: expected.id });
        };
        if declaration.descriptor != *expected {
            return Err(ExtensionPointError::DeclarationConflict { point: expected.id });
        }
        Ok(())
    }

    pub(crate) fn point_entries_for_descriptor<T>(
        &self,
        scope: ScopeId,
        scope_kind: crate::resource::ScopeKind,
        scope_key: crate::resource::ScopeKey,
        expected: &super::ExtensionPointDescriptor,
        owners: &BTreeMap<ExtensionId, Option<OwnerId>>,
        epoch: CodeEpoch,
    ) -> Result<Vec<ExtensionPointEntry<T>>, ExtensionPointError> {
        self.validate_point_descriptor(expected)?;
        let mut entries = Vec::new();
        for provider in &self.topology {
            let Some(record) = self.extensions.get(provider) else {
                continue;
            };
            let mut provider_entries: Vec<_> = record
                .point_entries
                .iter()
                .filter(|entry| {
                    entry.point.id == expected.id
                        && entry.target.kind() == scope_kind
                        && entry.target.key() == scope_key
                })
                .collect();
            provider_entries.sort_by_key(|entry| (Reverse(entry.priority), entry.local_key));
            let Some(owner) = owners.get(provider).copied().flatten() else {
                return Err(ExtensionPointError::ProviderUnavailable {
                    provider: *provider,
                });
            };
            entries.extend(provider_entries.into_iter().map(|entry| {
                ExtensionPointEntry::new(
                    entry.point.clone(),
                    *provider,
                    CodeOrigin::new(owner, epoch),
                    entry.local_key,
                    scope,
                    entry.payload.clone(),
                )
            }));
        }
        if expected.cardinality == super::ExtensionPointCardinality::Exclusive {
            let mut visible = None;
            for entry in entries {
                visible = Some(entry);
            }
            return Ok(visible.into_iter().collect());
        }
        Ok(entries)
    }

    pub(crate) fn validate_retained_point_entry<T>(
        &self,
        entry: &ExtensionPointEntry<T>,
        scope_kind: crate::resource::ScopeKind,
        scope_key: crate::resource::ScopeKey,
        owners: &BTreeMap<ExtensionId, Option<OwnerId>>,
    ) -> Result<(), ExtensionPointError> {
        let entry_unavailable = || ExtensionPointError::EntryUnavailable {
            point: entry.point_id(),
            provider: entry.provider(),
            local_key: entry.local_key(),
        };
        let Some(owner) = owners.get(&entry.provider()).copied().flatten() else {
            return Err(entry_unavailable());
        };
        if owner != entry.origin().owner() {
            return Err(entry_unavailable());
        }
        let Some(record) = self.extensions.get(&entry.provider()) else {
            return Err(entry_unavailable());
        };
        let declaration = self.extensions.values().find_map(|record| {
            record
                .point_declarations
                .iter()
                .find(|declaration| declaration.descriptor.id == entry.point_id())
        });
        let Some(declaration) = declaration else {
            return Err(ExtensionPointError::Missing {
                point: entry.point_id(),
            });
        };
        if declaration.descriptor != *entry.descriptor() {
            return Err(ExtensionPointError::DeclarationConflict {
                point: entry.point_id(),
            });
        }
        let matches_target =
            |target: ExtensionScopeTarget| target.kind() == scope_kind && target.key() == scope_key;
        let mut current = Vec::new();
        for provider in &self.topology {
            let Some(provider_record) = self.extensions.get(provider) else {
                continue;
            };
            let mut contributions: Vec<_> = provider_record
                .point_entries
                .iter()
                .filter(|contribution| {
                    contribution.point.id == entry.point_id() && matches_target(contribution.target)
                })
                .collect();
            contributions.sort_by_key(|contribution| {
                (Reverse(contribution.priority), contribution.local_key)
            });
            current.extend(
                contributions
                    .into_iter()
                    .map(|contribution| (*provider, contribution.local_key)),
            );
        }
        if !current.contains(&(record.manifest.id(), entry.local_key())) {
            return Err(ExtensionPointError::EntryUnavailable {
                point: entry.point_id(),
                provider: entry.provider(),
                local_key: entry.local_key(),
            });
        }
        if entry.descriptor().cardinality == super::ExtensionPointCardinality::Exclusive
            && current.last().copied() != Some((entry.provider(), entry.local_key()))
        {
            return Err(ExtensionPointError::EntryUnavailable {
                point: entry.point_id(),
                provider: entry.provider(),
                local_key: entry.local_key(),
            });
        }
        Ok(())
    }

    pub(crate) fn keymap_entries(&self) -> Vec<ExtensionKeymapEntry> {
        let mut entries = Vec::new();
        for provider in &self.topology {
            let Some(record) = self.extensions.get(provider) else {
                continue;
            };
            let mut provider_entries: Vec<_> = record.keymaps.iter().collect();
            provider_entries.sort_by_key(|entry| (Reverse(entry.priority), entry.local_key));
            entries.extend(
                provider_entries
                    .into_iter()
                    .map(|entry| ExtensionKeymapEntry {
                        provider: *provider,
                        local_key: entry.local_key,
                        binding: entry.binding.clone(),
                        mode: entry.mode,
                    }),
            );
        }
        visible_keymap_entries(entries)
    }

    pub(crate) fn menu_entries(&self) -> Vec<ExtensionMenuEntry> {
        let mut entries = Vec::new();
        for provider in &self.topology {
            let Some(record) = self.extensions.get(provider) else {
                continue;
            };
            let mut provider_entries: Vec<_> = record.menus.iter().collect();
            provider_entries.sort_by_key(|entry| (Reverse(entry.priority), entry.local_key));
            entries.extend(
                provider_entries
                    .into_iter()
                    .map(|entry| ExtensionMenuEntry {
                        provider: *provider,
                        local_key: entry.local_key,
                        menu: entry.menu.clone(),
                        mode: entry.mode,
                    }),
            );
        }
        visible_menu_entries(entries)
    }
}

fn visible_keymap_entries(entries: Vec<ExtensionKeymapEntry>) -> Vec<ExtensionKeymapEntry> {
    let mut visible = Vec::new();
    for entry in entries {
        let signature = KeymapBindingSignature {
            platform: entry.binding.platform,
            sequence: entry.binding.sequence.clone(),
            when: entry.binding.when.clone(),
        };
        if entry.mode == super::ContributionMode::Multiple {
            visible.push(entry);
        } else if let Some(position) = visible.iter().position(|current: &ExtensionKeymapEntry| {
            current.binding.platform == signature.platform
                && current.binding.sequence == signature.sequence
                && current.binding.when == signature.when
        }) {
            visible[position] = entry;
        } else {
            visible.push(entry);
        }
    }
    visible
}

fn visible_menu_entries(entries: Vec<ExtensionMenuEntry>) -> Vec<ExtensionMenuEntry> {
    let mut visible = Vec::new();
    for entry in entries {
        if entry.mode == super::ContributionMode::Multiple {
            visible.push(entry);
        } else if let Some(position) = visible.iter().position(|current: &ExtensionMenuEntry| {
            current.menu.title == entry.menu.title && current.menu.role == entry.menu.role
        }) {
            visible[position] = entry;
        } else {
            visible.push(entry);
        }
    }
    visible
}

pub(crate) struct LiveExtensionState {
    pub(crate) snapshot: Arc<ExtensionSnapshot>,
    pub(crate) owners: BTreeMap<ExtensionId, Option<OwnerId>>,
    pub(crate) activated_capabilities: BTreeMap<ExtensionId, ActivatedCapabilities>,
}

struct ExtensionSession {
    origin: CodeOrigin,
    state: ExtensionSessionState,
    required: BTreeMap<LocalContributionKey, super::ExtensionContributionKind>,
    pending_current_children: Option<Vec<ExtensionChildSessionKey>>,
    tasks: HashMap<TaskId, RuntimeTaskRetention>,
    subscriptions: HashMap<SubscriptionId, RuntimeSubscriptionRetention>,
}

/// Exact identity of one provider factory instance for one live scope generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct ExtensionChildSessionKey {
    extension: ExtensionId,
    factory_local_key: LocalContributionKey,
    scope: ScopeId,
}

impl ExtensionChildSessionKey {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U8a scope-factory coordinator constructs exact child-session keys"
        )
    )]
    pub(super) const fn new(
        extension: ExtensionId,
        factory_local_key: LocalContributionKey,
        scope: ScopeId,
    ) -> Self {
        Self {
            extension,
            factory_local_key,
            scope,
        }
    }
}

struct ExtensionChildSession {
    root_origin: CodeOrigin,
    origin: CodeOrigin,
    state: ExtensionChildSessionState,
    tasks: HashMap<TaskId, RuntimeTaskRetention>,
    subscriptions: HashMap<SubscriptionId, RuntimeSubscriptionRetention>,
}

/// One exact current-scope child requested from an authenticated activation context.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U8a per-scope factory authoring consumes this request"
    )
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct CurrentExtensionChildSessionRequest {
    factory_local_key: LocalContributionKey,
    scope: ScopeId,
    kind: ScopeKind,
}

impl CurrentExtensionChildSessionRequest {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory authoring constructs this request"
        )
    )]
    pub(super) const fn new(
        factory_local_key: LocalContributionKey,
        scope: ScopeId,
        kind: ScopeKind,
    ) -> Self {
        Self {
            factory_local_key,
            scope,
            kind,
        }
    }
}

/// Move-only activation authority for one exact child owner created by the runtime.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U8a per-scope factory activation consumes this authority"
    )
)]
#[derive(Debug)]
#[must_use = "activate or retain the exact child session until activation fails closed"]
pub(super) struct OpeningExtensionChildSession {
    key: ExtensionChildSessionKey,
    origin: CodeOrigin,
}

impl OpeningExtensionChildSession {
    pub(super) const fn extension(&self) -> ExtensionId {
        self.key.extension
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation reads the exact origin"
        )
    )]
    pub(super) const fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub(super) const fn factory_local_key(&self) -> LocalContributionKey {
        self.key.factory_local_key
    }

    pub(super) const fn scope(&self) -> ScopeId {
        self.key.scope
    }

    #[cfg(test)]
    const fn key(&self) -> ExtensionChildSessionKey {
        self.key
    }
}

/// Single-use authority for retiring one exact child-session owner and its reverse indexes.
#[derive(Debug)]
#[must_use = "finish the exact child owner retirement before discarding its close claim"]
pub(crate) struct ExtensionChildSessionCloseClaim {
    key: ExtensionChildSessionKey,
    root_origin: CodeOrigin,
    origin: CodeOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ExtensionChildSessionCloseAdmission {
    Fresh,
    FinalExitRecovery,
}

#[allow(
    dead_code,
    reason = "scope-close retry will recover the exact claim through this rejection"
)]
#[derive(Debug)]
pub(super) struct RejectedExtensionChildSessionCloseClaim {
    reason: ExtensionChildSessionError,
    claim: ExtensionChildSessionCloseClaim,
}

impl RejectedExtensionChildSessionCloseClaim {
    #[cfg(test)]
    pub(super) fn into_parts(
        self,
    ) -> (ExtensionChildSessionError, ExtensionChildSessionCloseClaim) {
        (self.reason, self.claim)
    }
}

impl ExtensionChildSessionCloseClaim {
    pub(super) const fn extension(&self) -> ExtensionId {
        self.key.extension
    }

    pub(super) const fn owner(&self) -> OwnerId {
        self.origin.owner()
    }
}

#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U8a child sessions are wired before public factory authoring"
    )
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtensionChildSessionState {
    Opening,
    Active,
    Closing,
}

impl ExtensionChildSessionState {
    const fn label(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Active => "active",
            Self::Closing => "closing",
        }
    }
}

#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U8a child sessions are wired before public factory authoring"
    )
)]
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ExtensionChildSessionError {
    #[error(transparent)]
    Scope(#[from] ScopeError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error(transparent)]
    Extension(#[from] ExtensionError),
    #[error("Extension {extension} has no active root session for child-scope activation")]
    RootSessionUnavailable { extension: ExtensionId },
    #[error(
        "Extension {extension} factory {factory_local_key} already has a child session for scope {scope:?}"
    )]
    Duplicate {
        extension: ExtensionId,
        factory_local_key: LocalContributionKey,
        scope: ScopeId,
    },
    #[error(
        "Extension {extension} factory {factory_local_key} child session for scope {scope:?} is stale"
    )]
    Stale {
        extension: ExtensionId,
        factory_local_key: LocalContributionKey,
        scope: ScopeId,
    },
    #[error(
        "Extension {extension} factory {factory_local_key} child session for scope {scope:?} cannot transition from {state}"
    )]
    InvalidTransition {
        extension: ExtensionId,
        factory_local_key: LocalContributionKey,
        scope: ScopeId,
        state: &'static str,
    },
    #[error("Extension {extension} already declared its current-scope child cohort")]
    CurrentCohortAlreadyDeclared { extension: ExtensionId },
    #[error("Extension {extension} current-scope child cohort is not exact")]
    CurrentCohortMismatch { extension: ExtensionId },
    #[error("Extension child-session indexes are inconsistent")]
    IndexInvariant,
    #[error("Extension child owner {owner:?} has not completed retirement")]
    OwnerNotRetired { owner: OwnerId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExtensionSessionState {
    Pending { deadline: Instant },
    Active,
    Failed,
    DeadlineExceeded,
}

impl ExtensionSession {
    fn new(origin: CodeOrigin, capabilities: &[CapabilityContribution], timeout: Duration) -> Self {
        let required = capabilities
            .iter()
            .map(|capability| (capability.local_key(), capability.kind()))
            .collect::<BTreeMap<_, _>>();
        let state = if required.is_empty() {
            ExtensionSessionState::Active
        } else {
            ExtensionSessionState::Pending {
                deadline: extension_activation_deadline(timeout),
            }
        };
        Self {
            origin,
            state,
            required,
            pending_current_children: None,
            tasks: HashMap::new(),
            subscriptions: HashMap::new(),
        }
    }

    fn is_pending(&self) -> bool {
        matches!(self.state, ExtensionSessionState::Pending { .. })
    }

    fn deadline(&self) -> Option<Instant> {
        match self.state {
            ExtensionSessionState::Pending { deadline } => Some(deadline),
            ExtensionSessionState::Active
            | ExtensionSessionState::Failed
            | ExtensionSessionState::DeadlineExceeded => None,
        }
    }
}

fn extension_activation_deadline(timeout: Duration) -> Instant {
    let started_at = Instant::now();
    let timeout = if timeout == Duration::MAX {
        DEFAULT_EXTENSION_ACTIVATION_TIMEOUT
    } else {
        timeout
    };
    started_at
        .checked_add(timeout)
        .or_else(|| started_at.checked_add(DEFAULT_EXTENSION_ACTIVATION_TIMEOUT))
        .expect("the finite default Extension activation timeout must fit this clock")
}

#[derive(Debug, Clone)]
pub(crate) struct ActivatedCapabilities {
    owner: OwnerId,
    bindings: BTreeMap<LocalContributionKey, CapabilityBinding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CapabilityBinding {
    Reserved(super::ExtensionContributionKind),
    Handler(HandlerId),
    Task(TaskId),
    Subscription(SubscriptionId),
    ScopeFactory(ScopeFactoryId),
    ScopeResourceMutation(ScopeFactoryId),
}

impl CapabilityBinding {
    const fn kind(self) -> super::ExtensionContributionKind {
        match self {
            Self::Reserved(kind) => kind,
            Self::Handler(_) => super::ExtensionContributionKind::Handler,
            Self::Task(_) => super::ExtensionContributionKind::Task,
            Self::Subscription(_) => super::ExtensionContributionKind::Subscription,
            Self::ScopeFactory(_) | Self::ScopeResourceMutation(_) => {
                super::ExtensionContributionKind::Registry
            }
        }
    }
}

impl Default for LiveExtensionState {
    fn default() -> Self {
        Self {
            snapshot: Arc::new(ExtensionSnapshot::default()),
            owners: BTreeMap::new(),
            activated_capabilities: BTreeMap::new(),
        }
    }
}

pub(crate) struct ExtensionLedger {
    pub(crate) live: LiveExtensionState,
    pub(crate) revision: u64,
    sessions: BTreeMap<ExtensionId, ExtensionSession>,
    root_extension_by_owner: HashMap<OwnerId, ExtensionId>,
    child_sessions: HashMap<ExtensionChildSessionKey, ExtensionChildSession>,
    child_session_by_owner: HashMap<OwnerId, ExtensionChildSessionKey>,
    child_sessions_by_scope: HashMap<ScopeId, BTreeMap<ExtensionContributionIdentity, OwnerId>>,
    child_sessions_by_extension: HashMap<ExtensionId, HashSet<ExtensionChildSessionKey>>,
    activation_timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LifecycleExtensionLedgerState {
    pub(crate) graph_extensions: usize,
    pub(crate) topology_entries: usize,
    pub(crate) owner_mappings: usize,
    pub(crate) activated_capability_sets: usize,
    pub(crate) root_sessions: usize,
    pub(crate) child_sessions: usize,
    pub(crate) root_reverse_owner_mappings: usize,
    pub(crate) child_reverse_owner_mappings: usize,
    pub(crate) child_scope_mappings: usize,
    pub(crate) child_extension_mappings: usize,
}

impl LifecycleExtensionLedgerState {
    pub(crate) const fn is_empty(self) -> bool {
        self.graph_extensions == 0
            && self.topology_entries == 0
            && self.owner_mappings == 0
            && self.activated_capability_sets == 0
            && self.root_sessions == 0
            && self.child_sessions == 0
            && self.root_reverse_owner_mappings == 0
            && self.child_reverse_owner_mappings == 0
            && self.child_scope_mappings == 0
            && self.child_extension_mappings == 0
    }
}

impl Default for ExtensionLedger {
    fn default() -> Self {
        Self {
            live: LiveExtensionState::default(),
            revision: 0,
            sessions: BTreeMap::new(),
            root_extension_by_owner: HashMap::new(),
            child_sessions: HashMap::new(),
            child_session_by_owner: HashMap::new(),
            child_sessions_by_scope: HashMap::new(),
            child_sessions_by_extension: HashMap::new(),
            activation_timeout: DEFAULT_EXTENSION_ACTIVATION_TIMEOUT,
        }
    }
}

impl ExtensionLedger {
    pub(crate) fn commit_owner_index(&mut self, owners: &BTreeMap<ExtensionId, Option<OwnerId>>) {
        self.sessions.retain(|extension, session| {
            owners.get(extension).copied().flatten() == Some(session.origin.owner())
        });

        self.root_extension_by_owner.clear();
        for (extension, owner) in owners {
            let Some(owner) = owner else {
                continue;
            };
            let replaced = self.root_extension_by_owner.insert(*owner, *extension);
            debug_assert!(
                replaced.is_none(),
                "one owner generation cannot back multiple live Extensions"
            );
        }
    }

    pub(crate) fn begin_opening_sessions(
        &mut self,
        snapshot: &ExtensionSnapshot,
        opening_origins: &BTreeMap<ExtensionId, CodeOrigin>,
        revision: u64,
    ) -> BTreeMap<ExtensionId, super::ExtensionActivation> {
        let mut activations = BTreeMap::new();
        for (extension, origin) in opening_origins {
            let record = snapshot
                .extensions
                .get(extension)
                .expect("an opening Extension must exist in the prepared snapshot");
            let session =
                ExtensionSession::new(*origin, &record.capabilities, self.activation_timeout);
            if session.is_pending() {
                activations.insert(
                    *extension,
                    super::ExtensionActivation::new(*extension, *origin, revision),
                );
            }
            let replaced = self.sessions.insert(*extension, session);
            debug_assert!(
                replaced.is_none(),
                "a prepared opening generation cannot retain the previous Extension session"
            );
        }
        activations
    }

    pub(crate) fn shutdown(&mut self) {
        self.sessions.clear();
        self.root_extension_by_owner.clear();
        self.child_sessions.clear();
        self.child_session_by_owner.clear();
        self.child_sessions_by_scope.clear();
        self.child_sessions_by_extension.clear();
        self.live = LiveExtensionState::default();
    }

    pub(crate) fn lifecycle_shutdown_state(&self) -> LifecycleExtensionLedgerState {
        LifecycleExtensionLedgerState {
            graph_extensions: self.live.snapshot.extensions.len(),
            topology_entries: self.live.snapshot.topology.len(),
            owner_mappings: self.live.owners.len(),
            activated_capability_sets: self.live.activated_capabilities.len(),
            root_sessions: self.sessions.len(),
            child_sessions: self.child_sessions.len(),
            root_reverse_owner_mappings: self.root_extension_by_owner.len(),
            child_reverse_owner_mappings: self.child_session_by_owner.len(),
            child_scope_mappings: self
                .child_sessions_by_scope
                .values()
                .map(BTreeMap::len)
                .sum(),
            child_extension_mappings: self
                .child_sessions_by_extension
                .values()
                .map(HashSet::len)
                .sum(),
        }
    }

    pub(crate) fn validate_lifecycle_shutdown_graph(&self) -> Result<(), ExtensionError> {
        let snapshot = self.live.snapshot.as_ref();
        if snapshot.extensions.is_empty() {
            if self.lifecycle_shutdown_state().is_empty() {
                return Ok(());
            }
            return Err(ExtensionError::LifecycleShutdownInvariant);
        }

        let extension_ids = snapshot.extensions.keys().copied().collect::<HashSet<_>>();
        let topology_ids = snapshot.topology.iter().copied().collect::<HashSet<_>>();
        if snapshot.topology.len() != snapshot.extensions.len()
            || topology_ids.len() != snapshot.topology.len()
            || topology_ids != extension_ids
            || self.live.owners.len() != extension_ids.len()
            || self.live.owners.keys().copied().collect::<HashSet<_>>() != extension_ids
            || self.sessions.len() != extension_ids.len()
            || self.sessions.keys().copied().collect::<HashSet<_>>() != extension_ids
            || self.root_extension_by_owner.len() != extension_ids.len()
            || self.live.owners.iter().any(|(extension, owner)| {
                owner.is_none()
                    || owner.and_then(|owner| self.root_extension_by_owner.get(&owner).copied())
                        != Some(*extension)
            })
            || self
                .live
                .activated_capabilities
                .keys()
                .any(|extension| !extension_ids.contains(extension))
            || !self.child_session_indexes_are_consistent()
        {
            return Err(ExtensionError::LifecycleShutdownInvariant);
        }
        Ok(())
    }

    pub(crate) fn next_activation_deadline(&self) -> Option<Instant> {
        self.sessions
            .values()
            .filter_map(ExtensionSession::deadline)
            .min()
    }

    pub(crate) fn expire_activation_deadlines(&mut self, observed_at: Instant) -> Vec<ExtensionId> {
        let mut expired = Vec::new();
        for (extension, session) in &mut self.sessions {
            if session
                .deadline()
                .is_some_and(|deadline| observed_at >= deadline)
            {
                session.state = ExtensionSessionState::DeadlineExceeded;
                expired.push(*extension);
            }
        }
        expired
    }

    pub(crate) fn pending_activation_extensions(&self) -> Vec<ExtensionId> {
        self.sessions
            .iter()
            .filter_map(|(extension, session)| session.is_pending().then_some(*extension))
            .collect()
    }

    pub(crate) fn validate_session_admission(
        &self,
        owner: OwnerId,
        kind: OwnerKind,
    ) -> Result<(), OwnerError> {
        if let Some(extension) = self.root_extension_by_owner.get(&owner) {
            if kind != OwnerKind::Extension {
                return Err(OwnerError::Poisoned { owner });
            }
            let Some(session) = self.sessions.get(extension) else {
                return Err(OwnerError::Poisoned { owner });
            };
            if session.origin.owner() != owner {
                return Err(OwnerError::Poisoned { owner });
            }
            return match session.state {
                ExtensionSessionState::Active => Ok(()),
                ExtensionSessionState::Pending { .. } => {
                    Err(OwnerError::ExtensionActivationPending { owner })
                }
                ExtensionSessionState::Failed | ExtensionSessionState::DeadlineExceeded => {
                    Err(OwnerError::Poisoned { owner })
                }
            };
        }

        if let Some(key) = self.child_session_by_owner.get(&owner) {
            if kind != OwnerKind::Extension {
                return Err(OwnerError::Poisoned { owner });
            }
            let Some(session) = self.child_sessions.get(key) else {
                return Err(OwnerError::Poisoned { owner });
            };
            let Some(root) = self.sessions.get(&key.extension) else {
                return Err(OwnerError::Poisoned { owner });
            };
            if session.origin.owner() != owner
                || root.origin != session.root_origin
                || self
                    .root_extension_by_owner
                    .get(&root.origin.owner())
                    .copied()
                    != Some(key.extension)
            {
                return Err(OwnerError::Poisoned { owner });
            }
            if matches!(
                root.state,
                ExtensionSessionState::Failed | ExtensionSessionState::DeadlineExceeded
            ) {
                return Err(OwnerError::Poisoned { owner });
            }
            return match session.state {
                ExtensionChildSessionState::Opening => {
                    Err(OwnerError::ExtensionActivationPending { owner })
                }
                ExtensionChildSessionState::Active => match root.state {
                    ExtensionSessionState::Pending { .. } => {
                        Err(OwnerError::ExtensionActivationPending { owner })
                    }
                    ExtensionSessionState::Active => Ok(()),
                    ExtensionSessionState::Failed | ExtensionSessionState::DeadlineExceeded => {
                        unreachable!("failed root sessions are rejected before child admission")
                    }
                },
                ExtensionChildSessionState::Closing => Err(OwnerError::Closing { owner }),
            };
        }

        if kind == OwnerKind::Extension {
            Err(OwnerError::Poisoned { owner })
        } else {
            Ok(())
        }
    }

    #[cfg(test)]
    pub(crate) fn set_activation_timeout(&mut self, timeout: Duration) {
        self.activation_timeout = timeout;
    }

    pub(crate) fn has_scope_contribution(&self, target: ExtensionScopeTarget) -> bool {
        self.live.snapshot.extensions.values().any(|record| {
            record
                .resources
                .iter()
                .any(|resource| resource.target == target)
                || record
                    .point_entries
                    .iter()
                    .any(|entry| entry.target == target)
        })
    }

    pub(crate) fn owner(&self, extension: ExtensionId) -> Result<OwnerId, ExtensionError> {
        let Some(owner) = self.live.owners.get(&extension) else {
            return Err(ExtensionError::MissingExtension { extension });
        };
        owner.ok_or(ExtensionError::OwnerMappingMissing { extension })
    }

    pub(crate) fn extension_for_owner(&self, owner: OwnerId) -> Option<ExtensionId> {
        self.root_extension_by_owner
            .get(&owner)
            .copied()
            .or_else(|| {
                self.child_session_by_owner
                    .get(&owner)
                    .map(|key| key.extension)
            })
    }

    #[cfg(test)]
    pub(crate) fn bind_owner_for_test(&mut self, extension: ExtensionId, origin: CodeOrigin) {
        let owner = origin.owner();
        let replaced = self.root_extension_by_owner.insert(owner, extension);
        assert!(
            replaced.is_none() || replaced == Some(extension),
            "one test owner generation cannot represent multiple Extensions"
        );
        self.sessions.insert(
            extension,
            ExtensionSession::new(origin, &[], self.activation_timeout),
        );
    }

    #[cfg(test)]
    fn bind_active_child_for_test(
        &mut self,
        key: ExtensionChildSessionKey,
        root_origin: CodeOrigin,
        origin: CodeOrigin,
    ) {
        let root = self
            .sessions
            .get(&key.extension)
            .expect("a test child session requires its exact root session");
        assert_eq!(root.origin, root_origin);
        assert_eq!(root.state, ExtensionSessionState::Active);
        assert_eq!(
            self.root_extension_by_owner.get(&root_origin.owner()),
            Some(&key.extension)
        );
        assert!(!self.child_sessions.contains_key(&key));
        assert!(!self.child_session_by_owner.contains_key(&origin.owner()));
        let session = ExtensionChildSession {
            root_origin,
            origin,
            state: ExtensionChildSessionState::Active,
            tasks: HashMap::new(),
            subscriptions: HashMap::new(),
        };
        self.child_sessions.insert(key, session);
        self.child_session_by_owner.insert(origin.owner(), key);
        self.child_sessions_by_scope
            .entry(key.scope)
            .or_default()
            .insert(
                ExtensionContributionIdentity::new(key.extension, key.factory_local_key),
                origin.owner(),
            );
        self.child_sessions_by_extension
            .entry(key.extension)
            .or_default()
            .insert(key);
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation owns this preflight"
        )
    )]
    fn validate_current_child_session_cohort(
        &self,
        extension: ExtensionId,
        root_origin: CodeOrigin,
        revision: u64,
        keys: &[ExtensionChildSessionKey],
    ) -> Result<(), ExtensionChildSessionError> {
        let Some(root) = self.sessions.get(&extension) else {
            return Err(ExtensionChildSessionError::RootSessionUnavailable { extension });
        };
        if self.revision != revision
            || root.origin != root_origin
            || !root.is_pending()
            || self
                .root_extension_by_owner
                .get(&root.origin.owner())
                .copied()
                != Some(extension)
        {
            return Err(ExtensionChildSessionError::RootSessionUnavailable { extension });
        }
        if root.pending_current_children.is_some() {
            return Err(ExtensionChildSessionError::CurrentCohortAlreadyDeclared { extension });
        }
        let mut unique = HashSet::with_capacity(keys.len());
        for key in keys {
            if key.extension != extension || !unique.insert(*key) {
                return Err(ExtensionChildSessionError::CurrentCohortMismatch { extension });
            }
            if self.child_sessions.contains_key(key)
                || self
                    .child_sessions_by_scope
                    .get(&key.scope)
                    .is_some_and(|children| {
                        children.contains_key(&ExtensionContributionIdentity::new(
                            key.extension,
                            key.factory_local_key,
                        ))
                    })
            {
                return Err(ExtensionChildSessionError::Duplicate {
                    extension,
                    factory_local_key: key.factory_local_key,
                    scope: key.scope,
                });
            }
        }
        Ok(())
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation owns this cohort"
        )
    )]
    fn begin_current_child_session_cohort(
        &mut self,
        extension: ExtensionId,
        root_origin: CodeOrigin,
        revision: u64,
        children: Vec<(ExtensionChildSessionKey, CodeOrigin)>,
    ) -> Result<Vec<OpeningExtensionChildSession>, ExtensionChildSessionError> {
        let keys = children.iter().map(|(key, _)| *key).collect::<Vec<_>>();
        self.validate_current_child_session_cohort(extension, root_origin, revision, &keys)?;
        if children.iter().any(|(_, origin)| {
            origin.owner() == root_origin.owner()
                || origin.epoch() != root_origin.epoch()
                || self.root_extension_by_owner.contains_key(&origin.owner())
                || self.child_session_by_owner.contains_key(&origin.owner())
        }) {
            return Err(ExtensionChildSessionError::CurrentCohortMismatch { extension });
        }

        self.sessions
            .get_mut(&extension)
            .expect("a validated child cohort retains its root session")
            .pending_current_children = Some(keys.clone());
        let mut opening = Vec::with_capacity(children.len());
        for (key, origin) in children {
            let session = ExtensionChildSession {
                root_origin,
                origin,
                state: ExtensionChildSessionState::Opening,
                tasks: HashMap::new(),
                subscriptions: HashMap::new(),
            };
            let replaced = self.child_sessions.insert(key, session);
            debug_assert!(replaced.is_none());
            let replaced = self.child_session_by_owner.insert(origin.owner(), key);
            debug_assert!(replaced.is_none());
            let replaced = self
                .child_sessions_by_scope
                .entry(key.scope)
                .or_default()
                .insert(
                    ExtensionContributionIdentity::new(key.extension, key.factory_local_key),
                    origin.owner(),
                );
            debug_assert!(replaced.is_none());
            let inserted = self
                .child_sessions_by_extension
                .entry(key.extension)
                .or_default()
                .insert(key);
            debug_assert!(inserted);
            opening.push(OpeningExtensionChildSession { key, origin });
        }
        Ok(opening)
    }

    fn validate_future_child_session_cohort(
        &self,
        scope: ScopeId,
        kind: ScopeKind,
        factories: &[ActiveScopeFactory],
    ) -> Result<(), ExtensionChildSessionError> {
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let mut unique = HashSet::with_capacity(factories.len());
        for factory in factories {
            if factory.selector().scope_kind() != kind
                || !unique.insert((factory.extension, factory.local_key))
            {
                return Err(ExtensionChildSessionError::IndexInvariant);
            }
            let Some(root) = self.sessions.get(&factory.extension) else {
                return Err(ExtensionChildSessionError::RootSessionUnavailable {
                    extension: factory.extension,
                });
            };
            let binding_is_current = self
                .live
                .activated_capabilities
                .get(&factory.extension)
                .is_some_and(|activated| {
                    activated.owner == root.origin.owner()
                        && activated.bindings.get(&factory.local_key).copied()
                            == Some(CapabilityBinding::ScopeFactory(factory.id))
                });
            if root.state != ExtensionSessionState::Active
                || root.origin != factory.id.origin()
                || self
                    .root_extension_by_owner
                    .get(&root.origin.owner())
                    .copied()
                    != Some(factory.extension)
                || self.live.owners.get(&factory.extension).copied().flatten()
                    != Some(root.origin.owner())
                || !binding_is_current
            {
                return Err(ExtensionChildSessionError::RootSessionUnavailable {
                    extension: factory.extension,
                });
            }
            let key = ExtensionChildSessionKey::new(factory.extension, factory.local_key, scope);
            let identity = ExtensionContributionIdentity::new(factory.extension, factory.local_key);
            if self.child_sessions.contains_key(&key)
                || self
                    .child_sessions_by_scope
                    .get(&scope)
                    .is_some_and(|children| children.contains_key(&identity))
            {
                return Err(ExtensionChildSessionError::Duplicate {
                    extension: factory.extension,
                    factory_local_key: factory.local_key,
                    scope,
                });
            }
        }
        Ok(())
    }

    fn begin_future_child_session_cohort(
        &mut self,
        scope: ScopeId,
        kind: ScopeKind,
        children: Vec<(ActiveScopeFactory, CodeOrigin)>,
    ) -> Result<Vec<OpeningExtensionChildSession>, ExtensionChildSessionError> {
        let factories = children
            .iter()
            .map(|(factory, _)| factory.clone())
            .collect::<Vec<_>>();
        self.validate_future_child_session_cohort(scope, kind, &factories)?;
        if children.iter().any(|(factory, origin)| {
            origin.owner() == factory.id.origin().owner()
                || origin.epoch() != factory.id.origin().epoch()
                || self.root_extension_by_owner.contains_key(&origin.owner())
                || self.child_session_by_owner.contains_key(&origin.owner())
        }) {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }

        let mut opening = Vec::with_capacity(children.len());
        for (factory, origin) in children {
            let key = ExtensionChildSessionKey::new(factory.extension, factory.local_key, scope);
            let session = ExtensionChildSession {
                root_origin: factory.id.origin(),
                origin,
                state: ExtensionChildSessionState::Opening,
                tasks: HashMap::new(),
                subscriptions: HashMap::new(),
            };
            let replaced = self.child_sessions.insert(key, session);
            debug_assert!(replaced.is_none());
            let replaced = self.child_session_by_owner.insert(origin.owner(), key);
            debug_assert!(replaced.is_none());
            let replaced = self
                .child_sessions_by_scope
                .entry(scope)
                .or_default()
                .insert(
                    ExtensionContributionIdentity::new(factory.extension, factory.local_key),
                    origin.owner(),
                );
            debug_assert!(replaced.is_none());
            let inserted = self
                .child_sessions_by_extension
                .entry(factory.extension)
                .or_default()
                .insert(key);
            debug_assert!(inserted);
            opening.push(OpeningExtensionChildSession { key, origin });
        }
        Ok(opening)
    }

    fn activate_future_child_session_cohort(
        &mut self,
        opening: Vec<OpeningExtensionChildSession>,
    ) -> Result<(), ExtensionChildSessionError> {
        let mut unique = HashSet::with_capacity(opening.len());
        for child in &opening {
            let key = child.key;
            if !unique.insert(key) {
                return Err(ExtensionChildSessionError::IndexInvariant);
            }
            let Some(session) = self.child_sessions.get(&key) else {
                return Err(Self::stale_child_session(key));
            };
            let Some(root) = self.sessions.get(&key.extension) else {
                return Err(Self::stale_child_session(key));
            };
            let identity = ExtensionContributionIdentity::new(key.extension, key.factory_local_key);
            if session.state != ExtensionChildSessionState::Opening
                || session.origin != child.origin
                || root.state != ExtensionSessionState::Active
                || root.origin != session.root_origin
                || self
                    .root_extension_by_owner
                    .get(&root.origin.owner())
                    .copied()
                    != Some(key.extension)
                || self
                    .child_session_by_owner
                    .get(&child.origin.owner())
                    .copied()
                    != Some(key)
                || self
                    .child_sessions_by_scope
                    .get(&key.scope)
                    .and_then(|children| children.get(&identity))
                    .copied()
                    != Some(child.origin.owner())
            {
                return Err(Self::stale_child_session(key));
            }
        }
        for child in opening {
            self.child_sessions
                .get_mut(&child.key)
                .expect("a cohort-validated future child session remains live")
                .state = ExtensionChildSessionState::Active;
        }
        Ok(())
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation consumes this authority"
        )
    )]
    fn activate_child_session(
        &mut self,
        opening: OpeningExtensionChildSession,
    ) -> Result<(), ExtensionChildSessionError> {
        let key = opening.key;
        let origin = opening.origin;
        let Some(session) = self.child_sessions.get(&key) else {
            return Err(Self::stale_child_session(key));
        };
        let root_is_current = self.sessions.get(&key.extension).is_some_and(|root| {
            root.origin == session.root_origin
                && root.is_pending()
                && root
                    .pending_current_children
                    .as_ref()
                    .is_some_and(|pending| pending.contains(&key))
                && self
                    .root_extension_by_owner
                    .get(&root.origin.owner())
                    .copied()
                    == Some(key.extension)
        });
        if session.origin != origin
            || !root_is_current
            || self.child_session_by_owner.get(&origin.owner()).copied() != Some(key)
        {
            return Err(Self::stale_child_session(key));
        }
        if session.state != ExtensionChildSessionState::Opening {
            return Err(Self::invalid_child_session_transition(key, session.state));
        }
        self.child_sessions
            .get_mut(&key)
            .expect("a validated child session must remain installed")
            .state = ExtensionChildSessionState::Active;
        let pending = self
            .sessions
            .get_mut(&key.extension)
            .expect("a validated child session retains its root session")
            .pending_current_children
            .as_mut()
            .expect("a current child session belongs to one activation cohort");
        pending.retain(|candidate| *candidate != key);
        Ok(())
    }

    fn activate_current_child_session_cohort(
        &mut self,
        opening: Vec<OpeningExtensionChildSession>,
    ) -> Result<(), ExtensionChildSessionError> {
        if opening.is_empty() {
            return Ok(());
        }
        let extension = opening[0].key.extension;
        let mut unique = HashSet::with_capacity(opening.len());
        for child in &opening {
            let key = child.key;
            if key.extension != extension || !unique.insert(key) {
                return Err(ExtensionChildSessionError::IndexInvariant);
            }
            let Some(session) = self.child_sessions.get(&key) else {
                return Err(Self::stale_child_session(key));
            };
            let root_is_current = self.sessions.get(&extension).is_some_and(|root| {
                root.origin == session.root_origin
                    && root.is_pending()
                    && root
                        .pending_current_children
                        .as_ref()
                        .is_some_and(|pending| pending.contains(&key))
                    && self
                        .root_extension_by_owner
                        .get(&root.origin.owner())
                        .copied()
                        == Some(extension)
            });
            if session.state != ExtensionChildSessionState::Opening
                || session.origin != child.origin
                || !root_is_current
                || self
                    .child_session_by_owner
                    .get(&child.origin.owner())
                    .copied()
                    != Some(key)
            {
                return Err(Self::stale_child_session(key));
            }
        }

        for child in &opening {
            self.child_sessions
                .get_mut(&child.key)
                .expect("a cohort-validated current child session remains live")
                .state = ExtensionChildSessionState::Active;
        }
        let pending = self
            .sessions
            .get_mut(&extension)
            .expect("a current child cohort retains its root session")
            .pending_current_children
            .as_mut()
            .expect("a current child cohort retains its activation barrier");
        pending.retain(|candidate| !unique.contains(candidate));
        Ok(())
    }

    pub(super) fn validate_scope_factory_invocation(
        &self,
        invocation: &OpeningScopeFactoryInvocation,
    ) -> Result<(), ExtensionChildSessionError> {
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let factory = invocation.factory();
        let opening = invocation.opening();
        let key =
            ExtensionChildSessionKey::new(factory.extension, factory.local_key, opening.scope());
        if opening.extension() != factory.extension
            || opening.factory_local_key() != factory.local_key
        {
            return Err(Self::stale_child_session(key));
        }
        let Some(child) = self.child_sessions.get(&key) else {
            return Err(Self::stale_child_session(key));
        };
        let Some(root) = self.sessions.get(&factory.extension) else {
            return Err(ExtensionChildSessionError::RootSessionUnavailable {
                extension: factory.extension,
            });
        };
        let root_accepts_invocation = match root.state {
            ExtensionSessionState::Pending { .. } => root
                .pending_current_children
                .as_ref()
                .is_some_and(|pending| pending.contains(&key)),
            ExtensionSessionState::Active => true,
            ExtensionSessionState::Failed | ExtensionSessionState::DeadlineExceeded => false,
        };
        let descriptor_is_current = self
            .live
            .snapshot
            .extensions
            .get(&factory.extension)
            .and_then(|record| {
                record
                    .capabilities
                    .iter()
                    .find(|capability| capability.local_key() == factory.local_key)
            })
            .and_then(|capability| capability.scope_factory_descriptor())
            == Some(&factory.descriptor);
        let binding_is_current = self
            .live
            .activated_capabilities
            .get(&factory.extension)
            .is_some_and(|activated| {
                activated.owner == root.origin.owner()
                    && activated.bindings.get(&factory.local_key).copied()
                        == Some(CapabilityBinding::ScopeFactory(factory.id))
            });
        let identity = ExtensionContributionIdentity::new(factory.extension, factory.local_key);
        if child.state != ExtensionChildSessionState::Opening
            || child.origin != opening.origin()
            || child.root_origin != factory.id.origin()
            || root.origin != factory.id.origin()
            || !root_accepts_invocation
            || !descriptor_is_current
            || !binding_is_current
            || self
                .root_extension_by_owner
                .get(&root.origin.owner())
                .copied()
                != Some(factory.extension)
            || self
                .child_session_by_owner
                .get(&opening.origin().owner())
                .copied()
                != Some(key)
            || self
                .child_sessions_by_scope
                .get(&opening.scope())
                .and_then(|children| children.get(&identity))
                .copied()
                != Some(opening.origin().owner())
        {
            return Err(Self::stale_child_session(key));
        }
        Ok(())
    }

    fn validate_child_session_close(
        &self,
        key: ExtensionChildSessionKey,
        admission: ExtensionChildSessionCloseAdmission,
    ) -> Result<(CodeOrigin, CodeOrigin), ExtensionChildSessionError> {
        let Some(session) = self.child_sessions.get(&key) else {
            return Err(Self::stale_child_session(key));
        };
        if session.state == ExtensionChildSessionState::Closing
            && admission == ExtensionChildSessionCloseAdmission::Fresh
        {
            return Err(Self::invalid_child_session_transition(key, session.state));
        }
        let identity = ExtensionContributionIdentity::new(key.extension, key.factory_local_key);
        if self
            .child_session_by_owner
            .get(&session.origin.owner())
            .copied()
            != Some(key)
            || self
                .child_sessions_by_scope
                .get(&key.scope)
                .and_then(|children| children.get(&identity))
                .copied()
                != Some(session.origin.owner())
            || !self
                .child_sessions_by_extension
                .get(&key.extension)
                .is_some_and(|children| children.contains(&key))
            || !self.sessions.get(&key.extension).is_some_and(|root| {
                root.origin == session.root_origin
                    && self
                        .root_extension_by_owner
                        .get(&root.origin.owner())
                        .copied()
                        == Some(key.extension)
            })
        {
            return Err(Self::stale_child_session(key));
        }
        Ok((session.root_origin, session.origin))
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a scope-close coordination claims one exact child session"
        )
    )]
    fn claim_child_session_close(
        &mut self,
        key: ExtensionChildSessionKey,
    ) -> Result<ExtensionChildSessionCloseClaim, ExtensionChildSessionError> {
        let (root_origin, origin) =
            self.validate_child_session_close(key, ExtensionChildSessionCloseAdmission::Fresh)?;
        self.child_sessions
            .get_mut(&key)
            .expect("a validated child session remains live")
            .state = ExtensionChildSessionState::Closing;
        Ok(ExtensionChildSessionCloseClaim {
            key,
            root_origin,
            origin,
        })
    }

    fn child_session_keys_for_extensions(
        &self,
        extensions: &[ExtensionId],
    ) -> Result<Vec<ExtensionChildSessionKey>, ExtensionChildSessionError> {
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let mut keys = Vec::new();
        let mut unique = HashSet::new();
        for extension in extensions {
            if let Some(children) = self.child_sessions_by_extension.get(extension) {
                keys.extend(children.iter().copied().filter(|key| unique.insert(*key)));
            }
        }
        Ok(keys)
    }

    fn child_session_keys_for_scope(
        &self,
        scope: ScopeId,
    ) -> Result<Vec<ExtensionChildSessionKey>, ExtensionChildSessionError> {
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        Ok(self
            .child_sessions
            .keys()
            .copied()
            .filter(|key| key.scope == scope)
            .collect())
    }

    pub(super) fn child_session_owners_for_scope(
        &self,
        scope: ScopeId,
    ) -> Result<Vec<OwnerId>, ExtensionChildSessionError> {
        let keys = self.child_session_keys_for_scope(scope)?;
        keys.into_iter()
            .map(|key| {
                self.child_sessions
                    .get(&key)
                    .map(|session| session.origin.owner())
                    .ok_or_else(|| Self::stale_child_session(key))
            })
            .collect()
    }

    pub(crate) fn child_session_scope_for_owner(&self, owner: OwnerId) -> Option<ScopeId> {
        self.child_session_by_owner.get(&owner).map(|key| key.scope)
    }

    fn claim_child_sessions_in_order(
        &mut self,
        keys: &[ExtensionChildSessionKey],
        admission: ExtensionChildSessionCloseAdmission,
    ) -> Result<Vec<ExtensionChildSessionCloseClaim>, ExtensionChildSessionError> {
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let mut unique = HashSet::with_capacity(keys.len());
        let mut validated = Vec::with_capacity(keys.len());
        for key in keys {
            if !unique.insert(*key) {
                return Err(ExtensionChildSessionError::IndexInvariant);
            }
            let (root_origin, origin) = self.validate_child_session_close(*key, admission)?;
            validated.push((*key, root_origin, origin));
        }
        let claims = validated
            .iter()
            .map(
                |(key, root_origin, origin)| ExtensionChildSessionCloseClaim {
                    key: *key,
                    root_origin: *root_origin,
                    origin: *origin,
                },
            )
            .collect::<Vec<_>>();
        for (key, _, _) in &validated {
            self.child_sessions
                .get_mut(key)
                .expect("a batch-validated child session remains live")
                .state = ExtensionChildSessionState::Closing;
        }
        Ok(claims)
    }

    pub(super) fn finish_child_session_close(
        &mut self,
        claim: &ExtensionChildSessionCloseClaim,
    ) -> Result<(), ExtensionChildSessionError> {
        let key = claim.key;
        let origin = claim.origin;
        let Some(session) = self.child_sessions.get(&key) else {
            return Err(Self::stale_child_session(key));
        };
        if session.state != ExtensionChildSessionState::Closing {
            return Err(Self::invalid_child_session_transition(key, session.state));
        }
        let identity = ExtensionContributionIdentity::new(key.extension, key.factory_local_key);
        if session.origin != origin
            || session.root_origin != claim.root_origin
            || !session.tasks.is_empty()
            || !session.subscriptions.is_empty()
            || self.child_session_by_owner.get(&origin.owner()).copied() != Some(key)
            || self
                .child_sessions_by_scope
                .get(&key.scope)
                .and_then(|children| children.get(&identity))
                .copied()
                != Some(origin.owner())
            || !self
                .child_sessions_by_extension
                .get(&key.extension)
                .is_some_and(|children| children.contains(&key))
        {
            return Err(Self::stale_child_session(key));
        }

        self.child_sessions.remove(&key);
        let removed = self.child_session_by_owner.remove(&origin.owner());
        debug_assert_eq!(removed, Some(key));
        let remove_scope = self
            .child_sessions_by_scope
            .get_mut(&key.scope)
            .is_some_and(|children| {
                let removed = children.remove(&identity);
                debug_assert_eq!(removed, Some(origin.owner()));
                children.is_empty()
            });
        if remove_scope {
            self.child_sessions_by_scope.remove(&key.scope);
        }
        let remove_extension = self
            .child_sessions_by_extension
            .get_mut(&key.extension)
            .is_some_and(|children| {
                let removed = children.remove(&key);
                debug_assert!(removed);
                children.is_empty()
            });
        if remove_extension {
            self.child_sessions_by_extension.remove(&key.extension);
        }
        Ok(())
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a scope-close coordination consumes this reverse index"
        )
    )]
    pub(super) fn child_keys_for_scope(&self, scope: ScopeId) -> Vec<ExtensionChildSessionKey> {
        self.child_sessions_by_scope
            .get(&scope)
            .map(|children| {
                children
                    .values()
                    .filter_map(|owner| self.child_session_by_owner.get(owner).copied())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn child_session_indexes_are_consistent(&self) -> bool {
        let canonical = self.child_sessions.len();
        if self.child_session_by_owner.len() != canonical
            || self
                .child_sessions_by_scope
                .values()
                .map(BTreeMap::len)
                .sum::<usize>()
                != canonical
            || self
                .child_sessions_by_extension
                .values()
                .map(HashSet::len)
                .sum::<usize>()
                != canonical
        {
            return false;
        }
        self.child_sessions.iter().all(|(key, session)| {
            self.child_session_by_owner
                .get(&session.origin.owner())
                .copied()
                == Some(*key)
                && self
                    .child_sessions_by_scope
                    .get(&key.scope)
                    .and_then(|children| {
                        children.get(&ExtensionContributionIdentity::new(
                            key.extension,
                            key.factory_local_key,
                        ))
                    })
                    .copied()
                    == Some(session.origin.owner())
                && self
                    .child_sessions_by_extension
                    .get(&key.extension)
                    .is_some_and(|children| children.contains(key))
                && self.sessions.get(&key.extension).is_some_and(|root| {
                    root.origin == session.root_origin
                        && self
                            .root_extension_by_owner
                            .get(&root.origin.owner())
                            .copied()
                            == Some(key.extension)
                })
        })
    }

    pub(crate) fn child_sessions_match_owner_index(
        &self,
        owners: &BTreeMap<ExtensionId, Option<OwnerId>>,
    ) -> bool {
        self.child_session_indexes_are_consistent()
            && self.child_sessions.iter().all(|(key, session)| {
                owners.get(&key.extension).copied().flatten() == Some(session.root_origin.owner())
            })
    }

    fn stale_child_session(key: ExtensionChildSessionKey) -> ExtensionChildSessionError {
        ExtensionChildSessionError::Stale {
            extension: key.extension,
            factory_local_key: key.factory_local_key,
            scope: key.scope,
        }
    }

    fn invalid_child_session_transition(
        key: ExtensionChildSessionKey,
        state: ExtensionChildSessionState,
    ) -> ExtensionChildSessionError {
        ExtensionChildSessionError::InvalidTransition {
            extension: key.extension,
            factory_local_key: key.factory_local_key,
            scope: key.scope,
            state: state.label(),
        }
    }

    pub(crate) fn begin_activation(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        observed_at: Instant,
    ) -> Result<(), ExtensionError> {
        let owner = self.owner(extension)?;
        if owner != origin.owner() {
            return Err(ExtensionError::StaleActivation { extension });
        }
        let session = self
            .sessions
            .get_mut(&extension)
            .ok_or(ExtensionError::StaleActivation { extension })?;
        if session.origin != origin {
            return Err(ExtensionError::StaleActivation { extension });
        }
        if session.state == ExtensionSessionState::DeadlineExceeded {
            return Err(ExtensionError::ActivationDeadlineExceeded { extension });
        }
        if !session.is_pending() {
            return Err(ExtensionError::StaleActivation { extension });
        }
        if session
            .deadline()
            .is_some_and(|deadline| observed_at >= deadline)
        {
            session.state = ExtensionSessionState::DeadlineExceeded;
            return Err(ExtensionError::ActivationDeadlineExceeded { extension });
        }
        Ok(())
    }

    pub(crate) fn complete_activation(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        observed_at: Instant,
    ) -> Result<(), ExtensionError> {
        self.begin_activation(extension, origin, observed_at)?;
        let activated = self.live.activated_capabilities.get(&extension);
        let session = self
            .sessions
            .get_mut(&extension)
            .expect("a validated activation retains its root session");
        let pending = session
            .required
            .keys()
            .copied()
            .filter(|local_key| {
                !matches!(
                    activated.and_then(|activated| activated.bindings.get(local_key)),
                    Some(CapabilityBinding::Handler(_))
                        | Some(CapabilityBinding::Task(_))
                        | Some(CapabilityBinding::Subscription(_))
                        | Some(CapabilityBinding::ScopeFactory(_))
                        | Some(CapabilityBinding::ScopeResourceMutation(_))
                )
            })
            .collect::<Vec<_>>();
        if !pending.is_empty() {
            return Err(ExtensionError::RequiredActivationIncomplete { extension, pending });
        }
        if let Some(pending) = session
            .pending_current_children
            .as_ref()
            .filter(|pending| !pending.is_empty())
        {
            return Err(ExtensionError::ChildActivationIncomplete {
                extension,
                scopes: pending.iter().map(|key| key.scope).collect(),
            });
        }
        session.pending_current_children = None;
        session.state = ExtensionSessionState::Active;
        Ok(())
    }

    pub(crate) fn finish_failed_activation(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        observed_at: Instant,
    ) -> Result<bool, ExtensionError> {
        let owner = self.owner(extension)?;
        if owner != origin.owner() {
            return Err(ExtensionError::StaleActivation { extension });
        }
        let session = self
            .sessions
            .get_mut(&extension)
            .ok_or(ExtensionError::StaleActivation { extension })?;
        if session.origin != origin {
            return Err(ExtensionError::StaleActivation { extension });
        }
        match session.state {
            ExtensionSessionState::DeadlineExceeded => Ok(true),
            ExtensionSessionState::Pending { deadline } if observed_at >= deadline => {
                session.state = ExtensionSessionState::DeadlineExceeded;
                Ok(true)
            }
            ExtensionSessionState::Pending { .. } => {
                session.state = ExtensionSessionState::Failed;
                Ok(false)
            }
            ExtensionSessionState::Active | ExtensionSessionState::Failed => {
                Err(ExtensionError::StaleActivation { extension })
            }
        }
    }

    pub(crate) fn claim_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        kind: super::ExtensionContributionKind,
    ) -> Result<(), ExtensionError> {
        self.begin_activation(extension, origin, Instant::now())?;
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let declared = record
            .capabilities
            .iter()
            .any(|capability| capability.local_key() == local_key && capability.kind() == kind);
        if !declared {
            return Err(ExtensionError::CapabilityNotDeclared {
                extension,
                local_key,
                kind,
            });
        }
        self.reserve_capability(extension, origin, local_key, kind)
    }

    pub(crate) fn claim_handler_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        category: HandlerCategory,
    ) -> Result<(), ExtensionError> {
        self.begin_activation(extension, origin, Instant::now())?;
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let Some(declaration) = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == local_key)
        else {
            return Err(ExtensionError::CapabilityNotDeclared {
                extension,
                local_key,
                kind: super::ExtensionContributionKind::Handler,
            });
        };
        let Some(declared_category) = declaration.handler_category() else {
            return Err(ExtensionError::CapabilityNotDeclared {
                extension,
                local_key,
                kind: super::ExtensionContributionKind::Handler,
            });
        };
        if declared_category != category {
            return Err(ExtensionError::HandlerCategoryMismatch {
                extension,
                local_key,
                declared: declared_category,
                requested: category,
            });
        }
        self.reserve_capability(
            extension,
            origin,
            local_key,
            super::ExtensionContributionKind::Handler,
        )
    }

    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    pub(crate) fn claim_scope_factory_capability(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        local_key: LocalContributionKey,
        descriptor: &super::ScopeFactoryDescriptor,
    ) -> Result<(), ExtensionError> {
        self.begin_activation(extension, origin, Instant::now())?;
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let Some(declared) = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == local_key)
            .and_then(|capability| capability.scope_factory_descriptor())
        else {
            return Err(ExtensionError::CapabilityNotDeclared {
                extension,
                local_key,
                kind: super::ExtensionContributionKind::Registry,
            });
        };
        if declared != descriptor {
            return Err(ExtensionError::ScopeFactoryDescriptorMismatch {
                extension,
                local_key,
            });
        }
        self.reserve_capability(
            extension,
            origin,
            local_key,
            super::ExtensionContributionKind::Registry,
        )
    }

    pub(crate) fn claim_scope_resource_mutation_capability(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        local_key: LocalContributionKey,
        descriptor: &super::ScopeResourceMutationDescriptor,
    ) -> Result<ScopeFactoryId, ExtensionError> {
        self.begin_activation(extension, origin, Instant::now())?;
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let declared = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == local_key)
            .and_then(CapabilityContribution::scope_resource_mutation_descriptor);
        if declared != Some(descriptor) {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension,
                local_key,
            });
        }
        let factory_local_key = descriptor.factory_local_key();
        let factory_declared = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == factory_local_key)
            .and_then(CapabilityContribution::scope_factory_descriptor);
        if factory_declared != Some(descriptor.factory()) {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension,
                local_key,
            });
        }
        let factory = self
            .live
            .activated_capabilities
            .get(&extension)
            .filter(|activated| activated.owner == origin.owner())
            .and_then(|activated| activated.bindings.get(&factory_local_key))
            .and_then(|binding| match binding {
                CapabilityBinding::ScopeFactory(factory) => Some(*factory),
                _ => None,
            })
            .ok_or_else(|| ExtensionError::RequiredActivationIncomplete {
                extension,
                pending: vec![factory_local_key],
            })?;
        if factory.origin() != origin {
            return Err(ExtensionError::StaleActivation { extension });
        }
        self.reserve_capability(
            extension,
            origin,
            local_key,
            super::ExtensionContributionKind::Registry,
        )?;
        Ok(factory)
    }

    fn reserve_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        kind: super::ExtensionContributionKind,
    ) -> Result<(), ExtensionError> {
        let owner = origin.owner();
        let activated = self
            .live
            .activated_capabilities
            .entry(extension)
            .or_insert_with(|| ActivatedCapabilities {
                owner,
                bindings: BTreeMap::new(),
            });
        if activated.owner != owner {
            return Err(ExtensionError::StaleActivation { extension });
        }
        if activated.bindings.contains_key(&local_key) {
            return Err(ExtensionError::CapabilityAlreadyActivated {
                extension,
                local_key,
            });
        }
        activated
            .bindings
            .insert(local_key, CapabilityBinding::Reserved(kind));
        Ok(())
    }

    pub(crate) fn resolve_active_handler(
        &self,
        extension: ExtensionId,
        local_key: LocalContributionKey,
    ) -> Result<(HandlerId, HandlerCategory), ExtensionError> {
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let Some(category) = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == local_key)
            .and_then(|capability| capability.handler_category())
        else {
            return Err(ExtensionError::CapabilityNotDeclared {
                extension,
                local_key,
                kind: super::ExtensionContributionKind::Handler,
            });
        };
        let owner = self.owner(extension)?;
        let session = self
            .sessions
            .get(&extension)
            .ok_or(ExtensionError::StaleActivation { extension })?;
        if !matches!(session.state, ExtensionSessionState::Active)
            || session.origin.owner() != owner
        {
            return Err(ExtensionError::StaleActivation { extension });
        }
        let activated = self
            .live
            .activated_capabilities
            .get(&extension)
            .ok_or(ExtensionError::StaleActivation { extension })?;
        if activated.owner != owner {
            return Err(ExtensionError::StaleActivation { extension });
        }
        let handler = match activated.bindings.get(&local_key) {
            Some(CapabilityBinding::Handler(handler)) if handler.origin().owner() == owner => {
                *handler
            }
            _ => return Err(ExtensionError::StaleActivation { extension }),
        };
        Ok((handler, category))
    }

    pub(crate) fn bind_handler_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        handler: HandlerId,
    ) -> Result<(), ExtensionError> {
        self.bind_runtime_capability(
            extension,
            origin,
            local_key,
            CapabilityBinding::Handler(handler),
        )
    }

    pub(crate) fn bind_task_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        task: TaskId,
        retention: RuntimeTaskRetention,
    ) -> Result<(), ExtensionError> {
        self.bind_runtime_capability(extension, origin, local_key, CapabilityBinding::Task(task))?;
        let session = self
            .sessions
            .get_mut(&extension)
            .expect("a bound Extension capability retains its root session");
        debug_assert_eq!(retention.id(), task);
        let replaced = session.tasks.insert(task, retention);
        debug_assert!(replaced.is_none());
        Ok(())
    }

    pub(super) fn bind_child_task(
        &mut self,
        invocation: &OpeningScopeFactoryInvocation,
        task: TaskId,
        retention: RuntimeTaskRetention,
    ) -> Result<(), ExtensionChildSessionError> {
        self.validate_scope_factory_invocation(invocation)?;
        if !invocation.factory().descriptor.task_output() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let key = ExtensionChildSessionKey::new(
            invocation.factory().extension,
            invocation.factory().local_key,
            invocation.scope(),
        );
        let session = self
            .child_sessions
            .get_mut(&key)
            .ok_or_else(|| Self::stale_child_session(key))?;
        if session.state != ExtensionChildSessionState::Opening
            || session.origin != invocation.origin()
            || !session.tasks.is_empty()
            || retention.id() != task
        {
            return Err(Self::stale_child_session(key));
        }
        let replaced = session.tasks.insert(task, retention);
        debug_assert!(replaced.is_none());
        Ok(())
    }

    pub(super) fn bind_child_subscription(
        &mut self,
        invocation: &OpeningScopeFactoryInvocation,
        subscription: SubscriptionId,
        retention: RuntimeSubscriptionRetention,
    ) -> Result<(), ExtensionChildSessionError> {
        self.validate_scope_factory_invocation(invocation)?;
        if !invocation.factory().descriptor.subscription_output() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let key = ExtensionChildSessionKey::new(
            invocation.factory().extension,
            invocation.factory().local_key,
            invocation.scope(),
        );
        let session = self
            .child_sessions
            .get_mut(&key)
            .ok_or_else(|| Self::stale_child_session(key))?;
        if session.state != ExtensionChildSessionState::Opening
            || session.origin != invocation.origin()
            || !session.subscriptions.is_empty()
            || retention.id() != subscription
        {
            return Err(Self::stale_child_session(key));
        }
        let replaced = session.subscriptions.insert(subscription, retention);
        debug_assert!(replaced.is_none());
        Ok(())
    }

    pub(crate) fn validate_active_child_subscription(
        &self,
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
        subscription: SubscriptionId,
        origin: CodeOrigin,
    ) -> Result<(), ExtensionChildSessionError> {
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        let key = ExtensionChildSessionKey::new(extension, local_key, scope);
        let session = self
            .child_sessions
            .get(&key)
            .ok_or_else(|| Self::stale_child_session(key))?;
        let root = self
            .sessions
            .get(&extension)
            .ok_or(ExtensionChildSessionError::RootSessionUnavailable { extension })?;
        let factory = self
            .live
            .activated_capabilities
            .get(&extension)
            .and_then(|activated| activated.bindings.get(&local_key))
            .and_then(|binding| match binding {
                CapabilityBinding::ScopeFactory(factory) => Some(*factory),
                _ => None,
            })
            .ok_or_else(|| Self::stale_child_session(key))?;
        let descriptor_is_current = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .and_then(|record| {
                record
                    .capabilities
                    .iter()
                    .find(|capability| capability.local_key() == local_key)
            })
            .and_then(CapabilityContribution::scope_factory_descriptor)
            .is_some_and(super::ScopeFactoryDescriptor::subscription_output);
        let identity = ExtensionContributionIdentity::new(extension, local_key);
        if session.state != ExtensionChildSessionState::Active
            || session.origin != origin
            || !session.subscriptions.contains_key(&subscription)
            || session.root_origin != factory.origin()
            || root.origin != factory.origin()
            || matches!(
                root.state,
                ExtensionSessionState::Failed | ExtensionSessionState::DeadlineExceeded
            )
            || !descriptor_is_current
            || self
                .root_extension_by_owner
                .get(&root.origin.owner())
                .copied()
                != Some(extension)
            || self.child_session_by_owner.get(&origin.owner()).copied() != Some(key)
            || self
                .child_sessions_by_scope
                .get(&scope)
                .and_then(|children| children.get(&identity))
                .copied()
                != Some(origin.owner())
        {
            return Err(Self::stale_child_session(key));
        }
        Ok(())
    }

    pub(crate) fn resolve_active_scope_resource_mutation(
        &self,
        query: ActiveScopeResourceMutationQuery,
    ) -> Result<ScopeFactoryId, ExtensionError> {
        let ActiveScopeResourceMutationQuery {
            extension,
            local_key,
            factory_local_key,
            resource,
            scope,
            origin,
            type_id,
        } = query;
        if !self.child_session_indexes_are_consistent() {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension,
                local_key,
            });
        }
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let descriptor = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == local_key)
            .and_then(CapabilityContribution::scope_resource_mutation_descriptor)
            .ok_or(ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            })?;
        if descriptor.factory_local_key() != factory_local_key
            || descriptor.factory().resource_output() != Some(&resource)
        {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension,
                local_key,
            });
        }
        let declared_factory = record
            .capabilities
            .iter()
            .find(|capability| capability.local_key() == factory_local_key)
            .and_then(CapabilityContribution::scope_factory_descriptor);
        if declared_factory != Some(descriptor.factory()) {
            return Err(ExtensionError::ScopeResourceMutationDescriptorMismatch {
                extension,
                local_key,
            });
        }
        let root = self.sessions.get(&extension).ok_or(
            ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            },
        )?;
        let activated = self.live.activated_capabilities.get(&extension).ok_or(
            ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            },
        )?;
        let factory = activated
            .bindings
            .get(&factory_local_key)
            .and_then(|binding| match binding {
                CapabilityBinding::ScopeFactory(factory) => Some(*factory),
                _ => None,
            })
            .ok_or(ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            })?;
        let operation_factory = activated
            .bindings
            .get(&local_key)
            .and_then(|binding| match binding {
                CapabilityBinding::ScopeResourceMutation(factory) => Some(*factory),
                _ => None,
            })
            .ok_or(ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            })?;
        let key = ExtensionChildSessionKey::new(extension, factory_local_key, scope);
        let child = self.child_sessions.get(&key).ok_or(
            ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            },
        )?;
        let identity = ExtensionContributionIdentity::new(extension, factory_local_key);
        if root.state != ExtensionSessionState::Active
            || activated.owner != root.origin.owner()
            || factory != operation_factory
            || factory.origin() != root.origin
            || factory.output_type() != Some(type_id)
            || child.state != ExtensionChildSessionState::Active
            || child.root_origin != root.origin
            || child.origin != origin
            || self.live.owners.get(&extension).copied().flatten() != Some(root.origin.owner())
            || self
                .root_extension_by_owner
                .get(&root.origin.owner())
                .copied()
                != Some(extension)
            || self.child_session_by_owner.get(&origin.owner()).copied() != Some(key)
            || self
                .child_sessions_by_scope
                .get(&scope)
                .and_then(|children| children.get(&identity))
                .copied()
                != Some(origin.owner())
        {
            return Err(ExtensionError::ScopeResourceMutationUnavailable {
                extension,
                local_key,
            });
        }
        Ok(factory)
    }

    pub(crate) fn bind_subscription_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        subscription: SubscriptionId,
        retention: RuntimeSubscriptionRetention,
    ) -> Result<(), ExtensionError> {
        self.bind_runtime_capability(
            extension,
            origin,
            local_key,
            CapabilityBinding::Subscription(subscription),
        )?;
        let session = self
            .sessions
            .get_mut(&extension)
            .expect("a bound Extension capability retains its root session");
        debug_assert_eq!(retention.id(), subscription);
        let replaced = session.subscriptions.insert(subscription, retention);
        debug_assert!(replaced.is_none());
        Ok(())
    }

    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    pub(crate) fn bind_scope_factory_capability(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        local_key: LocalContributionKey,
        factory: ScopeFactoryId,
    ) -> Result<(), ExtensionError> {
        if factory.origin() != origin {
            return Err(ExtensionError::StaleActivation { extension });
        }
        self.bind_runtime_capability(
            extension,
            origin,
            local_key,
            CapabilityBinding::ScopeFactory(factory),
        )
    }

    pub(crate) fn bind_scope_resource_mutation_capability(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        local_key: LocalContributionKey,
        factory: ScopeFactoryId,
    ) -> Result<(), ExtensionError> {
        if factory.origin() != origin {
            return Err(ExtensionError::StaleActivation { extension });
        }
        self.bind_runtime_capability(
            extension,
            origin,
            local_key,
            CapabilityBinding::ScopeResourceMutation(factory),
        )
    }

    fn bind_runtime_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
        binding: CapabilityBinding,
    ) -> Result<(), ExtensionError> {
        let activated = self.live.activated_capabilities.get_mut(&extension).ok_or(
            ExtensionError::CapabilityNotReserved {
                extension,
                local_key,
            },
        )?;
        if activated.owner != origin.owner() {
            return Err(ExtensionError::StaleActivation { extension });
        }
        bind_capability(activated, extension, local_key, binding.kind(), binding)
    }

    pub(crate) fn release_unbound_capability(
        &mut self,
        extension: ExtensionId,
        origin: crate::owner::CodeOrigin,
        local_key: LocalContributionKey,
    ) {
        let remove_extension = self
            .live
            .activated_capabilities
            .get_mut(&extension)
            .is_some_and(|activated| {
                if activated.owner != origin.owner() {
                    return false;
                }
                if matches!(
                    activated.bindings.get(&local_key),
                    Some(CapabilityBinding::Reserved(_))
                ) {
                    activated.bindings.remove(&local_key);
                }
                activated.bindings.is_empty()
            });
        if remove_extension {
            self.live.activated_capabilities.remove(&extension);
        }
    }

    pub(crate) fn release_handler_capability(&mut self, handler: HandlerId) {
        self.release_capability(|binding| binding == CapabilityBinding::Handler(handler));
    }

    pub(crate) fn release_task_capability(&mut self, task: TaskId, origin: CodeOrigin) {
        self.release_capability(|binding| binding == CapabilityBinding::Task(task));
        if let Some(extension) = self.root_extension_by_owner.get(&origin.owner()).copied() {
            if let Some(session) = self.sessions.get_mut(&extension) {
                session.tasks.remove(&task);
            }
            return;
        }
        if let Some(key) = self.child_session_by_owner.get(&origin.owner()).copied()
            && let Some(session) = self.child_sessions.get_mut(&key)
        {
            session.tasks.remove(&task);
        }
    }

    pub(crate) fn release_subscription_capability(
        &mut self,
        subscription: SubscriptionId,
        origin: CodeOrigin,
    ) {
        self.release_capability(|binding| binding == CapabilityBinding::Subscription(subscription));
        if let Some(extension) = self.root_extension_by_owner.get(&origin.owner()).copied() {
            if let Some(session) = self.sessions.get_mut(&extension) {
                session.subscriptions.remove(&subscription);
            }
            return;
        }
        if let Some(key) = self.child_session_by_owner.get(&origin.owner()).copied()
            && let Some(session) = self.child_sessions.get_mut(&key)
        {
            session.subscriptions.remove(&subscription);
        }
    }

    pub(crate) fn release_scope_factory_capability(&mut self, factory: ScopeFactoryId) {
        self.release_capability(|binding| binding == CapabilityBinding::ScopeFactory(factory));
    }

    pub(crate) fn release_scope_resource_mutation_capability(
        &mut self,
        extension: ExtensionId,
        origin: CodeOrigin,
        local_key: LocalContributionKey,
        factory: ScopeFactoryId,
    ) {
        let remove_extension = self
            .live
            .activated_capabilities
            .get_mut(&extension)
            .is_some_and(|activated| {
                if activated.owner != origin.owner()
                    || activated.bindings.get(&local_key).copied()
                        != Some(CapabilityBinding::ScopeResourceMutation(factory))
                {
                    return false;
                }
                activated.bindings.remove(&local_key);
                activated.bindings.is_empty()
            });
        if remove_extension {
            self.live.activated_capabilities.remove(&extension);
        }
    }

    pub(crate) fn active_scope_factories(
        &self,
        extension: ExtensionId,
        origin: CodeOrigin,
    ) -> Result<Vec<ActiveScopeFactory>, ExtensionError> {
        let record = self
            .live
            .snapshot
            .extensions
            .get(&extension)
            .ok_or(ExtensionError::MissingExtension { extension })?;
        let declarations = record
            .capabilities
            .iter()
            .filter_map(|declaration| {
                declaration
                    .scope_factory_descriptor()
                    .map(|descriptor| (declaration.local_key(), descriptor))
            })
            .collect::<Vec<_>>();
        if declarations.is_empty() {
            return Ok(Vec::new());
        }
        let activated = self
            .live
            .activated_capabilities
            .get(&extension)
            .ok_or(ExtensionError::StaleActivation { extension })?;
        if activated.owner != origin.owner() {
            return Err(ExtensionError::StaleActivation { extension });
        }
        let mut factories = Vec::new();
        for (local_key, descriptor) in declarations {
            let Some(CapabilityBinding::ScopeFactory(id)) =
                activated.bindings.get(&local_key).copied()
            else {
                return Err(ExtensionError::RequiredActivationIncomplete {
                    extension,
                    pending: vec![local_key],
                });
            };
            if id.origin() != origin {
                return Err(ExtensionError::StaleActivation { extension });
            }
            factories.push(ActiveScopeFactory {
                extension,
                local_key,
                descriptor: descriptor.clone(),
                id,
            });
        }
        factories.sort_by_key(|factory| factory.local_key);
        Ok(factories)
    }

    pub(crate) fn active_scope_factories_for_kind(
        &self,
        kind: ScopeKind,
    ) -> Result<Vec<ActiveScopeFactory>, ExtensionError> {
        self.active_scope_factories_for_kind_excluding_owners(kind, &HashSet::new())
    }

    pub(crate) fn active_scope_factories_for_kind_excluding_owners(
        &self,
        kind: ScopeKind,
        excluded: &HashSet<OwnerId>,
    ) -> Result<Vec<ActiveScopeFactory>, ExtensionError> {
        let mut factories = Vec::new();
        for extension in &self.live.snapshot.topology {
            let Some(owner) = self.live.owners.get(extension).copied().flatten() else {
                return Err(ExtensionError::StaleActivation {
                    extension: *extension,
                });
            };
            if excluded.contains(&owner) {
                continue;
            }
            let Some(root) = self.sessions.get(extension) else {
                return Err(ExtensionError::StaleActivation {
                    extension: *extension,
                });
            };
            if root.state != ExtensionSessionState::Active
                || self
                    .root_extension_by_owner
                    .get(&root.origin.owner())
                    .copied()
                    != Some(*extension)
                || owner != root.origin.owner()
            {
                return Err(ExtensionError::StaleActivation {
                    extension: *extension,
                });
            }
            factories.extend(
                self.active_scope_factories(*extension, root.origin)?
                    .into_iter()
                    .filter(|factory| factory.selector().scope_kind() == kind),
            );
        }
        Ok(factories)
    }

    fn release_capability(&mut self, matches: impl Fn(CapabilityBinding) -> bool) {
        let found = self
            .live
            .activated_capabilities
            .iter()
            .find_map(|(extension, activated)| {
                activated.bindings.iter().find_map(|(local_key, binding)| {
                    matches(*binding).then_some((*extension, *local_key))
                })
            });
        let Some((extension, local_key)) = found else {
            return;
        };
        let remove_extension = self
            .live
            .activated_capabilities
            .get_mut(&extension)
            .is_some_and(|activated| {
                activated.bindings.remove(&local_key);
                activated.bindings.is_empty()
            });
        if remove_extension {
            self.live.activated_capabilities.remove(&extension);
        }
    }

    pub(crate) fn retained_activations(
        &self,
        owners: &BTreeMap<ExtensionId, Option<OwnerId>>,
    ) -> BTreeMap<ExtensionId, ActivatedCapabilities> {
        self.live
            .activated_capabilities
            .iter()
            .filter(|(extension, activated)| {
                owners.get(extension).copied().flatten() == Some(activated.owner)
            })
            .map(|(extension, activated)| (*extension, activated.clone()))
            .collect()
    }
}

impl Application {
    #[cfg(test)]
    pub(crate) fn create_active_extension_root_for_test(&mut self) -> OwnerId {
        let serial = NEXT_TEST_EXTENSION_COORDINATE.fetch_add(1, Ordering::Relaxed);
        let extension = ExtensionId::from_u128(u128::MAX - u128::from(serial));
        let owner = self
            .create_owner_internal(OwnerKind::Extension, Some(self.owner()))
            .expect("a test Extension root owner must be creatable");
        let origin = self
            .owner_origin(owner)
            .expect("a test Extension root owner must retain its exact origin");
        self.runtime()
            .extensions
            .borrow_mut()
            .bind_owner_for_test(extension, origin);
        owner
    }

    #[cfg(test)]
    pub(crate) fn create_active_extension_child_for_test(&mut self, root: OwnerId) -> OwnerId {
        let (extension, root_origin) = {
            let ledger = self.runtime().extensions.borrow();
            let extension = ledger
                .root_extension_by_owner
                .get(&root)
                .copied()
                .expect("a test child owner requires one exact Extension root");
            let session = ledger
                .sessions
                .get(&extension)
                .expect("a test child owner requires one live root session");
            assert_eq!(session.state, ExtensionSessionState::Active);
            (extension, session.origin)
        };
        let serial = NEXT_TEST_EXTENSION_COORDINATE.fetch_add(1, Ordering::Relaxed);
        let scope = self
            .create_window_scope(
                crate::resource::ScopeKey::from_u128(
                    0xffff_ffff_ffff_fffe_0000_0000_0000_0000_u128 | u128::from(serial),
                ),
                "test Extension child",
                None,
            )
            .expect("a test Extension child requires one exact live Window scope");
        self.runtime()
            .resource_scopes
            .borrow()
            .validate_child_session_scope(scope, ScopeKind::Window)
            .expect("the test child scope must retain its exact Window authority");
        let owner = self
            .create_owner_internal(OwnerKind::Extension, Some(root))
            .expect("a test Extension child owner must be creatable under its exact root");
        let origin = self
            .owner_origin(owner)
            .expect("a test Extension child owner must retain its exact origin");
        let key = ExtensionChildSessionKey::new(
            extension,
            LocalContributionKey::from_u128(
                0xffff_ffff_ffff_fffd_0000_0000_0000_0000_u128 | u128::from(serial),
            ),
            scope,
        );
        self.runtime()
            .extensions
            .borrow_mut()
            .bind_active_child_for_test(key, root_origin, origin);
        owner
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation owns this coordinator"
        )
    )]
    pub(super) fn begin_current_extension_child_sessions(
        &mut self,
        admission: &CurrentExtensionChildSessionAdmission,
        requests: &[CurrentExtensionChildSessionRequest],
    ) -> Result<Vec<OpeningExtensionChildSession>, ExtensionChildSessionError> {
        let extension = admission.extension();
        let root_origin = admission.origin();
        let revision = admission.revision();
        let mut ordered_requests = Vec::with_capacity(requests.len());
        {
            let scopes = self.runtime().resource_scopes.borrow();
            for request in requests.iter().copied() {
                scopes.validate_child_session_scope(request.scope, request.kind)?;
                ordered_requests.push((
                    request.factory_local_key,
                    scopes.key(request.scope)?,
                    request,
                ));
            }
        }
        ordered_requests.sort_by(|left, right| (left.0, left.1).cmp(&(right.0, right.1)));
        let keys = ordered_requests
            .iter()
            .map(|(_, _, request)| {
                ExtensionChildSessionKey::new(extension, request.factory_local_key, request.scope)
            })
            .collect::<Vec<_>>();
        self.runtime()
            .extensions
            .borrow()
            .validate_current_child_session_cohort(extension, root_origin, revision, &keys)?;

        let mut children = Vec::with_capacity(keys.len());
        let mut owners = Vec::with_capacity(keys.len());
        for key in keys {
            let owner =
                match self.create_owner_internal(OwnerKind::Extension, Some(root_origin.owner())) {
                    Ok(owner) => owner,
                    Err(error) => {
                        self.discard_unbound_extension_child_owners(&owners)?;
                        return Err(error.into());
                    }
                };
            owners.push(owner);
            let origin = match self.owner_origin(owner) {
                Ok(origin) => origin,
                Err(error) => {
                    self.discard_unbound_extension_child_owners(&owners)?;
                    return Err(error.into());
                }
            };
            children.push((key, owner, origin));
            debug_assert_eq!(origin.epoch(), root_origin.epoch());
        }

        let prepared = children
            .iter()
            .map(|(key, _, origin)| (*key, *origin))
            .collect::<Vec<_>>();
        let admission = self
            .runtime()
            .extensions
            .borrow_mut()
            .begin_current_child_session_cohort(extension, root_origin, revision, prepared);
        match admission {
            Ok(opening) => Ok(opening),
            Err(error) => {
                self.discard_unbound_extension_child_owners(&owners)?;
                Err(error)
            }
        }
    }

    pub(super) fn begin_future_extension_child_sessions(
        &mut self,
        prepared: &PreparedScopeOpen,
        expected_kind: ScopeKind,
    ) -> Result<Vec<OpeningScopeFactoryInvocation>, ExtensionChildSessionError> {
        let scope = prepared.scope();
        let (kind, _) = self
            .runtime()
            .resource_scopes
            .borrow()
            .prepared_scope_descriptor(prepared)?;
        if kind != expected_kind {
            return Err(ScopeError::KindMismatch {
                scope,
                expected: expected_kind,
                actual: kind,
            }
            .into());
        }
        let factories = self
            .runtime()
            .extensions
            .borrow()
            .active_scope_factories_for_kind(kind)?;
        self.runtime()
            .extensions
            .borrow()
            .validate_future_child_session_cohort(scope, kind, &factories)?;

        let mut children = Vec::with_capacity(factories.len());
        let mut owners = Vec::with_capacity(factories.len());
        for factory in factories.iter().cloned() {
            let owner = match self
                .create_owner_internal(OwnerKind::Extension, Some(factory.id.origin().owner()))
            {
                Ok(owner) => owner,
                Err(error) => {
                    self.discard_unbound_extension_child_owners(&owners)?;
                    return Err(error.into());
                }
            };
            owners.push(owner);
            let origin = match self.owner_origin(owner) {
                Ok(origin) => origin,
                Err(error) => {
                    self.discard_unbound_extension_child_owners(&owners)?;
                    return Err(error.into());
                }
            };
            debug_assert_eq!(origin.epoch(), factory.id.origin().epoch());
            children.push((factory, origin));
        }

        let admission = self
            .runtime()
            .extensions
            .borrow_mut()
            .begin_future_child_session_cohort(scope, kind, children);
        match admission {
            Ok(opening) => Ok(factories
                .into_iter()
                .zip(opening)
                .map(|(factory, opening)| {
                    OpeningScopeFactoryInvocation::new(factory, opening)
                        .expect("the admitted future cohort preserves exact factory order")
                })
                .collect()),
            Err(error) => {
                self.discard_unbound_extension_child_owners(&owners)?;
                Err(error)
            }
        }
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation consumes this authority"
        )
    )]
    pub(super) fn activate_extension_child_session(
        &mut self,
        opening: OpeningExtensionChildSession,
    ) -> Result<(), ExtensionChildSessionError> {
        self.runtime()
            .extensions
            .borrow_mut()
            .activate_child_session(opening)
    }

    pub(super) fn activate_current_extension_child_sessions(
        &mut self,
        opening: Vec<OpeningExtensionChildSession>,
    ) -> Result<(), ExtensionChildSessionError> {
        self.runtime()
            .extensions
            .borrow_mut()
            .activate_current_child_session_cohort(opening)
    }

    pub(super) fn activate_future_extension_child_sessions(
        &mut self,
        opening: Vec<OpeningExtensionChildSession>,
    ) -> Result<(), ExtensionChildSessionError> {
        self.runtime()
            .extensions
            .borrow_mut()
            .activate_future_child_session_cohort(opening)
    }

    pub(super) fn claim_extension_child_sessions_for_scope(
        &mut self,
        scope: ScopeId,
        admission: ExtensionChildSessionCloseAdmission,
    ) -> Result<Vec<ExtensionChildSessionCloseClaim>, ExtensionChildSessionError> {
        let (keys, topology) = {
            let ledger = self.runtime().extensions.borrow();
            (
                ledger.child_session_keys_for_scope(scope)?,
                ledger.live.snapshot.topology.clone(),
            )
        };
        let topology = topology
            .into_iter()
            .enumerate()
            .map(|(index, extension)| (extension, index))
            .collect::<HashMap<_, _>>();
        let mut ordered = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(index) = topology.get(&key.extension).copied() else {
                return Err(ExtensionChildSessionError::IndexInvariant);
            };
            ordered.push((index, key.factory_local_key, key));
        }
        ordered.sort_by_key(|(index, local_key, _)| (*index, *local_key));
        let keys = ordered
            .into_iter()
            .map(|(_, _, key)| key)
            .collect::<Vec<_>>();
        self.runtime()
            .extensions
            .borrow_mut()
            .claim_child_sessions_in_order(&keys, admission)
    }

    pub(super) fn claim_extension_child_sessions_for_scopes(
        &mut self,
        scopes: &[ScopeId],
        admission: ExtensionChildSessionCloseAdmission,
    ) -> Result<Vec<ExtensionChildSessionCloseClaim>, ExtensionChildSessionError> {
        let mut scope_order = HashMap::with_capacity(scopes.len());
        for (index, scope) in scopes.iter().copied().enumerate() {
            if scope_order.insert(scope, index).is_some() {
                return Err(ExtensionChildSessionError::IndexInvariant);
            }
        }
        let (keys, topology) = {
            let ledger = self.runtime().extensions.borrow();
            let mut keys = Vec::new();
            for scope in scopes {
                keys.extend(ledger.child_session_keys_for_scope(*scope)?);
            }
            (keys, ledger.live.snapshot.topology.clone())
        };
        let topology = topology
            .into_iter()
            .enumerate()
            .map(|(index, extension)| (extension, index))
            .collect::<HashMap<_, _>>();
        let mut ordered = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(scope_index) = scope_order.get(&key.scope).copied() else {
                return Err(ExtensionChildSessionError::IndexInvariant);
            };
            let Some(extension_index) = topology.get(&key.extension).copied() else {
                return Err(ExtensionChildSessionError::IndexInvariant);
            };
            ordered.push((
                scope_index,
                Reverse(extension_index),
                Reverse(key.factory_local_key),
                key,
            ));
        }
        ordered.sort_by_key(|(scope, extension, local_key, _)| (*scope, *extension, *local_key));
        let keys = ordered
            .into_iter()
            .map(|(_, _, _, key)| key)
            .collect::<Vec<_>>();
        self.runtime()
            .extensions
            .borrow_mut()
            .claim_child_sessions_in_order(&keys, admission)
    }

    pub(crate) fn begin_extension_scope_child_close(
        &mut self,
        scopes: &[ScopeId],
    ) -> Result<(), ExtensionChildSessionError> {
        if let Some(pending) = self.pending_extension_scope_close.as_ref() {
            return if pending.scopes == scopes {
                Ok(())
            } else {
                Err(ExtensionChildSessionError::IndexInvariant)
            };
        }
        let scopes = scopes.to_vec();
        let claims = self.claim_extension_child_sessions_for_scopes(
            &scopes,
            ExtensionChildSessionCloseAdmission::Fresh,
        )?;
        if !claims.is_empty() {
            self.pending_extension_scope_close =
                Some(PendingExtensionScopeClose { scopes, claims });
        }
        Ok(())
    }

    pub(crate) fn pending_extension_scope_close_scope(&self) -> Option<ScopeId> {
        self.pending_extension_scope_close
            .as_ref()
            .and_then(|pending| pending.scopes.first().copied())
    }

    pub(crate) fn pending_extension_scope_close_owner(&self) -> Option<OwnerId> {
        self.pending_extension_scope_close
            .as_ref()
            .and_then(|pending| pending.claims.first())
            .map(ExtensionChildSessionCloseClaim::owner)
    }

    pub(crate) fn continue_extension_scope_child_close(
        &mut self,
        scopes: &[ScopeId],
    ) -> Result<(), ExtensionChildSessionError> {
        let Some(pending) = self.pending_extension_scope_close.as_ref() else {
            return Ok(());
        };
        if pending.scopes != scopes {
            return Err(ExtensionChildSessionError::IndexInvariant);
        }
        self.continue_pending_extension_scope_child_close(false)
    }

    pub(crate) fn continue_pending_extension_scope_child_close_for_final_exit(
        &mut self,
    ) -> Result<(), ExtensionChildSessionError> {
        self.continue_pending_extension_scope_child_close(true)
    }

    fn continue_pending_extension_scope_child_close(
        &mut self,
        final_exit: bool,
    ) -> Result<(), ExtensionChildSessionError> {
        loop {
            let Some(owner) = self
                .pending_extension_scope_close
                .as_ref()
                .and_then(|pending| pending.claims.first())
                .map(ExtensionChildSessionCloseClaim::owner)
            else {
                self.pending_extension_scope_close = None;
                return Ok(());
            };

            let owner_is_stale = match self.owner_state(owner) {
                Ok(crate::owner::OwnerState::Open) => {
                    if final_exit {
                        self.begin_final_exit_owner_close_internal(owner)?;
                    } else {
                        self.begin_owner_close_internal(owner)?;
                    }
                    false
                }
                Ok(crate::owner::OwnerState::Closing) => false,
                Ok(crate::owner::OwnerState::Poisoned) if final_exit => {
                    self.begin_final_exit_owner_close_internal(owner)?;
                    false
                }
                Ok(crate::owner::OwnerState::Poisoned) => {
                    return Err(OwnerError::Poisoned { owner }.into());
                }
                Err(OwnerError::Stale { owner: stale }) if stale == owner => true,
                Err(error) => return Err(error.into()),
            };
            if !owner_is_stale {
                let proof = self.poll_owner_quiescence_internal(owner)?;
                self.finish_owner_close_internal(owner, proof)?;
            }
            {
                let claim = self
                    .pending_extension_scope_close
                    .as_ref()
                    .and_then(|pending| pending.claims.first())
                    .expect("one pending scope close retains its exact child claim");
                self.runtime()
                    .extensions
                    .borrow_mut()
                    .finish_child_session_close(claim)?;
            }
            let _finished_claim = self
                .pending_extension_scope_close
                .as_mut()
                .expect("one pending scope close remains installed")
                .claims
                .remove(0);
        }
    }

    pub(super) fn prepare_provisional_extension_child_session_rollback(
        &mut self,
        scope: ScopeId,
    ) -> Result<Vec<ExtensionChildSessionCloseClaim>, ExtensionChildSessionError> {
        let owners = self
            .runtime()
            .extensions
            .borrow()
            .child_session_owners_for_scope(scope)?;
        for owner in owners {
            self.preflight_immediate_owner_close_internal(owner)?;
        }
        self.claim_extension_child_sessions_for_scope(
            scope,
            ExtensionChildSessionCloseAdmission::Fresh,
        )
    }

    pub(super) fn claim_extension_child_sessions_for_extensions(
        &mut self,
        extensions: &[ExtensionId],
        admission: ExtensionChildSessionCloseAdmission,
    ) -> Result<Vec<ExtensionChildSessionCloseClaim>, ExtensionChildSessionError> {
        let keys = self
            .runtime()
            .extensions
            .borrow()
            .child_session_keys_for_extensions(extensions)?;
        let mut extension_order = HashMap::with_capacity(extensions.len());
        for (index, extension) in extensions.iter().copied().enumerate() {
            extension_order.entry(extension).or_insert(index);
        }
        let mut ordered = Vec::with_capacity(keys.len());
        {
            let scopes = self.runtime().resource_scopes.borrow();
            for key in keys {
                let Some(index) = extension_order.get(&key.extension).copied() else {
                    return Err(ExtensionChildSessionError::IndexInvariant);
                };
                ordered.push((index, key.factory_local_key, scopes.key(key.scope)?, key));
            }
        }
        ordered.sort_by(|left, right| (left.0, left.1, left.2).cmp(&(right.0, right.1, right.2)));
        let keys = ordered
            .into_iter()
            .map(|(_, _, _, key)| key)
            .collect::<Vec<_>>();
        self.runtime()
            .extensions
            .borrow_mut()
            .claim_child_sessions_in_order(&keys, admission)
    }

    pub(super) fn finish_extension_child_session_close(
        &mut self,
        claim: ExtensionChildSessionCloseClaim,
    ) -> Result<(), Box<RejectedExtensionChildSessionCloseClaim>> {
        let result = self.finish_extension_child_session_close_borrowed(&claim);
        match result {
            Ok(()) => Ok(()),
            Err(reason) => Err(Box::new(RejectedExtensionChildSessionCloseClaim {
                reason,
                claim,
            })),
        }
    }

    pub(super) fn finish_extension_child_session_close_borrowed(
        &mut self,
        claim: &ExtensionChildSessionCloseClaim,
    ) -> Result<(), ExtensionChildSessionError> {
        let owner = claim.owner();
        if !matches!(
            self.owner_state(owner),
            Err(OwnerError::Stale { owner: stale }) if stale == owner
        ) {
            return Err(ExtensionChildSessionError::OwnerNotRetired { owner });
        }
        self.runtime()
            .extensions
            .borrow_mut()
            .finish_child_session_close(claim)
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory rejection rolls back owner allocation"
        )
    )]
    fn discard_unbound_extension_child_owners(
        &mut self,
        owners: &[OwnerId],
    ) -> Result<(), OwnerError> {
        for owner in owners.iter().rev() {
            self.begin_owner_close_internal(*owner)?;
            let proof = self.poll_owner_quiescence_internal(*owner)?;
            self.finish_owner_close_internal(*owner, proof)?;
        }
        Ok(())
    }
}

fn bind_capability(
    activated: &mut ActivatedCapabilities,
    extension: ExtensionId,
    local_key: LocalContributionKey,
    expected: super::ExtensionContributionKind,
    binding: CapabilityBinding,
) -> Result<(), ExtensionError> {
    let reserved =
        activated
            .bindings
            .get_mut(&local_key)
            .ok_or(ExtensionError::CapabilityNotReserved {
                extension,
                local_key,
            })?;
    if *reserved != CapabilityBinding::Reserved(expected) {
        return Err(ExtensionError::CapabilityAlreadyActivated {
            extension,
            local_key,
        });
    }
    *reserved = binding;
    Ok(())
}

#[cfg(test)]
mod child_session_tests {
    use crate::application::Application;
    use crate::owner::OwnerKind;
    use crate::resource::ScopeKey;

    use super::*;

    const EXTENSION: ExtensionId = ExtensionId::from_u128(0xc501);
    const FACTORY: LocalContributionKey = LocalContributionKey::from_u128(0xc502);

    fn bind_pending_root(app: &mut Application) -> (OwnerId, CodeOrigin) {
        let owner = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let origin = app.owner_origin(owner).unwrap();
        let mut ledger = app.runtime().extensions.borrow_mut();
        let activation_timeout = ledger.activation_timeout;
        let mut session = ExtensionSession::new(origin, &[], activation_timeout);
        session.state = ExtensionSessionState::Pending {
            deadline: extension_activation_deadline(activation_timeout),
        };
        ledger.live.owners.insert(EXTENSION, Some(owner));
        ledger.root_extension_by_owner.insert(owner, EXTENSION);
        ledger.sessions.insert(EXTENSION, session);
        (owner, origin)
    }

    fn begin_children(
        app: &mut Application,
        root_origin: CodeOrigin,
        requests: &[CurrentExtensionChildSessionRequest],
    ) -> Vec<OpeningExtensionChildSession> {
        let revision = app.runtime().extensions.borrow().revision;
        let admission =
            CurrentExtensionChildSessionAdmission::for_test(EXTENSION, root_origin, revision);
        app.begin_current_extension_child_sessions(&admission, requests)
            .unwrap()
    }

    fn activate_children(
        app: &mut Application,
        root_origin: CodeOrigin,
        opening: Vec<OpeningExtensionChildSession>,
    ) -> Vec<(ExtensionChildSessionKey, OwnerId)> {
        let children = opening
            .iter()
            .map(|child| (child.key(), child.origin().owner()))
            .collect::<Vec<_>>();
        for child in opening {
            app.activate_extension_child_session(child).unwrap();
        }
        app.runtime()
            .extensions
            .borrow_mut()
            .complete_activation(EXTENSION, root_origin, Instant::now())
            .unwrap();
        children
    }

    fn close_child(app: &mut Application, key: ExtensionChildSessionKey) {
        let claim = app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_child_session_close(key)
            .unwrap();
        let owner = claim.owner();
        assert!(matches!(
            app.runtime()
                .extensions
                .borrow_mut()
                .claim_child_session_close(key),
            Err(ExtensionChildSessionError::InvalidTransition {
                state: "closing",
                ..
            })
        ));

        let rejected = app
            .finish_extension_child_session_close(claim)
            .expect_err("child indexes cannot disappear before owner retirement");
        let (reason, claim) = rejected.into_parts();
        assert_eq!(
            reason,
            ExtensionChildSessionError::OwnerNotRetired { owner }
        );

        app.begin_owner_close_internal(owner).unwrap();
        let proof = app.poll_owner_quiescence_internal(owner).unwrap();
        app.finish_owner_close_internal(owner, proof).unwrap();
        app.finish_extension_child_session_close(claim).unwrap();
    }

    #[test]
    fn current_child_cohort_uses_runtime_created_descendants_and_exact_scope_authority() {
        let mut app = Application::new();
        let (root, root_origin) = bind_pending_root(&mut app);
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0xc503), "child window", None)
            .unwrap();
        let requests = [CurrentExtensionChildSessionRequest::new(
            FACTORY,
            scope,
            ScopeKind::Window,
        )];

        let opening = begin_children(&mut app, root_origin, &requests);
        let child = opening[0].origin().owner();
        assert_eq!(app.owner_parent_for_test(child).unwrap(), Some(root));
        assert!(
            app.lifecycle_owner_subtrees_postorder(&[root])
                .unwrap()
                .contains(&child)
        );
        assert!(matches!(
            app.runtime()
                .extensions
                .borrow()
                .validate_session_admission(child, OwnerKind::Extension),
            Err(OwnerError::ExtensionActivationPending { owner }) if owner == child
        ));

        let children = activate_children(&mut app, root_origin, opening);
        let key = children[0].0;
        assert!(
            app.runtime()
                .extensions
                .borrow()
                .validate_session_admission(child, OwnerKind::Extension)
                .is_ok()
        );
        assert_eq!(
            app.runtime().extensions.borrow().extension_for_owner(child),
            Some(EXTENSION)
        );
        assert_eq!(
            app.runtime()
                .extensions
                .borrow()
                .child_keys_for_scope(scope),
            vec![key]
        );

        close_child(&mut app, key);

        let ledger = app.runtime().extensions.borrow();
        assert!(ledger.child_keys_for_scope(scope).is_empty());
        assert_eq!(ledger.extension_for_owner(child), None);
        assert!(ledger.child_session_indexes_are_consistent());
        drop(ledger);
        assert!(matches!(
            app.owner_state(child),
            Err(OwnerError::Stale { owner }) if owner == child
        ));
        app.close_window_scope(scope).unwrap();
    }

    #[test]
    fn current_child_scope_validation_rejects_foreign_and_wrong_kind_without_owner_residue() {
        let mut app = Application::new();
        let (_, root_origin) = bind_pending_root(&mut app);
        let workspace = app
            .create_workspace_scope(ScopeKey::from_u128(0xc504), "workspace")
            .unwrap();
        let foreign_scope = Application::new()
            .create_window_scope(ScopeKey::from_u128(0xc505), "foreign", None)
            .unwrap();
        let baseline = app.lifecycle_extension_owner_count();

        assert!(matches!(
            app.begin_current_extension_child_sessions(
                &CurrentExtensionChildSessionAdmission::for_test(EXTENSION, root_origin, 0),
                &[CurrentExtensionChildSessionRequest::new(
                    FACTORY,
                    workspace,
                    ScopeKind::Window,
                )],
            ),
            Err(ExtensionChildSessionError::Scope(ScopeError::KindMismatch {
                scope,
                expected: ScopeKind::Window,
                actual: ScopeKind::Workspace,
            })) if scope == workspace
        ));
        assert!(matches!(
            app.begin_current_extension_child_sessions(
                &CurrentExtensionChildSessionAdmission::for_test(EXTENSION, root_origin, 0),
                &[CurrentExtensionChildSessionRequest::new(
                    FACTORY,
                    foreign_scope,
                    ScopeKind::Window,
                )],
            ),
            Err(ExtensionChildSessionError::Scope(ScopeError::Foreign { scope }))
                if scope == foreign_scope
        ));
        assert_eq!(app.lifecycle_extension_owner_count(), baseline);
        app.close_workspace_scope(
            workspace,
            crate::resource::WorkspaceClosePolicy::CloseWindows,
        )
        .unwrap();
    }

    #[test]
    fn root_activation_waits_for_the_complete_declared_child_cohort() {
        let mut app = Application::new();
        let (_, root_origin) = bind_pending_root(&mut app);
        let first_scope = app
            .create_window_scope(ScopeKey::from_u128(0xc506), "first", None)
            .unwrap();
        let second_scope = app
            .create_window_scope(ScopeKey::from_u128(0xc507), "second", None)
            .unwrap();
        let requests = [
            CurrentExtensionChildSessionRequest::new(FACTORY, first_scope, ScopeKind::Window),
            CurrentExtensionChildSessionRequest::new(FACTORY, second_scope, ScopeKind::Window),
        ];
        let mut opening = begin_children(&mut app, root_origin, &requests);
        let second = opening.pop().unwrap();
        let first = opening.pop().unwrap();
        let first_key = first.key();
        let second_key = second.key();

        app.activate_extension_child_session(first).unwrap();
        assert_eq!(
            app.runtime().extensions.borrow_mut().complete_activation(
                EXTENSION,
                root_origin,
                Instant::now(),
            ),
            Err(ExtensionError::ChildActivationIncomplete {
                extension: EXTENSION,
                scopes: vec![second_scope],
            })
        );
        app.activate_extension_child_session(second).unwrap();
        app.runtime()
            .extensions
            .borrow_mut()
            .complete_activation(EXTENSION, root_origin, Instant::now())
            .unwrap();

        close_child(&mut app, first_key);
        close_child(&mut app, second_key);
        app.close_window_scope(first_scope).unwrap();
        app.close_window_scope(second_scope).unwrap();
    }

    #[test]
    fn duplicate_current_child_identity_rejects_before_owner_creation() {
        let mut app = Application::new();
        let (_, root_origin) = bind_pending_root(&mut app);
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0xc508), "duplicate", None)
            .unwrap();
        let request = CurrentExtensionChildSessionRequest::new(FACTORY, scope, ScopeKind::Window);
        let baseline = app.lifecycle_extension_owner_count();

        assert_eq!(
            app.begin_current_extension_child_sessions(
                &CurrentExtensionChildSessionAdmission::for_test(EXTENSION, root_origin, 0),
                &[request, request],
            )
            .unwrap_err(),
            ExtensionChildSessionError::CurrentCohortMismatch {
                extension: EXTENSION,
            }
        );
        assert_eq!(app.lifecycle_extension_owner_count(), baseline);
        app.close_window_scope(scope).unwrap();
    }

    #[test]
    fn child_close_rejects_index_drift_before_mutating_the_canonical_session() {
        let mut app = Application::new();
        let (_, root_origin) = bind_pending_root(&mut app);
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0xc509), "index drift", None)
            .unwrap();
        let opening = begin_children(
            &mut app,
            root_origin,
            &[CurrentExtensionChildSessionRequest::new(
                FACTORY,
                scope,
                ScopeKind::Window,
            )],
        );
        let children = activate_children(&mut app, root_origin, opening);
        let (key, child) = children[0];
        let identity = ExtensionContributionIdentity::new(EXTENSION, FACTORY);
        let claim = app
            .runtime()
            .extensions
            .borrow_mut()
            .claim_child_session_close(key)
            .unwrap();

        app.begin_owner_close_internal(child).unwrap();
        let proof = app.poll_owner_quiescence_internal(child).unwrap();
        app.finish_owner_close_internal(child, proof).unwrap();
        assert_eq!(
            app.runtime()
                .extensions
                .borrow_mut()
                .child_sessions_by_scope
                .get_mut(&scope)
                .unwrap()
                .remove(&identity),
            Some(child)
        );
        let rejected = app
            .finish_extension_child_session_close(claim)
            .expect_err("index drift must preserve the exact close claim");
        let (reason, claim) = rejected.into_parts();
        assert_eq!(
            reason,
            ExtensionChildSessionError::Stale {
                extension: EXTENSION,
                factory_local_key: FACTORY,
                scope,
            }
        );
        app.runtime()
            .extensions
            .borrow_mut()
            .child_sessions_by_scope
            .entry(scope)
            .or_default()
            .insert(identity, child);
        app.finish_extension_child_session_close(claim).unwrap();
        app.close_window_scope(scope).unwrap();
    }

    #[test]
    fn final_exit_can_recover_a_dropped_transaction_child_close_claim() {
        let mut app = Application::new();
        let (_, root_origin) = bind_pending_root(&mut app);
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0xc50b), "recovery", None)
            .unwrap();
        let opening = begin_children(
            &mut app,
            root_origin,
            &[CurrentExtensionChildSessionRequest::new(
                FACTORY,
                scope,
                ScopeKind::Window,
            )],
        );
        let children = activate_children(&mut app, root_origin, opening);
        let child = children[0].1;

        let claims = app
            .claim_extension_child_sessions_for_extensions(
                &[EXTENSION],
                ExtensionChildSessionCloseAdmission::Fresh,
            )
            .unwrap();
        assert!(matches!(
            app.claim_extension_child_sessions_for_extensions(
                &[EXTENSION],
                ExtensionChildSessionCloseAdmission::Fresh,
            ),
            Err(ExtensionChildSessionError::InvalidTransition {
                state: "closing",
                ..
            })
        ));
        drop(claims);

        let mut recovered = app
            .claim_extension_child_sessions_for_extensions(
                &[EXTENSION],
                ExtensionChildSessionCloseAdmission::FinalExitRecovery,
            )
            .unwrap();
        assert_eq!(recovered.len(), 1);
        let claim = recovered.pop().unwrap();
        assert_eq!(claim.owner(), child);

        app.begin_owner_close_internal(child).unwrap();
        let proof = app.poll_owner_quiescence_internal(child).unwrap();
        app.finish_owner_close_internal(child, proof).unwrap();
        app.finish_extension_child_session_close(claim).unwrap();
        app.close_window_scope(scope).unwrap();
    }

    #[test]
    fn batch_child_close_claims_follow_factory_then_stable_scope_order() {
        const LATER_FACTORY: LocalContributionKey = LocalContributionKey::from_u128(0xc50c);

        let mut app = Application::new();
        let (_, root_origin) = bind_pending_root(&mut app);
        let later_scope = app
            .create_window_scope(ScopeKey::from_u128(0xc50e), "later", None)
            .unwrap();
        let earlier_scope = app
            .create_window_scope(ScopeKey::from_u128(0xc50d), "earlier", None)
            .unwrap();
        let requests = [
            CurrentExtensionChildSessionRequest::new(
                LATER_FACTORY,
                earlier_scope,
                ScopeKind::Window,
            ),
            CurrentExtensionChildSessionRequest::new(FACTORY, later_scope, ScopeKind::Window),
            CurrentExtensionChildSessionRequest::new(FACTORY, earlier_scope, ScopeKind::Window),
        ];
        let opening = begin_children(&mut app, root_origin, &requests);
        assert_eq!(
            opening.iter().map(|child| child.key()).collect::<Vec<_>>(),
            vec![
                ExtensionChildSessionKey::new(EXTENSION, FACTORY, earlier_scope),
                ExtensionChildSessionKey::new(EXTENSION, FACTORY, later_scope),
                ExtensionChildSessionKey::new(EXTENSION, LATER_FACTORY, earlier_scope),
            ]
        );
        activate_children(&mut app, root_origin, opening);

        let claims = app
            .claim_extension_child_sessions_for_extensions(
                &[EXTENSION],
                ExtensionChildSessionCloseAdmission::Fresh,
            )
            .unwrap();
        assert_eq!(
            claims.iter().map(|claim| claim.key).collect::<Vec<_>>(),
            vec![
                ExtensionChildSessionKey::new(EXTENSION, FACTORY, earlier_scope),
                ExtensionChildSessionKey::new(EXTENSION, FACTORY, later_scope),
                ExtensionChildSessionKey::new(EXTENSION, LATER_FACTORY, earlier_scope),
            ]
        );

        for claim in claims {
            let owner = claim.owner();
            app.begin_owner_close_internal(owner).unwrap();
            let proof = app.poll_owner_quiescence_internal(owner).unwrap();
            app.finish_owner_close_internal(owner, proof).unwrap();
            app.finish_extension_child_session_close(claim).unwrap();
        }
        app.close_window_scope(earlier_scope).unwrap();
        app.close_window_scope(later_scope).unwrap();
    }

    #[test]
    fn child_session_is_fenced_by_the_exact_root_generation() {
        let mut app = Application::new();
        let (root, root_origin) = bind_pending_root(&mut app);
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0xc50a), "old root", None)
            .unwrap();
        let opening = begin_children(
            &mut app,
            root_origin,
            &[CurrentExtensionChildSessionRequest::new(
                FACTORY,
                scope,
                ScopeKind::Window,
            )],
        );
        let children = activate_children(&mut app, root_origin, opening);
        let (key, child) = children[0];
        let replacement = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let replacement_origin = app.owner_origin(replacement).unwrap();

        {
            let mut ledger = app.runtime().extensions.borrow_mut();
            ledger.root_extension_by_owner.remove(&root);
            ledger
                .root_extension_by_owner
                .insert(replacement, EXTENSION);
            ledger.live.owners.insert(EXTENSION, Some(replacement));
            let activation_timeout = ledger.activation_timeout;
            ledger.sessions.insert(
                EXTENSION,
                ExtensionSession::new(replacement_origin, &[], activation_timeout),
            );
            assert!(matches!(
                ledger.validate_session_admission(child, OwnerKind::Extension),
                Err(OwnerError::Poisoned { owner }) if owner == child
            ));
        }

        assert!(matches!(
            app.runtime()
                .extensions
                .borrow_mut()
                .claim_child_session_close(key),
            Err(ExtensionChildSessionError::Stale { .. })
        ));
        {
            let mut ledger = app.runtime().extensions.borrow_mut();
            ledger.root_extension_by_owner.remove(&replacement);
            ledger.root_extension_by_owner.insert(root, EXTENSION);
            ledger.live.owners.insert(EXTENSION, Some(root));
            let activation_timeout = ledger.activation_timeout;
            ledger.sessions.insert(
                EXTENSION,
                ExtensionSession::new(root_origin, &[], activation_timeout),
            );
        }
        close_child(&mut app, key);
        app.close_window_scope(scope).unwrap();
        app.begin_owner_close_internal(replacement).unwrap();
        let proof = app.poll_owner_quiescence_internal(replacement).unwrap();
        app.finish_owner_close_internal(replacement, proof).unwrap();
    }

    #[test]
    fn unknown_extension_owner_fails_closed_without_restricting_runtime_owners() {
        let mut app = Application::new();
        let unknown = app
            .create_owner_internal(OwnerKind::Extension, Some(app.owner()))
            .unwrap();
        let ledger = app.runtime().extensions.borrow();

        assert!(matches!(
            ledger.validate_session_admission(unknown, OwnerKind::Extension),
            Err(OwnerError::Poisoned { owner }) if owner == unknown
        ));
        assert!(
            ledger
                .validate_session_admission(app.owner(), OwnerKind::Runtime)
                .is_ok()
        );
        drop(ledger);

        app.begin_owner_close_internal(unknown).unwrap();
        let proof = app.poll_owner_quiescence_internal(unknown).unwrap();
        app.finish_owner_close_internal(unknown, proof).unwrap();
    }
}

/// Opaque, exact content fingerprint for the live Extension contribution graph.
#[derive(Clone, PartialEq, Eq)]
pub struct ExtensionGraphFingerprint {
    records: Vec<(ExtensionId, ExtensionRecord)>,
}

impl ExtensionGraphFingerprint {
    pub(crate) fn from_snapshot(snapshot: &ExtensionSnapshot) -> Self {
        Self {
            records: snapshot
                .extensions
                .iter()
                .map(|(id, record)| (*id, record.clone()))
                .collect(),
        }
    }

    pub fn extension_count(&self) -> usize {
        self.records.len()
    }
}

impl std::fmt::Debug for ExtensionGraphFingerprint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionGraphFingerprint")
            .field("extension_count", &self.records.len())
            .finish()
    }
}

/// Visible command metadata plus its owning Extension identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionCommand {
    provider: ExtensionId,
    local_key: LocalContributionKey,
    command: CommandId,
    metadata: CommandMeta,
}

impl ExtensionCommand {
    pub const fn provider(&self) -> ExtensionId {
        self.provider
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub fn command(&self) -> &CommandId {
        &self.command
    }

    pub fn metadata(&self) -> &CommandMeta {
        &self.metadata
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionKeymapEntry {
    provider: ExtensionId,
    local_key: LocalContributionKey,
    binding: Binding,
    mode: super::ContributionMode,
}

impl ExtensionKeymapEntry {
    pub const fn provider(&self) -> ExtensionId {
        self.provider
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub fn binding(&self) -> &Binding {
        &self.binding
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionMenuEntry {
    provider: ExtensionId,
    local_key: LocalContributionKey,
    menu: Menu,
    mode: super::ContributionMode,
}

impl ExtensionMenuEntry {
    pub const fn provider(&self) -> ExtensionId {
        self.provider
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub fn menu(&self) -> &Menu {
        &self.menu
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cascade {
    Dependents,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtensionRestartReason {
    ActivationFailed {
        extension: ExtensionId,
    },
    ActivationPanic {
        extension: ExtensionId,
    },
    ScopeFactoryPanicked {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
    },
    ScopeFactoryOpenFailed {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
    },
    ScopeResourceMutationPanicked {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
    },
    ScopeResourceMutationFailed {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
    },
    ScopeFactoryCohortUnavailable {
        scope: ScopeId,
    },
    HandlerPanicked {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    ExtensionPointDecodePanicked {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    ActivationDeadlineExceeded {
        extensions: Vec<ExtensionId>,
    },
    CommitPanic,
    GraphRevisionOverflow,
    ActiveCarrier {
        extension: ExtensionId,
    },
    TeardownPanic {
        extension: ExtensionId,
    },
    OwnerTeardown {
        extension: ExtensionId,
        error: OwnerError,
    },
    OwnerMappingMissing {
        extension: ExtensionId,
    },
    ChildSessionTeardownIncomplete {
        extensions: Vec<ExtensionId>,
    },
    TransactionDeadlineExceeded {
        departing: Vec<ExtensionId>,
    },
    ResourceMigration {
        extension: ExtensionId,
        resource: Option<ResourceId>,
        phase: ExtensionMigrationFailurePhase,
        error: Option<Box<ResourceMigrationError>>,
    },
    /// Live external Window UI products cannot yet prove zero for a departing Extension owner.
    UnattributedWindowUiProducts {
        departing: Vec<ExtensionId>,
        product_count: usize,
    },
    /// An exact pre-close Window UI retirement batch did not produce every required proof.
    WindowUiRetirementIncomplete {
        departing: Vec<ExtensionId>,
        product_count: usize,
    },
    /// The ordinary V1 path does not enable structural reconstruction for retained Window UI.
    WindowUiReconstructionUnavailable {
        departing: Vec<ExtensionId>,
        product_count: usize,
    },
    /// Retired Window UI products did not all publish a replacement before admission reopened.
    WindowUiReconstructionIncomplete {
        departing: Vec<ExtensionId>,
        product_count: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtensionMigrationFailurePhase {
    EncodePanicked,
    SourceRestoreFailed,
    CodecRestoreFailed,
    DecodeFailed,
    DecodePanicked,
    StagedValueDropPanicked,
    AccountingFault,
    Abandoned,
    BatchInvariant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtensionConflictIdentity {
    Command(CommandId),
    Keymap(KeymapBindingSignature),
    Menu {
        title: Arc<str>,
        role: Option<MenuRole>,
    },
    Resource {
        resource: crate::resource::ResourceId,
        target: ExtensionScopeTarget,
    },
    ExtensionPoint(ExtensionPointId),
    ExtensionPointEntry {
        point: ExtensionPointId,
        target: ExtensionScopeTarget,
    },
    LocalContribution {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
}

/// Complete validation or destructive-boundary failure for one Extension transaction.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionError {
    #[error("Extension {extension} is already installed")]
    DuplicateExtension { extension: ExtensionId },
    #[error("Extension install batch must not be empty")]
    EmptyBatch,
    #[error("Extension {extension} is not installed")]
    MissingExtension { extension: ExtensionId },
    #[error("Extension {extension} requires missing dependency {dependency}")]
    MissingDependency {
        extension: ExtensionId,
        dependency: ExtensionId,
    },
    #[error("Extension {extension} has an incompatible version of dependency {dependency}")]
    DependencyVersionMismatch {
        extension: ExtensionId,
        dependency: ExtensionId,
    },
    #[error("Extension dependency cycle contains {extensions:?}")]
    DependencyCycle { extensions: Vec<ExtensionId> },
    #[error("Extension {extension} cannot be removed while {dependents:?} depend on it")]
    ActiveDependents {
        extension: ExtensionId,
        dependents: Vec<ExtensionId>,
    },
    #[error("replacement Extension {extension} version must advance beyond {current:?}")]
    ReplacementVersionNotNewer {
        extension: ExtensionId,
        current: super::ExtensionVersion,
    },
    #[error(
        "replacement Extension {extension} declares an in-process replacement policy of Reject"
    )]
    ReplacementRejected { extension: ExtensionId },
    #[error("Extension {extension} does not support this runtime contract")]
    RuntimeContractMismatch { extension: ExtensionId },
    #[error("duplicate contribution identity {identity:?}")]
    ContributionIdentityConflict {
        identity: Box<ExtensionConflictIdentity>,
    },
    #[error("exclusive contribution {identity:?} conflicts between {providers:?}")]
    ExclusiveConflict {
        identity: Box<ExtensionConflictIdentity>,
        providers: Box<[ExtensionId]>,
    },
    #[error("contribution {identity:?} declares an invalid override of {provider}")]
    InvalidOverride {
        identity: Box<ExtensionConflictIdentity>,
        provider: ExtensionId,
    },
    #[error(
        "Extension {extension} contributes to point {point} without depending on owner {owner}"
    )]
    PointOwnerDependencyMissing {
        extension: ExtensionId,
        point: ExtensionPointId,
        owner: ExtensionId,
    },
    #[error("Extension transaction is waiting for owner {owner:?} to leave user execution")]
    SafePointBusy { owner: OwnerId },
    #[error("Extension transaction has no unissued Window UI retirement request")]
    WindowUiRetirementNotPending,
    #[error("Extension transaction already issued its Window UI retirement request")]
    WindowUiRetirementRequestAlreadyIssued,
    #[error("Extension transaction received a mismatched Window UI retirement proof")]
    WindowUiRetirementProofMismatch,
    #[error("Extension transaction has no unissued Window UI reconstruction request")]
    WindowUiReconstructionNotPending,
    #[error("Extension transaction already issued its Window UI reconstruction request")]
    WindowUiReconstructionRequestAlreadyIssued,
    #[error("Extension transaction received a mismatched Window UI reconstruction proof")]
    WindowUiReconstructionProofMismatch,
    #[error("live Extension {extension} has no owner mapping")]
    OwnerMappingMissing { extension: ExtensionId },
    #[error("the activation ticket for Extension {extension} is stale")]
    StaleActivation { extension: ExtensionId },
    #[error("Extension {extension} activation exceeded its runtime-owned deadline")]
    ActivationDeadlineExceeded { extension: ExtensionId },
    #[error("Extension {extension} did not declare {kind:?} capability {local_key}")]
    CapabilityNotDeclared {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        kind: super::ExtensionContributionKind,
    },
    #[error(
        "Extension {extension} Handler {local_key} declared category {declared:?}, not {requested:?}"
    )]
    HandlerCategoryMismatch {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        declared: HandlerCategory,
        requested: HandlerCategory,
    },
    #[error("Extension {extension} scope factory {local_key} activation descriptor is stale")]
    ScopeFactoryDescriptorMismatch {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Extension {extension} scoped Resource mutation {local_key} descriptor is stale")]
    ScopeResourceMutationDescriptorMismatch {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Extension {extension} scoped Resource mutation {local_key} is unavailable")]
    ScopeResourceMutationUnavailable {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("multiple per-scope factories provide Resource {resource:?} for {kind:?} scopes")]
    ScopeFactoryResourceConflict {
        kind: ScopeKind,
        resource: ResourceId,
    },
    #[error("Extension {extension} capability {local_key} is already active")]
    CapabilityAlreadyActivated {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Extension {extension} capability {local_key} has no pending reservation")]
    CapabilityNotReserved {
        extension: ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error(
        "Extension {extension} required activation is incomplete; pending contributions: {pending:?}"
    )]
    RequiredActivationIncomplete {
        extension: ExtensionId,
        pending: Vec<LocalContributionKey>,
    },
    #[error(
        "Extension {extension} current-scope child activation is incomplete for scopes {scopes:?}"
    )]
    ChildActivationIncomplete {
        extension: ExtensionId,
        scopes: Vec<ScopeId>,
    },
    #[error("Extension {extension} scope-factory child activation failed")]
    ChildSessionActivationFailed { extension: ExtensionId },
    #[error("Extension {extension} scope factory {local_key} failed for {scope:?}: {failure}")]
    ScopeFactoryActivationFailed {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
        failure: Box<ExtensionFailure>,
    },
    #[error("Extension graph mutation is blocked by pending required activation: {extensions:?}")]
    RequiredActivationPending { extensions: Vec<ExtensionId> },
    #[error("Extension lifecycle shutdown found inconsistent live ledger state")]
    LifecycleShutdownInvariant,
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(transparent)]
    Migration(Box<ResourceMigrationError>),
    #[error(transparent)]
    Point(#[from] ExtensionPointError),
    #[error(transparent)]
    Owner(#[from] OwnerError),
    #[error("Extension transaction crossed its destructive boundary: {reason:?}")]
    RestartRequired { reason: ExtensionRestartReason },
    #[error(transparent)]
    RuntimeUnavailable(#[from] RuntimeEntryError),
}

impl From<ResourceMigrationError> for ExtensionError {
    fn from(error: ResourceMigrationError) -> Self {
        Self::Migration(Box::new(error))
    }
}

/// Staged Extensions returned when a transaction rejects before destructive close begins.
///
/// Once old owner teardown starts, runtime-created or admitted values cannot safely become
/// caller-owned again. A post-close restart outcome therefore retains and destroys those values
/// inside the runtime and exposes an empty `extensions` collection.
pub struct RejectedExtensions {
    reason: ExtensionError,
    extensions: Vec<Extension>,
}

impl RejectedExtensions {
    pub(crate) fn new(reason: ExtensionError, extensions: Vec<Extension>) -> Self {
        Self { reason, extensions }
    }

    pub fn reason(&self) -> &ExtensionError {
        &self.reason
    }

    /// Returns retryable staged Extensions only for failures before destructive close.
    pub fn extensions(&self) -> &[Extension] {
        &self.extensions
    }

    /// Takes retryable staged Extensions, or an empty collection after destructive close.
    pub fn into_extensions(self) -> Vec<Extension> {
        self.extensions
    }
}

impl std::fmt::Debug for RejectedExtensions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedExtensions")
            .field("reason", &self.reason)
            .field("extension_count", &self.extensions.len())
            .finish()
    }
}

/// Observable result of one successful graph snapshot swap.
#[must_use = "inspect the graph result and complete every returned required activation"]
pub struct ExtensionCommit {
    revision: u64,
    installed: Vec<ExtensionId>,
    replaced: Vec<ExtensionId>,
    removed: Vec<ExtensionId>,
    activations: BTreeMap<ExtensionId, super::ExtensionActivation>,
}

impl ExtensionCommit {
    pub(crate) fn new(
        revision: u64,
        installed: Vec<ExtensionId>,
        replaced: Vec<ExtensionId>,
        removed: Vec<ExtensionId>,
        activations: BTreeMap<ExtensionId, super::ExtensionActivation>,
    ) -> Self {
        Self {
            revision,
            installed,
            replaced,
            removed,
            activations,
        }
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn installed(&self) -> &[ExtensionId] {
        &self.installed
    }

    pub fn replaced(&self) -> &[ExtensionId] {
        &self.replaced
    }

    pub fn removed(&self) -> &[ExtensionId] {
        &self.removed
    }

    pub(crate) fn pending_activation_count(&self) -> usize {
        self.activations.len()
    }

    pub(crate) fn first_pending_activation_extension(&self) -> Option<ExtensionId> {
        self.activations.keys().next().copied()
    }

    pub fn take_activation(
        &mut self,
        extension: ExtensionId,
    ) -> Option<super::ExtensionActivation> {
        self.activations.remove(&extension)
    }
}

impl std::fmt::Debug for ExtensionCommit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ExtensionCommit")
            .field("revision", &self.revision)
            .field("installed", &self.installed)
            .field("replaced", &self.replaced)
            .field("removed", &self.removed)
            .field("pending_activations", &self.activations.keys())
            .finish()
    }
}
