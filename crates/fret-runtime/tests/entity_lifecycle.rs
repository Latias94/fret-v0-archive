use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::rc::Rc;

use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::entity::EntityError;
use fret_runtime::handler::{HandlerCategory, HandlerError, HandlerRoute, HandlerTarget};
use fret_runtime::owner::OwnerState;
use fret_runtime::restart::RuntimeRestartReason;

struct EntityCallbackPanic;
struct EntityOwnerReapPanic;

struct PanickingEntityOwnerValue(Rc<Cell<u32>>);

impl Drop for PanickingEntityOwnerValue {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic_any(EntityOwnerReapPanic);
    }
}

#[test]
fn entities_have_independent_identity_and_targeted_updates() {
    let mut app = Application::new();
    let first = app.new_entity(10_u32).unwrap();
    let second = app.new_entity(10_u32).unwrap();

    assert_ne!(first.id(), second.id());

    first
        .update(&mut app, |value, cx| {
            *value += 5;
            assert_eq!(cx.entity_id(), first.id());
        })
        .unwrap();

    assert_eq!(first.read(&app, |value| *value).unwrap(), 15);
    assert_eq!(second.read(&app, |value| *value).unwrap(), 10);
    assert_eq!(app.take_changed_entities(), vec![first.id()]);
}

#[test]
fn entity_equality_uses_runtime_scoped_generational_identity() {
    let mut first_app = Application::new();
    let mut second_app = Application::new();
    let first = first_app.new_entity(1_u32).unwrap();
    let clone = first.clone();
    let independent = first_app.new_entity(1_u32).unwrap();
    let foreign = second_app.new_entity(1_u32).unwrap();

    assert_eq!(first, clone);
    assert_ne!(first, independent);
    assert_ne!(first, foreign);
}

#[test]
fn strong_weak_and_last_strong_release_are_deterministic() {
    struct DropProbe(Rc<Cell<u32>>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let entity = app.new_entity(DropProbe(drops.clone())).unwrap();
    let clone = entity.clone();
    let weak = entity.downgrade();

    drop(entity);
    assert!(weak.upgrade().is_some());
    assert_eq!(drops.get(), 0);

    drop(clone);
    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 1);
}

#[test]
fn stale_entity_generation_never_resolves_a_reused_slot() {
    let mut app = Application::new();
    let first = app.new_entity(1_u32).unwrap();
    let first_id = first.id();
    let stale = first.downgrade();
    drop(first);

    let replacement = app.new_entity(2_u32).unwrap();
    assert_ne!(replacement.id(), first_id);
    assert!(stale.upgrade().is_none());
    assert_eq!(replacement.read(&app, |value| *value).unwrap(), 2);
}

#[test]
fn same_entity_reentry_fails_instead_of_exposing_the_store() {
    let mut app = Application::new();
    let entity = app.new_entity(0_u32).unwrap();

    entity
        .update(&mut app, |value, cx| {
            *value += 1;
            let error = cx.update(&entity, |nested, _| *nested += 1).unwrap_err();
            assert_eq!(
                error,
                EntityError::AlreadyUpdating {
                    entity: entity.id(),
                }
            );
        })
        .unwrap();

    assert_eq!(entity.read(&app, |value| *value).unwrap(), 1);
}

#[test]
fn update_unwind_restores_runtime_invariants() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let revision = entity.revision(&app).unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = entity.update(&mut app, |value, _| {
            *value = 2;
            panic!("intentional update panic");
        });
    }));
    assert!(panic.is_err());
    assert_eq!(entity.revision(&app).unwrap(), revision + 1);
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 2);

    entity.update(&mut app, |value, _| *value = 3).unwrap();
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 3);
}

#[test]
fn an_entity_cannot_be_used_with_another_application() {
    let mut first_app = Application::new();
    let mut second_app = Application::new();
    let entity = first_app.new_entity(1_u32).unwrap();

    assert_eq!(
        entity
            .update(&mut second_app, |value, _| *value += 1)
            .unwrap_err(),
        EntityError::WrongApplication
    );
}

#[test]
fn entity_value_drop_can_release_another_entity_without_store_reentry() {
    struct OwnsEntity {
        _inner: fret_runtime::Entity<u32>,
    }

    let mut app = Application::new();
    let inner = app.new_entity(1_u32).unwrap();
    let weak = inner.downgrade();
    let outer = app.new_entity(OwnsEntity { _inner: inner }).unwrap();

    drop(outer);
    assert!(weak.upgrade().is_none());
}

#[test]
fn entity_reads_and_updates_hold_active_execution_leases_through_unwind_cleanup() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    let read_panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = entity.read(&app, |_| {
            assert_eq!(
                app.census().count(origin, CodeCarrierKind::ActiveExecution),
                1
            );
            panic!("intentional read panic");
        });
    }));
    assert!(read_panic.is_err());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );

    entity
        .update(&mut app, |_, cx| {
            assert_eq!(cx.entity_id(), entity.id());
        })
        .unwrap();
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
}

#[test]
fn entity_callback_panic_remains_primary_when_final_owner_reap_panics() {
    let mut app = Application::new();
    let reaper_drops = Rc::new(Cell::new(0));
    let pending = app
        .new_entity(PanickingEntityOwnerValue(Rc::clone(&reaper_drops)))
        .unwrap();
    let pending_origin = app.entity_origin(pending.id()).unwrap();
    let blocker = app
        .begin_frame(pending_origin, "pending Entity owner blocker")
        .unwrap();
    drop(pending);
    assert_eq!(reaper_drops.get(), 0);

    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = entity.update(&mut app, move |_, _| -> () {
            let _blocker = blocker;
            panic_any(EntityCallbackPanic);
        });
    }))
    .expect_err("the Entity callback must unwind");

    assert!(panic.is::<EntityCallbackPanic>());
    assert_eq!(reaper_drops.get(), 0);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(
        app.owner_state(pending_origin.owner()),
        Ok(OwnerState::Closing)
    );
    assert_eq!(app.restart_reason(), None);

    let reaper_panic = catch_unwind(AssertUnwindSafe(|| app.poll_async_work()))
        .expect_err("the deferred owner-reap panic must surface at the later safe boundary");
    assert!(reaper_panic.is::<EntityOwnerReapPanic>());
    assert_eq!(reaper_drops.get(), 1);
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::AsyncWorkAccounting {
            owner: pending_origin.owner(),
        })
    );
}

#[test]
fn last_strong_release_drops_entity_owned_handlers_before_typed_state() {
    struct DropOrder {
        label: &'static str,
        order: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Drop for DropOrder {
        fn drop(&mut self) {
            self.order.borrow_mut().push(self.label);
        }
    }

    let order = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new();
    let entity = app
        .new_entity(DropOrder {
            label: "entity",
            order: order.clone(),
        })
        .unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Entity(entity.id()));
    let capture = DropOrder {
        label: "handler",
        order: order.clone(),
    };
    app.register_handler(origin, route, move |_| {
        let _ = &capture;
    })
    .unwrap();

    drop(entity);

    assert_eq!(&*order.borrow(), &["handler", "entity"]);
    assert!(app.check_epoch_empty(origin.epoch()).is_ok());
}

#[test]
fn handler_target_fails_closed_after_entity_release_without_losing_the_handler() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Entity(entity.id()));
    let handler = app.register_handler(app.origin(), route, |_| {}).unwrap();

    drop(entity);

    assert_eq!(
        app.invoke_handler(handler, route).unwrap_err(),
        HandlerError::TargetStale
    );
    app.unregister_handler(handler).unwrap();
}

#[test]
fn typed_state_drop_panic_poisons_its_owner_without_stranding_active_execution() {
    struct PanicOnDrop;

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("intentional typed-state drop panic");
        }
    }

    let mut app = Application::new();
    let entity = app.new_entity(PanicOnDrop).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| drop(entity)));

    assert!(panic.is_err());
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Poisoned
    );
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 1);
    assert!(app.check_epoch_empty(origin.epoch()).is_err());
}
