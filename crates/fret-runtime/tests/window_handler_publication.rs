use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::handler::{
    HandlerCategory, HandlerError, HandlerProtocolId, HandlerRoute, HandlerTarget,
};
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId, ScopeKey};
use fret_runtime::window_publication::{WindowHandlerKindId, WindowPublicationError};
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

const COUNTER: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_1001),
    "tests.window-handler-counter",
    ResourceScopes::ALL,
);
const ACTIVATE: WindowHandlerKindId = WindowHandlerKindId::from_u128(0x3444_1002);
const OTHER_KIND: WindowHandlerKindId = WindowHandlerKindId::from_u128(0x3444_1003);
const ACTIVATE_PROTOCOL: HandlerProtocolId = HandlerProtocolId::from_u128(0x3444_1004);

#[derive(Debug, Default, PartialEq, Eq)]
struct ViewState {
    total: u64,
}

struct PanickingCapture(Rc<Cell<u32>>);

impl Drop for PanickingCapture {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic!("intentional Window handler capture drop panic");
    }
}

struct DropCapture(Rc<Cell<u32>>);

impl Drop for DropCapture {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct PanickingEntityState(Rc<Cell<u32>>);

impl Drop for PanickingEntityState {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
        panic!("intentional pending-listener Entity drop panic");
    }
}

fn window(app: &mut Application, index: u128) -> ScopeId {
    app.create_window_scope(
        ScopeKey::from_u128(0x3444_2000 + index),
        "handler window",
        None,
    )
    .unwrap()
}

fn route(entity: fret_runtime::entity::EntityId) -> HandlerRoute {
    HandlerRoute::for_protocol(
        HandlerCategory::Event,
        HandlerTarget::Entity(entity),
        ACTIVATE_PROTOCOL,
    )
}

#[test]
fn published_handler_uses_window_scope_and_merges_entity_and_resource_invalidation() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 1);
    app.provide_resource(window, COUNTER, 10).unwrap();
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    assert_eq!(attempt.read_resource(COUNTER, |value| *value).unwrap(), 10);
    let pending = attempt
        .listener::<ViewState, u64, u64>(|view, increment, cx| {
            assert_eq!(cx.read_resource(COUNTER, |value| *value).unwrap(), 10);
            cx.update_resource(COUNTER, |value| *value += increment)
                .unwrap();
            view.total += increment;
            view.total
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);

    assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap();
    let binding = prepared.handler_bindings()[0].binding();
    drop(prepared.publish());

    assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(binding, ACTIVATE, 4)
            .unwrap(),
        4
    );
    assert_eq!(entity.read(&app, |view| view.total).unwrap(), 4);
    assert_eq!(
        app.read_resource(window, COUNTER, |value| *value).unwrap(),
        14
    );

    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), window);
    assert_eq!(invalidated[0].placement_id(), placement);
    assert_eq!(invalidated[0].publication_id(), publication);

    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
}

#[test]
fn same_kind_handlers_keep_exact_publication_local_sites_when_install_order_changes() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 12);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let first = attempt.listener::<ViewState, u64, u64>(|view, value, _| {
        view.total = 100 + value;
        view.total
    });
    let second = attempt.listener::<ViewState, u64, u64>(|view, value, _| {
        view.total = 200 + value;
        view.total
    });
    let first_site = first.site_id();
    let second_site = second.site_id();
    assert_ne!(first_site, second_site);

    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![
                second.bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL),
                first.bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL),
            ],
        )
        .unwrap();
    let bindings = prepared.handler_bindings();
    let first_binding = bindings
        .iter()
        .copied()
        .find(|binding| binding.site_id() == first_site)
        .unwrap()
        .binding();
    let second_binding = bindings
        .iter()
        .copied()
        .find(|binding| binding.site_id() == second_site)
        .unwrap()
        .binding();
    drop(prepared.publish());

    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(first_binding, ACTIVATE, 7)
            .unwrap(),
        107
    );
    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(second_binding, ACTIVATE, 9)
            .unwrap(),
        209
    );
}

#[test]
fn generic_handler_apis_cannot_bypass_window_publication_membership() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 2);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let pending = attempt
        .listener::<ViewState, u64, u64>(|view, increment, _| {
            view.total += increment;
            view.total
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap();
    let binding = prepared.handler_bindings()[0].binding();
    drop(prepared.publish());
    let handler = binding.handler_id();
    let route = route(entity.id());

    assert_eq!(
        app.invoke_typed_handler::<u64, u64>(handler, route, 1),
        Err(HandlerError::WindowPublicationCapabilityRequired)
    );
    assert_eq!(
        app.invoke_typed_handler_in_scope::<u64, u64>(handler, route, window, 1),
        Err(HandlerError::WindowPublicationCapabilityRequired)
    );
    assert_eq!(
        app.unregister_handler(handler),
        Err(HandlerError::WindowPublicationCapabilityRequired)
    );
    let origin = app.entity_origin(entity.id()).unwrap();
    assert!(matches!(
        app.replace_typed_handler::<u64, u64>(handler, origin, route, |_, value| value,),
        Err(HandlerError::WindowPublicationCapabilityRequired)
    ));
    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(binding, ACTIVATE, 2)
            .unwrap(),
        2
    );
    assert!(matches!(
        app.invoke_window_typed_handler::<u64, u64>(binding, OTHER_KIND, 1),
        Err(WindowPublicationError::HandlerKindMismatch { .. })
    ));
}

#[test]
fn aborted_candidate_binding_is_stale_and_releases_its_handler() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 3);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let pending = attempt.listener::<ViewState, (), ()>(|_, (), _| {}).bind(
        ACTIVATE,
        HandlerCategory::Event,
        ACTIVATE_PROTOCOL,
    );
    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap();
    let binding = prepared.handler_bindings()[0].binding();

    drop(prepared);

    assert_eq!(app.window_publication_head(window).unwrap(), None);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert!(matches!(
        app.invoke_window_typed_handler::<(), ()>(binding, ACTIVATE, ()),
        Err(WindowPublicationError::StalePublication { .. })
    ));
}

#[test]
fn head_replacement_invalidates_old_binding_before_retired_handler_cleanup() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 4);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app
        .create_view_placement(&first_draft, entity.id())
        .unwrap();
    let first_attempt = app.begin_view_render(&first_draft, placement).unwrap();
    let first_pending = first_attempt
        .listener::<ViewState, u64, u64>(|view, value, _| {
            view.total += value;
            view.total
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let first_prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            first_draft,
            vec![first_attempt.seal()],
            vec![first_pending],
        )
        .unwrap();
    let first_binding = first_prepared.handler_bindings()[0].binding();
    drop(first_prepared.publish());

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second_attempt = app.begin_view_render(&second_draft, placement).unwrap();
    let second_pending = second_attempt
        .listener::<ViewState, u64, u64>(|view, value, _| {
            view.total += value * 10;
            view.total
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let second_prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            second_draft,
            vec![second_attempt.seal()],
            vec![second_pending],
        )
        .unwrap();
    let second_binding = second_prepared.handler_bindings()[0].binding();
    let swap = second_prepared.publish();

    drop(swap);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
    assert!(matches!(
        app.invoke_window_typed_handler::<u64, u64>(first_binding, ACTIVATE, 1),
        Err(WindowPublicationError::StalePublication { .. })
    ));
    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(second_binding, ACTIVATE, 2)
            .unwrap(),
        20
    );
}

#[test]
fn one_entity_handler_resolves_resources_from_each_current_window() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let first_window = window(&mut app, 5);
    let second_window = window(&mut app, 6);
    app.provide_resource(first_window, COUNTER, 10).unwrap();
    app.provide_resource(second_window, COUNTER, 20).unwrap();
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();

    let mut bindings = Vec::new();
    for window in [first_window, second_window] {
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let pending = attempt
            .listener::<ViewState, (), u64>(|_, (), cx| {
                cx.read_resource(COUNTER, |value| *value).unwrap()
            })
            .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![pending],
            )
            .unwrap();
        bindings.push(prepared.handler_bindings()[0].binding());
        drop(prepared.publish());
    }

    assert_eq!(
        app.invoke_window_typed_handler::<(), u64>(bindings[0], ACTIVATE, ())
            .unwrap(),
        10
    );
    assert_eq!(
        app.invoke_window_typed_handler::<(), u64>(bindings[1], ACTIVATE, ())
            .unwrap(),
        20
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 2);

    app.shutdown_ui_managed_window_scopes(&authority, &[second_window, first_window])
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
}

#[test]
fn listener_panic_restores_entity_and_window_handler_registry() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 7);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let calls = Rc::new(Cell::new(0));
    let calls_in_handler = calls.clone();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let pending = attempt
        .listener::<ViewState, (), u64>(move |view, (), _| {
            let call = calls_in_handler.get();
            calls_in_handler.set(call + 1);
            view.total += 1;
            if call == 0 {
                panic!("intentional listener panic");
            }
            view.total
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap();
    let binding = prepared.handler_bindings()[0].binding();
    drop(prepared.publish());
    let revision = entity.revision(&app).unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.invoke_window_typed_handler::<(), u64>(binding, ACTIVATE, ());
    }));
    assert!(panic.is_err());
    assert_eq!(entity.revision(&app).unwrap(), revision + 1);
    assert_eq!(calls.get(), 1);

    assert_eq!(
        app.invoke_window_typed_handler::<(), u64>(binding, ACTIVATE, ())
            .unwrap(),
        2
    );
    assert_eq!(calls.get(), 2);
}

#[test]
fn entity_teardown_makes_binding_stale_and_publication_cleanup_tolerates_missing_slot() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 8);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let pending = attempt.listener::<ViewState, (), ()>(|_, (), _| {}).bind(
        ACTIVATE,
        HandlerCategory::Event,
        ACTIVATE_PROTOCOL,
    );
    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![pending],
        )
        .unwrap();
    let binding = prepared.handler_bindings()[0].binding();
    drop(prepared.publish());

    drop(entity);

    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 0);
    assert!(matches!(
        app.invoke_window_typed_handler::<(), ()>(binding, ACTIVATE, ()),
        Err(WindowPublicationError::Handler(HandlerError::Stale { .. }))
    ));
    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();
    assert_eq!(app.restart_reason(), None);
}

#[test]
fn handler_drop_panic_keeps_failed_carrier_and_continues_sibling_cleanup() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 9);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let panicking_drops = Rc::new(Cell::new(0));
    let sibling_drops = Rc::new(Cell::new(0));
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let panicking_capture = PanickingCapture(panicking_drops.clone());
    let sibling_capture = DropCapture(sibling_drops.clone());
    let first = attempt
        .listener::<ViewState, (), ()>(move |_, (), _| {
            let _ = &panicking_capture;
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let second = attempt
        .listener::<ViewState, (), ()>(move |_, (), _| {
            let _ = &sibling_capture;
        })
        .bind(OTHER_KIND, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![first, second],
        )
        .unwrap();
    drop(prepared.publish());

    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();

    assert_eq!(panicking_drops.get(), 1);
    assert_eq!(sibling_drops.get(), 1);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::CodeRegistry),
        1,
        "the failed destructor carrier must remain visible to epoch safety"
    );
    assert!(matches!(
        app.restart_reason(),
        Some(
            fret_runtime::restart::RuntimeRestartReason::UiPublicationHandlerCleanupPanicked {
                window: failed_window,
                publication: failed_publication,
            }
        ) if failed_window == window && failed_publication == publication
    ));
}

#[test]
fn dropping_an_uninstalled_listener_reaps_an_owner_blocked_after_render_pin_release() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 10);
    app.provide_resource(window, COUNTER, 10).unwrap();
    let entity = app.new_entity(ViewState::default()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let mut attempt = app.begin_view_render(&draft, placement).unwrap();
    assert_eq!(attempt.read_resource(COUNTER, |value| *value).unwrap(), 10);
    let retained_entity = entity.clone();
    let pending = attempt
        .listener::<ViewState, (), ()>(move |_, (), _| {
            let _ = &retained_entity;
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let attempt = attempt.seal();

    drop(entity);
    app.update_resource(window, COUNTER, |value, _| *value += 1)
        .unwrap();
    match app.prepare_window_publication_with_handlers(
        &authority,
        draft,
        vec![attempt],
        vec![pending],
    ) {
        Err(WindowPublicationError::ResourceDependencyChanged { .. }) => {}
        Err(error) => panic!("expected stale Resource dependency, got {error:?}"),
        Ok(_) => panic!("expected stale Resource dependency, got a prepared publication"),
    }

    assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::TypedState),
        0,
        "the final blocking carrier must rerun pending owner teardown"
    );
}

#[test]
fn uninstalled_listener_cleanup_isolates_a_newly_unblocked_entity_drop_panic() {
    let mut app = Application::new();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app, 11);
    let entity_drops = Rc::new(Cell::new(0));
    let entity = app
        .new_entity(PanickingEntityState(entity_drops.clone()))
        .unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let pending = attempt
        .listener::<PanickingEntityState, (), ()>(|_, (), _| {})
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let attempt = attempt.seal();

    drop(entity);
    drop(attempt);
    let cleanup = catch_unwind(AssertUnwindSafe(|| drop(pending)));

    assert!(cleanup.is_ok());
    assert_eq!(entity_drops.get(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::TypedState),
        1,
        "a failed Entity destructor must remain visible to epoch safety"
    );
    assert!(app.restart_reason().is_some());
}
