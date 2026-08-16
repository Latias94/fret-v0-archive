use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use slotmap::SlotMap;

pub use super::id::ScopeKey;
use crate::extension::{ExtensionFailure, ExtensionId, LocalContributionKey};
use crate::owner::{OwnerId, RuntimeId};

slotmap::new_key_type! {
    struct ScopeSlot;
}

/// Runtime-scoped generational identity for one live Resource scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScopeId {
    runtime: RuntimeId,
    slot: ScopeSlot,
}

impl ScopeId {
    const fn new(runtime: RuntimeId, slot: ScopeSlot) -> Self {
        Self { runtime, slot }
    }
}

/// Code-free identity of one live Window-to-Workspace Resource resolution edge.
///
/// This coordinate is intentionally not serializable. In-process reconstruction must retain the
/// exact generational scopes and resolution stamp, while process restart uses the separate
/// [`ResourceSnapshotScope`] stable-key contract.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowAttachmentCoordinate {
    window: ScopeId,
    window_key: ScopeKey,
    workspace: Option<ScopeId>,
    workspace_key: Option<ScopeKey>,
    resolution_stamp: u64,
}

impl WindowAttachmentCoordinate {
    pub const fn window(self) -> ScopeId {
        self.window
    }

    pub const fn window_key(self) -> ScopeKey {
        self.window_key
    }

    pub const fn workspace(self) -> Option<ScopeId> {
        self.workspace
    }

    pub const fn workspace_key(self) -> Option<ScopeKey> {
        self.workspace_key
    }

    pub const fn resolution_stamp(self) -> u64 {
        self.resolution_stamp
    }
}

/// The three lifetime domains supported by scoped Resource resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum ScopeKind {
    App,
    Workspace,
    Window,
}

/// Explicit handling for Windows attached to a Workspace that is closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WorkspaceClosePolicy {
    CloseWindows,
    DetachWindows,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ScopeError {
    #[error(transparent)]
    Runtime(#[from] crate::restart::RuntimeEntryError),
    #[error(transparent)]
    Owner(#[from] crate::owner::OwnerError),
    #[error("scope {scope:?} belongs to another application")]
    Foreign { scope: ScopeId },
    #[error("scope {scope:?} is stale")]
    Stale { scope: ScopeId },
    #[error("scope {scope:?} is still opening")]
    Opening { scope: ScopeId },
    #[error("scope {scope:?} is closing")]
    Closing { scope: ScopeId },
    #[error(
        "workspace scope {workspace:?} is already closing with policy {active:?}, not {requested:?}"
    )]
    WorkspaceClosePolicyMismatch {
        workspace: ScopeId,
        active: WorkspaceClosePolicy,
        requested: WorkspaceClosePolicy,
    },
    #[error("scope {scope:?} is not closing")]
    NotClosing { scope: ScopeId },
    #[error("scope {scope:?} has kind {actual:?}, expected {expected:?}")]
    KindMismatch {
        scope: ScopeId,
        expected: ScopeKind,
        actual: ScopeKind,
    },
    #[error("scope key {key} is already live")]
    DuplicateKey { key: ScopeKey },
    #[error("no live {kind:?} scope exists for stable key {key}")]
    MissingKey { kind: ScopeKind, key: ScopeKey },
    #[error("scope key {key} is reserved for the application scope")]
    ReservedKey { key: ScopeKey },
    #[error("the application scope cannot be closed independently")]
    AppScope,
    #[error("workspace scope {workspace:?} still has {count} attached windows")]
    AttachedWindows { workspace: ScopeId, count: usize },
    #[error("scope {scope:?} still has live lifetime children")]
    HasLifetimeChildren { scope: ScopeId },
    #[error("scope close order is inconsistent")]
    InvalidCloseOrder,
    #[error("scope open authority is stale or inconsistent for {scope:?}")]
    InvalidOpen { scope: ScopeId },
    #[error("Extension {extension} scope factory {local_key} rejected scope {scope:?}: {failure}")]
    ExtensionFactoryRejected {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        scope: ScopeId,
        failure: Box<ExtensionFailure>,
    },
    #[error("Window scope {scope:?} resolution stamp overflow requires a supervised restart")]
    ResolutionStampOverflow { scope: ScopeId },
    #[error("Window scope {window:?} attachment changed during an in-process reconstruction")]
    WindowAttachmentChanged { window: ScopeId },
}

/// Stable scope and attachment data captured without retaining a live ScopeId.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceSnapshotScope {
    kind: ScopeKind,
    key: ScopeKey,
    attached_workspace: Option<ScopeKey>,
}

impl ResourceSnapshotScope {
    pub(crate) const fn new(
        kind: ScopeKind,
        key: ScopeKey,
        attached_workspace: Option<ScopeKey>,
    ) -> Self {
        Self {
            kind,
            key,
            attached_workspace,
        }
    }

    pub const fn kind(&self) -> ScopeKind {
        self.kind
    }

    pub const fn key(&self) -> ScopeKey {
        self.key
    }

    pub const fn attached_workspace(&self) -> Option<ScopeKey> {
        self.attached_workspace
    }

    pub(crate) fn is_structurally_valid(&self) -> bool {
        match self.kind {
            ScopeKind::App => self.key == ScopeKey::APP && self.attached_workspace.is_none(),
            ScopeKind::Workspace => self.key != ScopeKey::APP && self.attached_workspace.is_none(),
            ScopeKind::Window => {
                self.key != ScopeKey::APP && self.attached_workspace != Some(ScopeKey::APP)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeState {
    Opening,
    Open,
    Closing(ScopeClosingKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeClosingKind {
    Window,
    Workspace(WorkspaceClosePolicy),
}

/// Linear authority for one exact scope generation that is not yet publicly resolvable.
///
/// The scope record and its owner already exist, but stable-key lookup, lifetime parentage, and
/// Window attachment remain unpublished until [`ScopeArena::prepare_commit`] validates this value
/// and [`ScopeArena::commit_open`] consumes the resulting sealed commit authority.
#[derive(Debug)]
#[must_use = "commit or abort the exact provisional scope generation"]
pub(crate) struct PreparedScopeOpen {
    scope: ScopeId,
    owner: OwnerId,
}

impl PreparedScopeOpen {
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U8a scope-factory coordinator consumes the exact opening ScopeId"
        )
    )]
    pub(crate) const fn scope(&self) -> ScopeId {
        self.scope
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U8a scope-factory coordinator tracks the exact provisional owner"
        )
    )]
    pub(crate) const fn owner(&self) -> OwnerId {
        self.owner
    }
}

/// Fully validated authority for publishing one exact prepared scope without further failure.
///
/// All fallible parent, attachment, and stable-key checks are completed before author-owned scope
/// factories run. The final publish step therefore contains no user-code boundary and cannot
/// expose a partially activated child-session cohort.
#[derive(Debug)]
#[must_use = "publish or abort the fully validated scope commit"]
pub(crate) struct PreparedScopeCommit {
    prepared: PreparedScopeOpen,
    kind: ScopeKind,
    key: ScopeKey,
    lifetime_parent: Option<ScopeSlot>,
    attached_workspace: Option<ScopeSlot>,
}

impl PreparedScopeCommit {
    pub(crate) const fn scope(&self) -> ScopeId {
        self.prepared.scope
    }

    pub(crate) const fn kind(&self) -> ScopeKind {
        self.kind
    }

    pub(crate) const fn open_authority(&self) -> &PreparedScopeOpen {
        &self.prepared
    }
}

#[derive(Debug)]
pub(crate) struct RejectedPreparedScopeOpen {
    reason: ScopeError,
    prepared: PreparedScopeOpen,
}

impl RejectedPreparedScopeOpen {
    pub(crate) fn into_parts(self) -> (ScopeError, PreparedScopeOpen) {
        (self.reason, self.prepared)
    }
}

struct ScopeRecord {
    kind: ScopeKind,
    key: ScopeKey,
    name: Arc<str>,
    owner: OwnerId,
    state: ScopeState,
    lifetime_parent: Option<ScopeSlot>,
    lifetime_children: BTreeMap<ScopeKey, ScopeSlot>,
    attached_workspace: Option<ScopeSlot>,
    attached_windows: BTreeMap<ScopeKey, ScopeSlot>,
    resolution_stamp: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScopeClosePlan {
    transition: ScopeCloseTransition,
    close_order: Vec<ScopeId>,
    resolution_changed: Vec<ScopeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ScopeCloseTransition {
    AlreadyClosing,
    Window {
        window: ScopeId,
    },
    Workspace {
        workspace: ScopeId,
        windows: Vec<ScopeId>,
        detached_window_stamps: Vec<(ScopeId, u64)>,
        policy: WorkspaceClosePolicy,
    },
}

pub(crate) struct ScopeResolutionChain {
    scopes: [ScopeId; 3],
    len: usize,
}

impl ScopeResolutionChain {
    fn one(scope: ScopeId) -> Self {
        Self {
            scopes: [scope; 3],
            len: 1,
        }
    }

    fn two(first: ScopeId, second: ScopeId) -> Self {
        Self {
            scopes: [first, second, second],
            len: 2,
        }
    }

    fn three(first: ScopeId, second: ScopeId, third: ScopeId) -> Self {
        Self {
            scopes: [first, second, third],
            len: 3,
        }
    }

    pub(crate) fn as_slice(&self) -> &[ScopeId] {
        &self.scopes[..self.len]
    }
}

impl ScopeClosePlan {
    pub(crate) fn close_order(&self) -> &[ScopeId] {
        &self.close_order
    }

    pub(crate) fn resolution_changed(&self) -> &[ScopeId] {
        &self.resolution_changed
    }
}

pub(crate) struct ScopeArena {
    runtime: RuntimeId,
    scopes: SlotMap<ScopeSlot, ScopeRecord>,
    by_key: HashMap<ScopeKey, ScopeSlot>,
    opening_by_key: HashMap<ScopeKey, ScopeSlot>,
    app: ScopeId,
}

impl ScopeArena {
    pub(crate) fn new(runtime: RuntimeId, app_owner: OwnerId) -> Self {
        let mut scopes = SlotMap::with_key();
        let app_slot = scopes.insert(ScopeRecord {
            kind: ScopeKind::App,
            key: ScopeKey::APP,
            name: Arc::from("app"),
            owner: app_owner,
            state: ScopeState::Open,
            lifetime_parent: None,
            lifetime_children: BTreeMap::new(),
            attached_workspace: None,
            attached_windows: BTreeMap::new(),
            resolution_stamp: 0,
        });
        let mut by_key = HashMap::new();
        by_key.insert(ScopeKey::APP, app_slot);
        Self {
            runtime,
            scopes,
            by_key,
            opening_by_key: HashMap::new(),
            app: ScopeId::new(runtime, app_slot),
        }
    }

    pub(crate) fn app_scope(&self) -> ScopeId {
        self.app
    }

    pub(crate) fn kind(&self, scope: ScopeId) -> Result<ScopeKind, ScopeError> {
        self.committed_record(scope).map(|record| record.kind)
    }

    pub(crate) fn ensure_open(&self, scope: ScopeId) -> Result<(), ScopeError> {
        self.open_record(scope).map(|_| ())
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a per-scope factory activation validates exact scopes"
        )
    )]
    pub(crate) fn validate_child_session_scope(
        &self,
        scope: ScopeId,
        expected: ScopeKind,
    ) -> Result<(), ScopeError> {
        self.open_scope_of_kind(scope, expected).map(|_| ())
    }

    pub(crate) fn key(&self, scope: ScopeId) -> Result<ScopeKey, ScopeError> {
        self.committed_record(scope).map(|record| record.key)
    }

    pub(crate) fn open_scopes_of_kind(&self, kind: ScopeKind) -> Vec<(ScopeKey, ScopeId)> {
        let mut scopes = self
            .scopes
            .iter()
            .filter_map(|(slot, record)| {
                (record.kind == kind && record.state == ScopeState::Open)
                    .then_some((record.key, ScopeId::new(self.runtime, slot)))
            })
            .collect::<Vec<_>>();
        scopes.sort_by_key(|(key, _)| *key);
        scopes
    }

    pub(crate) fn prepared_scope_descriptor(
        &self,
        prepared: &PreparedScopeOpen,
    ) -> Result<(ScopeKind, ScopeKey), ScopeError> {
        let scope = prepared.scope();
        let record = self.record(scope)?;
        if record.state != ScopeState::Opening
            || record.owner != prepared.owner
            || self.opening_by_key.get(&record.key).copied() != Some(scope.slot)
            || self.by_key.contains_key(&record.key)
        {
            return Err(ScopeError::InvalidOpen { scope });
        }
        Ok((record.kind, record.key))
    }

    pub(crate) fn resolve_key(
        &self,
        kind: ScopeKind,
        key: ScopeKey,
    ) -> Result<ScopeId, ScopeError> {
        let Some(slot) = self.by_key.get(&key).copied() else {
            return Err(ScopeError::MissingKey { kind, key });
        };
        let scope = ScopeId::new(self.runtime, slot);
        let actual = self.kind(scope)?;
        if actual != kind {
            return Err(ScopeError::KindMismatch {
                scope,
                expected: kind,
                actual,
            });
        }
        self.open_scope_of_kind(scope, kind).map(|_| scope)
    }

    pub(crate) fn name(&self, scope: ScopeId) -> Result<&str, ScopeError> {
        self.committed_record(scope)
            .map(|record| record.name.as_ref())
    }

    pub(crate) fn owner(&self, scope: ScopeId) -> Result<OwnerId, ScopeError> {
        self.committed_record(scope).map(|record| record.owner)
    }

    #[cfg(test)]
    pub(crate) fn create_workspace(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
        owner: OwnerId,
    ) -> Result<ScopeId, ScopeError> {
        let prepared = self.prepare_workspace(key, name, owner)?;
        self.commit_open_for_test(prepared)
    }

    #[cfg(test)]
    pub(crate) fn create_window(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
        owner: OwnerId,
        workspace: Option<ScopeId>,
    ) -> Result<ScopeId, ScopeError> {
        let prepared = self.prepare_window(key, name, owner, workspace)?;
        self.commit_open_for_test(prepared)
    }

    #[cfg(test)]
    fn commit_open_for_test(&mut self, prepared: PreparedScopeOpen) -> Result<ScopeId, ScopeError> {
        match self.prepare_commit(prepared) {
            Ok(prepared) => Ok(self.commit_open(&prepared)),
            Err(rejected) => {
                let (reason, prepared) = rejected.into_parts();
                self.abort_open(prepared)
                    .expect("an immediately rejected test scope must remain abortable");
                Err(reason)
            }
        }
    }

    pub(crate) fn prepare_workspace(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
        owner: OwnerId,
    ) -> Result<PreparedScopeOpen, ScopeError> {
        self.prepare_scope(ScopeKind::Workspace, key, name, owner, None)
    }

    pub(crate) fn prepare_window(
        &mut self,
        key: ScopeKey,
        name: impl AsRef<str>,
        owner: OwnerId,
        workspace: Option<ScopeId>,
    ) -> Result<PreparedScopeOpen, ScopeError> {
        let workspace_slot = workspace
            .map(|workspace| self.open_scope_of_kind(workspace, ScopeKind::Workspace))
            .transpose()?;
        self.prepare_scope(ScopeKind::Window, key, name, owner, workspace_slot)
    }

    fn prepare_scope(
        &mut self,
        kind: ScopeKind,
        key: ScopeKey,
        name: impl AsRef<str>,
        owner: OwnerId,
        attached_workspace: Option<ScopeSlot>,
    ) -> Result<PreparedScopeOpen, ScopeError> {
        if key == ScopeKey::APP {
            return Err(ScopeError::ReservedKey { key });
        }
        if self.by_key.contains_key(&key) || self.opening_by_key.contains_key(&key) {
            return Err(ScopeError::DuplicateKey { key });
        }

        let app_slot = self.app.slot;
        let slot = self.scopes.insert(ScopeRecord {
            kind,
            key,
            name: Arc::from(name.as_ref()),
            owner,
            state: ScopeState::Opening,
            lifetime_parent: Some(app_slot),
            lifetime_children: BTreeMap::new(),
            attached_workspace,
            attached_windows: BTreeMap::new(),
            resolution_stamp: 0,
        });
        self.opening_by_key.insert(key, slot);
        Ok(PreparedScopeOpen {
            scope: ScopeId::new(self.runtime, slot),
            owner,
        })
    }

    pub(crate) fn prepare_commit(
        &self,
        prepared: PreparedScopeOpen,
    ) -> Result<PreparedScopeCommit, RejectedPreparedScopeOpen> {
        let scope = prepared.scope();
        let validation = (|| {
            let record = self.record(scope)?;
            if record.state != ScopeState::Opening || record.owner != prepared.owner {
                return Err(ScopeError::InvalidOpen { scope });
            }
            let key = record.key;
            if self.opening_by_key.get(&key).copied() != Some(scope.slot)
                || self.by_key.contains_key(&key)
            {
                return Err(ScopeError::InvalidOpen { scope });
            }
            let lifetime_parent = record.lifetime_parent;
            let attached_workspace = record.attached_workspace;

            if let Some(parent) = lifetime_parent {
                let parent = self
                    .scopes
                    .get(parent)
                    .ok_or(ScopeError::InvalidOpen { scope })?;
                if parent.state != ScopeState::Open || parent.lifetime_children.contains_key(&key) {
                    return Err(ScopeError::InvalidOpen { scope });
                }
            }
            if let Some(workspace) = attached_workspace {
                let workspace_id = ScopeId::new(self.runtime, workspace);
                let workspace = self
                    .scopes
                    .get(workspace)
                    .ok_or(ScopeError::InvalidOpen { scope })?;
                if workspace.kind != ScopeKind::Workspace {
                    return Err(ScopeError::InvalidOpen { scope });
                }
                match workspace.state {
                    ScopeState::Opening => {
                        return Err(ScopeError::Opening {
                            scope: workspace_id,
                        });
                    }
                    ScopeState::Closing(_) => {
                        return Err(ScopeError::Closing {
                            scope: workspace_id,
                        });
                    }
                    ScopeState::Open => {}
                }
                if workspace.attached_windows.contains_key(&key) {
                    return Err(ScopeError::InvalidOpen { scope });
                }
            }
            Ok((record.kind, key, lifetime_parent, attached_workspace))
        })();
        let (kind, key, lifetime_parent, attached_workspace) = match validation {
            Ok(validation) => validation,
            Err(reason) => return Err(RejectedPreparedScopeOpen { reason, prepared }),
        };

        Ok(PreparedScopeCommit {
            prepared,
            kind,
            key,
            lifetime_parent,
            attached_workspace,
        })
    }

    pub(crate) fn commit_open(&mut self, prepared: &PreparedScopeCommit) -> ScopeId {
        let scope = prepared.scope();
        let key = prepared.key;
        let lifetime_parent = prepared.lifetime_parent;
        let attached_workspace = prepared.attached_workspace;

        self.scopes
            .get_mut(scope.slot)
            .expect("a prepared scope must remain live")
            .state = ScopeState::Open;
        let removed = self.opening_by_key.remove(&key);
        debug_assert_eq!(removed, Some(scope.slot));
        self.by_key.insert(key, scope.slot);
        if let Some(parent) = lifetime_parent {
            self.scopes
                .get_mut(parent)
                .expect("a prepared scope lifetime parent must remain live")
                .lifetime_children
                .insert(key, scope.slot);
        }
        if let Some(workspace) = attached_workspace {
            self.scopes
                .get_mut(workspace)
                .expect("a prepared Window attachment must remain live")
                .attached_windows
                .insert(key, scope.slot);
        }
        scope
    }

    pub(crate) fn abort_commit(
        &mut self,
        prepared: &PreparedScopeCommit,
    ) -> Result<OwnerId, ScopeError> {
        let scope = prepared.scope();
        let record = self.record(scope)?;
        if record.state != ScopeState::Opening
            || record.owner != prepared.prepared.owner
            || record.kind != prepared.kind
            || record.key != prepared.key
            || record.lifetime_parent != prepared.lifetime_parent
            || record.attached_workspace != prepared.attached_workspace
        {
            return Err(ScopeError::InvalidOpen { scope });
        }
        let key = record.key;
        let owner = record.owner;
        if self.opening_by_key.get(&key).copied() != Some(scope.slot) {
            return Err(ScopeError::InvalidOpen { scope });
        }
        self.opening_by_key.remove(&key);
        self.scopes.remove(scope.slot);
        Ok(owner)
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the U8a scope-factory coordinator aborts provisional scopes through this seam"
        )
    )]
    pub(crate) fn abort_open(
        &mut self,
        prepared: PreparedScopeOpen,
    ) -> Result<OwnerId, ScopeError> {
        let scope = prepared.scope;
        let record = self.record(scope)?;
        if record.state != ScopeState::Opening || record.owner != prepared.owner {
            return Err(ScopeError::InvalidOpen { scope });
        }
        let key = record.key;
        let owner = record.owner;
        if self.opening_by_key.get(&key).copied() != Some(scope.slot) {
            return Err(ScopeError::InvalidOpen { scope });
        }
        self.opening_by_key.remove(&key);
        self.scopes.remove(scope.slot);
        Ok(owner)
    }

    pub(crate) fn reattach_window(
        &mut self,
        window: ScopeId,
        workspace: Option<ScopeId>,
    ) -> Result<bool, ScopeError> {
        let window_slot = self.open_scope_of_kind(window, ScopeKind::Window)?;
        let next_workspace = workspace
            .map(|workspace| self.open_scope_of_kind(workspace, ScopeKind::Workspace))
            .transpose()?;
        let previous_workspace = self
            .scopes
            .get(window_slot)
            .expect("a validated Window must remain live")
            .attached_workspace;

        if previous_workspace == next_workspace {
            return Ok(false);
        }

        let next_stamp = self
            .scopes
            .get(window_slot)
            .expect("a validated Window must remain live")
            .resolution_stamp
            .checked_add(1)
            .ok_or(ScopeError::ResolutionStampOverflow { scope: window })?;

        let window_key = self
            .scopes
            .get(window_slot)
            .expect("a validated Window must remain live")
            .key;
        if let Some(previous) = previous_workspace {
            self.scopes
                .get_mut(previous)
                .expect("an attached Workspace cannot disappear while its Window is open")
                .attached_windows
                .remove(&window_key);
        }
        let window_record = self
            .scopes
            .get_mut(window_slot)
            .expect("a validated Window must remain live");
        window_record.attached_workspace = next_workspace;
        window_record.resolution_stamp = next_stamp;
        if let Some(next) = next_workspace {
            self.scopes
                .get_mut(next)
                .expect("a validated Workspace must remain live")
                .attached_windows
                .insert(window_key, window_slot);
        }
        Ok(true)
    }

    pub(crate) fn window_workspace(&self, window: ScopeId) -> Result<Option<ScopeId>, ScopeError> {
        let slot = self.committed_scope_of_kind(window, ScopeKind::Window)?;
        Ok(self
            .scopes
            .get(slot)
            .expect("a validated Window must remain live")
            .attached_workspace
            .map(|workspace| ScopeId::new(self.runtime, workspace)))
    }

    pub(crate) fn window_resolution_stamp(&self, window: ScopeId) -> Result<u64, ScopeError> {
        let slot = self.committed_scope_of_kind(window, ScopeKind::Window)?;
        Ok(self
            .scopes
            .get(slot)
            .expect("a validated Window must remain live")
            .resolution_stamp)
    }

    #[cfg(test)]
    pub(crate) fn set_window_resolution_stamp_for_test(
        &mut self,
        window: ScopeId,
        stamp: u64,
    ) -> Result<(), ScopeError> {
        let slot = self.committed_scope_of_kind(window, ScopeKind::Window)?;
        self.scopes
            .get_mut(slot)
            .expect("a validated Window must remain live")
            .resolution_stamp = stamp;
        Ok(())
    }

    pub(crate) fn window_attachment_coordinate(
        &self,
        window: ScopeId,
    ) -> Result<WindowAttachmentCoordinate, ScopeError> {
        let window_slot = self.open_scope_of_kind(window, ScopeKind::Window)?;
        let window_record = self
            .scopes
            .get(window_slot)
            .expect("a validated Window must remain live");
        let workspace = window_record
            .attached_workspace
            .map(|workspace_slot| ScopeId::new(self.runtime, workspace_slot));
        let workspace_key = match workspace {
            Some(workspace) => {
                let workspace_slot = self.open_scope_of_kind(workspace, ScopeKind::Workspace)?;
                Some(
                    self.scopes
                        .get(workspace_slot)
                        .expect("a validated Workspace must remain live")
                        .key,
                )
            }
            None => None,
        };
        Ok(WindowAttachmentCoordinate {
            window,
            window_key: window_record.key,
            workspace,
            workspace_key,
            resolution_stamp: window_record.resolution_stamp,
        })
    }

    pub(crate) fn validate_window_attachment_coordinate(
        &self,
        coordinate: WindowAttachmentCoordinate,
    ) -> Result<(), ScopeError> {
        let current = self.window_attachment_coordinate(coordinate.window)?;
        if current == coordinate {
            Ok(())
        } else {
            Err(ScopeError::WindowAttachmentChanged {
                window: coordinate.window,
            })
        }
    }

    pub(crate) fn attached_windows(&self, workspace: ScopeId) -> Result<Vec<ScopeId>, ScopeError> {
        let slot = self.committed_scope_of_kind(workspace, ScopeKind::Workspace)?;
        Ok(self
            .scopes
            .get(slot)
            .expect("a validated Workspace must remain live")
            .attached_windows
            .values()
            .copied()
            .map(|window| ScopeId::new(self.runtime, window))
            .collect())
    }

    pub(crate) fn shutdown_order(&self) -> Vec<ScopeId> {
        let mut scopes: Vec<_> = self
            .scopes
            .iter()
            .map(|(slot, record)| (record.kind, record.key, ScopeId::new(self.runtime, slot)))
            .collect();
        scopes.sort_by_key(|(kind, key, _)| {
            let rank = match kind {
                ScopeKind::Window => 0,
                ScopeKind::Workspace => 1,
                ScopeKind::App => 2,
            };
            (rank, *key)
        });
        scopes.into_iter().map(|(_, _, scope)| scope).collect()
    }

    pub(crate) fn resolution_chain(
        &self,
        scope: ScopeId,
    ) -> Result<ScopeResolutionChain, ScopeError> {
        let record = self.open_record(scope)?;
        let chain = match record.kind {
            ScopeKind::App => ScopeResolutionChain::one(scope),
            ScopeKind::Workspace => ScopeResolutionChain::two(scope, self.app),
            ScopeKind::Window => {
                if let Some(workspace) = record.attached_workspace {
                    let workspace = ScopeId::new(self.runtime, workspace);
                    self.open_scope_of_kind(workspace, ScopeKind::Workspace)?;
                    ScopeResolutionChain::three(scope, workspace, self.app)
                } else {
                    ScopeResolutionChain::two(scope, self.app)
                }
            }
        };
        Ok(chain)
    }

    pub(crate) fn snapshot_descriptor(
        &self,
        scope: ScopeId,
    ) -> Result<ResourceSnapshotScope, ScopeError> {
        let record = self.committed_record(scope)?;
        let attached_workspace = record
            .attached_workspace
            .map(|workspace| {
                self.scopes
                    .get(workspace)
                    .map(|workspace| workspace.key)
                    .ok_or(ScopeError::InvalidCloseOrder)
            })
            .transpose()?;
        Ok(ResourceSnapshotScope::new(
            record.kind,
            record.key,
            attached_workspace,
        ))
    }

    pub(crate) fn plan_close_window(&self, window: ScopeId) -> Result<ScopeClosePlan, ScopeError> {
        let slot = self.committed_scope_of_kind(window, ScopeKind::Window)?;
        let state = self
            .scopes
            .get(slot)
            .expect("a validated Window must remain live")
            .state;
        match state {
            ScopeState::Closing(ScopeClosingKind::Window) => {
                return Ok(ScopeClosePlan {
                    transition: ScopeCloseTransition::AlreadyClosing,
                    close_order: vec![window],
                    resolution_changed: vec![window],
                });
            }
            ScopeState::Closing(ScopeClosingKind::Workspace(_)) => {
                return Err(ScopeError::InvalidCloseOrder);
            }
            ScopeState::Opening | ScopeState::Open => {}
        }
        if !self
            .scopes
            .get(slot)
            .expect("a validated Window must remain live")
            .lifetime_children
            .is_empty()
        {
            return Err(ScopeError::HasLifetimeChildren { scope: window });
        }
        Ok(ScopeClosePlan {
            transition: ScopeCloseTransition::Window { window },
            close_order: vec![window],
            resolution_changed: vec![window],
        })
    }

    pub(crate) fn plan_close_workspace(
        &self,
        workspace: ScopeId,
        policy: WorkspaceClosePolicy,
    ) -> Result<ScopeClosePlan, ScopeError> {
        let workspace_slot = self.committed_scope_of_kind(workspace, ScopeKind::Workspace)?;
        let workspace_record = self
            .scopes
            .get(workspace_slot)
            .expect("a validated Workspace must remain live");
        match workspace_record.state {
            ScopeState::Closing(ScopeClosingKind::Workspace(active)) => {
                if active != policy {
                    return Err(ScopeError::WorkspaceClosePolicyMismatch {
                        workspace,
                        active,
                        requested: policy,
                    });
                }
                let mut close_order: Vec<_> = workspace_record
                    .attached_windows
                    .values()
                    .copied()
                    .map(|window| ScopeId::new(self.runtime, window))
                    .collect();
                for window in &close_order {
                    let record = self.record(*window)?;
                    if record.kind != ScopeKind::Window
                        || record.state != ScopeState::Closing(ScopeClosingKind::Window)
                        || record.attached_workspace != Some(workspace_slot)
                    {
                        return Err(ScopeError::InvalidCloseOrder);
                    }
                }
                close_order.push(workspace);
                return Ok(ScopeClosePlan {
                    transition: ScopeCloseTransition::AlreadyClosing,
                    resolution_changed: close_order.clone(),
                    close_order,
                });
            }
            ScopeState::Closing(ScopeClosingKind::Window) => {
                return Err(ScopeError::InvalidCloseOrder);
            }
            ScopeState::Opening | ScopeState::Open => {}
        }
        if !self
            .scopes
            .get(workspace_slot)
            .expect("a validated Workspace must remain live")
            .lifetime_children
            .is_empty()
        {
            return Err(ScopeError::HasLifetimeChildren { scope: workspace });
        }
        let windows: Vec<_> = self
            .scopes
            .get(workspace_slot)
            .expect("a validated Workspace must remain live")
            .attached_windows
            .values()
            .copied()
            .collect();
        for window in &windows {
            let window_id = ScopeId::new(self.runtime, *window);
            let record = self.open_record(window_id)?;
            if record.kind != ScopeKind::Window || record.attached_workspace != Some(workspace_slot)
            {
                return Err(ScopeError::InvalidCloseOrder);
            }
            if !record.lifetime_children.is_empty() {
                return Err(ScopeError::HasLifetimeChildren { scope: window_id });
            }
        }

        let window_ids: Vec<_> = windows
            .iter()
            .copied()
            .map(|slot| ScopeId::new(self.runtime, slot))
            .collect();
        let detached_window_stamps = match policy {
            WorkspaceClosePolicy::CloseWindows => Vec::new(),
            WorkspaceClosePolicy::DetachWindows => window_ids
                .iter()
                .map(|window| {
                    self.scopes
                        .get(window.slot)
                        .expect("a planned Window must remain live")
                        .resolution_stamp
                        .checked_add(1)
                        .map(|stamp| (*window, stamp))
                        .ok_or(ScopeError::ResolutionStampOverflow { scope: *window })
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        let mut close_order = Vec::with_capacity(window_ids.len() + 1);
        match policy {
            WorkspaceClosePolicy::CloseWindows => {
                close_order.extend(window_ids.iter().copied());
            }
            WorkspaceClosePolicy::DetachWindows => {}
        }
        close_order.push(workspace);
        let mut resolution_changed = window_ids;
        resolution_changed.push(workspace);
        Ok(ScopeClosePlan {
            transition: ScopeCloseTransition::Workspace {
                workspace,
                windows: resolution_changed[..resolution_changed.len() - 1].to_vec(),
                detached_window_stamps,
                policy,
            },
            close_order,
            resolution_changed,
        })
    }

    pub(crate) fn begin_close(&mut self, plan: &ScopeClosePlan) -> Result<(), ScopeError> {
        match &plan.transition {
            ScopeCloseTransition::AlreadyClosing => self.validate_close_order(&plan.close_order),
            ScopeCloseTransition::Window { window } => {
                if self.plan_close_window(*window)? != *plan {
                    return Err(ScopeError::InvalidCloseOrder);
                }
                self.scopes
                    .get_mut(window.slot)
                    .expect("a planned Window must remain live")
                    .state = ScopeState::Closing(ScopeClosingKind::Window);
                Ok(())
            }
            ScopeCloseTransition::Workspace {
                workspace,
                windows,
                detached_window_stamps,
                policy,
            } => {
                if self.plan_close_workspace(*workspace, *policy)? != *plan {
                    return Err(ScopeError::InvalidCloseOrder);
                }
                match policy {
                    WorkspaceClosePolicy::CloseWindows => {
                        for window in windows {
                            self.scopes
                                .get_mut(window.slot)
                                .expect("a planned Window must remain live")
                                .state = ScopeState::Closing(ScopeClosingKind::Window);
                        }
                    }
                    WorkspaceClosePolicy::DetachWindows => {
                        debug_assert_eq!(detached_window_stamps.len(), windows.len());
                        for (window, stamp) in detached_window_stamps.iter().copied() {
                            let record = self
                                .scopes
                                .get_mut(window.slot)
                                .expect("a planned Window must remain live");
                            record.attached_workspace = None;
                            record.resolution_stamp = stamp;
                        }
                        self.scopes
                            .get_mut(workspace.slot)
                            .expect("a planned Workspace must remain live")
                            .attached_windows
                            .clear();
                    }
                }
                let workspace_record = self
                    .scopes
                    .get_mut(workspace.slot)
                    .expect("a planned Workspace must remain live");
                workspace_record.state = ScopeState::Closing(ScopeClosingKind::Workspace(*policy));
                Ok(())
            }
        }
    }

    pub(crate) fn finish_close(&mut self, plan: &ScopeClosePlan) -> Result<(), ScopeError> {
        self.validate_close_order(&plan.close_order)?;
        for scope in plan.close_order.iter().copied() {
            self.remove_closing_scope(scope)?;
        }
        Ok(())
    }

    fn validate_close_order(&self, order: &[ScopeId]) -> Result<(), ScopeError> {
        let positions: HashMap<ScopeSlot, usize> = order
            .iter()
            .enumerate()
            .map(|(index, scope)| {
                self.record(*scope).map(|record| {
                    if !matches!(record.state, ScopeState::Closing(_)) {
                        return Err(ScopeError::NotClosing { scope: *scope });
                    }
                    Ok((scope.slot, index))
                })?
            })
            .collect::<Result<_, _>>()?;
        if positions.len() != order.len() {
            return Err(ScopeError::InvalidCloseOrder);
        }

        for (index, scope) in order.iter().copied().enumerate() {
            let record = self.record(scope)?;
            if scope == self.app {
                return Err(ScopeError::AppScope);
            }
            for child in record.lifetime_children.values() {
                if positions
                    .get(child)
                    .is_none_or(|child_index| *child_index >= index)
                {
                    return Err(ScopeError::HasLifetimeChildren { scope });
                }
            }
            if record.kind == ScopeKind::Workspace {
                for window in record.attached_windows.values() {
                    if positions
                        .get(window)
                        .is_none_or(|window_index| *window_index >= index)
                    {
                        return Err(ScopeError::AttachedWindows {
                            workspace: scope,
                            count: record.attached_windows.len(),
                        });
                    }
                }
            }
        }
        Ok(())
    }

    fn remove_closing_scope(&mut self, scope: ScopeId) -> Result<(), ScopeError> {
        let record = self.record(scope)?;
        if !matches!(record.state, ScopeState::Closing(_)) {
            return Err(ScopeError::NotClosing { scope });
        }
        if !record.lifetime_children.is_empty() {
            return Err(ScopeError::HasLifetimeChildren { scope });
        }
        if !record.attached_windows.is_empty() {
            return Err(ScopeError::AttachedWindows {
                workspace: scope,
                count: record.attached_windows.len(),
            });
        }

        let key = record.key;
        let lifetime_parent = record.lifetime_parent;
        let attached_workspace = record.attached_workspace;
        self.scopes.remove(scope.slot);
        self.by_key.remove(&key);
        if let Some(parent) = lifetime_parent {
            self.scopes
                .get_mut(parent)
                .expect("a lifetime child cannot outlive its parent")
                .lifetime_children
                .remove(&key);
        }
        if let Some(workspace) = attached_workspace
            && let Some(workspace) = self.scopes.get_mut(workspace)
        {
            workspace.attached_windows.remove(&key);
        }
        Ok(())
    }

    fn scope_of_kind(&self, scope: ScopeId, expected: ScopeKind) -> Result<ScopeSlot, ScopeError> {
        let record = self.record(scope)?;
        if record.kind == expected {
            Ok(scope.slot)
        } else {
            Err(ScopeError::KindMismatch {
                scope,
                expected,
                actual: record.kind,
            })
        }
    }

    fn open_scope_of_kind(
        &self,
        scope: ScopeId,
        expected: ScopeKind,
    ) -> Result<ScopeSlot, ScopeError> {
        let slot = self.scope_of_kind(scope, expected)?;
        match self
            .scopes
            .get(slot)
            .expect("a validated scope must remain live")
            .state
        {
            ScopeState::Opening => Err(ScopeError::Opening { scope }),
            ScopeState::Open => Ok(slot),
            ScopeState::Closing(_) => Err(ScopeError::Closing { scope }),
        }
    }

    fn committed_scope_of_kind(
        &self,
        scope: ScopeId,
        expected: ScopeKind,
    ) -> Result<ScopeSlot, ScopeError> {
        let slot = self.scope_of_kind(scope, expected)?;
        if self
            .scopes
            .get(slot)
            .expect("a validated scope must remain live")
            .state
            == ScopeState::Opening
        {
            Err(ScopeError::Opening { scope })
        } else {
            Ok(slot)
        }
    }

    fn open_record(&self, scope: ScopeId) -> Result<&ScopeRecord, ScopeError> {
        let record = self.record(scope)?;
        match record.state {
            ScopeState::Opening => Err(ScopeError::Opening { scope }),
            ScopeState::Open => Ok(record),
            ScopeState::Closing(_) => Err(ScopeError::Closing { scope }),
        }
    }

    fn committed_record(&self, scope: ScopeId) -> Result<&ScopeRecord, ScopeError> {
        let record = self.record(scope)?;
        if record.state == ScopeState::Opening {
            Err(ScopeError::Opening { scope })
        } else {
            Ok(record)
        }
    }

    fn record(&self, scope: ScopeId) -> Result<&ScopeRecord, ScopeError> {
        if scope.runtime != self.runtime {
            return Err(ScopeError::Foreign { scope });
        }
        self.scopes
            .get(scope.slot)
            .ok_or(ScopeError::Stale { scope })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_epoch::CodeEpoch;
    use crate::owner::OwnerArena;

    fn arena() -> ScopeArena {
        let runtime = RuntimeId::allocate();
        let owners = OwnerArena::new(runtime, CodeEpoch::initial());
        ScopeArena::new(runtime, owners.root())
    }

    #[test]
    fn prepared_scope_is_invisible_until_commit() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let workspace_key = ScopeKey::from_u128(0x101);
        let window_key = ScopeKey::from_u128(0x102);
        let workspace = scopes
            .create_workspace(workspace_key, "workspace", owner)
            .unwrap();
        let prepared = scopes
            .prepare_window(window_key, "window", owner, Some(workspace))
            .unwrap();
        let opening = prepared.scope();

        assert!(matches!(
            scopes.resolve_key(ScopeKind::Window, window_key),
            Err(ScopeError::MissingKey { kind: ScopeKind::Window, key }) if key == window_key
        ));
        assert!(matches!(
            scopes.kind(opening),
            Err(ScopeError::Opening { scope }) if scope == opening
        ));
        assert!(scopes.attached_windows(workspace).unwrap().is_empty());

        let prepared = scopes.prepare_commit(prepared).unwrap();
        let committed = scopes.commit_open(&prepared);
        assert_eq!(committed, opening);
        assert_eq!(
            scopes.resolve_key(ScopeKind::Window, window_key).unwrap(),
            committed
        );
        assert_eq!(scopes.attached_windows(workspace).unwrap(), vec![committed]);
    }

    #[test]
    fn aborted_scope_releases_the_key_and_invalidates_its_generation() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let key = ScopeKey::from_u128(0x103);
        let prepared = scopes.prepare_workspace(key, "first", owner).unwrap();
        let aborted = prepared.scope();

        assert_eq!(scopes.abort_open(prepared).unwrap(), owner);
        assert!(matches!(
            scopes.kind(aborted),
            Err(ScopeError::Stale { scope }) if scope == aborted
        ));

        let replacement = scopes.create_workspace(key, "replacement", owner).unwrap();
        assert_ne!(replacement, aborted);
        assert_eq!(
            scopes.resolve_key(ScopeKind::Workspace, key).unwrap(),
            replacement
        );
    }

    #[test]
    fn rejected_commit_returns_exact_open_authority_for_clean_abort() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let workspace = scopes
            .create_workspace(ScopeKey::from_u128(0x104), "workspace", owner)
            .unwrap();
        let window_key = ScopeKey::from_u128(0x105);
        let prepared = scopes
            .prepare_window(window_key, "window", owner, Some(workspace))
            .unwrap();
        let opening = prepared.scope();
        let close = scopes
            .plan_close_workspace(workspace, WorkspaceClosePolicy::DetachWindows)
            .unwrap();
        scopes.begin_close(&close).unwrap();

        let rejected = scopes.prepare_commit(prepared).unwrap_err();
        let (reason, prepared) = rejected.into_parts();
        assert!(matches!(
            reason,
            ScopeError::Closing { scope } if scope == workspace
        ));
        assert_eq!(prepared.scope(), opening);
        assert_eq!(scopes.abort_open(prepared).unwrap(), owner);
        assert!(matches!(
            scopes.kind(opening),
            Err(ScopeError::Stale { scope }) if scope == opening
        ));
        assert!(matches!(
            scopes.resolve_key(ScopeKind::Window, window_key),
            Err(ScopeError::MissingKey { kind: ScopeKind::Window, key }) if key == window_key
        ));
    }

    #[test]
    fn attachment_is_separate_from_lifetime_parentage() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let first = scopes
            .create_workspace(ScopeKey::from_u128(1), "first", owner)
            .unwrap();
        let second = scopes
            .create_workspace(ScopeKey::from_u128(2), "second", owner)
            .unwrap();
        let window = scopes
            .create_window(ScopeKey::from_u128(3), "window", owner, Some(first))
            .unwrap();

        scopes.reattach_window(window, Some(second)).unwrap();

        assert_eq!(scopes.window_workspace(window).unwrap(), Some(second));
        assert!(scopes.attached_windows(first).unwrap().is_empty());
        assert_eq!(scopes.attached_windows(second).unwrap(), vec![window]);
    }

    #[test]
    fn window_attachment_coordinate_rejects_reattach_aba() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let first = scopes
            .create_workspace(ScopeKey::from_u128(4), "first", owner)
            .unwrap();
        let second = scopes
            .create_workspace(ScopeKey::from_u128(5), "second", owner)
            .unwrap();
        let window = scopes
            .create_window(ScopeKey::from_u128(6), "window", owner, Some(first))
            .unwrap();
        let coordinate = scopes.window_attachment_coordinate(window).unwrap();

        scopes.reattach_window(window, Some(second)).unwrap();
        scopes.reattach_window(window, Some(first)).unwrap();

        let current = scopes.window_attachment_coordinate(window).unwrap();
        assert_eq!(current.window(), coordinate.window());
        assert_eq!(current.window_key(), coordinate.window_key());
        assert_eq!(current.workspace(), coordinate.workspace());
        assert_eq!(current.workspace_key(), coordinate.workspace_key());
        assert_eq!(
            current.resolution_stamp(),
            coordinate.resolution_stamp() + 2
        );
        assert!(matches!(
            scopes.validate_window_attachment_coordinate(coordinate),
            Err(ScopeError::WindowAttachmentChanged { window: changed }) if changed == window
        ));
        scopes
            .validate_window_attachment_coordinate(current)
            .unwrap();
    }

    #[test]
    fn detached_window_attachment_coordinate_rejects_later_attachment() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let workspace = scopes
            .create_workspace(ScopeKey::from_u128(7), "workspace", owner)
            .unwrap();
        let window = scopes
            .create_window(ScopeKey::from_u128(8), "window", owner, None)
            .unwrap();
        let detached = scopes.window_attachment_coordinate(window).unwrap();

        assert_eq!(detached.workspace(), None);
        assert_eq!(detached.workspace_key(), None);
        scopes
            .validate_window_attachment_coordinate(detached)
            .unwrap();

        scopes.reattach_window(window, Some(workspace)).unwrap();

        assert!(matches!(
            scopes.validate_window_attachment_coordinate(detached),
            Err(ScopeError::WindowAttachmentChanged { window: changed }) if changed == window
        ));
        let attached = scopes.window_attachment_coordinate(window).unwrap();
        assert_eq!(attached.workspace(), Some(workspace));
        assert_eq!(attached.workspace_key(), Some(ScopeKey::from_u128(7)));
        assert_eq!(attached.resolution_stamp(), detached.resolution_stamp() + 1);
    }

    #[test]
    fn detach_plan_rejects_resolution_overflow_without_mutating_scope_graph() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let workspace = scopes
            .create_workspace(ScopeKey::from_u128(9), "workspace", owner)
            .unwrap();
        let stable_window = scopes
            .create_window(
                ScopeKey::from_u128(10),
                "stable window",
                owner,
                Some(workspace),
            )
            .unwrap();
        let overflow_window = scopes
            .create_window(
                ScopeKey::from_u128(11),
                "overflow window",
                owner,
                Some(workspace),
            )
            .unwrap();
        scopes
            .set_window_resolution_stamp_for_test(overflow_window, u64::MAX)
            .unwrap();

        assert!(matches!(
            scopes.plan_close_workspace(workspace, WorkspaceClosePolicy::DetachWindows),
            Err(ScopeError::ResolutionStampOverflow { scope }) if scope == overflow_window
        ));
        assert_eq!(
            scopes.window_workspace(stable_window).unwrap(),
            Some(workspace)
        );
        assert_eq!(
            scopes.window_workspace(overflow_window).unwrap(),
            Some(workspace)
        );
        assert_eq!(
            scopes.attached_windows(workspace).unwrap(),
            vec![stable_window, overflow_window]
        );
        assert_eq!(scopes.window_resolution_stamp(stable_window).unwrap(), 0);
        assert_eq!(
            scopes.window_resolution_stamp(overflow_window).unwrap(),
            u64::MAX
        );
        assert!(scopes.plan_close_window(stable_window).is_ok());
        assert!(scopes.plan_close_window(overflow_window).is_ok());
    }

    #[test]
    fn workspace_close_policy_is_sticky_until_the_closing_generation_retires() {
        for (active, requested) in [
            (
                WorkspaceClosePolicy::CloseWindows,
                WorkspaceClosePolicy::DetachWindows,
            ),
            (
                WorkspaceClosePolicy::DetachWindows,
                WorkspaceClosePolicy::CloseWindows,
            ),
        ] {
            let mut scopes = arena();
            let owner = scopes.owner(scopes.app_scope()).unwrap();
            let workspace = scopes
                .create_workspace(ScopeKey::from_u128(0x12), "workspace", owner)
                .unwrap();
            let window = scopes
                .create_window(ScopeKey::from_u128(0x13), "window", owner, Some(workspace))
                .unwrap();

            let initial = scopes.plan_close_workspace(workspace, active).unwrap();
            scopes.begin_close(&initial).unwrap();

            assert!(matches!(
                scopes.plan_close_workspace(workspace, requested),
                Err(ScopeError::WorkspaceClosePolicyMismatch {
                    workspace: actual,
                    active: actual_active,
                    requested: actual_requested,
                }) if actual == workspace
                    && actual_active == active
                    && actual_requested == requested
            ));

            let retry = scopes.plan_close_workspace(workspace, active).unwrap();
            scopes.finish_close(&retry).unwrap();
            match active {
                WorkspaceClosePolicy::CloseWindows => {
                    assert!(matches!(
                        scopes.kind(window),
                        Err(ScopeError::Stale { scope }) if scope == window
                    ));
                }
                WorkspaceClosePolicy::DetachWindows => {
                    assert_eq!(scopes.window_workspace(window).unwrap(), None);
                    let close = scopes.plan_close_window(window).unwrap();
                    scopes.begin_close(&close).unwrap();
                    scopes.finish_close(&close).unwrap();
                }
            }
        }
    }

    #[test]
    fn close_windows_policy_is_deterministic_and_aba_safe() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let workspace = scopes
            .create_workspace(ScopeKey::from_u128(10), "workspace", owner)
            .unwrap();
        let second = scopes
            .create_window(ScopeKey::from_u128(12), "second", owner, Some(workspace))
            .unwrap();
        let first = scopes
            .create_window(ScopeKey::from_u128(11), "first", owner, Some(workspace))
            .unwrap();

        let plan = scopes
            .plan_close_workspace(workspace, WorkspaceClosePolicy::CloseWindows)
            .unwrap();
        assert_eq!(plan.close_order(), &[first, second, workspace]);
        scopes.begin_close(&plan).unwrap();
        scopes.finish_close(&plan).unwrap();

        let replacement = scopes
            .create_window(ScopeKey::from_u128(11), "replacement", owner, None)
            .unwrap();
        assert_ne!(first, replacement);
        assert!(matches!(scopes.kind(first), Err(ScopeError::Stale { .. })));
    }

    #[test]
    fn snapshot_descriptors_use_stable_keys_instead_of_runtime_ids() {
        let mut scopes = arena();
        let owner = scopes.owner(scopes.app_scope()).unwrap();
        let workspace = scopes
            .create_workspace(ScopeKey::from_u128(20), "workspace", owner)
            .unwrap();
        let window = scopes
            .create_window(ScopeKey::from_u128(21), "window", owner, Some(workspace))
            .unwrap();

        let descriptor = scopes.snapshot_descriptor(window).unwrap();
        assert_eq!(descriptor.kind(), ScopeKind::Window);
        assert_eq!(descriptor.key(), ScopeKey::from_u128(21));
        assert_eq!(
            descriptor.attached_workspace(),
            Some(ScopeKey::from_u128(20))
        );
        assert!(descriptor.is_structurally_valid());
    }
}
