mod support;

use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::handler::{
    HandlerCategory, HandlerError, HandlerProtocolId, HandlerRoute, HandlerTarget,
};
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId, ScopeKey};
use fret_runtime::window_publication::{
    WindowHandlerKindId, WindowPublicationError, WindowUiAuthority,
};
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use support::PublishCodeFreeForTest;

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

fn acquire_window_ui_authority(app: &mut Application) -> WindowUiAuthority {
    // SAFETY: this mechanism test owns the complete Application/Window publication lifecycle.
    unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap()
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
fn window_root_handler_publishes_without_forging_a_view_placement() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = window(&mut app, 13);
    app.provide_resource(window, COUNTER, 10).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let pending = draft
        .stateless_handler::<u64, u64>(|cx, increment| {
            cx.read_resource(COUNTER, |value| *value).unwrap() + increment
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);

    let prepared = app
        .prepare_window_publication_with_handlers(&authority, draft, Vec::new(), vec![pending])
        .unwrap();
    let binding = prepared.handler_bindings()[0].binding();
    drop(unsafe { prepared.publish_code_free_for_test() });

    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(binding, ACTIVATE, 4)
            .unwrap(),
        14
    );
    app.close_ui_managed_window_scope(&authority, window)
        .unwrap();
}

#[test]
fn window_root_handler_from_another_publication_is_rejected() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let source_window = window(&mut app, 17);
    let target_window = window(&mut app, 18);
    let source_draft = app
        .begin_window_publication(&authority, source_window)
        .unwrap();
    let source_publication = source_draft.id();
    let pending = source_draft.stateless_handler::<(), ()>(|_, ()| {}).bind(
        ACTIVATE,
        HandlerCategory::Event,
        ACTIVATE_PROTOCOL,
    );
    let target_draft = app
        .begin_window_publication(&authority, target_window)
        .unwrap();

    assert!(matches!(
        app.prepare_window_publication_with_handlers(
            &authority,
            target_draft,
            Vec::new(),
            vec![pending],
        ),
        Err(WindowPublicationError::PendingWindowRootHandlerPublicationMismatch {
            publication,
        }) if publication == source_publication
    ));
}

#[test]
fn failed_candidate_preserves_the_current_window_root_binding() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = window(&mut app, 14);
    app.provide_resource(window, COUNTER, 10).unwrap();
    let calls = Rc::new(Cell::new(0));

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let first_calls = calls.clone();
    let first_pending = first_draft
        .stateless_handler::<(), u32>(move |_, ()| {
            first_calls.set(first_calls.get() + 1);
            first_calls.get()
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let first_prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            first_draft,
            Vec::new(),
            vec![first_pending],
        )
        .unwrap();
    let first_binding = first_prepared.handler_bindings()[0].binding();
    drop(unsafe { first_prepared.publish_code_free_for_test() });
    assert_eq!(
        app.invoke_window_typed_handler::<(), u32>(first_binding, ACTIVATE, ())
            .unwrap(),
        1
    );

    let candidate_drops = Rc::new(Cell::new(0));
    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let entity = app.new_entity(ViewState::default()).unwrap();
    let placement = app
        .create_view_placement(&second_draft, entity.id())
        .unwrap();
    let mut attempt = app.begin_view_render(&second_draft, placement).unwrap();
    assert_eq!(attempt.read_resource(COUNTER, |value| *value).unwrap(), 10);
    let candidate_capture = DropCapture(candidate_drops.clone());
    let second_pending = second_draft
        .stateless_handler::<(), ()>(move |_, ()| {
            let _ = &candidate_capture;
        })
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    app.update_resource(window, COUNTER, |value, _| *value += 1)
        .unwrap();

    assert!(matches!(
        app.prepare_window_publication_with_handlers(
            &authority,
            second_draft,
            vec![attempt.seal()],
            vec![second_pending],
        ),
        Err(WindowPublicationError::ResourceDependencyChanged { .. })
    ));
    assert_eq!(candidate_drops.get(), 1);
    assert_eq!(
        app.invoke_window_typed_handler::<(), u32>(first_binding, ACTIVATE, ())
            .unwrap(),
        2
    );
}

#[test]
fn replacing_a_window_root_handler_makes_the_old_binding_stale() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = window(&mut app, 15);

    let first_draft = app.begin_window_publication(&authority, window).unwrap();
    let first = first_draft
        .stateless_handler::<u64, u64>(|_, value| value + 1)
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let first_prepared = app
        .prepare_window_publication_with_handlers(&authority, first_draft, Vec::new(), vec![first])
        .unwrap();
    let first_binding = first_prepared.handler_bindings()[0].binding();
    drop(unsafe { first_prepared.publish_code_free_for_test() });

    let second_draft = app.begin_window_publication(&authority, window).unwrap();
    let second = second_draft
        .stateless_handler::<u64, u64>(|_, value| value + 10)
        .bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL);
    let second_prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            second_draft,
            Vec::new(),
            vec![second],
        )
        .unwrap();
    let second_binding = second_prepared.handler_bindings()[0].binding();
    drop(unsafe { second_prepared.publish_code_free_for_test() });

    assert!(matches!(
        app.invoke_window_typed_handler::<u64, u64>(first_binding, ACTIVATE, 1),
        Err(WindowPublicationError::StalePublication { .. })
            | Err(WindowPublicationError::StaleHandlerBinding { .. })
    ));
    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(second_binding, ACTIVATE, 1)
            .unwrap(),
        11
    );
}

#[test]
fn window_root_and_entity_handlers_join_exact_sites_after_reverse_install_order() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
    let window = window(&mut app, 16);
    let entity = app.new_entity(ViewState::default()).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let root = draft.stateless_handler::<u64, u64>(|_, value| 1_000 + value);
    let root_site = root.site_id();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let entity_handler = attempt.listener::<ViewState, u64, u64>(|view, value, _| {
        view.total = 2_000 + value;
        view.total
    });
    let entity_site = entity_handler.site_id();
    assert_ne!(root_site, entity_site);

    let prepared = app
        .prepare_window_publication_with_handlers(
            &authority,
            draft,
            vec![attempt.seal()],
            vec![
                entity_handler.bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL),
                root.bind(ACTIVATE, HandlerCategory::Event, ACTIVATE_PROTOCOL),
            ],
        )
        .unwrap();
    let root_binding = prepared
        .handler_bindings()
        .iter()
        .copied()
        .find(|binding| binding.site_id() == root_site)
        .unwrap()
        .binding();
    let entity_binding = prepared
        .handler_bindings()
        .iter()
        .copied()
        .find(|binding| binding.site_id() == entity_site)
        .unwrap()
        .binding();
    drop(unsafe { prepared.publish_code_free_for_test() });

    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(root_binding, ACTIVATE, 7)
            .unwrap(),
        1_007
    );
    assert_eq!(
        app.invoke_window_typed_handler::<u64, u64>(entity_binding, ACTIVATE, 9)
            .unwrap(),
        2_009
    );
}

#[test]
fn published_handler_uses_window_scope_and_merges_entity_and_resource_invalidation() {
    let mut app = Application::new();
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { prepared.publish_code_free_for_test() });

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
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { prepared.publish_code_free_for_test() });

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
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { prepared.publish_code_free_for_test() });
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
    let authority = acquire_window_ui_authority(&mut app);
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
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { first_prepared.publish_code_free_for_test() });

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
    let swap = unsafe { second_prepared.publish_code_free_for_test() };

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
    let authority = acquire_window_ui_authority(&mut app);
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
        drop(unsafe { prepared.publish_code_free_for_test() });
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
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { prepared.publish_code_free_for_test() });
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
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { prepared.publish_code_free_for_test() });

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
    let authority = acquire_window_ui_authority(&mut app);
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
    drop(unsafe { prepared.publish_code_free_for_test() });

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
    let authority = acquire_window_ui_authority(&mut app);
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
    let authority = acquire_window_ui_authority(&mut app);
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
