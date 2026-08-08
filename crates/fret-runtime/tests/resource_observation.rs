use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::rc::Rc;

use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::owner::OwnerState;
use fret_runtime::resource::{
    RejectedResource, Resource, ResourceError, ResourceId, ResourceRetention, ResourceSchema,
    ResourceScopes, ResourceSlot,
};
use fret_runtime::restart::RuntimeRestartReason;

struct ResourceCallbackPanic;
struct ResourceOwnerReapPanic;

struct PanickingResourceOwnerValue(Rc<Cell<u32>>);

impl Drop for PanickingResourceOwnerValue {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic_any(ResourceOwnerReapPanic);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Counter(u64);

struct DropCounter {
    value: u64,
    drops: Rc<Cell<u32>>,
}

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct OtherDropCounter {
    drops: Rc<Cell<u32>>,
}

impl Drop for OtherDropCounter {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

const COUNTER: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x4001),
    "tests.counter",
    ResourceScopes::ALL,
);

const OTHER_COUNTER: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x4002),
    "tests.other-counter",
    ResourceScopes::ALL,
);

const ABSENT_COUNTER: Resource<Counter> = Resource::transient(
    ResourceId::from_u128(0x4005),
    "tests.absent-counter",
    ResourceScopes::ALL,
);

const DROP_COUNTER: Resource<DropCounter> = Resource::transient(
    ResourceId::from_u128(0x4006),
    "tests.drop-counter",
    ResourceScopes::ALL,
);

const DROP_COUNTER_RENAMED: Resource<DropCounter> = Resource::new(
    DROP_COUNTER.id(),
    "tests.renamed-drop-counter",
    ResourceSchema::new("tests.drop-counter", 1),
    ResourceScopes::ALL,
    ResourceRetention::Transient,
);

const DROP_COUNTER_AS_OTHER: Resource<OtherDropCounter> =
    Resource::transient(DROP_COUNTER.id(), "tests.drop-counter", ResourceScopes::ALL);

fn rejection_reason<T>(result: Result<ResourceSlot<T>, Box<RejectedResource<T>>>) -> ResourceError {
    let rejected = result.expect_err("Resource provision should be rejected");
    let (reason, value) = (*rejected).into_parts();
    drop(value);
    reason
}

#[test]
fn shadowed_provider_changes_do_not_stale_the_nearer_observation() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4101),
            "window",
            None,
        )
        .unwrap();
    app.provide_resource(app_scope, COUNTER, Counter(1))
        .unwrap();
    app.provide_resource(window, COUNTER, Counter(10)).unwrap();
    let observation = app.observe_resource(window, COUNTER).unwrap();

    app.update_resource(app_scope, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();

    assert!(!observation.is_stale(&app).unwrap());
    app.remove_resource(window, COUNTER).unwrap();
    assert!(observation.is_stale(&app).unwrap());
}

#[test]
fn optional_absence_is_observed_and_installing_a_provider_stales_it() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let observation = app.observe_optional_resource(scope, COUNTER).unwrap();
    assert_eq!(observation.resolved_slot(), None);

    app.provide_resource(scope, COUNTER, Counter(1)).unwrap();

    assert!(observation.is_stale(&app).unwrap());
}

#[test]
fn provider_and_declaration_conflicts_leave_store_and_census_unchanged() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4104),
            "window",
            None,
        )
        .unwrap();
    let slot = app
        .provide_resource(app_scope, COUNTER, Counter(7))
        .unwrap();
    app.take_resource_changes();
    let revision = slot.revision(&app).unwrap();
    let origin = app.origin();
    let typed_state_count = app.census().count(origin, CodeCarrierKind::TypedState);

    assert!(matches!(
        rejection_reason(app.provide_resource(app_scope, COUNTER, Counter(99))),
        ResourceError::DuplicateProvider { resource, scope }
            if resource == COUNTER.id() && scope == app_scope
    ));

    let conflicts = [
        Resource::new(
            COUNTER.id(),
            "tests.renamed-counter",
            COUNTER.schema(),
            COUNTER.scopes(),
            COUNTER.retention(),
        ),
        Resource::new(
            COUNTER.id(),
            COUNTER.diagnostic_name(),
            ResourceSchema::new("tests.renamed-counter", 1),
            COUNTER.scopes(),
            COUNTER.retention(),
        ),
        Resource::new(
            COUNTER.id(),
            COUNTER.diagnostic_name(),
            ResourceSchema::new(COUNTER.schema().name(), 2),
            COUNTER.scopes(),
            COUNTER.retention(),
        ),
        Resource::new(
            COUNTER.id(),
            COUNTER.diagnostic_name(),
            COUNTER.schema(),
            ResourceScopes::new(true, false, true),
            COUNTER.retention(),
        ),
        Resource::new(
            COUNTER.id(),
            COUNTER.diagnostic_name(),
            COUNTER.schema(),
            COUNTER.scopes(),
            ResourceRetention::SnapshotBytes,
        ),
    ];
    for conflict in conflicts {
        assert!(matches!(
            rejection_reason(app.provide_resource(window, conflict, Counter(99))),
            ResourceError::DeclarationConflict { resource } if resource == COUNTER.id()
        ));
    }

    assert_eq!(
        app.read_resource(app_scope, COUNTER, |counter| counter.0)
            .unwrap(),
        7
    );
    assert_eq!(slot.revision(&app).unwrap(), revision);
    assert!(app.take_resource_changes().is_empty());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::TypedState),
        typed_state_count
    );
}

#[test]
fn rejected_provider_values_drop_once_without_invalidating_consumers() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4105),
            "window",
            None,
        )
        .unwrap();
    let slot = app
        .provide_resource(
            app_scope,
            DROP_COUNTER,
            DropCounter {
                value: 7,
                drops: drops.clone(),
            },
        )
        .unwrap();
    app.take_resource_changes();
    let revision = slot.revision(&app).unwrap();
    let origin = app.origin();
    let typed_state_count = app.census().count(origin, CodeCarrierKind::TypedState);
    let entity = app.new_entity(()).unwrap();
    let dependency = app
        .observe_resource(window, DROP_COUNTER)
        .unwrap()
        .dependency();
    app.commit_resource_dependencies(entity.id(), [dependency])
        .unwrap();

    assert!(matches!(
        rejection_reason(app.provide_resource(
            app_scope,
            DROP_COUNTER,
            DropCounter {
                value: 8,
                drops: drops.clone(),
            },
        )),
        ResourceError::DuplicateProvider { .. }
    ));
    assert!(matches!(
        rejection_reason(app.provide_resource(
            window,
            DROP_COUNTER_RENAMED,
            DropCounter {
                value: 9,
                drops: drops.clone(),
            },
        )),
        ResourceError::DeclarationConflict { .. }
    ));
    assert!(matches!(
        rejection_reason(app.provide_resource(
            window,
            DROP_COUNTER_AS_OTHER,
            OtherDropCounter {
                drops: drops.clone(),
            },
        )),
        ResourceError::TypeMismatch { .. }
    ));

    assert_eq!(drops.get(), 3);
    assert_eq!(
        app.read_resource(app_scope, DROP_COUNTER, |counter| counter.value)
            .unwrap(),
        7
    );
    assert_eq!(slot.revision(&app).unwrap(), revision);
    assert!(app.take_resource_changes().is_empty());
    assert!(app.take_changed_entities().is_empty());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::TypedState),
        typed_state_count
    );
}

#[test]
fn same_slot_reentry_is_busy_but_different_slots_can_be_accessed() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4103),
            "window",
            None,
        )
        .unwrap();
    let counter_slot = app.provide_resource(scope, COUNTER, Counter(1)).unwrap();
    let window_slot = app.provide_resource(window, COUNTER, Counter(10)).unwrap();
    app.take_resource_changes();
    let revision = counter_slot.revision(&app).unwrap();
    let nested_errors = Rc::new(RefCell::new(Vec::new()));
    let nested_errors_from_update = nested_errors.clone();

    app.update_resource(scope, COUNTER, |counter, cx| {
        nested_errors_from_update
            .borrow_mut()
            .push(cx.read_resource(scope, COUNTER, |_| ()).unwrap_err());
        nested_errors_from_update
            .borrow_mut()
            .push(cx.update_resource(scope, COUNTER, |_, _| ()).unwrap_err());
        let other = cx.read_resource(window, COUNTER, |other| other.0).unwrap();
        counter.0 += other;
    })
    .unwrap();

    assert!(
        nested_errors.borrow().iter().all(
            |error| matches!(error, ResourceError::Busy { slot } if *slot == counter_slot.id())
        )
    );
    assert_eq!(nested_errors.borrow().len(), 2);
    assert_ne!(counter_slot.id(), window_slot.id());
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        11
    );
    assert_eq!(counter_slot.revision(&app).unwrap(), revision + 1);
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), counter_slot.id());
}

#[test]
fn same_slot_revision_changes_stale_only_the_observed_revision() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let slot = app.provide_resource(scope, COUNTER, Counter(1)).unwrap();
    let old = app.observe_resource(scope, COUNTER).unwrap();

    app.update_resource(scope, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();

    assert!(old.is_stale(&app).unwrap());
    let fresh = app.observe_resource(scope, COUNTER).unwrap();
    assert_eq!(fresh.resolved_slot(), Some(slot.id()));
    assert_eq!(fresh.revision(), Some(old.revision().unwrap() + 1));
    assert!(!fresh.is_stale(&app).unwrap());
}

#[test]
fn resource_dependencies_deliver_precise_entity_invalidations() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace_a = app
        .create_workspace_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4201),
            "workspace-a",
        )
        .unwrap();
    let workspace_b = app
        .create_workspace_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4202),
            "workspace-b",
        )
        .unwrap();
    let moving_window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4203),
            "moving",
            Some(workspace_a),
        )
        .unwrap();
    let stable_window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4204),
            "stable",
            Some(workspace_a),
        )
        .unwrap();
    app.provide_resource(app_scope, COUNTER, Counter(1))
        .unwrap();
    app.provide_resource(workspace_a, COUNTER, Counter(2))
        .unwrap();
    app.provide_resource(workspace_b, COUNTER, Counter(3))
        .unwrap();
    app.provide_resource(app_scope, OTHER_COUNTER, Counter(10))
        .unwrap();

    let moving = app.new_entity(()).unwrap();
    let app_fallback = app.new_entity(()).unwrap();
    let stable = app.new_entity(()).unwrap();
    app.commit_resource_dependencies(
        moving.id(),
        [app.observe_resource(moving_window, COUNTER)
            .unwrap()
            .dependency()],
    )
    .unwrap();
    app.commit_resource_dependencies(
        app_fallback.id(),
        [app.observe_resource(moving_window, OTHER_COUNTER)
            .unwrap()
            .dependency()],
    )
    .unwrap();
    app.commit_resource_dependencies(
        stable.id(),
        [app.observe_resource(stable_window, COUNTER)
            .unwrap()
            .dependency()],
    )
    .unwrap();

    app.reattach_window_scope(moving_window, Some(workspace_b))
        .unwrap();

    assert_eq!(app.take_changed_entities(), [moving.id()]);
    app.commit_resource_dependencies(
        moving.id(),
        [app.observe_resource(moving_window, COUNTER)
            .unwrap()
            .dependency()],
    )
    .unwrap();

    app.update_resource(app_scope, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert!(app.take_changed_entities().is_empty());

    app.provide_resource(moving_window, COUNTER, Counter(20))
        .unwrap();
    assert_eq!(app.take_changed_entities(), [moving.id()]);
    app.commit_resource_dependencies(
        moving.id(),
        [app.observe_resource(moving_window, COUNTER)
            .unwrap()
            .dependency()],
    )
    .unwrap();

    app.remove_resource(moving_window, COUNTER).unwrap();
    assert_eq!(app.take_changed_entities(), [moving.id()]);
}

#[test]
fn stale_dependency_commit_is_atomic_in_every_input_position() {
    for stale_position in 0..3 {
        let mut app = Application::new();
        let scope = app.app_scope();
        app.provide_resource(scope, COUNTER, Counter(1)).unwrap();
        app.provide_resource(scope, OTHER_COUNTER, Counter(2))
            .unwrap();
        app.provide_resource(scope, ABSENT_COUNTER, Counter(3))
            .unwrap();
        app.take_resource_changes();
        let entity = app.new_entity(()).unwrap();
        let committed = app.observe_resource(scope, COUNTER).unwrap().dependency();
        app.commit_resource_dependencies(entity.id(), [committed])
            .unwrap();
        let failed_new = app
            .observe_resource(scope, OTHER_COUNTER)
            .unwrap()
            .dependency();
        let stale = app
            .observe_resource(scope, ABSENT_COUNTER)
            .unwrap()
            .dependency();
        app.update_resource(scope, ABSENT_COUNTER, |counter, _| counter.0 += 1)
            .unwrap();
        assert!(app.take_changed_entities().is_empty());
        let attempted = match stale_position {
            0 => [stale, failed_new, committed],
            1 => [failed_new, stale, committed],
            2 => [failed_new, committed, stale],
            _ => unreachable!(),
        };

        assert!(matches!(
            app.commit_resource_dependencies(entity.id(), attempted),
            Err(fret_runtime::resource::ResourceDependencyError::Stale {
                entity: stale_entity,
                resource,
                scope: stale_scope,
            }) if stale_entity == entity.id()
                && resource == ABSENT_COUNTER.id()
                && stale_scope == scope
        ));
        assert_eq!(app.take_changed_entities(), [entity.id()]);

        app.update_resource(scope, OTHER_COUNTER, |counter, _| counter.0 += 1)
            .unwrap();
        assert!(app.take_changed_entities().is_empty());
        app.update_resource(scope, ABSENT_COUNTER, |counter, _| counter.0 += 1)
            .unwrap();
        assert!(app.take_changed_entities().is_empty());
        app.update_resource(scope, COUNTER, |counter, _| counter.0 += 1)
            .unwrap();
        assert_eq!(
            app.take_changed_entities(),
            [entity.id()],
            "failed commit at input position {stale_position} replaced the old dependency set"
        );
    }
}

#[test]
fn successful_dependency_replacement_and_empty_commit_remove_old_indexes() {
    let mut app = Application::new();
    let scope = app.app_scope();
    app.provide_resource(scope, COUNTER, Counter(1)).unwrap();
    app.provide_resource(scope, OTHER_COUNTER, Counter(2))
        .unwrap();
    let entity = app.new_entity(()).unwrap();
    let counter = app.observe_resource(scope, COUNTER).unwrap().dependency();
    let other = app
        .observe_resource(scope, OTHER_COUNTER)
        .unwrap()
        .dependency();

    app.commit_resource_dependencies(entity.id(), [counter])
        .unwrap();
    app.commit_resource_dependencies(entity.id(), [other])
        .unwrap();
    app.update_resource(scope, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert!(app.take_changed_entities().is_empty());
    app.update_resource(scope, OTHER_COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert_eq!(app.take_changed_entities(), [entity.id()]);

    app.commit_resource_dependencies(entity.id(), []).unwrap();
    app.update_resource(scope, OTHER_COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    assert!(app.take_changed_entities().is_empty());
}

#[test]
fn required_and_optional_absence_share_the_same_invalidation_dependency() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let required_consumer = app.new_entity(()).unwrap();
    let optional_consumer = app.new_entity(()).unwrap();
    let absence = app
        .observe_optional_resource(scope, ABSENT_COUNTER)
        .unwrap()
        .dependency();
    assert!(matches!(
        app.read_resource(scope, ABSENT_COUNTER, |_| ()),
        Err(ResourceError::Missing { .. })
    ));
    app.commit_resource_dependencies(required_consumer.id(), [absence])
        .unwrap();
    app.commit_resource_dependencies(optional_consumer.id(), [absence])
        .unwrap();

    app.provide_resource(scope, ABSENT_COUNTER, Counter(1))
        .unwrap();

    assert_eq!(
        app.take_changed_entities(),
        [required_consumer.id(), optional_consumer.id()]
    );
}

#[test]
fn successful_updates_publish_one_latest_revision_after_restore() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let slot = app.provide_resource(scope, COUNTER, Counter(1)).unwrap();
    app.take_resource_changes();
    let initial_revision = slot.revision(&app).unwrap();

    app.update_resource(scope, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();
    app.update_resource(scope, COUNTER, |counter, _| counter.0 += 1)
        .unwrap();

    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        3
    );
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), slot.id());
    assert_eq!(changes[0].revision(), initial_revision + 2);
    assert!(app.take_resource_changes().is_empty());
}

#[test]
fn provider_removal_preserves_a_coalesced_invalidation_after_the_slot_is_gone() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let slot = app.provide_resource(scope, COUNTER, Counter(1)).unwrap();

    app.remove_resource(scope, COUNTER).unwrap();

    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), slot.id());
    assert_eq!(changes[0].resource_id(), COUNTER.id());
    assert_eq!(changes[0].scope(), scope);
    assert_eq!(changes[0].revision(), 1);
    assert!(!slot.is_live(&app));
}

#[test]
fn inserting_and_removing_an_override_each_publish_one_reresolution_change() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window = app
        .create_window_scope(
            fret_runtime::resource::ScopeKey::from_u128(0x4102),
            "window",
            None,
        )
        .unwrap();
    app.provide_resource(app_scope, COUNTER, Counter(1))
        .unwrap();
    app.take_resource_changes();
    let fallback = app.observe_resource(window, COUNTER).unwrap();

    let override_slot = app.provide_resource(window, COUNTER, Counter(2)).unwrap();

    assert!(fallback.is_stale(&app).unwrap());
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), override_slot.id());
    let overridden = app.observe_resource(window, COUNTER).unwrap();

    app.remove_resource(window, COUNTER).unwrap();

    assert!(overridden.is_stale(&app).unwrap());
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), override_slot.id());
    assert_eq!(
        app.read_resource(window, COUNTER, |counter| counter.0)
            .unwrap(),
        1
    );
}

#[test]
fn removed_and_reprovided_slots_keep_distinct_generations_and_changes() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let old_slot = app.provide_resource(scope, COUNTER, Counter(1)).unwrap();
    let old_observation = app.observe_resource(scope, COUNTER).unwrap();
    app.take_resource_changes();

    app.remove_resource(scope, COUNTER).unwrap();
    let new_slot = app.provide_resource(scope, COUNTER, Counter(2)).unwrap();

    assert_ne!(old_slot.id(), new_slot.id());
    assert!(!old_slot.is_live(&app));
    assert!(new_slot.is_live(&app));
    assert!(old_observation.is_stale(&app).unwrap());
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].slot(), old_slot.id());
    assert_eq!(changes[1].slot(), new_slot.id());
}

#[test]
fn read_panic_restores_the_slot_without_poisoning_or_notifying() {
    let mut app = Application::new();
    let scope = app.app_scope();
    app.provide_resource(scope, COUNTER, Counter(7)).unwrap();
    app.take_resource_changes();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        app.read_resource(scope, COUNTER, |_| -> () { panic!("read panic") })
            .unwrap();
    }));

    assert!(panic.is_err());
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        7
    );
    assert!(app.take_resource_changes().is_empty());
}

#[test]
fn resource_callback_panic_remains_primary_when_final_owner_reap_panics() {
    let mut app = Application::new();
    let scope = app.app_scope();
    app.provide_resource(scope, COUNTER, Counter(7)).unwrap();
    let reaper_drops = Rc::new(Cell::new(0));
    let pending = app
        .new_entity(PanickingResourceOwnerValue(Rc::clone(&reaper_drops)))
        .unwrap();
    let pending_origin = app.entity_origin(pending.id()).unwrap();
    let blocker = app
        .begin_frame(pending_origin, "pending Resource owner blocker")
        .unwrap();
    drop(pending);
    assert_eq!(reaper_drops.get(), 0);

    let resource_origin = app.origin();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.read_resource(scope, COUNTER, move |_| -> () {
            let _blocker = blocker;
            panic_any(ResourceCallbackPanic);
        });
    }))
    .expect_err("the Resource callback must unwind");

    assert!(panic.is::<ResourceCallbackPanic>());
    assert_eq!(reaper_drops.get(), 0);
    assert_eq!(
        app.census()
            .count(resource_origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(
        app.owner_state(pending_origin.owner()),
        Ok(OwnerState::Closing)
    );
    assert_eq!(app.restart_reason(), None);

    let reaper_panic = catch_unwind(AssertUnwindSafe(|| app.poll_async_work()))
        .expect_err("the deferred owner-reap panic must surface at the later safe boundary");
    assert!(reaper_panic.is::<ResourceOwnerReapPanic>());
    assert_eq!(reaper_drops.get(), 1);
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::AsyncWorkAccounting {
            owner: pending_origin.owner(),
        })
    );
}
