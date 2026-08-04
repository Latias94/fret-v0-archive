use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;
use std::task::Poll;

use crate::CommandId;
use crate::application::{Application, ExtensionCloseGuard};
use crate::census::{CodeCarrierKind, TransferableCodeCarrier};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, OwnerKind};
use crate::resource::{ErasedResourceInsert, ResourceError, ResourceMigrationTarget, ScopeId};
use crate::window_publication::WindowUiProductDepartureBlocker;

use super::ledger::{ExtensionRecord, ExtensionSnapshot, LiveExtensionState};
use super::registrar::{StagedContribution, StagedResource};
use super::{
    Cascade, ContributionMode, Extension, ExtensionCommit, ExtensionConflictIdentity,
    ExtensionError, ExtensionGraphFingerprint, ExtensionId, ExtensionKeymapEntry,
    ExtensionMenuEntry, ExtensionPoint, ExtensionPointCardinality, ExtensionPointEntry,
    ExtensionPointError, ExtensionPointId, ExtensionReplacementPolicy, ExtensionRestartReason,
    RejectedExtensions,
};

struct PreparedExtensionTransaction {
    snapshot: Arc<ExtensionSnapshot>,
    owners: BTreeMap<ExtensionId, Option<crate::owner::OwnerId>>,
    staged: Vec<Extension>,
    departing: Vec<ExtensionId>,
    opening: Vec<ExtensionId>,
    installed: Vec<ExtensionId>,
    replaced: Vec<ExtensionId>,
    removed: Vec<ExtensionId>,
    revision: u64,
    resource_scopes: BTreeMap<super::ContributionId, ScopeId>,
}

/// A close transaction that must be retained and polled until it commits or fails.
///
/// Replace and uninstall can wait on owner-bound Tasks or Subscriptions. Holding that wait across
/// driver turns keeps the runtime entry gate closed without blocking the UI thread.
#[must_use = "poll the Extension transaction until it commits or reports a restart outcome"]
pub struct ExtensionTransaction {
    runtime_owner: OwnerId,
    prepared: Option<PreparedExtensionTransaction>,
    opening_owners: Vec<(ExtensionId, OwnerId)>,
    opening_origins: BTreeMap<ExtensionId, CodeOrigin>,
    close_guard: Option<ExtensionCloseGuard>,
    finished: bool,
}

impl std::fmt::Debug for ExtensionTransaction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let departing = self
            .prepared
            .as_ref()
            .map(|prepared| prepared.departing.as_slice())
            .unwrap_or_default();
        formatter
            .debug_struct("ExtensionTransaction")
            .field("departing", &departing)
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl Application {
    pub fn install_extension(
        &mut self,
        extension: Extension,
    ) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
        self.install_extensions(vec![extension])
    }

    pub fn install_extensions(
        &mut self,
        extensions: Vec<Extension>,
    ) -> Result<ExtensionCommit, Box<RejectedExtensions>> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(Box::new(RejectedExtensions::new(
                ExtensionError::RuntimeUnavailable(reason),
                extensions,
            )));
        }
        if extensions.is_empty() {
            return Err(Box::new(RejectedExtensions::new(
                ExtensionError::EmptyBatch,
                extensions,
            )));
        }
        let prepared = match self.prepare_install(extensions) {
            Ok(prepared) => prepared,
            Err((reason, extensions)) => {
                return Err(Box::new(RejectedExtensions::new(reason, extensions)));
            }
        };
        let mut transaction =
            self.begin_extension_transaction(prepared)
                .map_err(|(reason, extensions)| {
                    Box::new(RejectedExtensions::new(reason, extensions))
                })?;
        match self.poll_extension_transaction(&mut transaction) {
            Poll::Ready(result) => result,
            Poll::Pending => unreachable!("installing a new Extension has no departing owner"),
        }
    }

    pub fn begin_replace_extension(
        &mut self,
        extension: Extension,
    ) -> Result<ExtensionTransaction, Box<RejectedExtensions>> {
        let prepared = match self.prepare_replace(extension) {
            Ok(prepared) => prepared,
            Err(rejected) => {
                let (reason, extension) = *rejected;
                return Err(Box::new(RejectedExtensions::new(reason, vec![extension])));
            }
        };
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, extensions)| Box::new(RejectedExtensions::new(reason, extensions)))
    }

    pub fn begin_uninstall_extension(
        &mut self,
        extension: ExtensionId,
    ) -> Result<ExtensionTransaction, ExtensionError> {
        let prepared = self.prepare_uninstall(extension, false)?;
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, _)| reason)
    }

    pub fn begin_uninstall_extension_cascade(
        &mut self,
        extension: ExtensionId,
        cascade: Cascade,
    ) -> Result<ExtensionTransaction, ExtensionError> {
        match cascade {
            Cascade::Dependents => {}
        }
        let prepared = self.prepare_uninstall(extension, true)?;
        self.begin_extension_transaction(prepared)
            .map_err(|(reason, _)| reason)
    }

    /// Advance a pending replace or uninstall without blocking the UI thread.
    pub fn poll_extension_transaction(
        &mut self,
        transaction: &mut ExtensionTransaction,
    ) -> Poll<Result<ExtensionCommit, Box<RejectedExtensions>>> {
        assert_eq!(
            transaction.runtime_owner,
            self.owner(),
            "an Extension transaction can only be polled by its originating Application"
        );
        assert!(
            !transaction.finished,
            "a completed Extension transaction cannot be polled again"
        );
        let polled = catch_unwind(AssertUnwindSafe(|| {
            self.poll_extension_transaction_inner(transaction)
        }));
        match polled {
            Ok(polled) => polled.map(|result| {
                result.map_err(|(reason, extensions)| {
                    Box::new(RejectedExtensions::new(reason, extensions))
                })
            }),
            Err(panic) => {
                for (_, owner) in &transaction.opening_owners {
                    self.runtime().poison_owner(*owner);
                }
                self.runtime()
                    .request_restart(ExtensionRestartReason::CommitPanic);
                if let Some(guard) = transaction.close_guard.take() {
                    guard.finish();
                }
                transaction.finished = true;
                resume_unwind(panic)
            }
        }
    }

    pub fn extension_graph_fingerprint(&self) -> ExtensionGraphFingerprint {
        let ledger = self.runtime().extensions.borrow();
        ExtensionGraphFingerprint::from_snapshot(&ledger.live.snapshot)
    }

    pub fn extension_graph_revision(&self) -> u64 {
        self.runtime().extensions.borrow().revision
    }

    pub fn extension_command(&self, command: &CommandId) -> Option<super::ExtensionCommand> {
        self.runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .command(command)
    }

    pub fn extension_keymap_entries(&self) -> Vec<ExtensionKeymapEntry> {
        self.runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .keymap_entries()
    }

    pub fn extension_menu_entries(&self) -> Vec<ExtensionMenuEntry> {
        self.runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .menu_entries()
    }

    pub fn extension_point_contributions<T>(
        &self,
        scope: ScopeId,
        point: ExtensionPoint<T>,
    ) -> Result<Vec<ExtensionPointEntry<T>>, ExtensionPointError> {
        let scope_kind = self.scope_kind(scope)?;
        let scope_key = self.scope_key(scope)?;
        let epoch = self.code_epoch();
        let ledger = self.runtime().extensions.borrow();
        ledger.live.snapshot.point_entries(
            scope,
            scope_kind,
            scope_key,
            point,
            &ledger.live.owners,
            epoch,
        )
    }

    pub fn extension_restart_reason(&self) -> Option<ExtensionRestartReason> {
        self.restart_reason().and_then(|reason| match reason {
            crate::restart::RuntimeRestartReason::Extension(reason) => Some(reason),
            #[allow(unreachable_patterns)]
            _ => None,
        })
    }

    fn prepare_install(
        &self,
        extensions: Vec<Extension>,
    ) -> Result<PreparedExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err((ExtensionError::RuntimeUnavailable(reason), extensions));
        }
        let mut batch_ids = HashSet::new();
        {
            let ledger = self.runtime().extensions.borrow();
            for extension in &extensions {
                let id = extension.manifest.id();
                if !batch_ids.insert(id) || ledger.live.snapshot.extensions.contains_key(&id) {
                    return Err((
                        ExtensionError::DuplicateExtension { extension: id },
                        extensions,
                    ));
                }
            }
        }

        let mut snapshot = (*self.runtime().extensions.borrow().live.snapshot).clone();
        let mut installed: Vec<_> = extensions
            .iter()
            .map(|extension| extension.manifest.id())
            .collect();
        installed.sort();
        for extension in &extensions {
            snapshot.extensions.insert(
                extension.manifest.id(),
                ExtensionRecord::from_extension(extension),
            );
        }
        self.finish_preparation(
            snapshot,
            extensions,
            Vec::new(),
            installed.clone(),
            installed,
            Vec::new(),
            Vec::new(),
        )
    }

    fn prepare_replace(
        &self,
        extension: Extension,
    ) -> Result<PreparedExtensionTransaction, Box<(ExtensionError, Extension)>> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(Box::new((
                ExtensionError::RuntimeUnavailable(reason),
                extension,
            )));
        }
        let id = extension.manifest.id();
        let current = {
            let ledger = self.runtime().extensions.borrow();
            let Some(current) = ledger.live.snapshot.extensions.get(&id) else {
                return Err(Box::new((
                    ExtensionError::MissingExtension { extension: id },
                    extension,
                )));
            };
            current.manifest.version()
        };
        if extension.manifest.version() <= current {
            return Err(Box::new((
                ExtensionError::ReplacementVersionNotNewer {
                    extension: id,
                    current,
                },
                extension,
            )));
        }
        match extension.manifest.replacement_policy_value() {
            ExtensionReplacementPolicy::Reject => {
                return Err(Box::new((
                    ExtensionError::ReplacementRejected { extension: id },
                    extension,
                )));
            }
            ExtensionReplacementPolicy::Reset => {}
            ExtensionReplacementPolicy::Migrate => {
                return Err(Box::new((
                    ExtensionError::ReplacementMigrationUnavailable { extension: id },
                    extension,
                )));
            }
        }
        let mut snapshot = (*self.runtime().extensions.borrow().live.snapshot).clone();
        snapshot
            .extensions
            .insert(id, ExtensionRecord::from_extension(&extension));
        self.finish_preparation(
            snapshot,
            vec![extension],
            vec![id],
            vec![id],
            Vec::new(),
            vec![id],
            Vec::new(),
        )
        .map_err(|(reason, mut extensions)| {
            Box::new((
                reason,
                extensions
                    .pop()
                    .expect("replacement preparation retains its staged Extension"),
            ))
        })
    }

    fn prepare_uninstall(
        &self,
        extension: ExtensionId,
        cascade: bool,
    ) -> Result<PreparedExtensionTransaction, ExtensionError> {
        if let Err(reason) = self.require_user_dispatch_open() {
            return Err(ExtensionError::RuntimeUnavailable(reason));
        }
        let current = self.runtime().extensions.borrow().live.snapshot.clone();
        if !current.extensions.contains_key(&extension) {
            return Err(ExtensionError::MissingExtension { extension });
        }
        let direct = direct_dependents(&current, extension);
        if !cascade && !direct.is_empty() {
            return Err(ExtensionError::ActiveDependents {
                extension,
                dependents: direct,
            });
        }
        let mut removed = if cascade {
            dependent_closure(&current, extension)
        } else {
            vec![extension]
        };
        removed.sort();
        let removed_set: HashSet<_> = removed.iter().copied().collect();
        let mut snapshot = (*current).clone();
        snapshot
            .extensions
            .retain(|id, _| !removed_set.contains(id));
        self.finish_preparation(
            snapshot,
            Vec::new(),
            removed.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            removed,
        )
        .map_err(|(reason, _)| reason)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_preparation(
        &self,
        mut snapshot: ExtensionSnapshot,
        staged: Vec<Extension>,
        departing_ids: Vec<ExtensionId>,
        opening: Vec<ExtensionId>,
        installed: Vec<ExtensionId>,
        replaced: Vec<ExtensionId>,
        removed: Vec<ExtensionId>,
    ) -> Result<PreparedExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        let current_owners = self.runtime().extensions.borrow().live.owners.clone();
        let departing_owners: HashSet<_> = departing_ids
            .iter()
            .filter_map(|id| current_owners.get(id).copied().flatten())
            .collect();
        let resource_scopes =
            match validate_snapshot(self, &mut snapshot, &staged, &departing_owners) {
                Ok(resource_scopes) => resource_scopes,
                Err(reason) => return Err((reason, staged)),
            };
        // A true pre-close safe point includes departing owners. Active execution or a frame lease
        // must leave before any owner entry gate closes; otherwise the transaction would cross a
        // destructive boundary merely to discover work that cannot be quiesced yet.
        match self.first_executing_owner_outside(&[]) {
            Ok(Some(owner)) => {
                return Err((ExtensionError::SafePointBusy { owner }, staged));
            }
            Ok(None) => {}
            Err(error) => return Err((ExtensionError::Owner(error), staged)),
        }
        if !departing_ids.is_empty()
            && let Some(blocker) = self
                .runtime()
                .window_ui_products
                .borrow()
                .departure_blocker(&departing_owners)
        {
            let reason = match blocker {
                WindowUiProductDepartureBlocker::Incomplete { product_count } => {
                    let mut departing = departing_ids.clone();
                    departing.sort_unstable();
                    ExtensionRestartReason::UnattributedWindowUiProducts {
                        departing,
                        product_count,
                    }
                }
                WindowUiProductDepartureBlocker::Attributed {
                    retained_extensions,
                    product_count,
                } => ExtensionRestartReason::AttributedWindowUiProducts {
                    retained_extensions,
                    product_count,
                },
            };
            // Exact hits still require the all-Window pre-close retirement coordinator. Disjoint
            // complete products are not blockers; incomplete products remain globally conservative.
            self.runtime().request_restart(reason.clone());
            return Err((ExtensionError::RestartRequired { reason }, staged));
        }
        let Some(revision) = self.extension_graph_revision().checked_add(1) else {
            let reason = ExtensionRestartReason::GraphRevisionOverflow;
            self.runtime().request_restart(reason.clone());
            return Err((ExtensionError::RestartRequired { reason }, staged));
        };
        let mut owners = current_owners;
        for id in &departing_ids {
            owners.remove(id);
        }
        let opening_set: HashSet<_> = opening.iter().copied().collect();
        let opening: Vec<_> = snapshot
            .topology
            .iter()
            .copied()
            .filter(|id| opening_set.contains(id))
            .collect();
        for id in &opening {
            owners.insert(*id, None);
        }
        let departing_set: HashSet<_> = departing_ids.iter().copied().collect();
        let departing = self
            .runtime()
            .extensions
            .borrow()
            .live
            .snapshot
            .topology
            .iter()
            .rev()
            .copied()
            .filter(|id| departing_set.contains(id))
            .collect();
        Ok(PreparedExtensionTransaction {
            snapshot: Arc::new(snapshot),
            owners,
            staged,
            departing,
            opening,
            installed,
            replaced,
            removed,
            revision,
            resource_scopes,
        })
    }

    fn begin_extension_transaction(
        &mut self,
        mut prepared: PreparedExtensionTransaction,
    ) -> Result<ExtensionTransaction, (ExtensionError, Vec<Extension>)> {
        // Reserve and validate every incoming owner while the old graph is still fully live. Once
        // destructive close begins, activation contains no fallible owner allocation or lookup.
        let mut opening_owners = Vec::new();
        let mut opening_origins = BTreeMap::new();
        let reserve = catch_unwind(AssertUnwindSafe(|| {
            for extension in prepared.opening.iter().copied() {
                let owner = self
                    .create_owner_internal(OwnerKind::Extension, Some(self.owner()))
                    .map_err(ExtensionError::Owner)?;
                opening_owners.push((extension, owner));
                let origin = self.owner_origin(owner).map_err(ExtensionError::Owner)?;
                self.validate_origin(origin)
                    .map_err(ExtensionError::Owner)?;
                let Some(owner_slot) = prepared.owners.get_mut(&extension) else {
                    return Err(ExtensionError::Owner(OwnerError::Stale { owner }));
                };
                *owner_slot = Some(owner);
                opening_origins.insert(extension, origin);
            }
            Ok::<(), ExtensionError>(())
        }));
        match reserve {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                return Err(self.preclose_extension_failure_with_opening(
                    &opening_owners,
                    error,
                    prepared.staged,
                ));
            }
            Err(panic) => {
                self.runtime()
                    .request_restart(ExtensionRestartReason::CommitPanic);
                let cleanup = catch_unwind(AssertUnwindSafe(|| {
                    self.cleanup_opening_owners(&opening_owners)
                }));
                if let Err(cleanup_panic) = cleanup {
                    std::mem::forget(cleanup_panic);
                }
                resume_unwind(panic);
            }
        }

        for extension in &prepared.staged {
            let id = extension.manifest.id();
            if !opening_origins.contains_key(&id) {
                let error = ExtensionError::Owner(OwnerError::Stale {
                    owner: self.owner(),
                });
                return Err(self.preclose_extension_failure_with_opening(
                    &opening_owners,
                    error,
                    prepared.staged,
                ));
            }
        }
        let admission = catch_unwind(AssertUnwindSafe(|| {
            self.admit_staged_resource_values(&mut prepared, &opening_origins)
        }));
        if let Err(panic) = admission {
            self.runtime()
                .request_restart(ExtensionRestartReason::CommitPanic);
            let cleanup = catch_unwind(AssertUnwindSafe(|| {
                Self::release_staged_resource_admissions(&mut prepared.staged);
                self.cleanup_opening_owners(&opening_owners)
            }));
            if let Err(cleanup_panic) = cleanup {
                std::mem::forget(cleanup_panic);
            }
            resume_unwind(panic);
        }
        let close_guard = match self
            .begin_extension_close_guard(opening_owners.iter().map(|(_, owner)| *owner).collect())
        {
            Ok(guard) => guard,
            Err(error) => {
                return Err(self.preclose_extension_failure_with_opening(
                    &opening_owners,
                    ExtensionError::RuntimeUnavailable(error),
                    prepared.staged,
                ));
            }
        };

        for extension in prepared.departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(ExtensionError::OwnerMappingMissing { .. })
                | Err(ExtensionError::MissingExtension { .. }) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Err(self.extension_restart_failure_with_opening(
                        &opening_owners,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                        prepared.staged,
                    ));
                }
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Err(self.extension_restart_failure_with_opening(
                        &opening_owners,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                        prepared.staged,
                    ));
                }
            };
            if let Err(error) = self.begin_owner_close_internal(owner) {
                let reason = ExtensionRestartReason::OwnerTeardown {
                    extension,
                    error: error.clone(),
                };
                return Err(self.extension_restart_failure_with_opening(
                    &opening_owners,
                    reason.clone(),
                    ExtensionError::RestartRequired { reason },
                    prepared.staged,
                ));
            }
        }

        Ok(ExtensionTransaction {
            runtime_owner: self.owner(),
            prepared: Some(prepared),
            opening_owners,
            opening_origins,
            close_guard: Some(close_guard),
            finished: false,
        })
    }

    fn poll_extension_transaction_inner(
        &mut self,
        transaction: &mut ExtensionTransaction,
    ) -> Poll<Result<ExtensionCommit, (ExtensionError, Vec<Extension>)>> {
        let departing = transaction
            .prepared
            .as_ref()
            .expect("an active Extension transaction retains its preparation")
            .departing
            .clone();
        let mut departing_quiescence = BTreeMap::new();
        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            match self.poll_owner_quiescence_internal(owner) {
                Ok(proof) => {
                    departing_quiescence.insert(extension, proof);
                }
                Err(OwnerError::QuiescencePending { .. }) => return Poll::Pending,
                Err(error) => {
                    let reason = ExtensionRestartReason::OwnerTeardown {
                        extension,
                        error: error.clone(),
                    };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
        }

        // Closing entry gates is reversible until teardown begins. Preflight the entire departing
        // set first so a later dependent cannot fail after an earlier owner has already dropped.
        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            if let Err(error) = self.preflight_owner_close(owner) {
                let reason = if matches!(error, OwnerError::ActiveCarriers { .. }) {
                    ExtensionRestartReason::ActiveCarrier { extension }
                } else {
                    ExtensionRestartReason::OwnerTeardown {
                        extension,
                        error: error.clone(),
                    }
                };
                return Poll::Ready(Err(self.fail_extension_transaction(
                    transaction,
                    reason.clone(),
                    ExtensionError::RestartRequired { reason },
                )));
            }
        }

        for extension in departing.iter().copied() {
            let owner_result = { self.runtime().extensions.borrow().owner(extension) };
            let owner = match owner_result {
                Ok(owner) => owner,
                Err(_) => {
                    let reason = ExtensionRestartReason::OwnerMappingMissing { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            };
            let proof = departing_quiescence
                .remove(&extension)
                .expect("every departing Extension must have a quiescence proof");
            match catch_unwind(AssertUnwindSafe(|| {
                self.finish_owner_close_internal(owner, proof)
            })) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    let reason = if matches!(error, OwnerError::ActiveCarriers { .. }) {
                        ExtensionRestartReason::ActiveCarrier { extension }
                    } else {
                        ExtensionRestartReason::OwnerTeardown {
                            extension,
                            error: error.clone(),
                        }
                    };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
                Err(panic) => {
                    // The poisoned owner and retained census blocker make restart mandatory. The
                    // panic payload may itself own old drop glue, so do not run its destructor.
                    std::mem::forget(panic);
                    let reason = ExtensionRestartReason::TeardownPanic { extension };
                    return Poll::Ready(Err(self.fail_extension_transaction(
                        transaction,
                        reason.clone(),
                        ExtensionError::RestartRequired { reason },
                    )));
                }
            }
        }

        let mut prepared = transaction
            .prepared
            .take()
            .expect("an active Extension transaction retains its preparation");
        // Reap may release capabilities belonging to retained Extensions. Capture the surviving
        // bindings only after every quiescence poll and departing teardown has completed.
        let retained_activations = self
            .runtime()
            .extensions
            .borrow()
            .retained_activations(&prepared.owners);
        let changed_resources = prepared
            .staged
            .iter()
            .flat_map(|extension| extension.contributions.iter())
            .filter_map(|contribution| match contribution {
                StagedContribution::Resource(resource) => Some(resource.descriptor.id),
                _ => None,
            })
            .collect::<HashSet<_>>();
        let commit_activations = transaction
            .opening_origins
            .iter()
            .map(|(extension, origin)| {
                (
                    *extension,
                    super::ExtensionActivation::new(*extension, *origin, prepared.revision),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let staged = std::mem::take(&mut prepared.staged);
        for extension in staged {
            let id = extension.manifest.id();
            let origin = transaction
                .opening_origins
                .get(&id)
                .copied()
                .expect("staged Extension owner mapping was prevalidated before close");
            for contribution in extension.contributions {
                if let StagedContribution::Resource(resource) = contribution {
                    let scope = prepared
                        .resource_scopes
                        .remove(&resource.contribution)
                        .expect("validated staged Resources have one materialized scope");
                    self.install_extension_resource(scope, origin, resource);
                }
            }
        }
        self.runtime()
            .invalidate_resource_dependencies_for_resources(changed_resources);

        {
            let mut ledger = self.runtime().extensions.borrow_mut();
            ledger.live = LiveExtensionState {
                snapshot: prepared.snapshot,
                owners: prepared.owners,
                activated_capabilities: retained_activations,
            };
            ledger.revision = prepared.revision;
        }
        let commit = ExtensionCommit::new(
            prepared.revision,
            prepared.installed,
            prepared.replaced,
            prepared.removed,
            commit_activations,
        );
        transaction
            .close_guard
            .take()
            .expect("an active Extension transaction retains its close guard")
            .finish();
        transaction.finished = true;
        Poll::Ready(Ok(commit))
    }

    fn fail_extension_transaction(
        &mut self,
        transaction: &mut ExtensionTransaction,
        reason: ExtensionRestartReason,
        error: ExtensionError,
    ) -> (ExtensionError, Vec<Extension>) {
        self.runtime().request_restart(reason);
        let mut prepared = transaction
            .prepared
            .take()
            .expect("an active Extension transaction retains its preparation");
        let mut staged = std::mem::take(&mut prepared.staged);
        Self::release_staged_resource_admissions(&mut staged);
        self.cleanup_opening_owners(&transaction.opening_owners);
        transaction
            .close_guard
            .take()
            .expect("an active Extension transaction retains its close guard")
            .finish();
        transaction.finished = true;
        (error, staged)
    }

    fn install_extension_resource(
        &mut self,
        scope: ScopeId,
        origin: crate::owner::CodeOrigin,
        mut resource: StagedResource,
    ) {
        let target = ResourceMigrationTarget::new(scope, resource.descriptor.id);
        let type_id = resource.type_id;
        let (carrier, value) = resource.take_registered_value(self.runtime(), origin);
        let migration_codec = resource.take_registered_migration_codec(origin);
        self.runtime().resources.borrow_mut().insert_erased(
            scope,
            resource.descriptor,
            type_id,
            origin,
            value,
            carrier,
        );
        if let Some(codec) = migration_codec {
            self.runtime()
                .resource_migration_codecs
                .borrow_mut()
                .insert(self.runtime(), target, origin, type_id, codec)
                .expect("a validated staged Resource migration codec must install once");
        }
    }

    fn admit_staged_resource_values(
        &mut self,
        prepared: &mut PreparedExtensionTransaction,
        opening_origins: &BTreeMap<ExtensionId, CodeOrigin>,
    ) {
        for extension in &mut prepared.staged {
            let origin = opening_origins
                .get(&extension.manifest.id())
                .copied()
                .expect("staged Extension owner mappings are validated before admission");
            for contribution in &mut extension.contributions {
                let StagedContribution::Resource(resource) = contribution else {
                    continue;
                };
                let lease = self.runtime().register_code_carrier(
                    origin,
                    CodeCarrierKind::TypedState,
                    resource.descriptor.diagnostic_name.to_string(),
                );
                let value = resource.take_unadmitted_value();
                resource.admit_value(TransferableCodeCarrier::new(lease, value));
                if let Some(codec) = resource.take_unadmitted_migration_codec() {
                    let lease = self.runtime().register_code_carrier(
                        origin,
                        CodeCarrierKind::CodeRegistry,
                        format!("{} migration codec", resource.descriptor.diagnostic_name),
                    );
                    resource.admit_migration_codec(TransferableCodeCarrier::new(lease, codec));
                }
            }
        }
    }

    fn release_staged_resource_admissions(staged: &mut [Extension]) -> bool {
        let mut released = true;
        for extension in staged {
            for contribution in &mut extension.contributions {
                if let StagedContribution::Resource(resource) = contribution {
                    released &= resource.release_value_admission();
                    released &= resource.release_migration_codec_admission();
                }
            }
        }
        released
    }

    fn extension_restart_failure_with_opening(
        &mut self,
        opening: &[(ExtensionId, crate::owner::OwnerId)],
        reason: ExtensionRestartReason,
        error: ExtensionError,
        mut staged: Vec<Extension>,
    ) -> (ExtensionError, Vec<Extension>) {
        self.runtime().request_restart(reason.clone());
        Self::release_staged_resource_admissions(&mut staged);
        self.cleanup_opening_owners(opening);
        (error, staged)
    }

    fn preclose_extension_failure_with_opening(
        &mut self,
        opening: &[(ExtensionId, crate::owner::OwnerId)],
        error: ExtensionError,
        mut staged: Vec<Extension>,
    ) -> (ExtensionError, Vec<Extension>) {
        let admissions_released = Self::release_staged_resource_admissions(&mut staged);
        if admissions_released && self.cleanup_opening_owners(opening) {
            return (error, staged);
        }
        let reason = ExtensionRestartReason::CommitPanic;
        self.runtime().request_restart(reason.clone());
        (ExtensionError::RestartRequired { reason }, staged)
    }

    fn cleanup_opening_owners(&mut self, opening: &[(ExtensionId, crate::owner::OwnerId)]) -> bool {
        let mut clean = true;
        for (_, owner) in opening.iter().rev() {
            match self.owner_state(*owner) {
                Ok(crate::owner::OwnerState::Open) => {
                    if self.begin_owner_close_internal(*owner).is_err() {
                        clean = false;
                        continue;
                    }
                }
                Ok(crate::owner::OwnerState::Closing) => {}
                Ok(crate::owner::OwnerState::Poisoned) | Err(_) => {
                    clean = false;
                    continue;
                }
            }
            match catch_unwind(AssertUnwindSafe(|| {
                let proof = self.poll_owner_quiescence_internal(*owner)?;
                self.finish_owner_close_internal(*owner, proof)
            })) {
                Ok(Ok(())) => {}
                Ok(Err(_)) => clean = false,
                Err(panic) => {
                    std::mem::forget(panic);
                    clean = false;
                }
            }
        }
        clean
    }
}

fn validate_snapshot(
    app: &Application,
    snapshot: &mut ExtensionSnapshot,
    staged: &[Extension],
    departing_owners: &HashSet<crate::owner::OwnerId>,
) -> Result<BTreeMap<super::ContributionId, ScopeId>, ExtensionError> {
    for (id, record) in &snapshot.extensions {
        if !record.manifest.supports_current_runtime() {
            return Err(ExtensionError::RuntimeContractMismatch { extension: *id });
        }
    }
    snapshot.topology = dependency_topology(&snapshot.extensions)?;
    validate_contribution_ids(snapshot)?;
    validate_resource_bindings(snapshot)?;
    validate_extension_points(app, snapshot)?;
    validate_commands(snapshot)?;
    validate_keymaps(snapshot)?;
    validate_menus(snapshot)?;
    validate_staged_resources(app, staged, departing_owners)
}

fn dependency_topology(
    records: &BTreeMap<ExtensionId, ExtensionRecord>,
) -> Result<Vec<ExtensionId>, ExtensionError> {
    let mut indegree: BTreeMap<_, usize> = records.keys().map(|id| (*id, 0)).collect();
    let mut dependents: BTreeMap<ExtensionId, Vec<ExtensionId>> = BTreeMap::new();
    for (id, record) in records {
        for dependency in record.manifest.dependencies() {
            let Some(provider) = records.get(&dependency.extension()) else {
                if dependency.is_optional() {
                    continue;
                }
                return Err(ExtensionError::MissingDependency {
                    extension: *id,
                    dependency: dependency.extension(),
                });
            };
            if !dependency
                .requirement()
                .matches(provider.manifest.version())
            {
                return Err(ExtensionError::DependencyVersionMismatch {
                    extension: *id,
                    dependency: dependency.extension(),
                });
            }
            *indegree
                .get_mut(id)
                .expect("every Extension has an indegree entry") += 1;
            dependents
                .entry(dependency.extension())
                .or_default()
                .push(*id);
        }
    }
    for values in dependents.values_mut() {
        values.sort();
    }
    let mut ready: BTreeSet<_> = indegree
        .iter()
        .filter_map(|(id, count)| (*count == 0).then_some(*id))
        .collect();
    let mut raw = Vec::with_capacity(records.len());
    while let Some(id) = ready.pop_first() {
        raw.push(id);
        for dependent in dependents.get(&id).into_iter().flatten() {
            let count = indegree
                .get_mut(dependent)
                .expect("dependency targets remain in the future graph");
            *count -= 1;
            if *count == 0 {
                ready.insert(*dependent);
            }
        }
    }
    if raw.len() != records.len() {
        let extensions = indegree
            .into_iter()
            .filter_map(|(id, count)| (count != 0).then_some(id))
            .collect();
        return Err(ExtensionError::DependencyCycle { extensions });
    }

    let mut depth = BTreeMap::new();
    for id in raw {
        let record = records
            .get(&id)
            .expect("topology IDs must reference future records");
        let value = record
            .manifest
            .dependencies()
            .iter()
            .filter(|dependency| records.contains_key(&dependency.extension()))
            .filter_map(|dependency| depth.get(&dependency.extension()).copied())
            .max()
            .map_or(0, |parent| parent + 1);
        depth.insert(id, value);
    }
    let mut ordered: Vec<_> = records.keys().copied().collect();
    ordered.sort_by_key(|id| {
        let manifest = &records
            .get(id)
            .expect("sorted Extension IDs remain present")
            .manifest;
        (
            depth.get(id).copied().unwrap_or_default(),
            Reverse(manifest.priority_value()),
            *id,
        )
    });
    Ok(ordered)
}

fn validate_contribution_ids(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut seen = HashSet::new();
    for record in snapshot.extensions.values() {
        for declaration in record.manifest.contributions() {
            if !seen.insert(declaration.id()) {
                return Err(ExtensionError::ContributionIdentityConflict {
                    identity: Box::new(ExtensionConflictIdentity::Contribution(declaration.id())),
                });
            }
        }
    }
    Ok(())
}

fn validate_resource_bindings(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut bindings = HashMap::new();
    for extension in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(extension)
            .expect("topology entries reference records");
        for resource in &record.resources {
            let key = (resource.target, resource.descriptor.id);
            if let Some(provider) = bindings.insert(key, *extension) {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(ExtensionConflictIdentity::Resource {
                        resource: resource.descriptor.id,
                        target: resource.target,
                    }),
                    providers: vec![provider, *extension].into_boxed_slice(),
                });
            }
        }
    }
    Ok(())
}

fn validate_commands(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut command_ids: Vec<_> = snapshot
        .extensions
        .values()
        .flat_map(|record| record.commands.iter().map(|entry| entry.command.clone()))
        .collect();
    command_ids.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    command_ids.dedup();
    for command in command_ids {
        let mut entries = Vec::new();
        for provider in &snapshot.topology {
            let record = snapshot
                .extensions
                .get(provider)
                .expect("topology entries reference records");
            entries.extend(
                record
                    .commands
                    .iter()
                    .filter(|entry| entry.command == command)
                    .map(|entry| (*provider, entry.mode)),
            );
        }
        validate_unique_provider(
            &ExtensionConflictIdentity::Command(command.clone()),
            &entries,
        )?;
        validate_override_dependencies(
            snapshot,
            &ExtensionConflictIdentity::Command(command.clone()),
            &entries,
        )?;
        validate_exclusive_chain(
            ExtensionConflictIdentity::Command(command),
            entries.as_slice(),
        )?;
    }
    Ok(())
}

fn validate_keymaps(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    let mut groups: Vec<(
        crate::keymap::KeymapBindingSignature,
        Vec<(ExtensionId, ContributionMode)>,
    )> = Vec::new();
    for provider in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(provider)
            .expect("topology entries reference records");
        for entry in &record.keymaps {
            let signature = crate::keymap::KeymapBindingSignature {
                platform: entry.binding.platform,
                sequence: entry.binding.sequence.clone(),
                when: entry.binding.when.clone(),
            };
            if let Some((_, entries)) = groups
                .iter_mut()
                .find(|(candidate, _)| candidate == &signature)
            {
                entries.push((*provider, entry.mode));
            } else {
                groups.push((signature, vec![(*provider, entry.mode)]));
            }
        }
    }
    for (signature, entries) in groups {
        let identity = ExtensionConflictIdentity::Keymap(signature);
        validate_contribution_modes(snapshot, &identity, &entries)?;
    }
    Ok(())
}

fn validate_menus(snapshot: &ExtensionSnapshot) -> Result<(), ExtensionError> {
    type MenuGroup = (
        (Arc<str>, Option<crate::menu::MenuRole>),
        Vec<(ExtensionId, ContributionMode)>,
    );
    let mut groups: Vec<MenuGroup> = Vec::new();
    for provider in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(provider)
            .expect("topology entries reference records");
        for entry in &record.menus {
            let identity = (entry.menu.title.clone(), entry.menu.role);
            if let Some((_, entries)) = groups
                .iter_mut()
                .find(|(candidate, _)| candidate == &identity)
            {
                entries.push((*provider, entry.mode));
            } else {
                groups.push((identity, vec![(*provider, entry.mode)]));
            }
        }
    }
    for ((title, role), entries) in groups {
        let identity = ExtensionConflictIdentity::Menu { title, role };
        validate_contribution_modes(snapshot, &identity, &entries)?;
    }
    Ok(())
}

fn validate_contribution_modes(
    snapshot: &ExtensionSnapshot,
    identity: &ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    if entries
        .iter()
        .any(|(_, mode)| matches!(mode, ContributionMode::Multiple))
    {
        if entries
            .iter()
            .any(|(_, mode)| !matches!(mode, ContributionMode::Multiple))
        {
            return Err(ExtensionError::ExclusiveConflict {
                identity: Box::new(identity.clone()),
                providers: entries
                    .iter()
                    .map(|(provider, _)| *provider)
                    .collect::<Vec<_>>()
                    .into_boxed_slice(),
            });
        }
        return Ok(());
    }
    validate_unique_provider(identity, entries)?;
    validate_override_dependencies(snapshot, identity, entries)?;
    validate_exclusive_chain(identity.clone(), entries)
}

fn validate_extension_points(
    app: &Application,
    snapshot: &ExtensionSnapshot,
) -> Result<(), ExtensionError> {
    let mut declarations = HashMap::new();
    for (extension, record) in &snapshot.extensions {
        for declaration in &record.point_declarations {
            if let Some((provider, _)) = declarations.insert(
                declaration.descriptor.id,
                (*extension, &declaration.descriptor),
            ) {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(ExtensionConflictIdentity::ExtensionPoint(
                        declaration.descriptor.id,
                    )),
                    providers: vec![provider, *extension].into_boxed_slice(),
                });
            }
        }
    }

    let mut exclusive: HashMap<
        (ExtensionPointId, super::ExtensionScopeTarget),
        Vec<(ExtensionId, ContributionMode)>,
    > = HashMap::new();
    for extension in &snapshot.topology {
        let record = snapshot
            .extensions
            .get(extension)
            .expect("topology entries reference records");
        for entry in &record.point_entries {
            let Some((owner, declaration)) = declarations.get(&entry.point.id).copied() else {
                return Err(ExtensionPointError::Missing {
                    point: entry.point.id,
                }
                .into());
            };
            if declaration != &entry.point {
                return Err(ExtensionPointError::DeclarationConflict {
                    point: entry.point.id,
                }
                .into());
            }
            if *extension != owner
                && !record
                    .manifest
                    .dependencies()
                    .iter()
                    .any(|dependency| !dependency.is_optional() && dependency.extension() == owner)
            {
                return Err(ExtensionError::PointOwnerDependencyMissing {
                    extension: *extension,
                    point: entry.point.id,
                    owner,
                });
            }
            let scope = app
                .resolve_extension_scope_target(entry.target)
                .map_err(ResourceError::from)?;
            let kind = app.scope_kind(scope).map_err(ResourceError::from)?;
            if !entry.point.allows(kind) {
                return Err(ExtensionPointError::ScopeNotAllowed {
                    point: entry.point.id,
                    scope,
                    kind,
                }
                .into());
            }
            if entry.point.cardinality == ExtensionPointCardinality::Exclusive {
                exclusive
                    .entry((entry.point.id, entry.target))
                    .or_default()
                    .push((*extension, entry.mode));
            }
        }
    }
    let mut exclusive: Vec<_> = exclusive.into_iter().collect();
    exclusive.sort_by_key(|((point, target), _)| (*point, target.kind() as u8, target.key()));
    for ((point, target), entries) in exclusive {
        let identity = ExtensionConflictIdentity::ExtensionPointEntry { point, target };
        validate_unique_provider(&identity, &entries)?;
        validate_override_dependencies(snapshot, &identity, &entries)?;
        validate_exclusive_chain(identity, &entries)?;
    }
    Ok(())
}

fn validate_unique_provider(
    identity: &ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    let mut providers = HashSet::new();
    for (provider, _) in entries {
        if !providers.insert(*provider) {
            return Err(ExtensionError::ContributionIdentityConflict {
                identity: Box::new(identity.clone()),
            });
        }
    }
    Ok(())
}

fn validate_override_dependencies(
    snapshot: &ExtensionSnapshot,
    identity: &ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    for (extension, mode) in entries {
        let ContributionMode::Override { provider } = mode else {
            continue;
        };
        let record = snapshot
            .extensions
            .get(extension)
            .expect("contribution providers must remain in the future graph");
        if !record
            .manifest
            .dependencies()
            .iter()
            .any(|dependency| !dependency.is_optional() && dependency.extension() == *provider)
        {
            return Err(ExtensionError::InvalidOverride {
                identity: Box::new(identity.clone()),
                provider: *provider,
            });
        }
    }
    Ok(())
}

fn validate_exclusive_chain(
    identity: ExtensionConflictIdentity,
    entries: &[(ExtensionId, ContributionMode)],
) -> Result<(), ExtensionError> {
    let mut visible = None;
    for (provider, mode) in entries.iter().copied() {
        match (visible, mode) {
            (None, ContributionMode::Exclusive) => visible = Some(provider),
            (Some(current), ContributionMode::Override { provider: expected })
                if current == expected =>
            {
                visible = Some(provider);
            }
            (Some(current), ContributionMode::Exclusive) => {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(identity),
                    providers: vec![current, provider].into_boxed_slice(),
                });
            }
            (_, ContributionMode::Override { provider: expected }) => {
                return Err(ExtensionError::InvalidOverride {
                    identity: Box::new(identity),
                    provider: expected,
                });
            }
            (_, ContributionMode::Multiple) => {
                return Err(ExtensionError::ExclusiveConflict {
                    identity: Box::new(identity),
                    providers: entries
                        .iter()
                        .map(|(provider, _)| *provider)
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                });
            }
        }
    }
    Ok(())
}

fn validate_staged_resources(
    app: &Application,
    staged: &[Extension],
    departing_owners: &HashSet<crate::owner::OwnerId>,
) -> Result<BTreeMap<super::ContributionId, ScopeId>, ExtensionError> {
    let mut inserts = Vec::new();
    let mut scopes = BTreeMap::new();
    for extension in staged {
        for contribution in &extension.contributions {
            let StagedContribution::Resource(resource) = contribution else {
                continue;
            };
            let scope = app
                .resolve_extension_scope_target(resource.target)
                .map_err(ResourceError::from)?;
            let kind = app.scope_kind(scope).map_err(ResourceError::from)?;
            inserts.push(ErasedResourceInsert {
                scope,
                kind,
                descriptor: &resource.descriptor,
                type_id: resource.type_id,
            });
            scopes.insert(resource.contribution, scope);
        }
    }
    app.runtime()
        .resources
        .borrow()
        .validate_extension_batch(departing_owners, &inserts)?;
    Ok(scopes)
}

fn direct_dependents(snapshot: &ExtensionSnapshot, extension: ExtensionId) -> Vec<ExtensionId> {
    snapshot
        .extensions
        .iter()
        .filter_map(|(candidate, record)| {
            record
                .manifest
                .dependencies()
                .iter()
                .any(|dependency| !dependency.is_optional() && dependency.extension() == extension)
                .then_some(*candidate)
        })
        .collect()
}

fn dependent_closure(snapshot: &ExtensionSnapshot, extension: ExtensionId) -> Vec<ExtensionId> {
    let mut pending = vec![extension];
    let mut removed = BTreeSet::new();
    while let Some(current) = pending.pop() {
        if !removed.insert(current) {
            continue;
        }
        pending.extend(direct_dependents(snapshot, current));
    }
    removed.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::execution::{DispatchPriority, Dispatcher, Runnable};
    use crate::extension::{
        ContributionId, ExtensionContributionKind, ExtensionManifest, ExtensionRegistrar,
        ExtensionScopeTarget, ExtensionVersion,
    };
    use crate::resource::{
        Resource, ResourceCodecError, ResourceId, ResourceRetention, ResourceSchema,
        ResourceScopes, ScopeKey, TypedResourceMigrationCodec,
    };
    use crate::window_publication::{
        WindowPublicationPostCommit, WindowSubscriptionActivationOutcome, WindowUiAuthority,
        WindowUiExtensionOrigin, WindowUiProductAttribution, WindowUiRetention,
        WindowUiRetentionFinish,
    };

    const EXTENSION: ExtensionId = ExtensionId::from_u128(0xfeed);
    const RESOURCE: Resource<TestResource> = Resource::new(
        ResourceId::from_u128(0xfee1),
        "transaction-test-resource",
        ResourceSchema::new("transaction-test-resource", 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    );
    const MIGRATABLE_RESOURCE: Resource<TestResource> = Resource::snapshot_bytes(
        ResourceId::from_u128(0xfee4),
        "transaction-test-migratable-resource",
        1,
        ResourceScopes::APP,
    );

    struct TestResource(u32);

    struct DropProbe(Rc<Cell<usize>>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    #[derive(Default)]
    struct TestDispatcher;

    unsafe impl Dispatcher for TestDispatcher {
        fn dispatch_on_main_thread(&self, _task: Runnable) {}

        fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

        fn dispatch_after(&self, _delay: std::time::Duration, _task: Runnable) {}

        fn wake(&self, _window: Option<fret_core::AppWindowId>) {}

        fn exec_capabilities(&self) -> crate::ExecCapabilities {
            crate::ExecCapabilities::default()
        }
    }

    fn extension(version: u16) -> Extension {
        extension_for(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, version, 0),
        )
    }

    fn extension_for(id: ExtensionId, name: &'static str, version: ExtensionVersion) -> Extension {
        ExtensionRegistrar::new(
            ExtensionManifest::new(id, name, version)
                .replacement_policy(ExtensionReplacementPolicy::Reset),
        )
        .expect("test manifest is valid")
        .finish()
    }

    fn extension_with_resource() -> Extension {
        extension_with_resource_version(0, 1)
    }

    fn extension_with_resource_version(version: u16, value: u32) -> Extension {
        let manifest = ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, version, 0),
        );
        let manifest = if version > 0 {
            manifest.replacement_policy(ExtensionReplacementPolicy::Reset)
        } else {
            manifest
        };
        let mut registrar = ExtensionRegistrar::new(manifest).expect("test manifest is valid");
        registrar
            .provide_resource(
                ContributionId::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                RESOURCE,
                TestResource(value),
            )
            .unwrap();
        registrar.finish()
    }

    fn migration_codec(
        encode_calls: Rc<Cell<usize>>,
        decode_calls: Rc<Cell<usize>>,
    ) -> TypedResourceMigrationCodec<TestResource> {
        TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            move |value: &TestResource| {
                encode_calls.set(encode_calls.get() + 1);
                Ok(value.0.to_le_bytes().to_vec())
            },
            move |_, payload| {
                decode_calls.set(decode_calls.get() + 1);
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(TestResource(u32::from_le_bytes(bytes)))
            },
        )
    }

    fn extension_with_migratable_resource(
        version: u16,
        value: u32,
        subscription: bool,
        codec: TypedResourceMigrationCodec<TestResource>,
    ) -> Extension {
        let manifest = ExtensionManifest::new(
            EXTENSION,
            "transaction-test-extension",
            ExtensionVersion::new(1, version, 0),
        );
        let manifest = if version > 0 {
            manifest.replacement_policy(ExtensionReplacementPolicy::Reset)
        } else {
            manifest
        };
        let mut registrar = ExtensionRegistrar::new(manifest).expect("test manifest is valid");
        registrar
            .provide_migratable_resource(
                ContributionId::from_u128(0xfee2),
                ExtensionScopeTarget::App,
                MIGRATABLE_RESOURCE,
                TestResource(value),
                codec,
            )
            .unwrap();
        if subscription {
            registrar
                .declare_owned_capability(
                    ContributionId::from_u128(0xfee3),
                    ExtensionContributionKind::Subscription,
                )
                .unwrap();
        }
        registrar.finish()
    }

    fn retain_external_window_ui_product(
        app: &mut Application,
        key: u128,
    ) -> (WindowUiAuthority, ScopeId, WindowUiRetention) {
        retain_external_window_ui_product_with_attribution(
            app,
            key,
            WindowUiProductAttribution::incomplete(),
        )
    }

    fn retain_external_window_ui_product_with_attribution(
        app: &mut Application,
        key: u128,
        attribution: WindowUiProductAttribution,
    ) -> (WindowUiAuthority, ScopeId, WindowUiRetention) {
        let authority = app.acquire_window_ui_authority().unwrap();
        let (window, retention) =
            retain_external_window_ui_product_under_authority(app, &authority, key, attribution);
        (authority, window, retention)
    }

    fn retain_external_window_ui_product_under_authority(
        app: &mut Application,
        authority: &WindowUiAuthority,
        key: u128,
        attribution: WindowUiProductAttribution,
    ) -> (ScopeId, WindowUiRetention) {
        let before = app.runtime().outstanding_window_ui_product_count();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(key),
                "Extension UI retention gate",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(authority, window).unwrap();
        let prepared = app
            .prepare_window_publication(authority, draft, Vec::new())
            .unwrap();
        // SAFETY: these runtime-only tests retain no sibling product fields; each attribution is
        // built for this exact prepared publication and consumed once.
        let (prepared, retention) =
            unsafe { prepared.register_external_ui_retention_with_attribution(attribution) }
                .unwrap();
        let activation = match prepared.publish().unwrap() {
            WindowPublicationPostCommit::Ready(activation) => activation,
            WindowPublicationPostCommit::RetirementRequired(_) => {
                panic!("the first external Window UI product cannot require retirement")
            }
        };
        assert_eq!(
            activation.complete(),
            WindowSubscriptionActivationOutcome::Activated
        );
        assert_eq!(
            app.runtime().outstanding_window_ui_product_count(),
            before + 1
        );
        (window, retention)
    }

    fn complete_extension_attribution(
        app: &Application,
        extensions: impl IntoIterator<Item = ExtensionId>,
    ) -> WindowUiProductAttribution {
        let mut attribution = WindowUiProductAttribution::incomplete();
        for extension in extensions {
            let owner = app.runtime().extensions.borrow().owner(extension).unwrap();
            attribution.record_extension_origin(WindowUiExtensionOrigin::new(
                extension,
                app.owner_origin(owner).unwrap(),
            ));
        }
        // SAFETY: runtime-only tests retain no sibling product fields; the listed origins are the
        // complete synthetic attribution inventory for the receipt.
        unsafe { attribution.mark_complete() };
        attribution
    }

    fn release_external_window_ui_product(
        app: &mut Application,
        authority: WindowUiAuthority,
        window: ScopeId,
        retention: WindowUiRetention,
    ) {
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        assert_eq!(
            // SAFETY: this unit test registered no external UI product fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        drop(authority);
    }

    #[test]
    fn active_extension_carrier_requires_safe_point_before_replacement() {
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let origin = app.owner_origin(owner).unwrap();
        let active = app
            .enter_user_code(
                origin,
                CodeCarrierKind::FrameLocal,
                "extension transaction test",
            )
            .unwrap();

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::SafePointBusy { .. }
        ));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert!(app.extension_restart_reason().is_none());
        drop(active);
    }

    #[test]
    fn replacement_with_unattributed_window_ui_products_is_restart_only_before_close() {
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let (authority, window, retention) =
            retain_external_window_ui_product(&mut app, 0x3444_7101);
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn uninstall_with_unattributed_window_ui_products_is_restart_only_before_close() {
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let (authority, window, retention) =
            retain_external_window_ui_product(&mut app, 0x3444_7102);
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![EXTENSION],
            product_count: 1,
        };

        let error = app.begin_uninstall_extension(EXTENSION).unwrap_err();

        assert_eq!(
            error,
            ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn disjoint_complete_window_ui_product_does_not_block_replacement() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef0);
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        app.install_extension(extension_for(
            OTHER,
            "other-transaction-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let attribution = complete_extension_attribution(&app, [OTHER]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7103, attribution);

        let mut transaction = app.begin_replace_extension(extension(1)).unwrap();
        let commit = match app.poll_extension_transaction(&mut transaction) {
            Poll::Ready(Ok(commit)) => commit,
            other => panic!("disjoint complete UI products must not block replacement: {other:?}"),
        };

        assert_eq!(commit.replaced(), &[EXTENSION]);
        assert_eq!(app.extension_restart_reason(), None);
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn incomplete_product_with_known_origin_still_blocks_a_disjoint_departure() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef3);
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        app.install_extension(extension_for(
            OTHER,
            "other-incomplete-attribution-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let extension_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let origin = app.owner_origin(extension_owner).unwrap();
        let mut attribution = WindowUiProductAttribution::incomplete();
        attribution.record_extension_origin(WindowUiExtensionOrigin::new(EXTENSION, origin));
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7108, attribution);
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let departing_owner = app.runtime().extensions.borrow().owner(OTHER).unwrap();
        let reason = ExtensionRestartReason::UnattributedWindowUiProducts {
            departing: vec![OTHER],
            product_count: 1,
        };

        let rejected = app
            .begin_replace_extension(extension_for(
                OTHER,
                "other-incomplete-attribution-extension",
                ExtensionVersion::new(1, 1, 0),
            ))
            .unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(
            app.owner_state(departing_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn complete_multi_extension_product_blocks_only_its_departing_origin() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef1);
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        app.install_extension(extension_for(
            OTHER,
            "other-attributed-test-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let attribution = complete_extension_attribution(&app, [OTHER, EXTENSION, OTHER]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7104, attribution);
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let reason = ExtensionRestartReason::AttributedWindowUiProducts {
            retained_extensions: vec![EXTENSION],
            product_count: 1,
        };

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        release_external_window_ui_product(&mut app, authority, window, retention);
    }

    #[test]
    fn mismatched_extension_attribution_is_rejected_before_registration() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef2);
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        app.install_extension(extension_for(
            OTHER,
            "other-mismatched-attribution-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let extension_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let origin = app.owner_origin(extension_owner).unwrap();
        let mut attribution = WindowUiProductAttribution::incomplete();
        attribution.record_extension_origin(WindowUiExtensionOrigin::new(OTHER, origin));
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_7107),
                "Mismatched Window UI attribution",
                None,
            )
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, draft, Vec::new())
            .unwrap();

        // SAFETY: this synthetic attribution is consumed by this exact runtime-only product and is
        // expected to fail validation before registration.
        let error = match unsafe {
            prepared.register_external_ui_retention_with_attribution(attribution)
        } {
            Ok(_) => panic!("a mismatched Extension attribution must not register"),
            Err(error) => error,
        };

        assert_eq!(
            error,
            crate::window_publication::WindowPublicationError::UiProductAttributionMismatch {
                extension: OTHER,
                origin,
            }
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        drop(authority);
    }

    #[test]
    fn one_extension_across_two_windows_reports_both_exact_products() {
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let authority = app.acquire_window_ui_authority().unwrap();
        let first_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (first_window, first_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7105,
            first_attribution,
        );
        let second_attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (second_window, second_retention) = retain_external_window_ui_product_under_authority(
            &mut app,
            &authority,
            0x3444_7106,
            second_attribution,
        );
        let before = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let reason = ExtensionRestartReason::AttributedWindowUiProducts {
            retained_extensions: vec![EXTENSION],
            product_count: 2,
        };

        let rejected = app.begin_replace_extension(extension(1)).unwrap_err();

        assert_eq!(
            rejected.reason(),
            &ExtensionError::RestartRequired {
                reason: reason.clone(),
            }
        );
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert_eq!(app.extension_graph_fingerprint(), before);
        assert_eq!(app.extension_graph_revision(), revision);
        assert_eq!(app.owner_state(owner), Ok(crate::owner::OwnerState::Open));
        app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
            .unwrap();
        assert_eq!(
            // SAFETY: these runtime-only products retain no sibling fields.
            unsafe { first_retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        assert_eq!(
            // SAFETY: these runtime-only products retain no sibling fields.
            unsafe { second_retention.release_after_cleanup() },
            WindowUiRetentionFinish::Released
        );
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 0);
        drop(authority);
    }

    #[test]
    fn partial_extension_carrier_release_keeps_the_product_index_and_poisons_every_origin() {
        const OTHER: ExtensionId = ExtensionId::from_u128(0xfef4);
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        app.install_extension(extension_for(
            OTHER,
            "other-partial-release-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let other_owner = app.runtime().extensions.borrow().owner(OTHER).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION, OTHER]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7109, attribution);
        let publication = retention.publication_for_test();
        let epoch = app.code_epoch();
        let extension_carriers = retention.extension_carriers_for_test();
        assert_eq!(extension_carriers.len(), 2);
        let missing_carrier = extension_carriers[1].1;
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        app.runtime().unregister_carrier(missing_carrier).unwrap();

        assert_eq!(
            // SAFETY: this runtime-only product retains no sibling fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::RestartRequired
        );

        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert!(matches!(
            app.check_epoch_empty(epoch),
            Err(crate::census::EpochCensusError::LedgerPoisoned { .. })
        ));
        assert_eq!(
            app.owner_state(owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(
            app.owner_state(other_owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }
            )
        );
        drop(authority);
    }

    #[test]
    fn product_index_release_panic_is_caught_and_fails_closed_after_carrier_cleanup() {
        let mut app = Application::new();
        app.install_extension(extension(0)).unwrap();
        let owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let attribution = complete_extension_attribution(&app, [EXTENSION]);
        let (authority, window, retention) =
            retain_external_window_ui_product_with_attribution(&mut app, 0x3444_7110, attribution);
        let publication = retention.publication_for_test();
        let epoch = app.code_epoch();
        app.shutdown_ui_managed_window_scopes(&authority, &[window])
            .unwrap();
        let products = &app.runtime().window_ui_products;
        let held_index_borrow = products.borrow();

        assert_eq!(
            // SAFETY: this runtime-only product retains no sibling fields.
            unsafe { retention.release_after_cleanup() },
            WindowUiRetentionFinish::RestartRequired
        );

        drop(held_index_borrow);
        assert_eq!(app.runtime().outstanding_window_ui_product_count(), 1);
        assert!(matches!(
            app.check_epoch_empty(epoch),
            Err(crate::census::EpochCensusError::LedgerPoisoned { .. })
        ));
        assert_eq!(
            app.owner_state(owner),
            Ok(crate::owner::OwnerState::Poisoned)
        );
        assert_eq!(
            app.restart_reason(),
            Some(
                crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window,
                    publication,
                }
            )
        );
        drop(authority);
    }

    #[test]
    fn destructive_commit_panic_is_caught_by_the_runtime_gate_guard() {
        let mut app = Application::new();
        let mut prepared = app
            .prepare_install(vec![extension_with_resource()])
            .unwrap();
        prepared.resource_scopes.clear();

        let mut transaction = app.begin_extension_transaction(prepared).unwrap();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = app.poll_extension_transaction(&mut transaction);
        }));

        assert!(panic.is_err());
        assert!(!app.user_dispatch_open());
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::CommitPanic)
        );
        assert_eq!(app.extension_graph_revision(), 0);
    }

    #[test]
    fn staged_resource_and_codec_stay_counted_across_pending_and_commit() {
        let mut app = Application::new();
        let encode_calls = Rc::new(Cell::new(0));
        let decode_calls = Rc::new(Cell::new(0));
        let mut commit = app
            .install_extension(extension_with_migratable_resource(
                0,
                1,
                true,
                migration_codec(Rc::clone(&encode_calls), Rc::clone(&decode_calls)),
            ))
            .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let activation = commit.take_activation(EXTENSION).unwrap();
        let (_subscription, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_subscription(
                    ContributionId::from_u128(0xfee3),
                    "pending replacement subscription",
                )
            })
            .unwrap();
        let mut driver =
            ticket.into_local_driver(|| async { Ok(()) }, Arc::new(TestDispatcher), None);

        let mut transaction = app
            .begin_replace_extension(extension_with_migratable_resource(
                1,
                2,
                false,
                migration_codec(Rc::clone(&encode_calls), Rc::clone(&decode_calls)),
            ))
            .unwrap();
        let opening_owner = transaction.opening_owners[0].1;
        let opening_origin = app.owner_origin(opening_owner).unwrap();
        let staged_resource = transaction
            .prepared
            .as_ref()
            .unwrap()
            .staged
            .iter()
            .flat_map(|extension| &extension.contributions)
            .find_map(|contribution| match contribution {
                StagedContribution::Resource(resource) => Some(resource),
                _ => None,
            })
            .unwrap();

        assert!(staged_resource.value_is_admitted());
        assert!(staged_resource.migration_is_admitted());
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1
        );

        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Pending
        ));
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1,
            "the staged value must remain counted across driver turns"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1,
            "the staged codec must remain counted across driver turns"
        );

        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        assert!(matches!(
            std::future::Future::poll(std::pin::Pin::new(&mut driver), &mut context),
            Poll::Ready(())
        ));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            2
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::TypedState),
            1,
            "commit transfers the same registration into ResourceStore"
        );
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1,
            "commit transfers the same registration into the codec registry"
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            0
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            0
        );
        let target = ResourceMigrationTarget::new(app.app_scope(), MIGRATABLE_RESOURCE.id());
        let codecs = app.runtime().resource_migration_codecs.borrow();
        assert_eq!(codecs.registration_origin(target), Some(opening_origin));
        assert_eq!(
            codecs.registration_type(target),
            Some(std::any::TypeId::of::<TestResource>())
        );
        assert_eq!(
            codecs.descriptor(target).unwrap().target_schema().version(),
            1
        );
        assert_eq!(encode_calls.get(), 0, "Reset must not invoke an encoder");
        assert_eq!(decode_calls.get(), 0, "Reset must not invoke a decoder");
    }

    #[test]
    fn preclose_guard_rejection_returns_unadmitted_resource_and_codec_without_census_residue() {
        let mut app = Application::new();
        app.install_extension(extension_with_migratable_resource(
            0,
            1,
            false,
            migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
        ))
        .unwrap();
        let old_owner = app.runtime().extensions.borrow().owner(EXTENSION).unwrap();
        let old_origin = app.owner_origin(old_owner).unwrap();
        let prepared = app
            .prepare_replace(extension_with_migratable_resource(
                1,
                2,
                false,
                migration_codec(Rc::new(Cell::new(0)), Rc::new(Cell::new(0))),
            ))
            .unwrap();
        let guard = app.begin_extension_close_guard(Vec::new()).unwrap();

        let (error, mut staged) = app.begin_extension_transaction(prepared).unwrap_err();

        assert!(matches!(error, ExtensionError::RuntimeUnavailable(_)));
        assert!(app.restart_reason().is_none());
        assert_eq!(
            app.owner_state(old_owner),
            Ok(crate::owner::OwnerState::Open)
        );
        assert_eq!(
            app.census().count(old_origin, CodeCarrierKind::TypedState),
            1,
            "the failed opening owner must leave only the installed Resource carrier"
        );
        assert_eq!(
            app.census()
                .count(old_origin, CodeCarrierKind::CodeRegistry),
            1,
            "the failed opening owner must leave only the installed codec carrier"
        );
        let staged_resource = staged[0]
            .contributions
            .iter()
            .find_map(|contribution| match contribution {
                StagedContribution::Resource(resource) => Some(resource),
                _ => None,
            })
            .unwrap();
        assert!(!staged_resource.value_is_admitted());
        assert!(!staged_resource.migration_is_admitted());

        guard.finish();
        let mut transaction = app.begin_replace_extension(staged.pop().unwrap()).unwrap();
        let opening_origin = app.owner_origin(transaction.opening_owners[0].1).unwrap();
        assert_eq!(
            app.census()
                .count(opening_origin, CodeCarrierKind::CodeRegistry),
            1,
            "retry must admit the returned codec exactly once"
        );
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));
        assert_eq!(
            app.read_resource(app.app_scope(), MIGRATABLE_RESOURCE, |value| value.0)
                .unwrap(),
            2
        );
    }

    #[test]
    fn uninstall_drops_the_registered_migration_codec_exactly_once() {
        let drops = Rc::new(Cell::new(0));
        let probe = DropProbe(Rc::clone(&drops));
        let codec = TypedResourceMigrationCodec::new(
            [MIGRATABLE_RESOURCE.schema()],
            move |value: &TestResource| {
                let _retain_probe = &probe;
                Ok(value.0.to_le_bytes().to_vec())
            },
            |_, payload| {
                let bytes: [u8; 4] = payload
                    .try_into()
                    .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                Ok(TestResource(u32::from_le_bytes(bytes)))
            },
        );
        let mut app = Application::new();
        app.install_extension(extension_with_migratable_resource(0, 1, false, codec))
            .unwrap();
        assert_eq!(drops.get(), 0);

        let mut transaction = app.begin_uninstall_extension(EXTENSION).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn runtime_shutdown_drops_the_registered_migration_codec_exactly_once() {
        let drops = Rc::new(Cell::new(0));
        {
            let probe = DropProbe(Rc::clone(&drops));
            let codec = TypedResourceMigrationCodec::new(
                [MIGRATABLE_RESOURCE.schema()],
                move |value: &TestResource| {
                    let _retain_probe = &probe;
                    Ok(value.0.to_le_bytes().to_vec())
                },
                |_, payload| {
                    let bytes: [u8; 4] = payload
                        .try_into()
                        .map_err(|_| ResourceCodecError::new("expected four Resource bytes"))?;
                    Ok(TestResource(u32::from_le_bytes(bytes)))
                },
            );
            let mut app = Application::new();
            app.install_extension(extension_with_migratable_resource(0, 1, false, codec))
                .unwrap();
            assert_eq!(drops.get(), 0);
        }

        assert_eq!(drops.get(), 1);
    }

    #[test]
    fn graph_revision_overflow_is_sticky_restart_instead_of_a_retryable_error() {
        let mut app = Application::new();
        app.runtime().extensions.borrow_mut().revision = u64::MAX;

        let rejected = app.install_extension(extension(0)).unwrap_err();

        assert!(matches!(
            rejected.reason(),
            ExtensionError::RestartRequired {
                reason: ExtensionRestartReason::GraphRevisionOverflow
            }
        ));
        assert_eq!(
            app.extension_restart_reason(),
            Some(ExtensionRestartReason::GraphRevisionOverflow)
        );
        assert!(!app.user_dispatch_open());
        assert_eq!(app.extension_graph_revision(), u64::MAX);
    }

    #[test]
    fn transaction_reap_does_not_resurrect_a_retained_capability_binding() {
        let mut app = Application::new();
        let retained = ExtensionId::from_u128(0x00fe_ed10);
        let departing = ExtensionId::from_u128(0x00fe_ed20);
        let contribution = ContributionId::from_u128(0x00fe_ed11);
        let mut retained_registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            retained,
            "retained-capability-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        retained_registrar
            .declare_owned_capability(contribution, ExtensionContributionKind::Subscription)
            .unwrap();
        let departing_extension = ExtensionRegistrar::new(ExtensionManifest::new(
            departing,
            "departing-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap()
        .finish();
        let mut commit = app
            .install_extensions(vec![retained_registrar.finish(), departing_extension])
            .unwrap();
        let activation = commit.take_activation(retained).unwrap();
        let (subscription, ticket) = app
            .activate_extension(activation, |cx| {
                cx.register_subscription(contribution, "retained completed subscription")
            })
            .unwrap();
        let mut driver =
            ticket.into_local_driver(|| async { Ok(()) }, Arc::new(TestDispatcher), None);
        subscription.cancel();
        let waker = std::task::Waker::noop();
        let mut context = std::task::Context::from_waker(waker);
        assert!(matches!(
            std::future::Future::poll(std::pin::Pin::new(&mut driver), &mut context),
            Poll::Ready(())
        ));
        assert!(
            app.runtime()
                .extensions
                .borrow()
                .live
                .activated_capabilities
                .contains_key(&retained)
        );

        let mut transaction = app.begin_uninstall_extension(departing).unwrap();
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Ok(_))
        ));

        assert!(
            !app.runtime()
                .extensions
                .borrow()
                .live
                .activated_capabilities
                .contains_key(&retained),
            "the graph swap must not restore a capability removed by quiescence reap"
        );
    }
}
