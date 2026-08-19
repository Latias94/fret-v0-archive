use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::entity::EntityReclaim;
use crate::extension::{
    ContributionMode, Extension, ExtensionId, ExtensionManifest, ExtensionPoint,
    ExtensionPointCardinality, ExtensionPointId, ExtensionRegistrar, ExtensionReplacementPolicy,
    ExtensionScopeTarget, ExtensionVersion, LocalContributionKey, ScopeFactorySelector,
};
use crate::resource::ResourceScopes;
use crate::window_publication::authority::WindowUiRetentionRegistration;
use crate::window_publication::transaction::{
    InitialWindowPublicationBatchCommitOutcome, PreparedInitialWindowPublication,
    PreparedInitialWindowPublicationBatch,
};
use crate::window_publication::{
    InitialWindowRootReifier, UnpublishedWindowUiCleanupFinish, WindowPublicationDraft,
    WindowPublicationFrameScope, WindowPublicationPostCommit, WindowUiAuthority,
    WindowUiProductAttribution, WindowUiRetention, WindowUiRetentionFinish,
    WindowUiRetirementFinish,
};
use serde::{Deserialize, Serialize};

const INITIAL_BATCH_POINT_EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_01a0);
const INITIAL_BATCH_POINT_ENTRY: LocalContributionKey =
    LocalContributionKey::from_u128(0x3444_01a3);
const INITIAL_BATCH_POINT: ExtensionPoint<InitialBatchPointPayload> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x3444_01a1),
    "tests.initial-batch-point",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);
const PANICKING_INITIAL_BATCH_POINT: ExtensionPoint<PanickingInitialBatchPointPayload> =
    ExtensionPoint::new(
        ExtensionPointId::from_u128(0x3444_01a1),
        "tests.initial-batch-point",
        1,
        ResourceScopes::APP,
        ExtensionPointCardinality::Multiple,
    );

#[derive(Debug, Serialize, Deserialize)]
struct InitialBatchPointPayload {
    value: u64,
}

struct PanickingInitialBatchPointPayload;

impl<'de> Deserialize<'de> for PanickingInitialBatchPointPayload {
    fn deserialize<D>(_deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        panic!("intentional View ExtensionPoint decoder panic")
    }
}

fn initial_batch_point_extension(version: u16, value: u64) -> Extension {
    let manifest = ExtensionManifest::new(
        INITIAL_BATCH_POINT_EXTENSION,
        "initial-batch-point",
        ExtensionVersion::new(version, 0, 0),
    )
    .replacement_policy(ExtensionReplacementPolicy::Reset);
    let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
    registrar
        .extension_point(
            LocalContributionKey::from_u128(0x3444_01a2),
            INITIAL_BATCH_POINT,
        )
        .unwrap();
    registrar
        .contribute(
            INITIAL_BATCH_POINT_ENTRY,
            ExtensionScopeTarget::App,
            INITIAL_BATCH_POINT,
            0,
            ContributionMode::Multiple,
            &InitialBatchPointPayload { value },
        )
        .unwrap();
    registrar.finish()
}

fn bound_publication_frame(
    app: &Application,
    authority: &WindowUiAuthority,
    draft: &WindowPublicationDraft,
) -> WindowPublicationFrameScope {
    let mut frame = app.begin_window_publication_frame_scope();
    app.bind_window_publication_frame_scope(authority, draft, &mut frame)
        .unwrap();
    frame
}

fn prepared_initial_window_candidate<R: 'static>(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    value: R,
) -> (
    PreparedInitialWindowPublication,
    InitialWindowRootReifier<R>,
) {
    let (root, _) = app.new_lifecycle_root_entity(value).unwrap();
    let draft = app.begin_window_publication(authority, window).unwrap();
    let (root_placement, attempt) = app.begin_initial_window_root_render(&draft, &root).unwrap();
    let prepared = app
        .prepare_window_publication(authority, draft, vec![attempt.seal()])
        .unwrap();
    // SAFETY: these runtime-only tests retain no sibling UI product or source activator.
    unsafe {
        prepared
            .into_initial_window_batch_candidate(root, root_placement)
            .unwrap_or_else(|_| panic!("the runtime-only candidate must enter its initial batch"))
    }
}

fn prepared_retained_initial_window_candidate<R: 'static>(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    value: R,
) -> (
    PreparedInitialWindowPublication,
    InitialWindowRootReifier<R>,
    WindowUiRetention,
) {
    let (root, _) = app.new_lifecycle_root_entity(value).unwrap();
    let draft = app.begin_window_publication(authority, window).unwrap();
    let (root_placement, attempt) = app.begin_initial_window_root_render(&draft, &root).unwrap();
    let prepared = app
        .prepare_window_publication(authority, draft, vec![attempt.seal()])
        .unwrap();
    let (prepared, retention) = prepared.register_external_ui_retention().unwrap();
    // SAFETY: the synthetic sibling retains only the exact receipt returned alongside it.
    let (candidate, reifier) = unsafe {
        prepared
            .into_retained_initial_window_batch_candidate(root, root_placement)
            .unwrap_or_else(|rejected| {
                panic!(
                    "the retained initial candidate must enter its batch: {}",
                    rejected.reason()
                )
            })
    };
    (candidate, reifier, retention)
}

fn prepared_initial_window_candidate_with_entity_dependency<T: 'static>(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    value: u64,
    dependency: &crate::entity::Entity<T>,
) -> (
    PreparedInitialWindowPublication,
    InitialWindowRootReifier<u64>,
) {
    let (root, _) = app.new_lifecycle_root_entity(value).unwrap();
    let draft = app.begin_window_publication(authority, window).unwrap();
    let (root_placement, mut attempt) =
        app.begin_initial_window_root_render(&draft, &root).unwrap();
    attempt.read_entity(dependency, |_| ()).unwrap();
    let prepared = app
        .prepare_window_publication(authority, draft, vec![attempt.seal()])
        .unwrap();
    // SAFETY: these runtime-only tests retain no sibling UI product or source activator.
    unsafe {
        prepared
            .into_initial_window_batch_candidate(root, root_placement)
            .unwrap_or_else(|_| panic!("the runtime-only candidate must enter its initial batch"))
    }
}

fn prepared_initial_window_candidate_with_resource_dependency(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    value: u64,
) -> (
    PreparedInitialWindowPublication,
    InitialWindowRootReifier<u64>,
) {
    let (root, _) = app.new_lifecycle_root_entity(value).unwrap();
    let draft = app.begin_window_publication(authority, window).unwrap();
    let (root_placement, mut attempt) =
        app.begin_initial_window_root_render(&draft, &root).unwrap();
    assert_eq!(
        attempt
            .read_resource(INITIAL_BATCH_RESOURCE, |value| *value)
            .unwrap(),
        1
    );
    let prepared = app
        .prepare_window_publication(authority, draft, vec![attempt.seal()])
        .unwrap();
    // SAFETY: these runtime-only tests retain no sibling UI product or source activator.
    unsafe {
        prepared
            .into_initial_window_batch_candidate(root, root_placement)
            .unwrap_or_else(|_| panic!("the runtime-only candidate must enter its initial batch"))
    }
}

fn prepared_initial_window_candidate_with_extension_point_dependency(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    value: u64,
) -> (
    PreparedInitialWindowPublication,
    InitialWindowRootReifier<u64>,
) {
    let (root, _) = app.new_lifecycle_root_entity(value).unwrap();
    let draft = app.begin_window_publication(authority, window).unwrap();
    let (root_placement, mut attempt) =
        app.begin_initial_window_root_render(&draft, &root).unwrap();
    let observed = attempt
        .observe_extension_point(INITIAL_BATCH_POINT)
        .unwrap();
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].value().value, 1);
    drop(observed);
    let prepared = app
        .prepare_window_publication(authority, draft, vec![attempt.seal()])
        .unwrap();
    // SAFETY: these runtime-only tests retain no sibling UI product or source activator.
    unsafe {
        prepared
            .into_initial_window_batch_candidate(root, root_placement)
            .unwrap_or_else(|_| panic!("the runtime-only candidate must enter its initial batch"))
    }
}

struct InitialBatchDropProbe(Rc<Cell<usize>>);

impl Drop for InitialBatchDropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct InitialBatchHeadVisibilityProbe {
    runtime: Weak<RuntimeInner>,
    first_window: ScopeId,
    first_publication: WindowPublicationId,
    second_window: ScopeId,
    second_publication: WindowPublicationId,
    observed: Rc<Cell<Option<bool>>>,
    request_recovery: bool,
}

impl Drop for InitialBatchHeadVisibilityProbe {
    fn drop(&mut self) {
        let runtime = self.runtime.upgrade();
        let visible = runtime.as_ref().is_some_and(|runtime| {
            let store = runtime.window_publications.borrow();
            store.head(self.first_window) == Some(self.first_publication)
                && store.head(self.second_window) == Some(self.second_publication)
        });
        self.observed.set(Some(visible));
        if self.request_recovery
            && let Some(runtime) = runtime
        {
            runtime.request_restart_no_unwind(
                crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            );
        }
    }
}

fn restore_initial_roots<R>(
    roots: Vec<crate::entity::Entity<()>>,
    reifiers: Vec<InitialWindowRootReifier<R>>,
) -> Vec<crate::entity::Entity<R>> {
    assert_eq!(roots.len(), reifiers.len());
    roots
        .into_iter()
        .zip(reifiers)
        .map(|(root, reifier)| {
            reifier
                .restore(root)
                .unwrap_or_else(|_| panic!("the exact initial root reifier must match"))
        })
        .collect()
}

fn reclaim_initial_roots(
    app: &mut Application,
    roots: Vec<crate::entity::Entity<()>>,
    reifiers: Vec<InitialWindowRootReifier<u64>>,
) -> Vec<u64> {
    restore_initial_roots(roots, reifiers)
        .into_iter()
        .map(|root| match app.reclaim_initial_entity(root) {
            EntityReclaim::Returned(value) => value,
            EntityReclaim::RecoveryRequired { .. } | EntityReclaim::StillOwned { .. } => {
                panic!("a clean unpublished root must be reclaimable")
            }
        })
        .collect()
}

#[test]
fn initial_window_batch_publishes_all_fresh_heads_at_one_boundary() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0101);
    let second_window = window_with_raw(&mut app, 0x3444_0102);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 11);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 22);
    let first_publication = first.id();
    let second_publication = second.id();
    assert_eq!(first.window_scope(), first_window);
    assert_eq!(second.window_scope(), second_window);

    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let batch = match PreparedInitialWindowPublicationBatch::new(first, vec![second]) {
        Ok(batch) => batch,
        Err(rejected) => panic!("initial batch rejected: {}", rejected.reason()),
    };
    assert_eq!(batch.members().len(), 2);
    let accepted = match batch.reserve_head_commit(&app, &authority) {
        Ok(commit) => match commit.publish_and_accept() {
            InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => accepted,
            InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
                panic!("initial batch commit rejected: {}", rejected.reason())
            }
            InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
                panic!("initial batch commit unexpectedly required recovery")
            }
        },
        Err(rejected) => panic!("initial batch reservation rejected: {}", rejected.reason()),
    };
    assert_eq!(
        app.window_publication_head(first_window).unwrap(),
        Some(first_publication)
    );
    assert_eq!(
        app.window_publication_head(second_window).unwrap(),
        Some(second_publication)
    );

    let roots = restore_initial_roots(
        accepted
            .into_members()
            .into_iter()
            .map(|member| member.into_parts().2)
            .collect(),
        vec![first_reifier, second_reifier],
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
        .unwrap();
    drop(roots);
    assert!(app.restart_reason().is_none());
}

#[test]
fn ui_managed_window_shutdown_retires_its_exact_extension_child_session() {
    let extension = ExtensionId::from_u128(0x3444_01b0);
    let factory = LocalContributionKey::from_u128(0x3444_01b1);
    let mut builder = Extension::builder(
        extension,
        "ui-managed-window-child-session",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .scope_factory(factory, ScopeFactorySelector::EachWindow)
        .unwrap()
        .bind(|_| Ok(()))
        .unwrap();

    let mut app = test_application();
    let _ = app.install_extension(builder.finish().unwrap()).unwrap();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window_with_raw(&mut app, 0x3444_01b2);
    let extension_root = app.runtime().extensions.borrow().owner(extension).unwrap();
    let child = app
        .lifecycle_owner_subtrees_postorder(&[extension_root])
        .unwrap()
        .into_iter()
        .find(|owner| *owner != extension_root)
        .expect("the EachWindow factory creates one exact child owner");
    let (candidate, reifier) =
        prepared_initial_window_candidate(&mut app, &authority, window, 7_u64);
    let publication = candidate.id();
    let batch = PreparedInitialWindowPublicationBatch::new(candidate, Vec::new())
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let accepted = match batch
        .reserve_head_commit(&app, &authority)
        .unwrap_or_else(|rejected| {
            panic!("initial batch reservation rejected: {}", rejected.reason())
        })
        .publish_and_accept()
    {
        InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => accepted,
        InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
            panic!("initial batch commit rejected: {}", rejected.reason())
        }
        InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
            panic!("initial batch commit unexpectedly required recovery")
        }
    };
    let root = restore_initial_roots(
        accepted
            .into_members()
            .into_iter()
            .map(|member| member.into_parts().2)
            .collect(),
        vec![reifier],
    )
    .pop()
    .unwrap();

    let mut attribution = WindowUiProductAttribution::from_runtime_origins(
        app.runtime(),
        window,
        publication,
        [app.owner_origin(child).unwrap()],
    )
    .unwrap();
    // SAFETY: this runtime-only sibling product retains no code-bearing field besides its exact
    // child-origin retention receipt.
    unsafe { attribution.mark_complete() };
    let (registration, retention) = unsafe {
        WindowUiRetentionRegistration::register(app.runtime(), window, publication, attribution)
            .unwrap()
    };
    registration.mark_published().unwrap();

    assert!(matches!(
        app.shutdown_ui_managed_window_scopes(&authority, &[window]),
        Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
            if pending == window
    ));
    assert_eq!(app.restart_reason(), None);
    assert_eq!(
        // SAFETY: the simulated sibling product has no fields beyond this receipt.
        unsafe { retention.release_after_cleanup() },
        WindowUiRetentionFinish::Released
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();

    assert!(matches!(
        app.owner_state(child),
        Err(crate::owner::OwnerError::Stale { owner }) if owner == child
    ));
    assert_eq!(
        app.runtime()
            .extensions
            .borrow()
            .lifecycle_shutdown_state()
            .child_sessions,
        0
    );
    assert_eq!(app.pending_extension_scope_close_scope(), None);
    assert_eq!(app.restart_reason(), None);
    drop(root);
}

#[test]
fn dropping_a_reserved_initial_window_batch_keeps_every_head_hidden() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0103);
    let second_window = window_with_raw(&mut app, 0x3444_0104);
    let drops = Rc::new(Cell::new(0));
    let (first, _first_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        first_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let (second, _second_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        second_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let first_publication = first.id();
    let second_publication = second.id();
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let commit = batch
        .reserve_head_commit(&app, &authority)
        .unwrap_or_else(|rejected| {
            panic!("initial batch reservation rejected: {}", rejected.reason())
        });

    drop(commit);

    assert_eq!(drops.get(), 0);
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    assert!(
        !app.runtime()
            .window_publications
            .borrow()
            .contains_publication(first_publication)
    );
    assert!(
        !app.runtime()
            .window_publications
            .borrow()
            .contains_publication(second_publication)
    );
    let managed = authority.managed_window_scopes(&app).unwrap();
    assert_eq!(managed.len(), 2);
    assert!(managed.contains(&first_window));
    assert!(managed.contains(&second_window));
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn dropping_an_accepted_initial_window_batch_keeps_every_head_visible() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0105);
    let second_window = window_with_raw(&mut app, 0x3444_0106);
    let drops = Rc::new(Cell::new(0));
    let (first, _first_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        first_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let (second, _second_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        second_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let first_publication = first.id();
    let second_publication = second.id();
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let accepted = match batch
        .reserve_head_commit(&app, &authority)
        .unwrap_or_else(|rejected| {
            panic!("initial batch reservation rejected: {}", rejected.reason())
        })
        .publish_and_accept()
    {
        InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => accepted,
        InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
            panic!("initial batch commit rejected: {}", rejected.reason())
        }
        InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
            panic!("initial batch commit unexpectedly required recovery")
        }
    };

    drop(accepted);

    assert_eq!(drops.get(), 0);
    assert_eq!(
        app.window_publication_head(first_window).unwrap(),
        Some(first_publication)
    );
    assert_eq!(
        app.window_publication_head(second_window).unwrap(),
        Some(second_publication)
    );
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn final_initial_window_batch_admission_rejects_without_publishing() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0107);
    let second_window = window_with_raw(&mut app, 0x3444_0108);
    let drops = Rc::new(Cell::new(0));
    let (first, _first_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        first_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let (second, _second_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        second_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let commit = batch
        .reserve_head_commit(&app, &authority)
        .unwrap_or_else(|rejected| {
            panic!("initial batch reservation rejected: {}", rejected.reason())
        });
    app.runtime()
        .request_restart_no_unwind(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed);
    let rejected = match commit.publish_and_accept() {
        InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => rejected,
        InitialWindowPublicationBatchCommitOutcome::Accepted(_) => {
            panic!("closed runtime admission must not publish the initial Window batch")
        }
        InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
            panic!("runtime admission closed before the head commit")
        }
    };

    drop(rejected);

    assert_eq!(drops.get(), 0);
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn initial_window_batch_revalidates_root_revision_before_reserving_heads() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0161);
    let second_window = window_with_raw(&mut app, 0x3444_0162);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 71_u64);
    let changed_entity = first_reifier.id();
    let app_scope = app.app_scope();
    app.update_entity_by_id::<u64, _>(
        changed_entity,
        app_scope,
        "initial Window root revision test",
        |value, _| *value = 72,
    )
    .unwrap();
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 82_u64);
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a stale root render snapshot must reject the complete batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::EntityRevisionChanged { entity, .. }
            if *entity == changed_entity
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![72, 82]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_revalidates_entity_dependencies_before_reserving_heads() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0171);
    let second_window = window_with_raw(&mut app, 0x3444_0172);
    let dependency = app.new_entity(1_u64).unwrap();
    let dependency_id = dependency.id();
    let (first, first_reifier) = prepared_initial_window_candidate_with_entity_dependency(
        &mut app,
        &authority,
        first_window,
        91,
        &dependency,
    );
    dependency.update(&mut app, |value, _| *value = 2).unwrap();
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 92_u64);
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a stale Entity dependency must reject the complete batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::EntityRevisionChanged { entity, .. }
            if *entity == dependency_id
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![91, 92]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_rejects_a_released_entity_dependency_kept_only_by_its_render_pin() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0173);
    let second_window = window_with_raw(&mut app, 0x3444_0174);
    let dependency = app.new_entity(1_u64).unwrap();
    let dependency_id = dependency.id();
    let (first, first_reifier) = prepared_initial_window_candidate_with_entity_dependency(
        &mut app,
        &authority,
        first_window,
        93,
        &dependency,
    );
    drop(dependency);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 94_u64);
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a render pin must not authenticate a released Entity dependency"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::Entity(crate::entity::EntityError::Stale { entity })
            if *entity == dependency_id
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![93, 94]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_revalidates_resource_dependencies_before_reserving_heads() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0181);
    let second_window = window_with_raw(&mut app, 0x3444_0182);
    let _resource = app
        .provide_resource(first_window, INITIAL_BATCH_RESOURCE, 1_u64)
        .unwrap();
    let (first, first_reifier) = prepared_initial_window_candidate_with_resource_dependency(
        &mut app,
        &authority,
        first_window,
        101,
    );
    app.update_resource(first_window, INITIAL_BATCH_RESOURCE, |value, _| {
        *value = 2;
    })
    .unwrap();
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 102_u64);
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a stale Resource dependency must reject the complete batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::ResourceDependencyChanged { .. }
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![101, 102]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_revalidates_extension_point_dependencies_before_reserving_heads() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_01a4);
    let second_window = window_with_raw(&mut app, 0x3444_01a5);
    let _ = app
        .install_extension(initial_batch_point_extension(0, 1))
        .unwrap();
    let (first, first_reifier) = prepared_initial_window_candidate_with_extension_point_dependency(
        &mut app,
        &authority,
        first_window,
        121,
    );
    let mut replacement = app
        .begin_replace_extension(initial_batch_point_extension(1, 2))
        .unwrap();
    assert!(matches!(
        app.poll_extension_transaction(&mut replacement),
        Poll::Ready(Ok(_))
    ));
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 122_u64);
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a stale ExtensionPoint dependency must reject the complete batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::ExtensionPointDependencyChanged { .. }
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![121, 122]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn extension_point_decode_panic_without_frame_reservation_requests_runtime_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window_with_raw(&mut app, 0x3444_01a6);
    let _ = app
        .install_extension(initial_batch_point_extension(0, 1))
        .unwrap();
    let entity = app.new_entity(123_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    let provider_owner = app
        .runtime()
        .extensions
        .borrow()
        .live
        .owners
        .get(&INITIAL_BATCH_POINT_EXTENSION)
        .copied()
        .flatten()
        .unwrap();
    let baseline = app.census().owner_total(provider_owner);

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = attempt.observe_extension_point(PANICKING_INITIAL_BATCH_POINT);
    }));

    assert!(panic.is_err());
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::Extension(
            crate::extension::ExtensionRestartReason::ExtensionPointDecodePanicked {
                extension: INITIAL_BATCH_POINT_EXTENSION,
                local_key: INITIAL_BATCH_POINT_ENTRY,
            }
        ))
    );
    assert_eq!(app.census().owner_total(provider_owner), baseline);
}

#[test]
fn extension_point_decode_panic_preserves_an_outer_first_fault_reservation() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window_with_raw(&mut app, 0x3444_01a7);
    let _ = app
        .install_extension(initial_batch_point_extension(0, 1))
        .unwrap();
    let entity = app.new_entity(124_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    let provider_owner = app
        .runtime()
        .extensions
        .borrow()
        .live
        .owners
        .get(&INITIAL_BATCH_POINT_EXTENSION)
        .copied()
        .flatten()
        .unwrap();
    let baseline = app.census().owner_total(provider_owner);
    let _reservation = app.begin_unwind_first_fault_reservation(
        crate::restart::RuntimeRestartReason::UiRuntimeAbandoned,
    );

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = attempt.observe_extension_point(PANICKING_INITIAL_BATCH_POINT);
    }));

    assert!(panic.is_err());
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned)
    );
    assert_eq!(app.census().owner_total(provider_owner), baseline);
}

#[test]
fn initial_window_batch_revalidates_window_scope_resolution_before_reserving_heads() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0191);
    let second_window = window_with_raw(&mut app, 0x3444_0192);
    let workspace = app
        .create_workspace_scope(ScopeKey::from_u128(0x3444_0193), "batch-workspace")
        .unwrap();
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 111_u64);
    app.reattach_window_scope(first_window, Some(workspace))
        .unwrap();
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 112_u64);
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a stale Window scope resolution must reject the complete batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::ScopeResolutionChanged { .. }
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![111, 112]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_runs_pending_owner_reaper_only_after_all_heads_are_visible() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_01a1);
    let second_window = window_with_raw(&mut app, 0x3444_01a2);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 121_u64);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 122_u64);
    let first_publication = first.id();
    let second_publication = second.id();
    let observed = Rc::new(Cell::new(None));
    let pending_entity = app
        .new_entity(InitialBatchHeadVisibilityProbe {
            runtime: Rc::downgrade(app.runtime()),
            first_window,
            first_publication,
            second_window,
            second_publication,
            observed: observed.clone(),
            request_recovery: false,
        })
        .unwrap();
    let pending_origin = app.entity_origin(pending_entity.id()).unwrap();
    let blocker = app
        .begin_frame(pending_origin, "initial batch pending owner reaper blocker")
        .unwrap();
    drop(pending_entity);
    let (_, blocker_carrier) = blocker.into_registered_carrier_for_test();
    assert_eq!(
        app.owner_state(pending_origin.owner()),
        Ok(OwnerState::Closing)
    );
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let commit = batch
        .reserve_head_commit(&app, &authority)
        .unwrap_or_else(|rejected| {
            panic!("initial batch reservation rejected: {}", rejected.reason())
        });

    app.runtime().unregister_carrier(blocker_carrier).unwrap();
    assert_eq!(observed.get(), None);
    let accepted = match commit.publish_and_accept() {
        InitialWindowPublicationBatchCommitOutcome::Accepted(accepted) => accepted,
        InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
            panic!("initial batch commit rejected: {}", rejected.reason())
        }
        InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(_) => {
            panic!("clean owner reaping unexpectedly required recovery")
        }
    };

    assert_eq!(observed.get(), Some(true));
    let roots = restore_initial_roots(
        accepted
            .into_members()
            .into_iter()
            .map(|member| member.into_parts().2)
            .collect(),
        vec![first_reifier, second_reifier],
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
        .unwrap();
    drop(roots);
    assert!(app.restart_reason().is_none());
}

#[test]
fn postcommit_owner_reaper_fault_keeps_all_heads_visible_and_returns_recovery_custody() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_01b1);
    let second_window = window_with_raw(&mut app, 0x3444_01b2);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 131_u64);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 132_u64);
    let first_publication = first.id();
    let second_publication = second.id();
    let observed = Rc::new(Cell::new(None));
    let pending_entity = app
        .new_entity(InitialBatchHeadVisibilityProbe {
            runtime: Rc::downgrade(app.runtime()),
            first_window,
            first_publication,
            second_window,
            second_publication,
            observed: observed.clone(),
            request_recovery: true,
        })
        .unwrap();
    let pending_origin = app.entity_origin(pending_entity.id()).unwrap();
    let blocker = app
        .begin_frame(
            pending_origin,
            "initial batch faulting owner reaper blocker",
        )
        .unwrap();
    drop(pending_entity);
    let (_, blocker_carrier) = blocker.into_registered_carrier_for_test();
    assert_eq!(
        app.owner_state(pending_origin.owner()),
        Ok(OwnerState::Closing)
    );
    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second])
        .unwrap_or_else(|rejected| panic!("initial batch rejected: {}", rejected.reason()));
    let commit = batch
        .reserve_head_commit(&app, &authority)
        .unwrap_or_else(|rejected| {
            panic!("initial batch reservation rejected: {}", rejected.reason())
        });

    app.runtime().unregister_carrier(blocker_carrier).unwrap();
    let recovery = match commit.publish_and_accept() {
        InitialWindowPublicationBatchCommitOutcome::RecoveryRequired(recovery) => recovery,
        InitialWindowPublicationBatchCommitOutcome::Rejected(rejected) => {
            panic!(
                "postcommit recovery was rejected before visibility: {}",
                rejected.reason()
            )
        }
        InitialWindowPublicationBatchCommitOutcome::Accepted(_) => {
            panic!("a reaper restart must return committed recovery custody")
        }
    };

    assert_eq!(observed.get(), Some(true));
    assert_eq!(
        app.window_publication_head(first_window).unwrap(),
        Some(first_publication)
    );
    assert_eq!(
        app.window_publication_head(second_window).unwrap(),
        Some(second_publication)
    );
    let roots = restore_initial_roots(
        recovery
            .into_members()
            .into_iter()
            .map(|member| member.into_parts().2)
            .collect(),
        vec![first_reifier, second_reifier],
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[first_window, second_window])
        .unwrap();
    drop(roots);
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn initial_window_batch_abort_returns_every_root_without_publishing() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0111);
    let second_window = window_with_raw(&mut app, 0x3444_0112);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 31);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 32);
    let batch = match PreparedInitialWindowPublicationBatch::new(first, vec![second]) {
        Ok(batch) => batch,
        Err(rejected) => panic!("initial batch rejected: {}", rejected.reason()),
    };
    let roots = batch.abort().unwrap();

    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    assert_eq!(authority.managed_window_scopes(&app).unwrap(), Vec::new());
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![31, 32]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_rejects_an_escaped_root_before_any_head_is_visible() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0121);
    let second_window = window_with_raw(&mut app, 0x3444_0122);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 41);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 42);
    let escaped = second.root().clone();
    let batch = match PreparedInitialWindowPublicationBatch::new(first, vec![second]) {
        Ok(batch) => batch,
        Err(rejected) => panic!("initial batch rejected: {}", rejected.reason()),
    };
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("an escaped initial root lease must reject the entire batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::InitialRootLeaseEscaped { entity } if *entity == escaped.id()
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    drop(escaped);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![41, 42]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_revalidates_retention_after_unpublished_cleanup() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0123);
    let second_window = window_with_raw(&mut app, 0x3444_0124);
    let (first, first_reifier, first_retention) =
        prepared_retained_initial_window_candidate(&mut app, &authority, first_window, 43_u64);
    let (mut second, second_reifier, second_retention) =
        prepared_retained_initial_window_candidate(&mut app, &authority, second_window, 44_u64);
    let first_publication = first.id();
    let second_publication = second.id();

    let request = second.take_unpublished_ui_cleanup_request().unwrap();
    let proof = match
        // SAFETY: the synthetic sibling retains no field beyond this exact receipt.
        unsafe { second_retention.release_after_unpublished_cleanup(request) }
    {
        UnpublishedWindowUiCleanupFinish::Cleaned(proof) => proof,
        UnpublishedWindowUiCleanupFinish::RestartRequired => {
            panic!("the synthetic second sibling must cleanly release")
        }
    };
    second.accept_unpublished_ui_cleanup(proof).unwrap();

    let batch = PreparedInitialWindowPublicationBatch::new(first, vec![second]).unwrap_or_else(
        |rejected| panic!("initial batch rejected too early: {}", rejected.reason()),
    );
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a cleaned retained sibling must reject before any head commit"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::PublicationRetentionFailed { publication }
            if *publication == second_publication
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);

    let mut first_retention = Some(first_retention);
    let (_, roots) = rejected
        .abort_after_unpublished_ui_cleanup(|publication, request| {
            assert_eq!(publication, first_publication);
            match
                // SAFETY: the synthetic first sibling retains no field beyond this exact receipt.
                unsafe {
                    first_retention
                        .take()
                        .expect("the first retention is consumed once")
                        .release_after_unpublished_cleanup(request)
                }
            {
                UnpublishedWindowUiCleanupFinish::Cleaned(proof) => Ok(proof),
                UnpublishedWindowUiCleanupFinish::RestartRequired => Err(
                    WindowPublicationError::PublicationRetentionFailed { publication },
                ),
            }
        })
        .unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![43, 44]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn initial_window_batch_rejects_a_stale_member_without_publishing_a_prefix() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0131);
    let second_window = window_with_raw(&mut app, 0x3444_0132);
    let (first, first_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, first_window, 51);
    let (second, second_reifier) =
        prepared_initial_window_candidate(&mut app, &authority, second_window, 52);
    let stale = second.id();
    app.runtime().abort_window_publication(stale);
    let batch = match PreparedInitialWindowPublicationBatch::new(first, vec![second]) {
        Ok(batch) => batch,
        Err(rejected) => panic!("initial batch rejected too early: {}", rejected.reason()),
    };
    let rejected = match batch.reserve_head_commit(&app, &authority) {
        Ok(_) => panic!("a stale member must reject the complete initial Window batch"),
        Err(rejected) => rejected,
    };

    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::StalePublication { publication } if *publication == stale
    ));
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    let (_, roots) = rejected.abort().unwrap();
    assert_eq!(
        reclaim_initial_roots(&mut app, roots, vec![first_reifier, second_reifier]),
        vec![51, 52]
    );
    assert!(app.restart_reason().is_none());
}

#[test]
fn dropping_an_unpublished_initial_window_batch_forgets_roots_and_requests_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window_with_raw(&mut app, 0x3444_0141);
    let second_window = window_with_raw(&mut app, 0x3444_0142);
    let drops = Rc::new(Cell::new(0));
    let (first, _first_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        first_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let (second, _second_reifier) = prepared_initial_window_candidate(
        &mut app,
        &authority,
        second_window,
        InitialBatchDropProbe(drops.clone()),
    );
    let batch = match PreparedInitialWindowPublicationBatch::new(first, vec![second]) {
        Ok(batch) => batch,
        Err(rejected) => panic!("initial batch rejected: {}", rejected.reason()),
    };

    drop(batch);

    assert_eq!(drops.get(), 0);
    assert_eq!(app.window_publication_head(first_window).unwrap(), None);
    assert_eq!(app.window_publication_head(second_window).unwrap(), None);
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn initial_window_batch_rejects_source_activation_before_transferring_the_root() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window_with_raw(&mut app, 0x3444_0151);
    let (root, _) = app.new_lifecycle_root_entity(61_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let (root_placement, attempt) = app.begin_initial_window_root_render(&draft, &root).unwrap();
    let probe = TestSubscriptionProbe::new();
    let subscription = test_window_subscription(&attempt, "initial-batch", 1, 1, &probe);
    let prepared = app
        .prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![subscription],
        )
        .unwrap();
    // SAFETY: the conversion must reject before any source activator or external sibling escapes.
    let rejected =
        match unsafe { prepared.into_initial_window_batch_candidate(root, root_placement) } {
            Ok(_) => panic!("source-bearing initial publications require a later batch admission"),
            Err(rejected) => rejected,
        };
    assert!(matches!(
        rejected.reason(),
        WindowPublicationError::InitialWindowPublicationBatchSourcesUnadmitted { publication: _ }
    ));
    let (_, prepared, root, root_placement) = rejected.into_parts();
    drop(root_placement);
    drop(prepared);

    assert_eq!(probe.activations.get(), 0);
    assert!(probe.receivers.borrow().is_empty());
    let value = match app.reclaim_initial_entity(root) {
        EntityReclaim::Returned(value) => value,
        EntityReclaim::RecoveryRequired { .. } | EntityReclaim::StillOwned { .. } => {
            panic!("the rejected pre-erasure root must be reclaimable")
        }
    };
    assert_eq!(value, 61);
    assert!(app.restart_reason().is_none());
}

#[test]
fn prepare_failure_aborts_the_candidate_before_releasing_render_pins() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let present_during_drop = Rc::new(Cell::new(None));
    let entity = app
        .new_entity(CandidatePresenceProbe {
            runtime: Rc::downgrade(app.runtime()),
            publication,
            present_during_drop: present_during_drop.clone(),
        })
        .unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap().seal();
    drop(entity);

    assert!(
        app.prepare_window_publication(&authority, draft, vec![attempt])
            .is_err()
    );

    assert_eq!(present_during_drop.get(), Some(false));
    assert_eq!(app.window_publication_head(window).unwrap(), None);
}

#[test]
fn dropping_a_registered_prepared_publication_fails_closed_without_publishing() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let epoch = app.code_epoch();
    let prepared = app
        .prepare_window_publication(&authority, draft, Vec::new())
        .unwrap();
    let (prepared, retention) = prepared.register_external_ui_retention().unwrap();

    drop(prepared);

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
    let first = app.check_epoch_empty(epoch).unwrap_err();
    assert_eq!(first.blockers().len(), 1);
    assert!(first.blockers()[0].label().contains(&format!("{window:?}")));
    assert!(
        first.blockers()[0]
            .label()
            .contains(&format!("{publication:?}"))
    );

    drop(retention);
    assert_eq!(
        app.check_epoch_empty(epoch).unwrap_err().blockers().len(),
        1
    );
}

#[test]
fn dropping_retention_before_publish_cannot_commit_the_window_head() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let prepared = app
        .prepare_window_publication(&authority, draft, Vec::new())
        .unwrap();
    let (prepared, retention) = prepared.register_external_ui_retention().unwrap();

    drop(retention);
    assert!(matches!(
        prepared.publish(),
        Err(WindowPublicationError::PublicationRetentionFailed { publication: failed })
            if failed == publication
    ));

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
}

#[test]
fn dropping_an_unaccepted_retirement_proof_fails_closed_with_a_named_blocker() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let epoch = app.code_epoch();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let retired = first_draft.id();
    let first_prepared = app
        .prepare_window_publication(&authority, first_draft, Vec::new())
        .unwrap();
    let (first_prepared, retired_retention) =
        first_prepared.register_external_ui_retention().unwrap();
    let first_activation = match first_prepared.publish().unwrap() {
        WindowPublicationPostCommit::Ready(activation) => activation,
        WindowPublicationPostCommit::RetirementRequired(_) => {
            panic!("the first publication cannot require external retirement")
        }
    };
    assert_eq!(
        first_activation.complete(),
        WindowSubscriptionActivationOutcome::Activated
    );

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_prepared = app
        .prepare_window_publication(&authority, second_draft, Vec::new())
        .unwrap();
    let (second_prepared, current_retention) =
        second_prepared.register_external_ui_retention().unwrap();
    let mut swap = match second_prepared.publish().unwrap() {
        WindowPublicationPostCommit::Ready(_) => {
            panic!("a replacement publication must require external retirement")
        }
        WindowPublicationPostCommit::RetirementRequired(swap) => swap,
    };
    let request = swap.take_retirement_request();
    let proof = match
        // SAFETY: this unit test registered no external UI product fields.
        unsafe { retired_retention.release_after_cleanup_for_retirement(request) }
    {
        WindowUiRetirementFinish::Retired(proof) => proof,
        WindowUiRetirementFinish::RestartRequired => {
            panic!("an empty external product must release successfully")
        }
    };

    drop(proof);
    drop(swap);

    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication: retired,
            }
        )
    );
    let blockers = app.check_epoch_empty(epoch).unwrap_err();
    assert!(blockers.blockers().iter().any(|blocker| {
        blocker.kind() == CodeCarrierKind::ExternalRegistration
            && blocker
                .label()
                .contains("missing WindowUiPublication retention accounting")
            && blocker.label().contains(&format!("{retired:?}"))
    }));

    drop(current_retention);
}

#[test]
fn last_strong_release_does_not_mutate_the_current_publication_record() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    drop(entity);

    let publications = app.runtime().window_publications.borrow();
    let current = publications
        .publication(publication)
        .expect("the current publication must remain live");
    assert!(
        current.placements.contains_key(&placement),
        "last-strong release must affect future publications without rewriting the current head"
    );
}

#[test]
fn failed_first_publication_rolls_back_window_enrollment_at_attempt_boundary() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);

    assert!(matches!(
        app.close_window_scope(window),
        Err(ResourceError::UiManagedWindow { window: managed }) if managed == window
    ));
    drop(draft);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "candidate cleanup cannot release enrollment before the outer attempt settles"
    );
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn frame_cleanup_fault_retains_failed_first_window_enrollment_for_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let mut frame = bound_publication_frame(&app, &authority, &draft);
    let cleanup_guard = draft
        .sibling_cleanup_guard_from_publication_frame(&mut frame)
        .unwrap();

    cleanup_guard.reporter().request_sibling_cleanup_restart();
    drop(cleanup_guard);
    drop(draft);
    assert!(frame.finish().is_err());

    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "a cleanup fault after candidate destruction must retain exact recovery enrollment"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}

#[test]
fn publication_frame_rejects_another_window_without_consuming_its_scope() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let frame_window = window(&mut app);
    let candidate_window = unbound_window(&mut app);
    let frame_draft = app
        .begin_window_publication(&authority, frame_window)
        .unwrap();
    let mut frame = bound_publication_frame(&app, &authority, &frame_draft);
    let draft = app
        .begin_window_publication(&authority, candidate_window)
        .unwrap();
    let publication = draft.id();

    assert!(matches!(
        draft.sibling_cleanup_guard_from_publication_frame(&mut frame),
        Err(WindowPublicationError::PublicationFrameCodeScopeMismatch {
            publication: mismatch,
        }) if mismatch == publication
    ));
    drop(frame_draft);
    frame.finish().unwrap();

    assert_eq!(app.restart_reason(), None);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&candidate_window),
        "a foreign frame cannot claim another Window's enrollment completion"
    );
    drop(draft);
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&candidate_window)
    );
    app.close_window_scope(candidate_window).unwrap();
    app.close_window_scope(frame_window).unwrap();
}

#[test]
fn failed_first_publication_rolls_back_while_an_extension_close_is_in_progress() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    app.runtime().begin_extension_close().unwrap();

    drop(draft);
    frame.finish().unwrap();

    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.runtime().finish_extension_close();
    app.close_window_scope(window).unwrap();
}

#[test]
fn concurrent_first_publication_aborts_wait_for_last_candidate_and_attempt_boundary() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let first = app.begin_window_publication(&authority, window).unwrap();
    let first_frame = bound_publication_frame(&app, &authority, &first);
    let second = app.begin_window_publication(&authority, window).unwrap();

    drop(first);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );

    drop(second);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "a sibling attempt cannot release enrollment while the first exact frame remains active"
    );
    first_frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn exact_cleanup_lifetime_blocks_same_window_attempt_release_after_frame_finish() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    let cleanup_lifetime = draft.cleanup_barrier().clone();

    drop(draft);
    frame.finish().unwrap();
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "the exact cleanup lifetime must outlive the frame before enrollment can be released"
    );

    let successor = app.begin_window_publication(&authority, window).unwrap();
    let successor_frame = bound_publication_frame(&app, &authority, &successor);

    drop(cleanup_lifetime);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "an old attempt lease cannot release a later same-Window enrollment"
    );

    drop(successor);
    successor_frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn attempt_release_borrow_contention_retains_enrollment_and_requests_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let cleanup_lifetime = draft.cleanup_barrier().clone();
    drop(draft);

    {
        let _publications = app.runtime().window_publications.borrow_mut();
        drop(cleanup_lifetime);
    }

    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "borrow contention must retain exact enrollment for recovery shutdown"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn pending_reason_borrow_contention_retains_exact_attempt_for_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let cleanup_lifetime = draft.cleanup_barrier().clone();
    drop(draft);

    app.runtime()
        .with_pending_restart_reason_borrowed_for_test(|| drop(cleanup_lifetime));

    assert_eq!(
        app.restart_reason(),
        Some(
            crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
                window,
                publication,
            }
        )
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "pending-reason contention must preserve enrollment and the exact attempt count"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_settlement_gate_contention_preserves_first_window_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);

    let error = app
        .runtime()
        .with_runtime_gate_borrowed_for_test(|| frame.finish())
        .expect_err("frame settlement contention must require recovery");

    assert_eq!(
        error.restart_reason(),
        Some(&crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "frame settlement failure must retain the uncommitted Window for recovery"
    );
    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(
        app.census()
            .count(app.origin(), crate::census::CodeCarrierKind::FrameLocal),
        1,
        "the failed frame boundary must retain its named blocker"
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
}

#[test]
fn frame_reservation_drop_contention_preserves_frame_recovery() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);

    let error = app
        .runtime()
        .with_unwind_first_fault_reservations_borrowed_for_test(|| frame.finish())
        .expect_err("reservation teardown contention must require recovery");

    assert_eq!(
        error.restart_reason(),
        Some(&crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_fail_closed_contention_preserves_the_frame_first_fault() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);

    app.runtime()
        .with_pending_restart_reason_borrowed_for_test(|| frame.fail_closed());

    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_settlement_returns_an_existing_enrollment_first_fault() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);
    app.runtime()
        .record_window_enrollment_recovery(window, publication);

    let error = app
        .runtime()
        .with_pending_restart_reason_borrowed_for_test(|| frame.finish())
        .expect_err("an existing enrollment fault must remain the settlement result");
    let expected = crate::restart::RuntimeRestartReason::UiPublicationRetirementFailed {
        window,
        publication,
    };

    assert_eq!(error.restart_reason(), Some(&expected));
    assert_eq!(app.restart_reason(), Some(expected));
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn frame_settlement_returns_a_sticky_gate_fault_during_gate_contention() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    drop(draft);
    let expected = crate::restart::RuntimeRestartReason::UiRuntimeAbandoned;
    app.runtime().request_restart(expected.clone());

    let error = app
        .runtime()
        .with_runtime_gate_borrowed_for_test(|| frame.finish())
        .expect_err("gate contention must retain the earlier sticky first fault");

    assert_eq!(error.restart_reason(), Some(&expected));
    assert_eq!(app.restart_reason(), Some(expected));
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn ordinary_publication_cannot_mint_reconstruction_cleanup_authority() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let frame = bound_publication_frame(&app, &authority, &draft);

    assert!(matches!(
        draft.sibling_cleanup_guard_for_reconstruction(),
        Err(WindowPublicationError::PublicationAdmissionMismatch {
            publication: rejected,
        }) if rejected == publication
    ));

    drop(draft);
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn stale_ordinary_draft_cannot_retain_a_new_frame_attempt() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    assert!(
        app.runtime()
            .window_publications
            .borrow_mut()
            .abort(publication)
            .is_some()
    );

    let mut frame = app.begin_window_publication_frame_scope();
    assert_eq!(
        app.bind_window_publication_frame_scope(&authority, &draft, &mut frame),
        Err(WindowPublicationError::StalePublication { publication })
    );

    drop(draft);
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window),
        "the final original attempt must still release an uncommitted stale publication"
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn bound_frame_cannot_transfer_cleanup_after_its_draft_is_removed() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let mut frame = bound_publication_frame(&app, &authority, &draft);
    assert!(
        app.runtime()
            .window_publications
            .borrow_mut()
            .abort(publication)
            .is_some()
    );

    assert!(matches!(
        draft.sibling_cleanup_guard_from_publication_frame(&mut frame),
        Err(WindowPublicationError::StalePublication {
            publication: rejected,
        }) if rejected == publication
    ));

    drop(draft);
    frame.finish().unwrap();
    assert!(
        !authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.close_window_scope(window).unwrap();
}

#[test]
fn successful_first_publication_keeps_enrollment_after_sibling_abort() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);

    let first = app.begin_window_publication(&authority, window).unwrap();
    let publication = first.id();
    let sibling = app.begin_window_publication(&authority, window).unwrap();
    let sibling_frame = bound_publication_frame(&app, &authority, &sibling);
    drop(unsafe {
        app.prepare_window_publication(&authority, first, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });

    drop(sibling);
    sibling_frame.finish().unwrap();

    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn established_window_enrollment_survives_a_headless_reconstruction_gap() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let first = app.begin_window_publication(&authority, window).unwrap();
    let publication = first.id();
    drop(unsafe {
        app.prepare_window_publication(&authority, first, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });
    drop(
        app.runtime()
            .window_publications
            .borrow_mut()
            .retire_current_for_extension(window, publication)
            .unwrap(),
    );

    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let replacement_frame = bound_publication_frame(&app, &authority, &replacement);
    drop(replacement);
    replacement_frame.finish().unwrap();

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert!(
        authority
            .managed_window_scopes(&app)
            .unwrap()
            .contains(&window)
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn dropping_the_authority_after_managing_a_window_poisons_the_root_owner() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });

    drop(authority);

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
    assert_eq!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiRuntimeAbandoned)
    );
}

#[test]
fn poisoned_placement_cancels_async_work_and_platform_close_resumes_after_restart() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let other_window = app
        .create_window_scope(ScopeKey::from_u128(0x3444_0004), "other Window", None)
        .unwrap();
    let unmanaged_window = app
        .create_window_scope(ScopeKey::from_u128(0x3444_0005), "unmanaged Window", None)
        .unwrap();
    let window = window(&mut app);
    let other_draft = app
        .begin_window_publication(&authority, other_window)
        .unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, other_draft, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    });
    let platform_window = AppWindowId::from(KeyData::from_ffi(0x3444_0003));
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let placement_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(placement)
        .unwrap();
    let placement_origin = app.owner_origin(placement_owner).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });

    let unregisters = Arc::new(AtomicUsize::new(0));
    let (subscription, ticket) = app
        .register_subscription(placement_origin, "poisoned placement watcher")
        .unwrap();
    let mut driver = ticket.into_send_driver(
        {
            let unregisters = unregisters.clone();
            move || async move {
                unregisters.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        },
        Arc::new(NoopDispatcher),
        None,
    );
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));
    app.runtime().poison_owner(placement_owner);

    assert!(matches!(
        app.close_ui_managed_platform_window(&authority, platform_window),
        Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
            if pending == window
    ));
    assert!(subscription.is_cancel_requested());
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
    let managed_before_rejected_enrollment = authority.managed_window_scopes(&app).unwrap();
    assert!(!managed_before_rejected_enrollment.contains(&unmanaged_window));
    assert!(matches!(
        app.begin_window_publication(&authority, unmanaged_window),
        Err(WindowPublicationError::Runtime(
            crate::restart::RuntimeEntryError::RestartPending {
                reason: crate::restart::RuntimeRestartReason::UiPlacementWorkFailed,
            },
        ))
    ));
    assert_eq!(
        authority.managed_window_scopes(&app).unwrap(),
        managed_before_rejected_enrollment
    );

    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    assert_eq!(
        app.close_ui_managed_platform_window(&authority, platform_window)
            .unwrap(),
        window
    );
    assert_eq!(unregisters.load(Ordering::SeqCst), 1);
    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
    assert!(app.scope_kind(other_window).is_ok());
    assert_eq!(
        authority.managed_window_scopes(&app).unwrap(),
        vec![other_window]
    );
    app.shutdown_ui_managed_window_scopes(&authority, &[other_window])
        .unwrap();
}

#[test]
fn current_head_execution_reservation_rejects_a_detached_or_missing_head() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let frame = bound_publication_frame(&app, &authority, &draft);
    let publication = draft.id();
    drop(draft);
    frame.finish().unwrap();

    assert!(matches!(
        authority.begin_current_head_execution_first_fault(
            &app,
            window,
            publication,
            crate::restart::UiWindowExecutionPhase::Layout,
        ),
        Err(WindowPublicationError::StalePublication { publication: stale })
            if stale == publication
    ));
    assert_eq!(app.restart_reason(), None);

    app.close_window_scope(window).unwrap();
}

#[test]
fn candidate_abort_isolates_placement_carrier_drop_panic() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let placement_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(placement)
        .unwrap();
    let origin = app.owner_origin(placement_owner).unwrap();
    let drops = Rc::new(Cell::new(0));
    let capture = PanickingHandlerCapture(drops.clone());
    app.register_handler(
        origin,
        HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application),
        move |_| {
            let _ = &capture;
        },
    )
    .unwrap();

    let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(draft)));

    assert!(cleanup.is_ok());
    assert_eq!(drops.get(), 1);
    assert!(app.restart_reason().is_some());
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn failed_prepare_preserves_candidate_placements_until_abort_owns_their_cleanup() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let retained_entity = app.new_entity(0_u64).unwrap();
    let omitted_entity = app.new_entity(1_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let retained = app
        .create_view_placement(&draft, retained_entity.id())
        .unwrap();
    let omitted = app
        .create_view_placement(&draft, omitted_entity.id())
        .unwrap();
    let (retained_owner, omitted_owner) = {
        let publications = app.runtime().window_publications.borrow();
        (
            publications.placement_owner(retained).unwrap(),
            publications.placement_owner(omitted).unwrap(),
        )
    };
    let attempt = app.begin_view_render(&draft, retained).unwrap().seal();
    app.runtime()
        .window_publications
        .borrow()
        .fail_next_subscription_index_prepare_for_test();

    let error = match app.prepare_window_publication(&authority, draft, vec![attempt]) {
        Ok(_) => panic!("the injected subscription-index failure must reject preparation"),
        Err(error) => error,
    };

    assert!(matches!(
        error,
        WindowPublicationError::SubscriptionSourceAccounting { publication: failed }
            if failed == publication
    ));
    assert!(matches!(
        app.owner_state(retained_owner),
        Err(OwnerError::Stale { owner }) if owner == retained_owner
    ));
    assert!(matches!(
        app.owner_state(omitted_owner),
        Err(OwnerError::Stale { owner }) if owner == omitted_owner
    ));
    assert!(matches!(
        app.view_placement_rank(retained),
        Err(WindowPublicationError::StalePlacement { placement }) if placement == retained
    ));
    assert!(matches!(
        app.view_placement_rank(omitted),
        Err(WindowPublicationError::StalePlacement { placement }) if placement == omitted
    ));
    assert!(
        !app.runtime()
            .window_publications
            .borrow()
            .has_placements_for_entity(retained_entity.id())
    );
    assert!(
        !app.runtime()
            .window_publications
            .borrow()
            .has_placements_for_entity(omitted_entity.id())
    );
    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn retired_head_isolates_placement_carrier_drop_panic() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let placement_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(placement)
        .unwrap();
    let origin = app.owner_origin(placement_owner).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });
    let drops = Rc::new(Cell::new(0));
    let capture = PanickingHandlerCapture(drops.clone());
    app.register_handler(
        origin,
        HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application),
        move |_| {
            let _ = &capture;
        },
    )
    .unwrap();
    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let swap = unsafe {
        app.prepare_window_publication(&authority, replacement, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    };

    let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(swap)));

    assert!(cleanup.is_ok());
    assert_eq!(drops.get(), 1);
    assert!(app.restart_reason().is_some());
    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
}

#[test]
fn retiring_placement_then_dropping_last_entity_merges_owner_closures() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let entity = app.new_entity(0_u64).unwrap();
    let entity_origin = app.entity_origin(entity.id()).unwrap();
    let weak_entity = entity.downgrade();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let placement_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(placement)
        .unwrap();
    let placement_origin = app.owner_origin(placement_owner).unwrap();
    assert_eq!(
        app.owner_kind(placement_owner).unwrap(),
        OwnerKind::ViewPlacement
    );
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, first_draft, vec![first_attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });

    let unregisters = Arc::new(AtomicUsize::new(0));
    let (subscription, ticket) = app
        .register_subscription(placement_origin, "placement-local watcher")
        .unwrap();
    let ingress = ticket.ingress();
    let mut driver = ticket.into_send_driver(
        {
            let unregisters = unregisters.clone();
            move || async move {
                unregisters.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        },
        Arc::new(NoopDispatcher),
        None,
    );
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));

    let aborted_draft = app.begin_window_publication(&authority, window).unwrap();
    let aborted_attempt = app.begin_view_render(&aborted_draft, placement).unwrap();
    let aborted = app
        .prepare_window_publication(&authority, aborted_draft, vec![aborted_attempt.seal()])
        .unwrap();
    drop(aborted);
    assert_eq!(app.owner_state(placement_owner).unwrap(), OwnerState::Open);
    assert_eq!(subscription.status(), SubscriptionStatus::Open);
    app.invoke_subscription(&ingress, |_| {}).unwrap();

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, second_draft, vec![second_attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });
    assert_eq!(
        app.runtime()
            .window_publications
            .borrow()
            .placement_owner(placement)
            .unwrap(),
        placement_owner
    );
    assert_eq!(app.owner_state(placement_owner).unwrap(), OwnerState::Open);
    assert_eq!(subscription.status(), SubscriptionStatus::Open);
    app.invoke_subscription(&ingress, |_| {}).unwrap();

    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let swap = unsafe {
        app.prepare_window_publication(&authority, replacement, Vec::new())
            .unwrap()
            .publish_code_free_for_test()
    };
    drop(swap);
    assert_eq!(
        app.owner_state(placement_owner).unwrap(),
        OwnerState::Closing
    );
    assert!(subscription.is_cancel_requested());
    assert!(matches!(
        app.invoke_subscription(&ingress, |_| panic!("retired callback entered")),
        Err(SubscriptionError::Stale { .. } | SubscriptionError::Owner(_))
    ));

    drop(entity);
    assert!(weak_entity.upgrade().is_none());
    assert_eq!(
        app.owner_state(entity_origin.owner()).unwrap(),
        OwnerState::Closing
    );

    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    assert_eq!(unregisters.load(Ordering::SeqCst), 1);
    let _ = app.poll_async_work();

    assert_eq!(subscription.status(), SubscriptionStatus::Quiescent);
    for origin in [placement_origin, entity_origin] {
        assert_eq!(
            app.census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            0
        );
        assert!(matches!(
            app.owner_state(origin.owner()),
            Err(OwnerError::Stale { owner }) if owner == origin.owner()
        ));
        assert_eq!(app.census().owner_total(origin.owner()), 0);
    }
}

#[test]
fn window_close_waits_for_placement_subscription_ack_before_resource_drop() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let unregisters = Arc::new(AtomicUsize::new(0));
    let observed_unregisters = Rc::new(Cell::new(None));
    app.provide_resource(
        window,
        WINDOW_DROP_PROBE,
        WindowDropProbe {
            observed_unregisters: observed_unregisters.clone(),
            unregisters: unregisters.clone(),
        },
    )
    .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let placement_owner = app
        .runtime()
        .window_publications
        .borrow()
        .placement_owner(placement)
        .unwrap();
    let placement_origin = app.owner_origin(placement_owner).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    });
    let (_subscription, ticket) = app
        .register_subscription(placement_origin, "Window close watcher")
        .unwrap();
    let mut driver = ticket.into_send_driver(
        {
            let unregisters = unregisters.clone();
            move || async move {
                unregisters.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        },
        Arc::new(NoopDispatcher),
        None,
    );
    assert!(matches!(poll_driver(&mut driver), Poll::Pending));

    assert!(matches!(
        app.close_ui_managed_window_scope(&authority, window),
        Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
            if pending == window
    ));
    assert_eq!(observed_unregisters.get(), None);
    assert_eq!(
        app.owner_state(placement_owner).unwrap(),
        OwnerState::Closing
    );

    assert!(matches!(poll_driver(&mut driver), Poll::Ready(())));
    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert_eq!(observed_unregisters.get(), Some(1));
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
    assert!(matches!(
        app.owner_state(placement_owner),
        Err(OwnerError::Stale { owner }) if owner == placement_owner
    ));
}

#[test]
fn window_close_waits_for_managed_source_ack_before_resource_drop() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let unregisters = Arc::new(AtomicUsize::new(0));
    let observed_unregisters = Rc::new(Cell::new(None));
    app.provide_resource(
        window,
        WINDOW_DROP_PROBE,
        WindowDropProbe {
            observed_unregisters: observed_unregisters.clone(),
            unregisters: unregisters.clone(),
        },
    )
    .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let probe = TestSubscriptionProbe {
        activations: Rc::new(Cell::new(0)),
        activation_order: Rc::new(RefCell::new(Vec::new())),
        callback_order: Rc::new(RefCell::new(Vec::new())),
        receivers: Rc::new(RefCell::new(Vec::new())),
        unregisters: unregisters.clone(),
    };
    let pending = test_window_subscription(&attempt, "managed-source", 1, 1, &probe);
    let spawner = RetainedDriverSpawner::default();
    let swap = unsafe {
        app.prepare_window_publication_with_subscriptions(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap()
        .publish_code_free_for_test()
    };
    assert_eq!(
        swap.complete_with_spawner(&spawner),
        WindowSubscriptionActivationOutcome::Activated
    );

    assert!(matches!(
        app.close_ui_managed_window_scope(&authority, window),
        Err(WindowPublicationError::UiWindowRetirementPending { window: pending })
            if pending == window
    ));
    assert_eq!(observed_unregisters.get(), None);
    assert_eq!(probe.unregisters.load(Ordering::SeqCst), 0);

    assert_eq!(spawner.poll_drivers(), vec![Poll::Ready(())]);
    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert_eq!(observed_unregisters.get(), Some(1));
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}

#[test]
fn window_retirement_fences_every_placement_before_isolating_drop_panics() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let first_entity = app.new_entity(0_u64).unwrap();
    let second_entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let first_placement = app
        .create_view_placement(&draft, first_entity.id())
        .unwrap();
    let second_placement = app
        .create_view_placement(&draft, second_entity.id())
        .unwrap();
    let (first_owner, second_owner) = {
        let publications = app.runtime().window_publications.borrow();
        (
            publications.placement_owner(first_placement).unwrap(),
            publications.placement_owner(second_placement).unwrap(),
        )
    };
    let first_origin = app.owner_origin(first_owner).unwrap();
    let second_origin = app.owner_origin(second_owner).unwrap();
    let first_attempt = app.begin_view_render(&draft, first_placement).unwrap();
    let second_attempt = app.begin_view_render(&draft, second_placement).unwrap();
    drop(unsafe {
        app.prepare_window_publication(
            &authority,
            draft,
            vec![first_attempt.seal(), second_attempt.seal()],
        )
        .unwrap()
        .publish_code_free_for_test()
    });

    let panicking_drops = Rc::new(Cell::new(0));
    let sibling_drops = Rc::new(Cell::new(0));
    let panicking_capture = PanickingHandlerCapture(panicking_drops.clone());
    let sibling_capture = HandlerDropCapture(sibling_drops.clone());
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    app.register_handler(first_origin, route, move |_| {
        let _ = &panicking_capture;
    })
    .unwrap();
    app.register_handler(second_origin, route, move |_| {
        let _ = &sibling_capture;
    })
    .unwrap();

    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert_eq!(panicking_drops.get(), 1);
    assert_eq!(sibling_drops.get(), 1);
    assert_eq!(app.census().owner_total(first_owner), 1);
    assert_eq!(app.census().owner_total(second_owner), 0);
    assert_eq!(app.owner_state(first_owner).unwrap(), OwnerState::Poisoned);
    assert!(matches!(
        app.owner_state(second_owner),
        Err(OwnerError::Stale { owner }) if owner == second_owner
    ));
    assert!(matches!(
        app.restart_reason(),
        Some(crate::restart::RuntimeRestartReason::UiPlacementWorkFailed)
    ));
    assert!(matches!(
        app.scope_kind(window),
        Err(ScopeError::Stale { scope }) if scope == window
    ));
}
