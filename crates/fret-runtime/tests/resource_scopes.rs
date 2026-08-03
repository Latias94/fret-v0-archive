use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use fret_runtime::application::Application;
use fret_runtime::owner::{OwnerError, OwnerState};
use fret_runtime::resource::{
    Resource, ResourceError, ResourceId, ResourceScopes, ScopeError, ScopeKey, ScopeKind,
    WorkspaceClosePolicy,
};
use fret_runtime::{Entity, RuntimeEntryError, RuntimeRestartReason};

#[derive(Debug, PartialEq, Eq)]
struct Label(&'static str);

const LABEL: Resource<Label> = Resource::transient(
    ResourceId::from_u128(0x1000),
    "tests.label",
    ResourceScopes::ALL,
);

const APP_ONLY_LABEL: Resource<Label> = Resource::transient(
    ResourceId::from_u128(0x1001),
    "tests.app-only-label",
    ResourceScopes::APP,
);

const LABEL_AS_STRING: Resource<String> =
    Resource::transient(LABEL.id(), "tests.label", ResourceScopes::ALL);

struct DropOrder {
    label: &'static str,
    log: Rc<RefCell<Vec<&'static str>>>,
}

impl Drop for DropOrder {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.label);
    }
}

const DROP_ORDER: Resource<DropOrder> = Resource::transient(
    ResourceId::from_u128(0x1002),
    "tests.drop-order",
    ResourceScopes::ALL,
);

struct PanicDropOrder {
    label: &'static str,
    log: Rc<RefCell<Vec<&'static str>>>,
    panic_on_drop: bool,
}

impl Drop for PanicDropOrder {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.label);
        if self.panic_on_drop {
            panic!("scope Resource drop panic");
        }
    }
}

const PANIC_DROP_ORDER: Resource<PanicDropOrder> = Resource::transient(
    ResourceId::from_u128(0x1003),
    "tests.panic-drop-order",
    ResourceScopes::ALL,
);

struct CountEntityDrop(Rc<Cell<usize>>);

impl Drop for CountEntityDrop {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct EntityHoldingResource {
    _entity: Entity<CountEntityDrop>,
}

const ENTITY_HOLDING_RESOURCE: Resource<EntityHoldingResource> = Resource::transient(
    ResourceId::from_u128(0x1004),
    "tests.entity-holding-resource",
    ResourceScopes::ALL,
);

fn workspace_key(index: u128) -> ScopeKey {
    ScopeKey::from_u128(0x2000 + index)
}

fn window_key(index: u128) -> ScopeKey {
    ScopeKey::from_u128(0x3000 + index)
}

fn read_label(app: &Application, scope: fret_runtime::resource::ScopeId) -> &'static str {
    app.read_resource(scope, LABEL, |label| label.0).unwrap()
}

#[test]
fn app_workspace_and_window_slots_are_distinct_and_resolve_nearest() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace_a = app
        .create_workspace_scope(workspace_key(1), "workspace-a")
        .unwrap();
    let workspace_b = app
        .create_workspace_scope(workspace_key(2), "workspace-b")
        .unwrap();
    let window = app
        .create_window_scope(window_key(1), "window", Some(workspace_a))
        .unwrap();

    let app_slot = app
        .provide_resource(app_scope, LABEL, Label("app"))
        .unwrap();
    let workspace_a_slot = app
        .provide_resource(workspace_a, LABEL, Label("workspace-a"))
        .unwrap();
    let workspace_b_slot = app
        .provide_resource(workspace_b, LABEL, Label("workspace-b"))
        .unwrap();
    let window_slot = app
        .provide_resource(window, LABEL, Label("window"))
        .unwrap();

    assert_ne!(app_slot.id(), workspace_a_slot.id());
    assert_ne!(workspace_a_slot.id(), workspace_b_slot.id());
    assert_ne!(workspace_b_slot.id(), window_slot.id());
    assert_eq!(read_label(&app, window), "window");

    app.remove_resource(window, LABEL).unwrap();
    assert_eq!(read_label(&app, window), "workspace-a");

    app.reattach_window_scope(window, Some(workspace_b))
        .unwrap();
    assert_eq!(read_label(&app, window), "workspace-b");

    app.reattach_window_scope(window, None).unwrap();
    assert_eq!(read_label(&app, window), "app");
}

#[test]
fn removing_the_final_resource_reaps_an_entity_released_by_its_value() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let entity_drops = Rc::new(Cell::new(0));
    let entity = app
        .new_entity(CountEntityDrop(entity_drops.clone()))
        .unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let owner = origin.owner();

    app.provide_resource(
        app_scope,
        ENTITY_HOLDING_RESOURCE,
        EntityHoldingResource {
            _entity: entity.clone(),
        },
    )
    .unwrap();
    drop(entity);

    app.remove_resource(app_scope, ENTITY_HOLDING_RESOURCE)
        .unwrap();

    assert_eq!(entity_drops.get(), 1);
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn window_reattachment_invalidates_only_observations_whose_resolution_changes() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace_a = app
        .create_workspace_scope(workspace_key(11), "workspace-a")
        .unwrap();
    let workspace_b = app
        .create_workspace_scope(workspace_key(12), "workspace-b")
        .unwrap();
    let moving_window = app
        .create_window_scope(window_key(11), "moving", Some(workspace_a))
        .unwrap();
    let stable_window = app
        .create_window_scope(window_key(12), "stable", Some(workspace_a))
        .unwrap();

    app.provide_resource(app_scope, LABEL, Label("app"))
        .unwrap();
    app.provide_resource(workspace_a, LABEL, Label("workspace-a"))
        .unwrap();
    app.provide_resource(workspace_b, LABEL, Label("workspace-b"))
        .unwrap();

    let moving = app.observe_resource(moving_window, LABEL).unwrap();
    let stable = app.observe_resource(stable_window, LABEL).unwrap();
    let app_observation = app.observe_resource(app_scope, LABEL).unwrap();

    app.reattach_window_scope(moving_window, Some(workspace_b))
        .unwrap();

    assert!(moving.is_stale(&app).unwrap());
    assert!(!stable.is_stale(&app).unwrap());
    assert!(!app_observation.is_stale(&app).unwrap());
    assert_eq!(read_label(&app, moving_window), "workspace-b");
}

#[test]
fn scope_close_is_explicit_and_stale_generations_never_resolve_reuse() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace = app
        .create_workspace_scope(workspace_key(21), "workspace")
        .unwrap();
    let detached_window = app
        .create_window_scope(window_key(21), "detached-later", Some(workspace))
        .unwrap();
    let closed_window = app
        .create_window_scope(window_key(22), "closed-first", Some(workspace))
        .unwrap();

    app.provide_resource(app_scope, LABEL, Label("app"))
        .unwrap();
    let detached_slot = app
        .provide_resource(detached_window, LABEL, Label("detached-window"))
        .unwrap();
    let closed_slot = app
        .provide_resource(closed_window, LABEL, Label("closed-window"))
        .unwrap();

    app.close_window_scope(closed_window).unwrap();
    assert!(!closed_slot.is_live(&app));
    assert!(detached_slot.is_live(&app));

    app.close_workspace_scope(workspace, WorkspaceClosePolicy::DetachWindows)
        .unwrap();
    assert_eq!(app.scope_kind(detached_window).unwrap(), ScopeKind::Window);
    assert_eq!(app.window_workspace(detached_window).unwrap(), None);
    assert_eq!(read_label(&app, detached_window), "detached-window");

    app.close_window_scope(detached_window).unwrap();
    let replacement = app
        .create_window_scope(window_key(21), "replacement", None)
        .unwrap();
    assert_ne!(detached_window, replacement);
    assert!(matches!(
        app.scope_kind(detached_window),
        Err(ScopeError::Stale { .. })
    ));
}

#[test]
fn closing_a_workspace_can_close_attached_windows_descendants_first() {
    let mut app = Application::new();
    let workspace = app
        .create_workspace_scope(workspace_key(31), "workspace")
        .unwrap();
    let first = app
        .create_window_scope(window_key(31), "first", Some(workspace))
        .unwrap();
    let second = app
        .create_window_scope(window_key(32), "second", Some(workspace))
        .unwrap();
    let first_slot = app.provide_resource(first, LABEL, Label("first")).unwrap();
    let second_slot = app
        .provide_resource(second, LABEL, Label("second"))
        .unwrap();

    app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        .unwrap();

    assert!(!first_slot.is_live(&app));
    assert!(!second_slot.is_live(&app));
    assert!(matches!(
        app.scope_kind(first),
        Err(ScopeError::Stale { .. })
    ));
    assert!(matches!(
        app.scope_kind(second),
        Err(ScopeError::Stale { .. })
    ));
    assert!(matches!(
        app.scope_kind(workspace),
        Err(ScopeError::Stale { .. })
    ));
}

#[test]
fn workspace_close_drops_window_resources_before_earlier_allocated_workspace_resources() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new();
    let workspace = app
        .create_workspace_scope(workspace_key(35), "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(35), "window", Some(workspace))
        .unwrap();
    app.provide_resource(
        workspace,
        DROP_ORDER,
        DropOrder {
            label: "workspace",
            log: log.clone(),
        },
    )
    .unwrap();
    app.provide_resource(
        window,
        DROP_ORDER,
        DropOrder {
            label: "window",
            log: log.clone(),
        },
    )
    .unwrap();

    app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        .unwrap();

    assert_eq!(&*log.borrow(), &["window", "workspace"]);
}

#[test]
fn scope_close_drop_panic_is_destructive_and_fail_closed() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window = app
        .create_window_scope(window_key(37), "window", None)
        .unwrap();
    let slot = app
        .provide_resource(
            window,
            PANIC_DROP_ORDER,
            PanicDropOrder {
                label: "window",
                log: log.clone(),
                panic_on_drop: true,
            },
        )
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| app.close_window_scope(window)));

    assert!(panic.is_err());
    assert_eq!(&*log.borrow(), &["window"]);
    assert!(!slot.is_live(&app));
    assert_eq!(app.scope_kind(window).unwrap(), ScopeKind::Window);
    assert!(matches!(
        app.read_optional_resource(window, PANIC_DROP_ORDER, |_| ()),
        Err(ResourceError::Runtime(RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::CarrierValueDropPanicked { owner },
        })) if owner == app.owner()
    ));
    assert!(matches!(
        app.close_window_scope(window),
        Err(ResourceError::Runtime(RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::CarrierValueDropPanicked { owner },
        })) if owner == app.owner()
    ));
    assert_eq!(app.owner_state(app.owner()).unwrap(), OwnerState::Poisoned);
    assert!(app.check_epoch_empty(app.code_epoch()).is_err());

    let rejected = app
        .provide_resource(app_scope, LABEL, Label("rejected"))
        .expect_err("the restart-only runtime must reject new Resources");
    assert!(matches!(
        rejected.reason(),
        ResourceError::Runtime(RuntimeEntryError::RestartPending {
            reason: RuntimeRestartReason::CarrierValueDropPanicked { owner },
        }) if *owner == app.owner()
    ));
    assert_eq!(&*log.borrow(), &["window"]);
}

fn application_shutdown_drop_order(reverse_insertion: bool) -> Vec<&'static str> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace = app
        .create_workspace_scope(workspace_key(36), "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(36), "window", Some(workspace))
        .unwrap();
    let scopes = if reverse_insertion {
        [
            (window, "window"),
            (workspace, "workspace"),
            (app_scope, "app"),
        ]
    } else {
        [
            (app_scope, "app"),
            (workspace, "workspace"),
            (window, "window"),
        ]
    };
    for (scope, label) in scopes {
        app.provide_resource(
            scope,
            DROP_ORDER,
            DropOrder {
                label,
                log: log.clone(),
            },
        )
        .unwrap();
    }
    let entity = app
        .new_entity(DropOrder {
            label: "entity",
            log: log.clone(),
        })
        .unwrap();

    drop(app);
    drop(entity);
    Rc::try_unwrap(log).unwrap().into_inner()
}

#[test]
fn application_shutdown_drops_resources_by_scope_postorder_before_entities() {
    assert_eq!(
        application_shutdown_drop_order(false),
        ["window", "workspace", "app", "entity"]
    );
    assert_eq!(
        application_shutdown_drop_order(true),
        ["window", "workspace", "app", "entity"]
    );
}

#[test]
fn application_shutdown_continues_after_the_first_resource_drop_panic() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace = app
        .create_workspace_scope(workspace_key(38), "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key(38), "window", Some(workspace))
        .unwrap();
    for (scope, label, panic_on_drop) in [
        (app_scope, "app", false),
        (workspace, "workspace", false),
        (window, "window", true),
    ] {
        app.provide_resource(
            scope,
            PANIC_DROP_ORDER,
            PanicDropOrder {
                label,
                log: log.clone(),
                panic_on_drop,
            },
        )
        .unwrap();
    }
    let entity = app
        .new_entity(PanicDropOrder {
            label: "entity",
            log: log.clone(),
            panic_on_drop: false,
        })
        .unwrap();

    let panic = catch_unwind(AssertUnwindSafe(|| drop(app)));

    assert!(panic.is_err());
    drop(entity);
    assert_eq!(&*log.borrow(), &["window", "workspace", "app", "entity"]);
    assert_eq!(Rc::strong_count(&log), 1);
    assert_eq!(Rc::try_unwrap(log).unwrap().into_inner().len(), 4);
}

#[test]
fn required_lookup_scope_policy_and_active_epoch_type_checks_fail_closed() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window = app
        .create_window_scope(window_key(41), "window", None)
        .unwrap();

    assert!(matches!(
        app.read_resource(app_scope, LABEL, |_| ()),
        Err(ResourceError::Missing { resource, scope })
            if resource == LABEL.id() && scope == app_scope
    ));
    let rejected = app
        .provide_resource(window, APP_ONLY_LABEL, Label("invalid"))
        .expect_err("Window must reject an App-only Resource");
    assert!(matches!(
        rejected.reason(),
        ResourceError::ScopeNotAllowed { resource, scope, kind: ScopeKind::Window }
            if *resource == APP_ONLY_LABEL.id() && *scope == window
    ));

    app.provide_resource(app_scope, LABEL, Label("typed"))
        .unwrap();
    assert!(matches!(
        app.read_optional_resource(app_scope, LABEL_AS_STRING, |_| ()),
        Err(ResourceError::TypeMismatch { resource }) if resource == LABEL.id()
    ));
}

#[test]
fn scope_ids_from_another_application_are_rejected_before_lookup() {
    let app = Application::new();
    let other = Application::new();
    let foreign = other.app_scope();

    assert!(matches!(
        app.scope_kind(foreign),
        Err(ScopeError::Foreign { scope }) if scope == foreign
    ));
    assert!(matches!(
        app.read_optional_resource(foreign, LABEL, |_| ()),
        Err(ResourceError::Scope(ScopeError::Foreign { scope })) if scope == foreign
    ));
}
