use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::CommandId;
use crate::code_epoch::CodeEpoch;
use crate::commands::CommandMeta;
use crate::handler::{HandlerCategory, HandlerId};
use crate::keymap::{Binding, KeymapBindingSignature};
use crate::menu::{Menu, MenuRole};
use crate::owner::{CodeOrigin, OwnerError, OwnerId};
use crate::resource::{
    OwnedResourceDescriptor, OwnedResourceMigrationCodecDescriptor, ResourceError, ResourceId,
    ResourceMigrationError, ScopeId,
};
use crate::restart::RuntimeEntryError;
use crate::subscription::{RuntimeSubscriptionRetention, SubscriptionId};
use crate::task::{RuntimeTaskRetention, TaskId};
use fret_core::time::{Duration, Instant};

use super::registrar::{
    CapabilityContribution, CommandContribution, KeymapContribution, MenuContribution,
    PointContribution, PointDeclaration, StagedContribution,
};
use super::{
    Extension, ExtensionId, ExtensionManifest, ExtensionPoint, ExtensionPointEntry,
    ExtensionPointError, ExtensionPointId, ExtensionScopeTarget, LocalContributionKey,
};

const DEFAULT_EXTENSION_ACTIVATION_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResourceContributionRecord {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) target: ExtensionScopeTarget,
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) migration: Option<OwnedResourceMigrationCodecDescriptor>,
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
                    record.capabilities.push(*capability);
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
    tasks: HashMap<TaskId, RuntimeTaskRetention>,
    subscriptions: HashMap<SubscriptionId, RuntimeSubscriptionRetention>,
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
}

impl CapabilityBinding {
    const fn kind(self) -> super::ExtensionContributionKind {
        match self {
            Self::Reserved(kind) => kind,
            Self::Handler(_) => super::ExtensionContributionKind::Handler,
            Self::Task(_) => super::ExtensionContributionKind::Task,
            Self::Subscription(_) => super::ExtensionContributionKind::Subscription,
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
    extension_by_owner: HashMap<OwnerId, ExtensionId>,
    activation_timeout: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LifecycleExtensionLedgerState {
    pub(crate) graph_extensions: usize,
    pub(crate) topology_entries: usize,
    pub(crate) owner_mappings: usize,
    pub(crate) activated_capability_sets: usize,
    pub(crate) sessions: usize,
    pub(crate) reverse_owner_mappings: usize,
}

impl LifecycleExtensionLedgerState {
    pub(crate) const fn is_empty(self) -> bool {
        self.graph_extensions == 0
            && self.topology_entries == 0
            && self.owner_mappings == 0
            && self.activated_capability_sets == 0
            && self.sessions == 0
            && self.reverse_owner_mappings == 0
    }
}

impl Default for ExtensionLedger {
    fn default() -> Self {
        Self {
            live: LiveExtensionState::default(),
            revision: 0,
            sessions: BTreeMap::new(),
            extension_by_owner: HashMap::new(),
            activation_timeout: DEFAULT_EXTENSION_ACTIVATION_TIMEOUT,
        }
    }
}

impl ExtensionLedger {
    pub(crate) fn commit_owner_index(&mut self, owners: &BTreeMap<ExtensionId, Option<OwnerId>>) {
        self.sessions.retain(|extension, session| {
            owners.get(extension).copied().flatten() == Some(session.origin.owner())
        });

        self.extension_by_owner.clear();
        for (extension, owner) in owners {
            let Some(owner) = owner else {
                continue;
            };
            let replaced = self.extension_by_owner.insert(*owner, *extension);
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
        self.extension_by_owner.clear();
        self.live = LiveExtensionState::default();
    }

    pub(crate) fn lifecycle_shutdown_state(&self) -> LifecycleExtensionLedgerState {
        LifecycleExtensionLedgerState {
            graph_extensions: self.live.snapshot.extensions.len(),
            topology_entries: self.live.snapshot.topology.len(),
            owner_mappings: self.live.owners.len(),
            activated_capability_sets: self.live.activated_capabilities.len(),
            sessions: self.sessions.len(),
            reverse_owner_mappings: self.extension_by_owner.len(),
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
            || self.extension_by_owner.len() != extension_ids.len()
            || self.live.owners.iter().any(|(extension, owner)| {
                owner.is_none()
                    || owner.and_then(|owner| self.extension_by_owner.get(&owner).copied())
                        != Some(*extension)
            })
            || self
                .live
                .activated_capabilities
                .keys()
                .any(|extension| !extension_ids.contains(extension))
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

    pub(crate) fn validate_session_admission(&self, owner: OwnerId) -> Result<(), OwnerError> {
        let Some(extension) = self.extension_by_owner.get(&owner) else {
            return Ok(());
        };
        let Some(session) = self.sessions.get(extension) else {
            return Err(OwnerError::Poisoned { owner });
        };
        if session.origin.owner() != owner {
            return Err(OwnerError::Poisoned { owner });
        }
        match session.state {
            ExtensionSessionState::Active => Ok(()),
            ExtensionSessionState::Pending { .. } => {
                Err(OwnerError::ExtensionActivationPending { owner })
            }
            ExtensionSessionState::Failed | ExtensionSessionState::DeadlineExceeded => {
                Err(OwnerError::Poisoned { owner })
            }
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
        self.extension_by_owner.get(&owner).copied()
    }

    #[cfg(test)]
    pub(crate) fn bind_owner_for_test(&mut self, extension: ExtensionId, origin: CodeOrigin) {
        let owner = origin.owner();
        let replaced = self.extension_by_owner.insert(owner, extension);
        assert!(
            replaced.is_none() || replaced == Some(extension),
            "one test owner generation cannot represent multiple Extensions"
        );
        self.sessions.insert(
            extension,
            ExtensionSession::new(origin, &[], self.activation_timeout),
        );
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
                )
            })
            .collect::<Vec<_>>();
        if !pending.is_empty() {
            return Err(ExtensionError::RequiredActivationIncomplete { extension, pending });
        }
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
            .copied()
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

    pub(crate) fn release_task_capability(&mut self, task: TaskId) {
        self.release_capability(|binding| binding == CapabilityBinding::Task(task));
        for session in self.sessions.values_mut() {
            if session.tasks.remove(&task).is_some() {
                break;
            }
        }
    }

    pub(crate) fn release_subscription_capability(&mut self, subscription: SubscriptionId) {
        self.release_capability(|binding| binding == CapabilityBinding::Subscription(subscription));
        for session in self.sessions.values_mut() {
            if session.subscriptions.remove(&subscription).is_some() {
                break;
            }
        }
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
    HandlerPanicked {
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
