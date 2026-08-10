use std::cell::Cell;
use std::rc::Rc;

use fret_runtime::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use fret_runtime::resource::{ScopeKey, ScopeKind};
use fret_runtime::{
    Application, CommandId, ContributionMode, Effect, Extension, ExtensionError, ExtensionId,
    ExtensionManifest, ExtensionPoint, ExtensionPointCardinality, ExtensionPointId,
    ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion, LocalContributionKey, Resource,
    ResourceId, ResourceRetention, ResourceSchema, ResourceScopes, RuntimeEntryError,
    UserDispatchError,
};
use serde::{Deserialize, Serialize};

const EXTENSION: ExtensionId = ExtensionId::from_u128(0x701);
const POINT_DECLARATION: LocalContributionKey = LocalContributionKey::from_u128(0x702);
const POINT_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x703);
const RESTART_EXTENSION: ExtensionId = ExtensionId::from_u128(0x70b);
const RESTART_HANDLER: LocalContributionKey = LocalContributionKey::from_u128(0x70c);
const RESOURCE: Resource<u32> = Resource::new(
    ResourceId::from_u128(0x704),
    "restart-gate-resource",
    ResourceSchema::new("restart-gate-resource", 1),
    ResourceScopes::APP,
    ResourceRetention::Transient,
);
const POINT: ExtensionPoint<Payload> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x705),
    "restart-gate-point",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Payload {
    value: String,
}

fn finish(configure: impl FnOnce(&mut ExtensionRegistrar)) -> Extension {
    let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
        EXTENSION,
        "restart-gate-extension",
        ExtensionVersion::new(1, 0, 0),
    ))
    .expect("restart gate manifest is valid");
    configure(&mut registrar);
    registrar.finish()
}

fn trigger_restart(app: &mut Application) {
    let extension = {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            RESTART_EXTENSION,
            "restart-trigger-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .expect("restart trigger manifest is valid");
        registrar
            .declare_owned_capability(
                RESTART_HANDLER,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
        registrar.finish()
    };
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(RESTART_EXTENSION).unwrap();
    let result: Result<(), fret_runtime::ExtensionActivationError> =
        app.activate_extension(activation, |_| {
            Err(fret_runtime::ExtensionActivationError::Extension(
                ExtensionError::MissingExtension {
                    extension: ExtensionId::from_u128(0x7ff),
                },
            ))
        });
    assert!(result.is_err());
    assert!(!app.user_dispatch_open());
}

#[test]
fn restart_gate_rejects_user_entry_points_and_never_runs_their_closures() {
    let mut app = Application::new();
    let origin = app.origin();
    let entity = app.new_entity(7_u32).unwrap();
    app.provide_resource(app.app_scope(), RESOURCE, 11_u32)
        .unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler_calls = Rc::new(Cell::new(0));
    let handler_calls_ref = handler_calls.clone();
    let handler = app
        .register_handler(origin, route, move |_| {
            handler_calls_ref.set(handler_calls_ref.get() + 1);
        })
        .unwrap();
    let workspace = app
        .create_workspace_scope(ScopeKey::from_u128(0x706), "restart-gate-workspace")
        .unwrap();
    let window = app
        .create_window_scope(
            ScopeKey::from_u128(0x707),
            "restart-gate-window",
            Some(workspace),
        )
        .unwrap();
    app.enqueue_command(origin, None, CommandId::from("restart.gate"))
        .unwrap();
    app.emit_effect(origin, Effect::QuitApp).unwrap();

    trigger_restart(&mut app);

    assert!(matches!(
        app.begin_frame(origin, "restart gate"),
        Err(UserDispatchError::Runtime(
            RuntimeEntryError::RestartPending { .. }
        ))
    ));
    let read_called = Cell::new(false);
    assert!(
        app.read_resource(app.app_scope(), RESOURCE, |_| {
            read_called.set(true);
        })
        .is_err()
    );
    assert!(!read_called.get());
    let update_called = Cell::new(false);
    assert!(
        app.update_resource(app.app_scope(), RESOURCE, |value, _| {
            update_called.set(true);
            *value = 12;
        })
        .is_err()
    );
    assert!(!update_called.get());
    let entity_called = Cell::new(false);
    assert!(
        entity
            .read(&app, |_| {
                entity_called.set(true);
            })
            .is_err()
    );
    assert!(!entity_called.get());
    assert!(app.invoke_handler(handler, route).is_err());
    assert_eq!(handler_calls.get(), 0);
    assert!(app.new_entity(8_u32).is_err());
    assert!(
        app.provide_resource(app.app_scope(), RESOURCE, 13_u32)
            .is_err()
    );
    assert!(
        app.create_workspace_scope(ScopeKey::from_u128(0x708), "rejected")
            .is_err()
    );
    assert!(app.close_window_scope(window).is_err());
    assert!(
        app.close_workspace_scope(
            workspace,
            fret_runtime::resource::WorkspaceClosePolicy::CloseWindows
        )
        .is_err()
    );
    assert!(app.install_extension(finish(|_| {})).is_err());

    let commands = app.take_commands();
    assert!(commands.accepted().is_empty());
    assert_eq!(commands.rejected().len(), 1);
    let effects = app.take_effects();
    assert!(effects.accepted().is_empty());
    assert_eq!(effects.rejected().len(), 1);
}

#[test]
fn restart_gate_keeps_extension_payload_inspectable_but_rejects_decode() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let extension = finish(|registrar| {
        registrar.extension_point(POINT_DECLARATION, POINT).unwrap();
        registrar
            .contribute(
                POINT_ENTRY,
                ExtensionScopeTarget::App,
                POINT,
                0,
                ContributionMode::Multiple,
                &Payload {
                    value: "payload".to_owned(),
                },
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let entry = app
        .extension_point_contributions(scope, POINT)
        .unwrap()
        .pop()
        .unwrap();
    assert!(entry.payload_len() > 0);
    assert!(commit.take_activation(EXTENSION).is_none());
    trigger_restart(&mut app);
    assert!(entry.decode(&app).is_err());
    drop(app);
}

#[test]
fn successful_extension_commit_restores_the_open_gate() {
    let mut app = Application::new();
    let _ = app.install_extension(finish(|_| {})).unwrap();
    assert!(app.user_dispatch_open());
    assert_eq!(app.scope_kind(app.app_scope()), Ok(ScopeKind::App));
}
