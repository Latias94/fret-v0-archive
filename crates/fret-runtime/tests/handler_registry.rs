use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::rc::Rc;

use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::handler::{
    HandlerCategory, HandlerError, HandlerProtocolId, HandlerRoute, HandlerTarget,
};
use fret_runtime::owner::{OwnerError, OwnerState};
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
use fret_runtime::{
    ClipboardToken, Entity, RuntimeEntryError, RuntimeRestartReason, ShareSheetToken, TimerToken,
};

const TYPED_PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x7465_7374_2d74_7970_6564);
const OTHER_PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x7465_7374_2d6f_7468_6572);

#[derive(Debug, PartialEq, Eq)]
struct HandlerResource(u32);

const HANDLER_RESOURCE: Resource<HandlerResource> = Resource::transient(
    ResourceId::from_u128(0x6861_6e64_6c65_722d_7265_736f_7572_6365),
    "tests.handler-resource",
    ResourceScopes::ALL,
);

struct CountDrop(Rc<Cell<usize>>);

impl Drop for CountDrop {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn handler_context_reads_entities_and_scoped_resources_without_application_access() {
    let mut app = Application::new();
    let scope = app.app_scope();
    app.provide_resource(scope, HANDLER_RESOURCE, HandlerResource(7))
        .unwrap();
    let entity = app.new_entity(11_u32).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_typed_handler::<(), u32>(app.origin(), route, move |cx, ()| {
            let entity_value = cx.read(&entity, |value| *value).unwrap();
            let resource_value = cx.read_resource(HANDLER_RESOURCE, |value| value.0).unwrap();
            entity_value + resource_value
        })
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<(), u32>(handler, route, ())
            .unwrap(),
        18
    );
}

#[test]
fn handler_invocation_uses_the_supplied_window_resource_scope() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window_scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x6861_6e64_6c65_722d_7363_6f70_652d_7769),
            "handler-window",
            None,
        )
        .unwrap();
    app.provide_resource(app_scope, HANDLER_RESOURCE, HandlerResource(1))
        .unwrap();
    app.provide_resource(window_scope, HANDLER_RESOURCE, HandlerResource(2))
        .unwrap();

    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_typed_handler::<(), u32>(app.origin(), route, |cx, ()| {
            cx.read_resource(HANDLER_RESOURCE, |value| value.0).unwrap()
        })
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<(), u32>(handler, route, ())
            .unwrap(),
        1
    );
    assert_eq!(
        app.invoke_typed_handler_in_scope::<(), u32>(handler, route, window_scope, ())
            .unwrap(),
        2
    );
}

#[test]
fn handler_context_reserves_ui_tokens_without_publishing_effects() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_typed_handler::<(), (TimerToken, ClipboardToken, ShareSheetToken)>(
            app.origin(),
            route,
            |cx, ()| {
                (
                    cx.reserve_timer_token(),
                    cx.reserve_clipboard_token(),
                    cx.reserve_share_sheet_token(),
                )
            },
        )
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<(), (TimerToken, ClipboardToken, ShareSheetToken)>(
            handler,
            route,
            (),
        )
        .unwrap(),
        (TimerToken(1), ClipboardToken(1), ShareSheetToken(1))
    );
    assert!(app.take_effects().accepted().is_empty());
}

#[test]
fn protocol_mismatch_is_rejected_before_user_code_runs() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let handler = app
        .register_typed_handler::<u32, u32>(app.origin(), route, move |_, payload| {
            calls_in_handler.set(calls_in_handler.get() + 1);
            payload + 1
        })
        .unwrap();
    let wrong_route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(OTHER_PROTOCOL);

    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(handler, wrong_route, 41)
            .unwrap_err(),
        HandlerError::ProtocolMismatch {
            expected: TYPED_PROTOCOL,
            actual: OTHER_PROTOCOL,
        }
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn payload_type_mismatch_for_the_same_protocol_is_explicit_and_side_effect_free() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let handler = app
        .register_typed_handler::<u32, u32>(app.origin(), route, move |_, payload| {
            calls_in_handler.set(calls_in_handler.get() + 1);
            payload + 1
        })
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<String, u32>(handler, route, "wrong type".to_owned())
            .unwrap_err(),
        HandlerError::PayloadTypeMismatch {
            protocol: TYPED_PROTOCOL,
        }
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn typed_handler_returns_its_typed_response() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_typed_handler::<u32, String>(app.origin(), route, |_, payload| {
            format!("response-{payload}")
        })
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<u32, String>(handler, route, 42)
            .unwrap(),
        "response-42"
    );
}

#[test]
fn typed_handler_replacement_is_generational_and_census_neutral() {
    let mut app = Application::new();
    let origin = app.origin();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let old_calls = Rc::new(Cell::new(0));
    let old_calls_in_handler = old_calls.clone();
    let old = app
        .register_typed_handler::<u32, u32>(origin, route, move |_, payload| {
            old_calls_in_handler.set(old_calls_in_handler.get() + 1);
            payload + 1
        })
        .unwrap();
    let new_calls = Rc::new(Cell::new(0));
    let new_calls_in_handler = new_calls.clone();

    let new = app
        .replace_typed_handler::<u32, u32>(old, origin, route, move |_, payload| {
            new_calls_in_handler.set(new_calls_in_handler.get() + 1);
            payload + 2
        })
        .unwrap();

    assert_ne!(new, old);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    assert!(matches!(
        app.invoke_typed_handler::<u32, u32>(old, route, 40),
        Err(HandlerError::Stale { handler }) if handler == old
    ));
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(new, route, 40)
            .unwrap(),
        42
    );
    assert_eq!(old_calls.get(), 0);
    assert_eq!(new_calls.get(), 1);
}

#[test]
fn typed_handler_replacement_rejects_signature_drift_without_retiring_old_id() {
    let mut app = Application::new();
    let origin = app.origin();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let old = app
        .register_typed_handler::<u32, u32>(origin, route, |_, payload| payload + 1)
        .unwrap();

    assert_eq!(
        app.replace_typed_handler::<String, u32>(old, origin, route, |_, payload| payload.len()
            as u32,)
            .unwrap_err(),
        HandlerError::PayloadTypeMismatch {
            protocol: TYPED_PROTOCOL,
        }
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(old, route, 41)
            .unwrap(),
        42
    );
}

#[test]
fn typed_handler_replacement_validation_failures_leave_source_registered() {
    let mut app = Application::new();
    let origin = app.origin();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let old = app
        .register_typed_handler::<u32, u32>(origin, route, move |_, payload| {
            calls_in_handler.set(calls_in_handler.get() + 1);
            payload + 1
        })
        .unwrap();

    let stale_origin_entity = app.new_entity(()).unwrap();
    let stale_origin = app.entity_origin(stale_origin_entity.id()).unwrap();
    drop(stale_origin_entity);
    assert!(matches!(
        app.replace_typed_handler::<u32, u32>(old, stale_origin, route, |_, payload| payload + 2,),
        Err(HandlerError::Owner(OwnerError::Stale { .. }))
    ));
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(old, route, 1).unwrap(),
        2
    );

    let wrong_category = HandlerRoute::new(HandlerCategory::Command, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    assert_eq!(
        app.replace_typed_handler::<u32, u32>(old, origin, wrong_category, |_, payload| payload
            + 2,)
            .unwrap_err(),
        HandlerError::CategoryMismatch
    );
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(old, route, 2).unwrap(),
        3
    );

    let live_target = app.new_entity(()).unwrap();
    let wrong_target = HandlerRoute::new(
        HandlerCategory::Action,
        HandlerTarget::Entity(live_target.id()),
    )
    .with_protocol(TYPED_PROTOCOL);
    assert_eq!(
        app.replace_typed_handler::<u32, u32>(old, origin, wrong_target, |_, payload| payload + 2,)
            .unwrap_err(),
        HandlerError::TargetMismatch
    );
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(old, route, 3).unwrap(),
        4
    );

    let wrong_protocol = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(OTHER_PROTOCOL);
    assert_eq!(
        app.replace_typed_handler::<u32, u32>(old, origin, wrong_protocol, |_, payload| payload
            + 2,)
            .unwrap_err(),
        HandlerError::ProtocolMismatch {
            expected: TYPED_PROTOCOL,
            actual: OTHER_PROTOCOL,
        }
    );
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(old, route, 4).unwrap(),
        5
    );

    let stale_target_entity = app.new_entity(()).unwrap();
    let stale_target = stale_target_entity.id();
    drop(stale_target_entity);
    let stale_target_route =
        HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Entity(stale_target))
            .with_protocol(TYPED_PROTOCOL);
    assert_eq!(
        app.replace_typed_handler::<u32, u32>(
            old,
            origin,
            stale_target_route,
            |_, payload| payload + 2,
        )
        .unwrap_err(),
        HandlerError::TargetStale
    );
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(old, route, 5).unwrap(),
        6
    );
    assert_eq!(calls.get(), 5);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
}

#[test]
fn response_type_mismatch_is_rejected_before_user_code_runs() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let handler = app
        .register_typed_handler::<u32, u32>(app.origin(), route, move |_, payload| {
            calls_in_handler.set(calls_in_handler.get() + 1);
            payload + 1
        })
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<u32, String>(handler, route, 41)
            .unwrap_err(),
        HandlerError::ResponseTypeMismatch {
            protocol: TYPED_PROTOCOL,
        }
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn typed_handler_is_restored_after_callback_panic() {
    let mut app = Application::new();
    let origin = app.origin();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let handler = app
        .register_typed_handler::<u32, u32>(origin, route, move |_, payload| {
            let call = calls_in_handler.get();
            calls_in_handler.set(call + 1);
            if call == 0 {
                panic!("intentional typed handler panic");
            }
            payload + 1
        })
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.invoke_typed_handler::<u32, u32>(handler, route, 1);
    }));
    assert!(panic.is_err());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(handler, route, 1)
            .unwrap(),
        2
    );
    assert_eq!(calls.get(), 2);
}

#[test]
fn typed_handler_callback_panic_defers_entity_reaping_to_the_next_safe_boundary() {
    struct CallbackPanic;

    let mut app = Application::new();
    let entity_drops = Rc::new(Cell::new(0));
    let entity = app.new_entity(CountDrop(entity_drops.clone())).unwrap();
    let weak = entity.downgrade();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();
    let retained = Rc::new(RefCell::new(Some(entity.clone())));
    let retained_in_handler = retained.clone();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_typed_handler::<(), ()>(origin, route, move |_, ()| {
            let released = retained_in_handler.borrow_mut().take();
            drop(released);
            panic_any(CallbackPanic);
        })
        .unwrap();
    drop(entity);

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.invoke_typed_handler::<(), ()>(handler, route, ());
    }))
    .expect_err("the callback must panic");

    assert!(panic.is::<CallbackPanic>());
    assert!(weak.upgrade().is_none());
    assert_eq!(entity_drops.get(), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(app.owner_state(owner), Ok(OwnerState::Closing));

    let _ = app.poll_async_work();
    assert_eq!(entity_drops.get(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn stale_handler_is_rejected_before_payload_type_interpretation() {
    let mut app = Application::new();
    let first_entity = app.new_entity(()).unwrap();
    let first_origin = app.entity_origin(first_entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let stale = app
        .register_typed_handler::<u32, u32>(first_origin, route, |_, payload| payload + 1)
        .unwrap();
    drop(first_entity);

    let replacement_entity = app.new_entity(()).unwrap();
    let replacement_origin = app.entity_origin(replacement_entity.id()).unwrap();
    let replacement_calls = Rc::new(Cell::new(0));
    let calls_in_handler = replacement_calls.clone();
    let replacement = app
        .register_typed_handler::<u32, u32>(replacement_origin, route, move |_, payload| {
            calls_in_handler.set(calls_in_handler.get() + 1);
            payload + 1
        })
        .unwrap();

    assert!(matches!(
        app.invoke_typed_handler::<String, u32>(stale, route, "wrong type".to_owned()),
        Err(HandlerError::Stale { handler }) if handler == stale
    ));
    assert_eq!(replacement_calls.get(), 0);
    assert_eq!(
        app.invoke_typed_handler::<u32, u32>(replacement, route, 1)
            .unwrap(),
        2
    );
    assert_eq!(replacement_calls.get(), 1);
}

#[test]
fn handler_invocation_restores_census_and_registry_after_unwind() {
    let mut app = Application::new();
    let origin = app.origin();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();

    let handler = app
        .register_handler(origin, route, move |_| {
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
    let retained = entity.clone();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app
        .register_handler(app.origin(), route, move |_| {
            let _ = &retained;
        })
        .unwrap();

    drop(entity);
    assert!(weak.upgrade().is_some());
    app.unregister_handler(handler).unwrap();
    assert!(weak.upgrade().is_none());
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
    let target = entity.clone();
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
fn entity_typed_handler_does_not_keep_its_target_alive() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let weak = entity.downgrade();
    let origin = app.entity_origin(entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Entity(entity.id()))
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_entity_typed_handler::<u32, (), ()>(entity.id(), route, |_, (), _| {})
        .unwrap();

    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    drop(entity);

    assert!(weak.upgrade().is_none());
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert!(matches!(
        app.invoke_typed_handler::<(), ()>(handler, route, ()),
        Err(HandlerError::Stale { .. }) | Err(HandlerError::Owner(OwnerError::Stale { .. }))
    ));
}

#[test]
fn entity_typed_handler_rejects_target_type_mismatch_before_listener_runs() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Entity(entity.id()))
        .with_protocol(TYPED_PROTOCOL);
    let calls = Rc::new(Cell::new(0));
    let calls_in_listener = calls.clone();
    let handler = app
        .register_entity_typed_handler::<String, (), ()>(entity.id(), route, move |_, (), _| {
            calls_in_listener.set(calls_in_listener.get() + 1)
        })
        .unwrap();

    assert_eq!(
        app.invoke_typed_handler::<(), ()>(handler, route, ())
            .unwrap_err(),
        HandlerError::Entity(fret_runtime::entity::EntityError::TypeMismatch {
            entity: entity.id(),
        })
    );
    assert_eq!(calls.get(), 0);

    assert_eq!(
        app.invoke_typed_handler::<(), ()>(handler, route, ())
            .unwrap_err(),
        HandlerError::Entity(fret_runtime::entity::EntityError::TypeMismatch {
            entity: entity.id(),
        })
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn entity_typed_handler_panic_restores_entity_and_registry() {
    let mut app = Application::new();
    let entity = app.new_entity(0_u32).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Entity(entity.id()))
        .with_protocol(TYPED_PROTOCOL);
    let panic_once = Rc::new(Cell::new(true));
    let panic_in_listener = panic_once.clone();
    let handler = app
        .register_entity_typed_handler::<u32, (), u32>(entity.id(), route, move |value, (), _| {
            *value += 1;
            if panic_in_listener.replace(false) {
                panic!("intentional entity listener panic");
            }
            *value
        })
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.invoke_typed_handler::<(), u32>(handler, route, ());
    }));
    assert!(panic.is_err());
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 1);

    assert_eq!(
        app.invoke_typed_handler::<(), u32>(handler, route, ())
            .unwrap(),
        2
    );
    assert_eq!(entity.read(&app, |value| *value).unwrap(), 2);
}

#[test]
fn last_entity_lease_released_during_listener_update_closes_after_restore() {
    struct SelfOwned {
        lease: Option<Entity<SelfOwned>>,
        drops: Rc<Cell<u32>>,
    }

    impl Drop for SelfOwned {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let entity = app
        .new_entity(SelfOwned {
            lease: None,
            drops: drops.clone(),
        })
        .unwrap();
    entity
        .update(&mut app, |value, _| value.lease = Some(entity.clone()))
        .unwrap();
    let weak = entity.downgrade();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Entity(entity.id()))
        .with_protocol(TYPED_PROTOCOL);
    let handler = app
        .register_entity_typed_handler::<SelfOwned, (), ()>(entity.id(), route, |value, (), _| {
            drop(value.lease.take())
        })
        .unwrap();
    drop(entity);
    assert!(weak.upgrade().is_some());

    assert!(matches!(
        app.invoke_typed_handler::<(), ()>(handler, route, ()),
        Err(HandlerError::Owner(OwnerError::Closing { owner: actual })) if actual == owner
    ));

    assert!(weak.upgrade().is_none());
    assert_eq!(drops.get(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn handler_closing_its_owner_discards_the_taken_handler_and_reaps_the_owner() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();
    let retained = Rc::new(RefCell::new(Some(entity.clone())));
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
fn unregistering_the_final_handler_reaps_an_entity_released_by_its_capture() {
    let mut app = Application::new();
    let entity_drops = Rc::new(Cell::new(0));
    let entity = app.new_entity(CountDrop(entity_drops.clone())).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();
    let captured = entity.clone();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app
        .register_handler(origin, route, move |_| {
            let _ = &captured;
        })
        .unwrap();
    drop(entity);

    app.unregister_handler(handler).unwrap();

    assert_eq!(entity_drops.get(), 1);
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

#[test]
fn typed_handler_replacement_drop_panic_keeps_failed_carrier_and_requires_restart() {
    struct PanicOnDrop;

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            panic!("intentional replaced handler capture drop panic");
        }
    }

    let mut app = Application::new();
    let replacement_origin = app.origin();
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let captured = PanicOnDrop;
    let old = app
        .register_typed_handler::<u32, u32>(origin, route, move |_, payload| {
            let _ = &captured;
            payload + 1
        })
        .unwrap();
    let replacement_drops = Rc::new(Cell::new(0));
    let replacement_capture = CountDrop(replacement_drops.clone());

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.replace_typed_handler::<u32, u32>(
            old,
            replacement_origin,
            route,
            move |_, payload| {
                let _ = &replacement_capture;
                payload + 2
            },
        );
    }));

    assert!(panic.is_err());
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Poisoned);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    assert_eq!(
        app.census()
            .count(replacement_origin, CodeCarrierKind::CodeRegistry),
        0
    );
    assert_eq!(replacement_drops.get(), 1);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::CarrierValueDropPanicked { owner })
    );

    assert!(matches!(
        app.register_typed_handler::<u32, u32>(replacement_origin, route, |_, payload| payload + 3),
        Err(HandlerError::Runtime(RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::CarrierValueDropPanicked { owner: actual },
        })) if actual == owner
    ));
}

#[test]
fn replacement_owner_reaper_panic_does_not_commit_an_unreturned_handler() {
    struct PanicOnDrop(Rc<Cell<usize>>);

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
            panic!("intentional replacement owner reaper panic");
        }
    }

    let mut app = Application::new();
    let entity_drops = Rc::new(Cell::new(0));
    let entity = app.new_entity(PanicOnDrop(entity_drops.clone())).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();
    let captured = entity.clone();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let old = app
        .register_typed_handler::<u32, u32>(origin, route, move |_, payload| {
            let _ = &captured;
            payload + 1
        })
        .unwrap();
    drop(entity);

    let replacement_origin = app.origin();
    let replacement_drops = Rc::new(Cell::new(0));
    let replacement_capture = CountDrop(replacement_drops.clone());
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.replace_typed_handler::<u32, u32>(
            old,
            replacement_origin,
            route,
            move |_, payload| {
                let _ = &replacement_capture;
                payload + 2
            },
        );
    }));

    assert!(panic.is_err());
    assert_eq!(entity_drops.get(), 1);
    assert_eq!(replacement_drops.get(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert_eq!(
        app.census()
            .count(replacement_origin, CodeCarrierKind::CodeRegistry),
        0,
        "a replacement that was never returned must not remain installed",
    );
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Poisoned);
    assert!(app.restart_reason().is_some());
}

#[test]
fn typed_handler_replacement_cleanup_panic_preserves_primary_failure() {
    struct PanicOnDrop {
        message: &'static str,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for PanicOnDrop {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic!("{}", self.message);
        }
    }

    let mut app = Application::new();
    let old_owner_entity = app.new_entity(()).unwrap();
    let old_owner = app.entity_origin(old_owner_entity.id()).unwrap().owner();
    let old_origin = app.entity_origin(old_owner_entity.id()).unwrap();
    let replacement_owner_entity = app.new_entity(()).unwrap();
    let replacement_owner = app
        .entity_origin(replacement_owner_entity.id())
        .unwrap()
        .owner();
    let replacement_origin = app.entity_origin(replacement_owner_entity.id()).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Action, HandlerTarget::Application)
        .with_protocol(TYPED_PROTOCOL);
    let old_drops = Rc::new(Cell::new(0));
    let old_capture = PanicOnDrop {
        message: "primary old handler drop panic",
        drops: old_drops.clone(),
    };
    let old = app
        .register_typed_handler::<u32, u32>(old_origin, route, move |_, payload| {
            let _ = &old_capture;
            payload + 1
        })
        .unwrap();
    let replacement_drops = Rc::new(Cell::new(0));
    let replacement_capture = PanicOnDrop {
        message: "secondary replacement drop panic",
        drops: replacement_drops.clone(),
    };

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.replace_typed_handler::<u32, u32>(
            old,
            replacement_origin,
            route,
            move |_, payload| {
                let _ = &replacement_capture;
                payload + 2
            },
        );
    }))
    .unwrap_err();

    assert_eq!(
        panic.downcast_ref::<String>().map(String::as_str),
        Some("primary old handler drop panic")
    );
    assert_eq!(old_drops.get(), 1);
    assert_eq!(replacement_drops.get(), 1);
    assert_eq!(app.owner_state(old_owner).unwrap(), OwnerState::Poisoned);
    assert_eq!(
        app.owner_state(replacement_owner).unwrap(),
        OwnerState::Poisoned
    );
    assert_eq!(
        app.census()
            .count(old_origin, CodeCarrierKind::CodeRegistry),
        1
    );
    assert_eq!(
        app.census()
            .count(replacement_origin, CodeCarrierKind::CodeRegistry),
        1
    );
    assert_eq!(
        app.census()
            .count(old_origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(
        app.census()
            .count(replacement_origin, CodeCarrierKind::ActiveExecution),
        0
    );
}
