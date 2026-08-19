mod support;

use fret_core::AppWindowId;
use fret_runtime::application::Application;
use fret_runtime::resource::{
    Resource, ResourceError, ResourceId, ResourceScopes, ScopeId, ScopeKey,
};
use fret_runtime::window_publication::{
    InvalidatedViewPlacement, PreparedWindowPublication, RenderAttemptId, ViewPlacementId,
    WindowPublicationDraft, WindowPublicationError, WindowPublicationId, WindowUiAuthority,
};
use slotmap::KeyData;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use support::PublishCodeFreeForTest;

#[derive(Debug, PartialEq, Eq)]
struct Counter(u64);

struct DropProbe(Rc<Cell<u32>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct PanickingDropProbe(Rc<Cell<u32>>);

impl Drop for PanickingDropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic!("entity destructor panic");
    }
}

const COUNTER: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x3440_0001),
    "tests.view-publication-counter",
    ResourceScopes::ALL,
);

fn workspace_key(index: u128) -> ScopeKey {
    ScopeKey::from_u128(0x3441_0000 + index)
}

fn window_key(index: u128) -> ScopeKey {
    ScopeKey::from_u128(0x3442_0000 + index)
}

fn platform_window(index: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(0x3443_0000 + index))
}

fn acquire_window_ui_authority(app: &mut Application) -> WindowUiAuthority {
    // SAFETY: this mechanism test owns the complete Application/Window publication lifecycle.
    unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap()
}

fn invalidation_coordinate(
    invalidation: InvalidatedViewPlacement,
) -> (ScopeId, ViewPlacementId, WindowPublicationId) {
    (
        invalidation.window_scope(),
        invalidation.placement_id(),
        invalidation.publication_id(),
    )
}

fn assert_invalidations(
    app: &mut Application,
    expected: &[(ScopeId, ViewPlacementId, WindowPublicationId)],
) {
    let actual: Vec<_> = app
        .take_invalidated_view_placements()
        .into_iter()
        .map(invalidation_coordinate)
        .collect();
    assert_eq!(
        actual.len(),
        expected.len(),
        "unexpected invalidations: {actual:?}"
    );
    for expected_coordinate in expected {
        assert!(
            actual.contains(expected_coordinate),
            "missing invalidation {expected_coordinate:?} in {actual:?}"
        );
    }
}

fn record_required_counter_miss(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    placement: ViewPlacementId,
) -> RenderAttemptId {
    let draft = app.begin_window_publication(authority, window).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    let attempt_id = attempt.id();
    let error = attempt
        .read_resource(COUNTER, |counter| counter.0)
        .unwrap_err();
    assert!(matches!(
        error,
        WindowPublicationError::Resource(ResourceError::Missing { resource, scope })
            if resource == COUNTER.id() && scope == window
    ));
    drop(attempt);
    drop(draft);
    attempt_id
}

#[test]
fn platform_window_binding_supports_bidirectional_lookup() {
    let mut app = Application::new();
    let scope = app
        .create_window_scope(window_key(18), "window", None)
        .unwrap();
    let platform_window = platform_window(1);

    assert!(matches!(
        app.window_scope_for_platform_window(platform_window),
        Err(WindowPublicationError::UnboundPlatformWindow { .. })
    ));
    assert!(matches!(
        app.platform_window_for_scope(scope),
        Err(WindowPublicationError::UnboundWindowScope { .. })
    ));

    app.bind_platform_window(platform_window, scope).unwrap();
    app.bind_platform_window(platform_window, scope).unwrap();

    assert_eq!(
        app.window_scope_for_platform_window(platform_window)
            .unwrap(),
        scope
    );
    assert_eq!(
        app.platform_window_for_scope(scope).unwrap(),
        platform_window
    );
}

#[test]
fn platform_window_binding_rejects_both_conflict_directions_atomically() {
    let mut app = Application::new();
    let first_scope = app
        .create_window_scope(window_key(19), "first", None)
        .unwrap();
    let second_scope = app
        .create_window_scope(window_key(20), "second", None)
        .unwrap();
    let first_platform_window = platform_window(2);
    let second_platform_window = platform_window(3);
    app.bind_platform_window(first_platform_window, first_scope)
        .unwrap();

    assert!(matches!(
        app.bind_platform_window(first_platform_window, second_scope),
        Err(WindowPublicationError::PlatformWindowAlreadyBound {
            platform_window,
            scope,
        }) if platform_window == first_platform_window && scope == first_scope
    ));
    assert!(matches!(
        app.platform_window_for_scope(second_scope),
        Err(WindowPublicationError::UnboundWindowScope { .. })
    ));

    assert!(matches!(
        app.bind_platform_window(second_platform_window, first_scope),
        Err(WindowPublicationError::WindowScopeAlreadyBound {
            scope,
            platform_window,
        }) if scope == first_scope && platform_window == first_platform_window
    ));
    assert!(matches!(
        app.window_scope_for_platform_window(second_platform_window),
        Err(WindowPublicationError::UnboundPlatformWindow { .. })
    ));
}

#[test]
fn closing_a_window_scope_releases_its_platform_window_binding() {
    let mut app = Application::new();
    let closed_scope = app
        .create_window_scope(window_key(21), "closed", None)
        .unwrap();
    let platform_window = platform_window(4);
    app.bind_platform_window(platform_window, closed_scope)
        .unwrap();

    app.close_window_scope(closed_scope).unwrap();

    assert!(matches!(
        app.window_scope_for_platform_window(platform_window),
        Err(WindowPublicationError::UnboundPlatformWindow { .. })
    ));
    let replacement_scope = app
        .create_window_scope(window_key(22), "replacement", None)
        .unwrap();
    app.bind_platform_window(platform_window, replacement_scope)
        .unwrap();
    assert_eq!(
        app.window_scope_for_platform_window(platform_window)
            .unwrap(),
        replacement_scope
    );
}

fn publish_new_placements(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    entities: &[fret_runtime::entity::EntityId],
) -> (WindowPublicationId, Vec<ViewPlacementId>) {
    let draft = app.begin_window_publication(authority, window).unwrap();
    let publication = draft.id();
    let placements: Vec<_> = entities
        .iter()
        .copied()
        .map(|entity| app.create_view_placement(&draft, entity).unwrap())
        .collect();
    let attempts: Vec<_> = placements
        .iter()
        .copied()
        .map(|placement| app.begin_view_render(&draft, placement).unwrap().seal())
        .collect();
    let prepared = app
        .prepare_window_publication(authority, draft, attempts)
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });
    (publication, placements)
}

#[test]
fn an_authority_from_another_application_is_rejected_before_prepare() {
    let mut owner = Application::new();
    let authority = acquire_window_ui_authority(&mut owner);
    let mut foreign = Application::new();
    let window = foreign
        .create_window_scope(window_key(25), "foreign window", None)
        .unwrap();
    let foreign_authority = acquire_window_ui_authority(&mut foreign);
    let entity = foreign.new_entity(0_u64).unwrap();
    let draft = foreign
        .begin_window_publication(&foreign_authority, window)
        .unwrap();
    let placement = foreign.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = foreign.begin_view_render(&draft, placement).unwrap().seal();

    let error = foreign
        .prepare_window_publication(&authority, draft, vec![attempt])
        .unwrap_err();

    assert_eq!(error, WindowPublicationError::InvalidUiAuthority);
}

#[test]
fn prepare_rejects_duplicate_attempts_for_one_placement_without_publishing() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(26), "duplicate placement window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let first = app.begin_view_render(&draft, placement).unwrap().seal();
    let second = app.begin_view_render(&draft, placement).unwrap().seal();

    let error = app
        .prepare_window_publication(&authority, draft, vec![first, second])
        .unwrap_err();

    assert_eq!(
        error,
        WindowPublicationError::DuplicatePlacement { placement }
    );
    assert_eq!(app.window_publication_head(window).unwrap(), None);
}

#[test]
fn ui_republication_batch_requires_exact_unique_current_membership() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(47), "exact UI republication batch", None)
        .unwrap();
    let first = app.new_entity(0_u64).unwrap();
    let second = app.new_entity(1_u64).unwrap();
    let (publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[first.id(), second.id()]);

    app.validate_current_view_placement_batch_for_ui(publication, &placements)
        .expect("the complete exact current placement batch must validate");
    assert_eq!(
        app.validate_current_view_placement_batch_for_ui(
            publication,
            &[placements[0], placements[0]],
        ),
        Err(WindowPublicationError::DuplicatePlacement {
            placement: placements[0],
        })
    );

    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let replacement_publication = replacement.id();
    let attempt = app
        .begin_view_render(&replacement, placements[0])
        .unwrap()
        .seal();
    let replacement = app
        .prepare_window_publication(&authority, replacement, vec![attempt])
        .unwrap();
    drop(unsafe { replacement.publish_code_free_for_test() });

    assert_eq!(
        app.validate_current_view_placement_batch_for_ui(publication, &placements),
        Err(WindowPublicationError::StalePublication { publication })
    );
    assert_eq!(
        app.validate_current_view_placement_batch_for_ui(
            replacement_publication,
            &[placements[1]],
        ),
        Err(WindowPublicationError::StalePlacement {
            placement: placements[1],
        })
    );
}

#[test]
fn render_attempt_rejects_self_dependency_without_publishing() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(27), "self dependency window", None)
        .unwrap();
    let entity = app.new_entity(41_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();

    let error = attempt.read_entity(&entity, |value| *value).unwrap_err();

    assert_eq!(error, WindowPublicationError::SelfDependency { placement });
    drop(attempt);
    drop(draft);
    assert_eq!(app.window_publication_head(window).unwrap(), None);
}

fn publish_new_placements_reading_counter(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    entities: &[fret_runtime::entity::EntityId],
) -> (WindowPublicationId, Vec<ViewPlacementId>, Vec<u64>) {
    let draft = app.begin_window_publication(authority, window).unwrap();
    let publication = draft.id();
    let placements: Vec<_> = entities
        .iter()
        .copied()
        .map(|entity| app.create_view_placement(&draft, entity).unwrap())
        .collect();
    let mut values = Vec::with_capacity(placements.len());
    let mut attempts = Vec::with_capacity(placements.len());
    for placement in placements.iter().copied() {
        let mut attempt = app.begin_view_render(&draft, placement).unwrap();
        values.push(attempt.read_resource(COUNTER, |counter| counter.0).unwrap());
        attempts.push(attempt.seal());
    }
    let prepared = app
        .prepare_window_publication(authority, draft, attempts)
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });
    (publication, placements, values)
}

fn publish_reading_counter(
    app: &mut Application,
    authority: &WindowUiAuthority,
    window: ScopeId,
    placements: &[ViewPlacementId],
) -> (WindowPublicationId, Vec<u64>) {
    let draft: WindowPublicationDraft = app.begin_window_publication(authority, window).unwrap();
    let publication = draft.id();
    let mut values = Vec::with_capacity(placements.len());
    let mut sealed_attempts = Vec::with_capacity(placements.len());
    for placement in placements.iter().copied() {
        let mut attempt = app.begin_view_render(&draft, placement).unwrap();
        values.push(attempt.read_resource(COUNTER, |counter| counter.0).unwrap());
        sealed_attempts.push(attempt.seal());
    }
    let prepared: PreparedWindowPublication<'_, '_> = app
        .prepare_window_publication(authority, draft, sealed_attempts)
        .unwrap();
    assert_eq!(prepared.id(), publication);
    let swap = unsafe { prepared.publish_code_free_for_test() };
    drop(swap);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    (publication, values)
}

#[test]
fn render_attempts_advance_monotonically_and_only_publish_changes_the_window_head() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(1), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let initial_head = app.window_publication_head(window).unwrap();

    let first_draft: WindowPublicationDraft =
        app.begin_window_publication(&authority, window).unwrap();
    let placement: ViewPlacementId = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let first_publication: WindowPublicationId = first_draft.id();
    assert_ne!(initial_head, Some(first_publication));
    assert_eq!(app.window_publication_head(window).unwrap(), initial_head);
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let first_attempt_id: RenderAttemptId = first_attempt.id();
    let first_prepared: PreparedWindowPublication<'_, '_> = app
        .prepare_window_publication(&authority, first_draft, vec![first_attempt.seal()])
        .unwrap();
    assert_eq!(first_prepared.id(), first_publication);
    let first_swap = unsafe { first_prepared.publish_code_free_for_test() };
    drop(first_swap);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(first_publication)
    );

    let second_draft: WindowPublicationDraft =
        app.begin_window_publication(&authority, window).unwrap();
    let second_publication: WindowPublicationId = second_draft.id();
    assert_ne!(second_publication, first_publication);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(first_publication)
    );
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    assert!(app.view_placement_rank(placement).is_ok());
    let second_attempt_id: RenderAttemptId = second_attempt.id();
    assert!(second_attempt_id.sequence() > first_attempt_id.sequence());
    let second_prepared: PreparedWindowPublication<'_, '_> = app
        .prepare_window_publication(&authority, second_draft, vec![second_attempt.seal()])
        .unwrap();
    let second_swap = unsafe { second_prepared.publish_code_free_for_test() };
    drop(second_swap);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(second_publication)
    );
}

#[test]
fn a_third_publication_can_prepare_after_second_retirement_finishes() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(23), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let first_swap = unsafe {
        app.prepare_window_publication(&authority, first_draft, vec![first_attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    };
    drop(first_swap);

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let second_swap = unsafe {
        app.prepare_window_publication(&authority, second_draft, vec![second_attempt.seal()])
            .unwrap()
            .publish_code_free_for_test()
    };
    drop(second_swap);

    let third_draft = app.begin_window_publication(&authority, window).unwrap();
    let third_attempt = app.begin_view_render(&third_draft, placement).unwrap();
    let third_prepared = app
        .prepare_window_publication(&authority, third_draft, vec![third_attempt.seal()])
        .expect("a retired first generation is not a pending prepared candidate");

    drop(third_prepared);
}

#[test]
fn aborted_draft_reclaims_new_placements_without_reusing_their_rank() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(2), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let aborted_draft = app.begin_window_publication(&authority, window).unwrap();
    let aborted = app
        .create_view_placement(&aborted_draft, entity.id())
        .unwrap();
    let aborted_rank = app.view_placement_rank(aborted).unwrap();
    drop(aborted_draft);

    let replacement_draft = app.begin_window_publication(&authority, window).unwrap();
    let replacement = app
        .create_view_placement(&replacement_draft, entity.id())
        .unwrap();
    assert!(app.view_placement_rank(replacement).unwrap() > aborted_rank);
    assert!(matches!(
        app.view_placement_rank(aborted),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert!(app.begin_view_render(&replacement_draft, aborted).is_err());
    assert!(
        app.begin_view_render(&replacement_draft, replacement)
            .is_ok()
    );
}

#[test]
fn prepare_reclaims_unretained_candidate_without_closing_the_published_placement() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(36), "window", None)
        .unwrap();
    let retained_entity = app.new_entity(0_u64).unwrap();
    let omitted_entity = app.new_entity(1_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let retained = app
        .create_view_placement(&draft, retained_entity.id())
        .unwrap();
    let omitted = app
        .create_view_placement(&draft, omitted_entity.id())
        .unwrap();
    let attempt = app.begin_view_render(&draft, retained).unwrap().seal();

    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt])
        .unwrap();
    let swap = unsafe { prepared.publish_code_free_for_test() };

    drop(swap);
    assert!(matches!(
        app.view_placement_rank(omitted),
        Err(WindowPublicationError::StalePlacement { placement }) if placement == omitted
    ));
    assert!(app.view_placement_rank(retained).is_ok());
}

#[test]
fn one_entity_has_independent_same_window_and_cross_window_placements() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let first_window = app
        .create_window_scope(window_key(3), "first", None)
        .unwrap();
    let second_window = app
        .create_window_scope(window_key(4), "second", None)
        .unwrap();
    app.provide_resource(first_window, COUNTER, Counter(10))
        .unwrap();
    app.provide_resource(second_window, COUNTER, Counter(20))
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (first_publication, first_placements, first_slots) = publish_new_placements_reading_counter(
        &mut app,
        &authority,
        first_window,
        &[entity.id(), entity.id()],
    );
    let first = first_placements[0];
    let second = first_placements[1];
    let (second_publication, second_placements, second_slots) =
        publish_new_placements_reading_counter(&mut app, &authority, second_window, &[entity.id()]);
    let third = second_placements[0];
    assert_ne!(first, second);
    assert_ne!(first, third);
    assert_ne!(second, third);
    assert_eq!(first_slots[0], first_slots[1]);
    assert_ne!(first_slots[0], second_slots[0]);

    entity.update(&mut app, |value, _| *value += 1).unwrap();
    assert_invalidations(
        &mut app,
        &[
            (first_window, first, first_publication),
            (first_window, second, first_publication),
            (second_window, third, second_publication),
        ],
    );

    let (fresh_first_publication, _) =
        publish_reading_counter(&mut app, &authority, first_window, &[first, second]);
    let (fresh_second_publication, _) =
        publish_reading_counter(&mut app, &authority, second_window, &[third]);

    app.update_resource(first_window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[
            (first_window, first, fresh_first_publication),
            (first_window, second, fresh_first_publication),
        ],
    );

    app.update_resource(second_window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[(second_window, third, fresh_second_publication)],
    );
}

#[test]
fn two_child_parent_tear_out_preserves_entity_identity_and_rebinds_window_resources() {
    struct ParentChildren {
        stationary: fret_runtime::Entity<u64>,
        tearout: fret_runtime::Entity<u64>,
    }

    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let source_window = app
        .create_window_scope(window_key(32), "source", None)
        .unwrap();
    let target_window = app
        .create_window_scope(window_key(33), "target", None)
        .unwrap();
    app.provide_resource(source_window, COUNTER, Counter(10))
        .unwrap();
    app.provide_resource(target_window, COUNTER, Counter(20))
        .unwrap();

    let stationary = app.new_entity(0_u64).unwrap();
    let stationary_weak = stationary.downgrade();
    let tearout = app.new_entity(0_u64).unwrap();
    let tearout_weak = tearout.downgrade();
    let tearout_survivor = tearout.clone();
    let parent = app
        .new_entity(ParentChildren {
            stationary,
            tearout,
        })
        .unwrap();
    let parent_weak = parent.downgrade();
    let parent_id = parent.id();
    let (stationary_id, tearout_id) = parent
        .read(&app, |children| {
            (children.stationary.id(), children.tearout.id())
        })
        .unwrap();
    assert_eq!(stationary_weak.id(), stationary_id);
    assert_eq!(tearout_weak.id(), tearout_id);
    assert_eq!(tearout_survivor.id(), tearout_id);

    let source_draft = app
        .begin_window_publication(&authority, source_window)
        .unwrap();
    let source_publication = source_draft.id();
    let source_parent_placement = app.create_view_placement(&source_draft, parent_id).unwrap();
    let source_stationary_placement = app
        .create_view_placement(&source_draft, stationary_id)
        .unwrap();
    let source_tearout_placement = app
        .create_view_placement(&source_draft, tearout_id)
        .unwrap();
    let source_parent_attempt = app
        .begin_view_render(&source_draft, source_parent_placement)
        .unwrap();
    let source_stationary_attempt = app
        .begin_view_render(&source_draft, source_stationary_placement)
        .unwrap();
    let mut source_tearout_attempt = app
        .begin_view_render(&source_draft, source_tearout_placement)
        .unwrap();
    assert_eq!(
        source_tearout_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        10
    );
    let source_prepared = app
        .prepare_window_publication(
            &authority,
            source_draft,
            vec![
                source_parent_attempt.seal(),
                source_stationary_attempt.seal(),
                source_tearout_attempt.seal(),
            ],
        )
        .unwrap();
    drop(unsafe { source_prepared.publish_code_free_for_test() });

    stationary_weak
        .upgrade()
        .unwrap()
        .update(&mut app, |value, _| *value += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[(
            source_window,
            source_stationary_placement,
            source_publication,
        )],
    );

    let target_draft = app
        .begin_window_publication(&authority, target_window)
        .unwrap();
    let target_publication = target_draft.id();
    let target_tearout_placement = app
        .create_view_placement(&target_draft, tearout_id)
        .unwrap();
    assert_ne!(source_tearout_placement, target_tearout_placement);
    let mut target_tearout_attempt = app
        .begin_view_render(&target_draft, target_tearout_placement)
        .unwrap();
    assert_eq!(
        target_tearout_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        20
    );
    let target_prepared = app
        .prepare_window_publication(
            &authority,
            target_draft,
            vec![target_tearout_attempt.seal()],
        )
        .unwrap();
    drop(unsafe { target_prepared.publish_code_free_for_test() });

    let source_replacement_draft = app
        .begin_window_publication(&authority, source_window)
        .unwrap();
    let source_replacement_publication = source_replacement_draft.id();
    let source_parent_attempt = app
        .begin_view_render(&source_replacement_draft, source_parent_placement)
        .unwrap();
    let source_stationary_attempt = app
        .begin_view_render(&source_replacement_draft, source_stationary_placement)
        .unwrap();
    let source_replacement_prepared = app
        .prepare_window_publication(
            &authority,
            source_replacement_draft,
            vec![
                source_parent_attempt.seal(),
                source_stationary_attempt.seal(),
            ],
        )
        .unwrap();
    let source_replacement_swap =
        unsafe { source_replacement_prepared.publish_code_free_for_test() };
    drop(source_replacement_swap);
    assert!(matches!(
        app.view_placement_rank(source_tearout_placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert!(app.view_placement_rank(target_tearout_placement).is_ok());
    assert_invalidations(&mut app, &[]);

    stationary_weak
        .upgrade()
        .unwrap()
        .update(&mut app, |value, _| *value += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[(
            source_window,
            source_stationary_placement,
            source_replacement_publication,
        )],
    );

    tearout_survivor
        .update(&mut app, |value, _| *value += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[(target_window, target_tearout_placement, target_publication)],
    );

    app.update_resource(source_window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(&mut app, &[]);
    app.update_resource(target_window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[(target_window, target_tearout_placement, target_publication)],
    );

    drop(parent);

    assert!(parent_weak.upgrade().is_none());
    assert!(stationary_weak.upgrade().is_none());
    assert!(tearout_weak.upgrade().is_some());
    assert_invalidations(
        &mut app,
        &[
            (
                source_window,
                source_parent_placement,
                source_replacement_publication,
            ),
            (
                source_window,
                source_stationary_placement,
                source_replacement_publication,
            ),
        ],
    );

    tearout_survivor
        .update(&mut app, |value, _| *value += 1)
        .unwrap();
    assert_invalidations(
        &mut app,
        &[(target_window, target_tearout_placement, target_publication)],
    );

    drop(tearout_survivor);

    assert!(tearout_weak.upgrade().is_none());
    assert!(matches!(
        app.view_placement_rank(target_tearout_placement),
        Err(WindowPublicationError::StalePlacement { placement })
            if placement == target_tearout_placement
    ));
    assert_invalidations(
        &mut app,
        &[(target_window, target_tearout_placement, target_publication)],
    );
}

#[test]
fn candidate_and_retired_dependencies_never_invalidate_outside_the_current_head() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(5), "window", None)
        .unwrap();
    app.provide_resource(window, COUNTER, Counter(0)).unwrap();
    let current_owner = app.new_entity(0_u64).unwrap();
    let candidate_owner = app.new_entity(0_u64).unwrap();
    let (current_publication, current_placements, _) =
        publish_new_placements_reading_counter(&mut app, &authority, window, &[current_owner.id()]);
    let current = current_placements[0];

    let candidate_draft = app.begin_window_publication(&authority, window).unwrap();
    let candidate = app
        .create_view_placement(&candidate_draft, candidate_owner.id())
        .unwrap();
    let mut candidate_attempt = app.begin_view_render(&candidate_draft, candidate).unwrap();
    candidate_attempt
        .read_resource(COUNTER, |counter| counter.0)
        .unwrap();

    app.update_resource(window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(&mut app, &[(window, current, current_publication)]);
    drop(candidate_attempt);
    drop(candidate_draft);

    let survivor_draft = app.begin_window_publication(&authority, window).unwrap();
    assert!(matches!(
        app.view_placement_rank(candidate),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert!(app.begin_view_render(&survivor_draft, current).is_ok());
    drop(survivor_draft);

    let (candidate_publication, replacements, _) = publish_new_placements_reading_counter(
        &mut app,
        &authority,
        window,
        &[candidate_owner.id()],
    );
    let replacement = replacements[0];
    app.update_resource(window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(&mut app, &[(window, replacement, candidate_publication)]);
}

#[test]
fn invalidation_drain_discards_a_coordinate_superseded_before_drain() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(34), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (first_publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    entity.update(&mut app, |value, _| *value += 1).unwrap();

    let replacement_draft = app.begin_window_publication(&authority, window).unwrap();
    let replacement_publication = replacement_draft.id();
    let replacement_attempt = app
        .begin_view_render(&replacement_draft, placement)
        .unwrap();
    let prepared = app
        .prepare_window_publication(
            &authority,
            replacement_draft,
            vec![replacement_attempt.seal()],
        )
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    assert_ne!(first_publication, replacement_publication);
    assert_invalidations(&mut app, &[]);
}

#[test]
fn invalidation_drain_discards_a_coordinate_from_a_closed_window() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(35), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    publish_new_placements(&mut app, &authority, window, &[entity.id()]);

    entity.update(&mut app, |value, _| *value += 1).unwrap();
    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert_invalidations(&mut app, &[]);
}

#[test]
fn a_published_placement_keeps_only_a_weak_owner_reference() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(7), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let weak = entity.downgrade();
    let (publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    drop(entity);

    assert!(weak.upgrade().is_none());
    assert_invalidations(&mut app, &[(window, placement, publication)]);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    assert!(app.begin_view_render(&draft, placement).is_err());
}

#[test]
fn a_render_attempt_pins_its_owner_only_until_the_attempt_is_discarded() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(8), "window", None)
        .unwrap();
    let entity = app.new_entity(DropProbe(drops.clone())).unwrap();
    let weak = entity.downgrade();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();

    drop(entity);

    assert!(weak.upgrade().is_none());
    assert_eq!(
        drops.get(),
        0,
        "the active attempt must pin the typed value"
    );
    drop(attempt);
    assert_eq!(
        drops.get(),
        1,
        "discarding the attempt must release its pin"
    );
    drop(draft);
}

#[test]
fn discarding_a_raw_render_attempt_isolates_a_last_owner_destructor_panic() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(36), "window", None)
        .unwrap();
    let entity = app.new_entity(PanickingDropProbe(drops.clone())).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    drop(entity);

    let cleanup = catch_unwind(AssertUnwindSafe(|| drop(attempt)));

    assert!(
        cleanup.is_ok(),
        "discarding an unsealed attempt must not propagate user destructor panic"
    );
    assert_eq!(drops.get(), 1);
    assert!(app.restart_reason().is_some());
    drop(draft);
}

#[test]
fn sealed_attempt_pin_cleanup_preserves_an_outer_render_panic() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(37), "window", None)
        .unwrap();
    let entity = app.new_entity(PanickingDropProbe(drops.clone())).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let sealed = app.begin_view_render(&draft, placement).unwrap().seal();
    drop(entity);

    let render_panic = catch_unwind(AssertUnwindSafe(|| {
        let _sealed = sealed;
        panic!("primary render panic");
    }))
    .expect_err("the primary render panic must remain observable");

    assert_eq!(
        render_panic.downcast_ref::<&'static str>(),
        Some(&"primary render panic")
    );
    assert_eq!(drops.get(), 1);
    drop(draft);
}

#[test]
fn a_prepared_publication_pins_its_owner_until_candidate_abort() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(24), "window", None)
        .unwrap();
    let entity = app.new_entity(DropProbe(drops.clone())).unwrap();
    let weak = entity.downgrade();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();

    drop(entity);

    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 0, "prepare must retain the owner render pin");
    drop(prepared);
    assert_eq!(drops.get(), 1, "abort must release the owner render pin");
    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert!(matches!(
        app.view_placement_rank(placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
}

#[test]
fn prepared_abort_isolates_a_last_owner_destructor_panic() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(29), "window", None)
        .unwrap();
    let entity = app.new_entity(PanickingDropProbe(drops.clone())).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap().seal();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt])
        .unwrap();
    drop(entity);

    let cleanup = catch_unwind(AssertUnwindSafe(|| drop(prepared)));

    assert!(
        cleanup.is_ok(),
        "prepared cleanup must not propagate user panic"
    );
    assert_eq!(drops.get(), 1);
    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert!(app.restart_reason().is_some());
}

#[test]
fn prepared_abort_releases_every_pin_when_multiple_destructors_panic() {
    let owner_drops = Rc::new(Cell::new(0));
    let source_drops = Rc::new(Cell::new(0));
    let survivor_drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(31), "window", None)
        .unwrap();
    let owner = app
        .new_entity(PanickingDropProbe(owner_drops.clone()))
        .unwrap();
    let source = app
        .new_entity(PanickingDropProbe(source_drops.clone()))
        .unwrap();
    let survivor = app.new_entity(DropProbe(survivor_drops.clone())).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, owner.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    attempt.read_entity(&source, |_| ()).unwrap();
    attempt.read_entity(&survivor, |_| ()).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();
    drop(owner);
    drop(source);
    drop(survivor);

    let cleanup = catch_unwind(AssertUnwindSafe(|| drop(prepared)));

    assert!(
        cleanup.is_ok(),
        "every pin must be released behind a panic boundary"
    );
    assert_eq!(owner_drops.get(), 1);
    assert_eq!(source_drops.get(), 1);
    assert_eq!(survivor_drops.get(), 1);
    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert!(app.restart_reason().is_some());
}

#[test]
fn a_published_swap_pins_a_source_until_retirement_finishes() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(25), "window", None)
        .unwrap();
    let owner = app.new_entity(0_u64).unwrap();
    let source = app.new_entity(DropProbe(drops.clone())).unwrap();
    let weak = source.downgrade();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, owner.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    attempt.read_entity(&source, |_| ()).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();

    drop(source);
    assert!(weak.upgrade().is_none());
    assert_eq!(
        drops.get(),
        0,
        "prepare must retain every source render pin"
    );

    let swap = unsafe { prepared.publish_code_free_for_test() };
    assert_eq!(
        drops.get(),
        0,
        "publish must transfer source pins to the swap"
    );
    drop(swap);
    assert_eq!(drops.get(), 1, "retirement must release source render pins");
    assert_invalidations(&mut app, &[(window, placement, publication)]);
}

#[test]
fn published_swap_retirement_isolates_a_last_owner_destructor_panic() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(30), "window", None)
        .unwrap();
    let entity = app.new_entity(PanickingDropProbe(drops.clone())).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap().seal();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt])
        .unwrap();
    let swap = unsafe { prepared.publish_code_free_for_test() };
    drop(entity);

    let cleanup = catch_unwind(AssertUnwindSafe(|| drop(swap)));

    assert!(
        cleanup.is_ok(),
        "swap cleanup must not propagate user panic"
    );
    assert_eq!(drops.get(), 1);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(app.restart_reason().is_some());
}

#[test]
fn source_entity_dependencies_invalidate_every_current_reader_placement() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(9), "window", None)
        .unwrap();
    let owner = app.new_entity(0_u64).unwrap();
    let source = app.new_entity(41_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, owner.id()).unwrap();
    let publication = draft.id();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();

    assert_eq!(attempt.read_entity(&source, |value| *value).unwrap(), 41);
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    source.update(&mut app, |value, _| *value += 1).unwrap();
    assert_invalidations(&mut app, &[(window, placement, publication)]);
}

#[test]
fn render_attempt_rejects_an_entity_from_another_application() {
    let mut app = Application::new();
    let mut other = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(17), "window", None)
        .unwrap();
    let owner = app.new_entity(0_u64).unwrap();
    let foreign = other.new_entity(41_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, owner.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();

    let error = attempt.read_entity(&foreign, |value| *value).unwrap_err();

    assert!(matches!(
        error,
        WindowPublicationError::Entity(fret_runtime::entity::EntityError::WrongApplication)
    ));
}

#[test]
fn a_newer_attempt_makes_an_older_attempt_unpreparable() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(10), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (_, placements) = publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];
    let older_draft = app.begin_window_publication(&authority, window).unwrap();
    let older = app
        .begin_view_render(&older_draft, placement)
        .unwrap()
        .seal();
    let newer_draft = app.begin_window_publication(&authority, window).unwrap();
    let newer = app
        .begin_view_render(&newer_draft, placement)
        .unwrap()
        .seal();
    let prepared = app
        .prepare_window_publication(&authority, newer_draft, vec![newer])
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    let error = app
        .prepare_window_publication(&authority, older_draft, vec![older])
        .unwrap_err();

    assert!(matches!(
        error,
        WindowPublicationError::SupersededAttempt { .. }
    ));
}

#[test]
fn owner_entity_change_after_seal_rejects_and_reclaims_the_candidate() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(35), "owner freshness window", None)
        .unwrap();
    let current_owner = app.new_entity(0_u64).unwrap();
    let (current_publication, _) =
        publish_new_placements(&mut app, &authority, window, &[current_owner.id()]);
    let candidate_owner = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let candidate = app
        .create_view_placement(&draft, candidate_owner.id())
        .unwrap();
    let attempt = app.begin_view_render(&draft, candidate).unwrap().seal();

    candidate_owner
        .update(&mut app, |value, _| *value += 1)
        .unwrap();
    let error = app
        .prepare_window_publication(&authority, draft, vec![attempt])
        .unwrap_err();

    assert!(matches!(
        error,
        WindowPublicationError::EntityRevisionChanged { entity, placement }
            if entity == candidate_owner.id() && placement == candidate
    ));
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(current_publication)
    );
    assert!(matches!(
        app.view_placement_rank(candidate),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert_invalidations(&mut app, &[]);
}

#[test]
fn source_entity_change_after_seal_rejects_and_reclaims_the_candidate() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(36), "source freshness window", None)
        .unwrap();
    let current_owner = app.new_entity(0_u64).unwrap();
    let (current_publication, _) =
        publish_new_placements(&mut app, &authority, window, &[current_owner.id()]);
    let candidate_owner = app.new_entity(0_u64).unwrap();
    let source = app.new_entity(41_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let candidate = app
        .create_view_placement(&draft, candidate_owner.id())
        .unwrap();
    let mut attempt = app.begin_view_render(&draft, candidate).unwrap();
    assert_eq!(attempt.read_entity(&source, |value| *value).unwrap(), 41);
    let attempt = attempt.seal();

    source.update(&mut app, |value, _| *value += 1).unwrap();
    let error = app
        .prepare_window_publication(&authority, draft, vec![attempt])
        .unwrap_err();

    assert!(matches!(
        error,
        WindowPublicationError::EntityRevisionChanged { entity, placement }
            if entity == source.id() && placement == candidate
    ));
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(current_publication)
    );
    assert!(matches!(
        app.view_placement_rank(candidate),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert_invalidations(&mut app, &[]);
}

#[test]
fn scope_rebinding_rejects_an_attempt_even_when_the_resource_slot_is_unchanged() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let workspace = app
        .create_workspace_scope(workspace_key(3), "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(11), "window", None)
        .unwrap();
    app.provide_resource(app.app_scope(), COUNTER, Counter(0))
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    let value = attempt.read_resource(COUNTER, |counter| counter.0).unwrap();

    app.reattach_window_scope(window, Some(workspace)).unwrap();
    assert_eq!(
        app.read_resource(window, COUNTER, |counter| counter.0)
            .unwrap(),
        value
    );
    let error = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap_err();
    assert!(matches!(
        error,
        WindowPublicationError::ScopeResolutionChanged { placement: stale }
            if stale == placement
    ));
}

#[test]
fn panicking_entity_update_keeps_the_current_head_and_invalidates_the_mutated_owner() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(12), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    let panic = catch_unwind(AssertUnwindSafe(|| {
        entity
            .update(&mut app, |value, _| {
                *value = 7;
                panic!("update failed after mutation");
            })
            .unwrap();
    }));

    assert!(panic.is_err());
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 7);
    assert_eq!(entity.revision(&app).unwrap(), 1);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert_invalidations(&mut app, &[(window, placement, publication)]);
}

#[test]
fn detaching_windows_during_workspace_close_does_not_invalidate_unobserving_placements() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let workspace = app
        .create_workspace_scope(workspace_key(4), "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(13), "window", Some(workspace))
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    publish_new_placements(&mut app, &authority, window, &[entity.id()]);

    app.close_workspace_scope(
        workspace,
        fret_runtime::resource::WorkspaceClosePolicy::DetachWindows,
    )
    .unwrap();

    assert_eq!(app.window_workspace(window).unwrap(), None);
    assert_invalidations(&mut app, &[]);
}

#[test]
fn reattaching_a_window_invalidates_only_readers_whose_resolved_slot_changes() {
    let mut app = Application::new();
    let first_workspace = app
        .create_workspace_scope(workspace_key(5), "first")
        .unwrap();
    let second_workspace = app
        .create_workspace_scope(workspace_key(6), "second")
        .unwrap();
    let window = app
        .create_window_scope(window_key(26), "window", Some(first_workspace))
        .unwrap();
    let first_slot = app
        .provide_resource(first_workspace, COUNTER, Counter(1))
        .unwrap()
        .id();
    let second_slot = app
        .provide_resource(second_workspace, COUNTER, Counter(2))
        .unwrap()
        .id();
    let reader = app.new_entity(0_u64).unwrap();
    let non_reader = app.new_entity(0_u64).unwrap();
    let authority = acquire_window_ui_authority(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let reader_placement = app.create_view_placement(&draft, reader.id()).unwrap();
    let non_reader_placement = app.create_view_placement(&draft, non_reader.id()).unwrap();
    let mut reader_attempt = app.begin_view_render(&draft, reader_placement).unwrap();
    assert_eq!(
        reader_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        1
    );
    assert_eq!(
        app.observe_resource(window, COUNTER)
            .unwrap()
            .resolved_slot(),
        Some(first_slot)
    );
    let non_reader_attempt = app.begin_view_render(&draft, non_reader_placement).unwrap();
    let prepared = app
        .prepare_window_publication(
            &authority,
            draft,
            vec![reader_attempt.seal(), non_reader_attempt.seal()],
        )
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    app.reattach_window_scope(window, Some(second_workspace))
        .unwrap();

    assert_eq!(
        app.observe_resource(window, COUNTER)
            .unwrap()
            .resolved_slot(),
        Some(second_slot)
    );
    assert_invalidations(&mut app, &[(window, reader_placement, publication)]);
}

#[test]
fn reattaching_a_window_does_not_invalidate_a_reader_when_resolution_is_unchanged() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let workspace = app
        .create_workspace_scope(workspace_key(7), "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(27), "window", None)
        .unwrap();
    let app_slot = app
        .provide_resource(app.app_scope(), COUNTER, Counter(1))
        .unwrap()
        .id();
    let entity = app.new_entity(0_u64).unwrap();
    let (publication, placements, values) =
        publish_new_placements_reading_counter(&mut app, &authority, window, &[entity.id()]);
    assert_eq!(values, vec![1]);
    assert_eq!(
        app.observe_resource(window, COUNTER)
            .unwrap()
            .resolved_slot(),
        Some(app_slot)
    );

    app.reattach_window_scope(window, Some(workspace)).unwrap();

    assert_eq!(
        app.observe_resource(window, COUNTER)
            .unwrap()
            .resolved_slot(),
        Some(app_slot)
    );
    assert_invalidations(&mut app, &[]);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(publication)
    );
    assert!(app.view_placement_rank(placements[0]).is_ok());
}

#[test]
fn closing_a_window_removes_its_publication_and_placement_state() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(14), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (_, placements) = publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert!(matches!(
        app.view_placement_rank(placement),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
}

#[test]
fn optional_resource_absence_participates_in_prepare_freshness() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(15), "window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();

    assert_eq!(
        attempt
            .read_optional_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        None
    );
    let sealed = attempt.seal();
    app.provide_resource(window, COUNTER, Counter(1)).unwrap();

    assert!(matches!(
        app.prepare_window_publication(&authority, draft, vec![sealed]),
        Err(WindowPublicationError::ResourceDependencyChanged {
            placement: stale
        }) if stale == placement
    ));
}

#[test]
fn required_missing_interest_schedules_only_an_eligible_current_placement_once() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let unrelated_workspace = app
        .create_workspace_scope(workspace_key(8), "unrelated workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(38), "required Resource window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    record_required_counter_miss(&mut app, &authority, window, placement);
    assert_invalidations(&mut app, &[]);

    app.provide_resource(unrelated_workspace, COUNTER, Counter(1))
        .unwrap();
    assert_invalidations(&mut app, &[]);

    app.provide_resource(window, COUNTER, Counter(2)).unwrap();
    assert_invalidations(&mut app, &[(window, placement, publication)]);

    app.provide_resource(app.app_scope(), COUNTER, Counter(3))
        .unwrap();
    assert_invalidations(&mut app, &[]);
}

#[test]
fn newer_required_missing_attempt_rearms_and_success_clears_interest() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(39), "required Resource retry window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    let first = record_required_counter_miss(&mut app, &authority, window, placement);
    app.provide_resource(window, COUNTER, Counter(1)).unwrap();
    assert_invalidations(&mut app, &[(window, placement, publication)]);
    app.remove_resource(window, COUNTER).unwrap();
    assert_invalidations(&mut app, &[]);

    let second = record_required_counter_miss(&mut app, &authority, window, placement);
    assert!(second.sequence() > first.sequence());
    app.provide_resource(window, COUNTER, Counter(2)).unwrap();
    assert_invalidations(&mut app, &[(window, placement, publication)]);

    let draft = app.begin_window_publication(&authority, window).unwrap();
    let mut successful = app.begin_view_render(&draft, placement).unwrap();
    assert_eq!(
        successful
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        2
    );
    assert!(successful.id().sequence() > second.sequence());
    drop(successful);
    drop(draft);

    app.remove_resource(window, COUNTER).unwrap();
    app.provide_resource(window, COUNTER, Counter(3)).unwrap();
    assert_invalidations(&mut app, &[]);
}

#[test]
fn only_a_committed_render_that_omits_the_resource_clears_missing_interest() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(43), "required Resource omission window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (current_publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    record_required_counter_miss(&mut app, &authority, window, placement);
    let abandoned = app.begin_window_publication(&authority, window).unwrap();
    let abandoned_attempt = app.begin_view_render(&abandoned, placement).unwrap();
    let abandoned = app
        .prepare_window_publication(&authority, abandoned, vec![abandoned_attempt.seal()])
        .unwrap();
    drop(abandoned);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(current_publication)
    );

    app.provide_resource(window, COUNTER, Counter(1)).unwrap();
    assert_invalidations(&mut app, &[(window, placement, current_publication)]);
    app.remove_resource(window, COUNTER).unwrap();

    record_required_counter_miss(&mut app, &authority, window, placement);
    let committed = app.begin_window_publication(&authority, window).unwrap();
    let committed_publication = committed.id();
    let committed_attempt = app.begin_view_render(&committed, placement).unwrap();
    let committed = app
        .prepare_window_publication(&authority, committed, vec![committed_attempt.seal()])
        .unwrap();
    drop(unsafe { committed.publish_code_free_for_test() });
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(committed_publication)
    );

    app.provide_resource(window, COUNTER, Counter(2)).unwrap();
    assert_invalidations(&mut app, &[]);
}

#[test]
fn scheduled_missing_interest_moves_to_the_new_current_head() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(
            window_key(44),
            "required Resource head migration window",
            None,
        )
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (_, placements) = publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    let older = app.begin_window_publication(&authority, window).unwrap();
    let older_attempt = app.begin_view_render(&older, placement).unwrap().seal();
    record_required_counter_miss(&mut app, &authority, window, placement);
    app.provide_resource(window, COUNTER, Counter(1)).unwrap();

    let newer_head = older.id();
    let older = app
        .prepare_window_publication(&authority, older, vec![older_attempt])
        .unwrap();
    drop(unsafe { older.publish_code_free_for_test() });

    assert_invalidations(&mut app, &[(window, placement, newer_head)]);
}

#[test]
fn aborted_attempts_cannot_record_or_clear_missing_interest() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(45), "aborted required Resource window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    let aborted = app.begin_window_publication(&authority, window).unwrap();
    let mut aborted_attempt = app.begin_view_render(&aborted, placement).unwrap();
    drop(aborted);
    assert!(matches!(
        aborted_attempt.read_resource(COUNTER, |counter| counter.0),
        Err(WindowPublicationError::Resource(
            ResourceError::Missing { .. }
        ))
    ));
    drop(aborted_attempt);
    app.provide_resource(window, COUNTER, Counter(1)).unwrap();
    assert_invalidations(&mut app, &[]);
    app.remove_resource(window, COUNTER).unwrap();

    let valid = app.begin_window_publication(&authority, window).unwrap();
    let mut valid_attempt = app.begin_view_render(&valid, placement).unwrap();
    let stale = app.begin_window_publication(&authority, window).unwrap();
    let mut stale_attempt = app.begin_view_render(&stale, placement).unwrap();
    drop(stale);
    assert!(matches!(
        valid_attempt.read_resource(COUNTER, |counter| counter.0),
        Err(WindowPublicationError::Resource(
            ResourceError::Missing { .. }
        ))
    ));
    drop(valid_attempt);
    drop(valid);
    assert_eq!(
        stale_attempt
            .read_optional_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        None
    );
    drop(stale_attempt);

    app.provide_resource(window, COUNTER, Counter(2)).unwrap();
    assert_invalidations(&mut app, &[(window, placement, publication)]);
}

#[test]
fn stale_attempt_cannot_rearm_interest_after_a_newer_head_commits() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(46), "stale required Resource window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (_, placements) = publish_new_placements(&mut app, &authority, window, &[entity.id()]);
    let placement = placements[0];

    let stale = app.begin_window_publication(&authority, window).unwrap();
    let mut stale_attempt = app.begin_view_render(&stale, placement).unwrap();
    let current = app.begin_window_publication(&authority, window).unwrap();
    let current_attempt = app.begin_view_render(&current, placement).unwrap();
    let current = app
        .prepare_window_publication(&authority, current, vec![current_attempt.seal()])
        .unwrap();
    drop(unsafe { current.publish_code_free_for_test() });

    assert!(matches!(
        stale_attempt.read_resource(COUNTER, |counter| counter.0),
        Err(WindowPublicationError::Resource(
            ResourceError::Missing { .. }
        ))
    ));
    drop(stale_attempt);
    drop(stale);
    app.provide_resource(window, COUNTER, Counter(1)).unwrap();

    assert_invalidations(&mut app, &[]);
}

#[test]
fn scope_rebind_clears_required_missing_interest() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let workspace = app
        .create_workspace_scope(workspace_key(9), "replacement workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(40), "rebound required Resource window", None)
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let (_, placements) = publish_new_placements(&mut app, &authority, window, &[entity.id()]);

    record_required_counter_miss(&mut app, &authority, window, placements[0]);
    app.reattach_window_scope(window, Some(workspace)).unwrap();
    app.provide_resource(workspace, COUNTER, Counter(1))
        .unwrap();

    assert_invalidations(&mut app, &[]);
}

#[test]
fn detach_and_retirement_clear_required_missing_interests() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let detached_window = app
        .create_window_scope(window_key(41), "detached required Resource window", None)
        .unwrap();
    let retired_window = app
        .create_window_scope(window_key(42), "retired required Resource window", None)
        .unwrap();
    let detached_entity = app.new_entity(0_u64).unwrap();
    let retired_entity = app.new_entity(1_u64).unwrap();
    let (detached_publication, detached_placements) = publish_new_placements(
        &mut app,
        &authority,
        detached_window,
        &[detached_entity.id()],
    );
    let (_, retired_placements) =
        publish_new_placements(&mut app, &authority, retired_window, &[retired_entity.id()]);

    record_required_counter_miss(
        &mut app,
        &authority,
        detached_window,
        detached_placements[0],
    );
    record_required_counter_miss(&mut app, &authority, retired_window, retired_placements[0]);

    drop(detached_entity);
    assert_invalidations(
        &mut app,
        &[(
            detached_window,
            detached_placements[0],
            detached_publication,
        )],
    );
    app.close_ui_managed_window_scope(&authority, retired_window)
        .unwrap();
    app.provide_resource(app.app_scope(), COUNTER, Counter(1))
        .unwrap();

    assert_invalidations(&mut app, &[]);
}

#[test]
fn optional_resource_presence_is_read_and_published_as_a_dependency() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(23), "window", None)
        .unwrap();
    app.provide_resource(window, COUNTER, Counter(7)).unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();

    assert_eq!(
        attempt
            .read_optional_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        Some(7)
    );
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    app.update_resource(window, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_invalidations(&mut app, &[(window, placement, publication)]);
}

#[test]
fn omitted_current_placement_is_reclaimed_only_after_swap_retirement() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(window_key(16), "window", None)
        .unwrap();
    let old_owner = app.new_entity(0_u64).unwrap();
    let replacement_owner = app.new_entity(1_u64).unwrap();
    let (old_publication, placements) =
        publish_new_placements(&mut app, &authority, window, &[old_owner.id()]);
    let old = placements[0];
    let old_rank = app.view_placement_rank(old).unwrap();

    let replacement_draft = app.begin_window_publication(&authority, window).unwrap();
    let replacement = app
        .create_view_placement(&replacement_draft, replacement_owner.id())
        .unwrap();
    assert!(app.view_placement_rank(replacement).unwrap() > old_rank);
    let replacement_attempt = app
        .begin_view_render(&replacement_draft, replacement)
        .unwrap()
        .seal();
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(old_publication)
    );
    let prepared = app
        .prepare_window_publication(&authority, replacement_draft, vec![replacement_attempt])
        .unwrap();
    let replacement_publication = prepared.id();
    let swap = unsafe { prepared.publish_code_free_for_test() };
    drop(swap);

    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(replacement_publication)
    );
    let probe = app.begin_window_publication(&authority, window).unwrap();
    assert!(app.begin_view_render(&probe, old).is_err());
    assert!(app.begin_view_render(&probe, replacement).is_ok());
    drop(probe);

    assert!(matches!(
        app.view_placement_rank(old),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert!(app.view_placement_rank(replacement).is_ok());
}
