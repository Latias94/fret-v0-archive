use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::handler::{HandlerCategory, HandlerError, HandlerRoute, HandlerTarget};
use fret_runtime::owner::{OwnerError, OwnerState};

#[test]
fn handler_invocation_is_census_accounted_and_unwind_safe() {
    let mut app = Application::new();
    let origin = app.origin();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let calls = Rc::new(Cell::new(0));
    let saw_active = Rc::new(Cell::new(false));
    let calls_in_handler = calls.clone();
    let saw_active_in_handler = saw_active.clone();

    let handler = app
        .register_handler(origin, route, move |cx| {
            saw_active_in_handler
                .set(cx.census().count(origin, CodeCarrierKind::ActiveExecution) == 1);
            let call = calls_in_handler.get();
            calls_in_handler.set(call + 1);
            if call == 0 {
                panic!("intentional handler panic");
            }
        })
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.invoke_handler(handler, route);
    }));
    assert!(panic.is_err());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );

    app.invoke_handler(handler, route).unwrap();
    assert!(saw_active.get());
    assert_eq!(calls.get(), 2);
}

#[test]
fn stale_handler_cannot_call_replacement_in_a_reused_slot() {
    let mut app = Application::new();
    let first_entity = app.new_entity(()).unwrap();
    let first_origin = app.entity_origin(first_entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Command, HandlerTarget::Application);
    let stale = app.register_handler(first_origin, route, |_| {}).unwrap();

    drop(first_entity);

    let replacement_entity = app.new_entity(()).unwrap();
    let replacement_origin = app.entity_origin(replacement_entity.id()).unwrap();
    let replacement_calls = Rc::new(Cell::new(0));
    let calls = replacement_calls.clone();
    let replacement = app
        .register_handler(replacement_origin, route, move |_| {
            calls.set(calls.get() + 1)
        })
        .unwrap();

    assert!(matches!(
        app.invoke_handler(stale, route),
        Err(HandlerError::Stale { .. })
    ));
    let wrong_route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    assert!(matches!(
        app.invoke_handler(stale, wrong_route),
        Err(HandlerError::Stale { .. })
    ));
    assert_eq!(replacement_calls.get(), 0);
    app.invoke_handler(replacement, route).unwrap();
    assert_eq!(replacement_calls.get(), 1);
}

#[test]
fn foreign_handler_cannot_unregister_a_local_handler_with_the_same_slot() {
    let mut first = Application::new();
    let mut second = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let local = first
        .register_handler(first.origin(), route, move |_| {
            calls_in_handler.set(calls_in_handler.get() + 1);
        })
        .unwrap();
    let foreign = second
        .register_handler(second.origin(), route, |_| {})
        .unwrap();

    assert!(matches!(
        first.unregister_handler(foreign),
        Err(HandlerError::Stale { .. })
    ));
    first.invoke_handler(local, route).unwrap();
    assert_eq!(calls.get(), 1);
}

#[test]
fn handler_resolution_validates_category_and_target() {
    let mut app = Application::new();
    let entity = app.new_entity(0_u32).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Entity(entity.id()));
    let handler = app.register_handler(app.origin(), route, |_| {}).unwrap();

    let wrong_category =
        HandlerRoute::new(HandlerCategory::Command, HandlerTarget::Entity(entity.id()));
    assert_eq!(
        app.invoke_handler(handler, wrong_category).unwrap_err(),
        HandlerError::CategoryMismatch
    );

    let wrong_target = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    assert_eq!(
        app.invoke_handler(handler, wrong_target).unwrap_err(),
        HandlerError::TargetMismatch
    );
}

#[test]
fn closing_owner_rejects_registration_and_handler_entry() {
    let mut app = Application::new();
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app.register_handler(origin, route, |_| {}).unwrap();

    let active = app.begin_frame(origin, "closing owner test").unwrap();
    drop(owner_entity);
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Closing);
    assert!(matches!(
        app.register_handler(origin, route, |_| {}),
        Err(HandlerError::Owner(_))
    ));
    assert!(matches!(
        app.invoke_handler(handler, route),
        Err(HandlerError::Owner(OwnerError::Closing { owner: actual })) if actual == owner
    ));
    drop(active);
}

#[test]
fn unregister_drops_captured_entities_without_holding_registry_borrow() {
    let mut app = Application::new();
    let entity = app.new_entity(0_u32).unwrap();
    let weak = entity.downgrade();
    let retained = entity.try_clone(&app).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app
        .register_handler(app.origin(), route, move |_| {
            let _ = &retained;
        })
        .unwrap();

    drop(entity);
    assert!(weak.upgrade(&app).unwrap().is_some());
    app.unregister_handler(handler).unwrap();
    assert!(weak.upgrade(&app).unwrap().is_none());
}

#[test]
fn foreign_entity_id_never_resolves_as_a_local_handler_target() {
    let mut first = Application::new();
    let mut second = Application::new();
    let _local = first.new_entity(0_u32).unwrap();
    let foreign = second.new_entity(0_u32).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Entity(foreign.id()));

    assert_eq!(
        first
            .register_handler(first.origin(), route, |_| {})
            .unwrap_err(),
        HandlerError::TargetStale
    );
}

#[test]
fn handler_updates_an_entity_without_holding_the_registry_borrow() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let target = entity.try_clone(&app).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Entity(entity.id()));
    let handler = app
        .register_handler(app.origin(), route, move |cx| {
            cx.update(&target, |value, _| *value += 1).unwrap();
        })
        .unwrap();

    app.invoke_handler(handler, route).unwrap();
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 2);
}

#[test]
fn same_handler_reentry_returns_busy() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let current = Rc::new(Cell::new(None));
    let current_in_handler = current.clone();
    let handler = app
        .register_handler(app.origin(), route, move |cx| {
            let error = cx
                .invoke_handler(current_in_handler.get().unwrap(), route)
                .unwrap_err();
            assert_eq!(error, HandlerError::Busy);
        })
        .unwrap();
    current.set(Some(handler));

    app.invoke_handler(handler, route).unwrap();
}

#[test]
fn handler_closing_its_owner_discards_the_taken_handler_and_reaps_the_owner() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();
    let retained = Rc::new(RefCell::new(Some(entity.try_clone(&app).unwrap())));
    let retained_in_handler = retained.clone();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app
        .register_handler(origin, route, move |_| {
            retained_in_handler.borrow_mut().take();
        })
        .unwrap();
    drop(entity);

    assert!(matches!(
        app.invoke_handler(handler, route),
        Err(HandlerError::Owner(OwnerError::Closing { owner: actual })) if actual == owner
    ));
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn handler_drop_panic_keeps_its_carrier_and_poisons_the_owner() {
    struct PanicOnDrop;

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("intentional handler capture drop panic");
        }
    }

    let mut app = Application::new();
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let captured = PanicOnDrop;
    app.register_handler(origin, route, move |_| {
        let _ = &captured;
    })
    .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| drop(owner_entity)));
    assert!(panic.is_err());
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Poisoned);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
}
