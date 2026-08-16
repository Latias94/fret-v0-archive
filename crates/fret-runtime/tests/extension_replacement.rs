use std::cell::RefCell;
use std::rc::Rc;

mod support;

use fret_runtime::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use fret_runtime::resource::{ResourceError, ResourceMigrationError};
use fret_runtime::{
    Application, Extension, ExtensionError, ExtensionId, ExtensionManifest, ExtensionRegistrar,
    ExtensionReplacementPolicy, ExtensionRestartReason, ExtensionScopeTarget, ExtensionVersion,
    LocalContributionKey, Resource, ResourceId, ResourceRetention, ResourceSchema, ResourceScopes,
};

const EXTENSION_A: ExtensionId = ExtensionId::from_u128(0xa);
const EXTENSION_B: ExtensionId = ExtensionId::from_u128(0xb);
const EXTENSION_C: ExtensionId = ExtensionId::from_u128(0xc);
const MISSING_EXTENSION: ExtensionId = ExtensionId::from_u128(0xffff);
const RESOURCE_CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x401);
const HANDLER_CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x404);
const COUNTER: Resource<Counter> = Resource::new(
    ResourceId::from_u128(0x402),
    "replacement-counter",
    ResourceSchema::new("replacement-counter", 1),
    ResourceScopes::APP,
    ResourceRetention::Transient,
)
.provided_by_extension(EXTENSION_A);
const COUNTER_V2: Resource<CounterV2> = Resource::new(
    ResourceId::from_u128(0x402),
    "replacement-counter-v2",
    ResourceSchema::new("replacement-counter", 2),
    ResourceScopes::APP,
    ResourceRetention::Transient,
)
.provided_by_extension(EXTENSION_A);
const PANIC_RESOURCE: Resource<PanicOnDrop> = Resource::new(
    ResourceId::from_u128(0x403),
    "replacement-panic",
    ResourceSchema::new("replacement-panic", 1),
    ResourceScopes::APP,
    ResourceRetention::Transient,
)
.provided_by_extension(EXTENSION_A);

#[derive(Debug, PartialEq, Eq)]
struct Counter(u32);

#[derive(Debug, PartialEq, Eq)]
struct CounterV2(String);

struct PanicOnDrop {
    armed: bool,
    drops: Rc<RefCell<u32>>,
}

impl Drop for PanicOnDrop {
    fn drop(&mut self) {
        *self.drops.borrow_mut() += 1;
        assert!(!self.armed, "injected extension Resource drop panic");
    }
}

fn manifest(version: u16) -> ExtensionManifest {
    ExtensionManifest::new(
        EXTENSION_A,
        "replacement-extension",
        ExtensionVersion::new(1, version, 0),
    )
    .replacement_policy(ExtensionReplacementPolicy::Reset)
}

fn finish(
    manifest: ExtensionManifest,
    configure: impl FnOnce(&mut ExtensionRegistrar),
) -> Extension {
    let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
    configure(&mut registrar);
    registrar.finish()
}

#[test]
fn replacement_validation_failure_keeps_v1_resource_and_graph_exactly_live() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(1),
            )
            .unwrap();
    });
    let _ = app.install_extension(v1).unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let invalid_v2 = finish(
        manifest(1).required_dependency(MISSING_EXTENSION),
        |registrar| {
            registrar
                .provide_resource(
                    RESOURCE_CONTRIBUTION,
                    ExtensionScopeTarget::App,
                    COUNTER,
                    Counter(2),
                )
                .unwrap();
        },
    );
    let rejected = support::replace(&mut app, invalid_v2).unwrap_err();

    assert!(matches!(
        rejected.reason(),
        ExtensionError::MissingDependency {
            extension: EXTENSION_A,
            dependency: MISSING_EXTENSION,
        }
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        1
    );
}

#[test]
fn default_reject_policy_preserves_the_installed_generation_before_close() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(1),
            )
            .unwrap();
    });
    let mut installed = app.install_extension(v1).unwrap();
    assert!(installed.take_activation(EXTENSION_A).is_none());
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let v2 = finish(
        ExtensionManifest::new(
            EXTENSION_A,
            "replacement-extension",
            ExtensionVersion::new(1, 1, 0),
        ),
        |registrar| {
            registrar
                .provide_resource(
                    RESOURCE_CONTRIBUTION,
                    ExtensionScopeTarget::App,
                    COUNTER,
                    Counter(2),
                )
                .unwrap();
        },
    );
    let rejected = support::replace(&mut app, v2).unwrap_err();

    assert_eq!(
        rejected.reason(),
        &ExtensionError::ReplacementRejected {
            extension: EXTENSION_A,
        }
    );
    assert_eq!(rejected.into_extensions().len(), 1);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        1
    );
    assert!(app.user_dispatch_open());
    assert!(app.extension_restart_reason().is_none());
}

#[test]
fn migrate_policy_without_snapshot_resources_preserves_the_installed_generation_before_close() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(1),
            )
            .unwrap();
    });
    let mut installed = app.install_extension(v1).unwrap();
    assert!(installed.take_activation(EXTENSION_A).is_none());
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let v2 = finish(
        manifest(1).replacement_policy(ExtensionReplacementPolicy::Migrate),
        |registrar| {
            registrar
                .provide_resource(
                    RESOURCE_CONTRIBUTION,
                    ExtensionScopeTarget::App,
                    COUNTER,
                    Counter(2),
                )
                .unwrap();
        },
    );
    let rejected = support::replace(&mut app, v2).unwrap_err();

    assert_eq!(
        rejected.reason(),
        &ExtensionError::Migration(Box::new(ResourceMigrationError::SnapshotNotAllowed {
            resource: COUNTER.id(),
        }))
    );
    assert_eq!(rejected.into_extensions().len(), 1);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        1
    );
    assert!(app.user_dispatch_open());
    assert!(app.extension_restart_reason().is_none());
}

#[test]
fn successful_replacement_closes_v1_then_publishes_v2_once() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(1),
            )
            .unwrap();
    });
    let _ = app.install_extension(v1).unwrap();
    app.take_resource_changes();
    let revision = app.extension_graph_revision();

    let v2 = finish(manifest(1), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(2),
            )
            .unwrap();
    });
    let committed = support::replace(&mut app, v2).unwrap();

    assert_eq!(committed.revision(), revision + 1);
    assert_eq!(app.extension_graph_revision(), revision + 1);
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        2
    );
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 2);
    assert_ne!(changes[0].slot(), changes[1].slot());
}

#[test]
fn replacement_rejects_schema_incompatible_reuse_of_a_departing_resource_id() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(1),
            )
            .unwrap();
    });
    let _ = app.install_extension(v1).unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let v2 = finish(manifest(1), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER_V2,
                CounterV2("two".to_owned()),
            )
            .unwrap();
    });
    let rejected = support::replace(&mut app, v2).unwrap_err();

    assert_eq!(
        rejected.reason(),
        &ExtensionError::Resource(ResourceError::DeclarationConflict {
            resource: COUNTER.id(),
        })
    );
    assert_eq!(rejected.into_extensions().len(), 1);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0),
        Ok(1)
    );
    assert!(app.user_dispatch_open());
    assert_eq!(app.extension_restart_reason(), None);
}

#[test]
fn resource_drop_panic_is_caught_as_restart_required_and_never_opens_v2() {
    let drops = Rc::new(RefCell::new(0));
    let mut app = Application::new();
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                PANIC_RESOURCE,
                PanicOnDrop {
                    armed: true,
                    drops: drops.clone(),
                },
            )
            .unwrap();
    });
    let _ = app.install_extension(v1).unwrap();
    let extension_b = finish(
        ExtensionManifest::new(
            EXTENSION_B,
            "unaffected-extension",
            ExtensionVersion::new(1, 0, 0),
        ),
        |registrar| {
            registrar
                .declare_owned_handler(HANDLER_CONTRIBUTION, HandlerCategory::Event)
                .unwrap();
        },
    );
    let mut b_commit = app.install_extension(extension_b).unwrap();
    let b_activation = b_commit.take_activation(EXTENSION_B).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let b_handler = app
        .activate_extension(b_activation, |cx| {
            cx.register_handler(HANDLER_CONTRIBUTION, route, |_| {})
        })
        .unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let v2 = finish(manifest(1), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                PANIC_RESOURCE,
                PanicOnDrop {
                    armed: false,
                    drops: drops.clone(),
                },
            )
            .unwrap();
    });

    let rejected = support::replace(&mut app, v2).unwrap_err();

    assert!(matches!(
        rejected.reason(),
        ExtensionError::RestartRequired {
            reason: ExtensionRestartReason::TeardownPanic {
                extension: EXTENSION_A,
            },
        }
    ));
    assert!(
        rejected.extensions().is_empty(),
        "a destructive restart must not return the admitted opening Extension"
    );
    assert_eq!(
        *drops.borrow(),
        2,
        "the old Resource and the admitted opening value must each be destroyed once"
    );
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(
        app.extension_restart_reason(),
        Some(ExtensionRestartReason::TeardownPanic {
            extension: EXTENSION_A,
        })
    );

    let reason = app.extension_restart_reason().unwrap();
    let census = app.check_epoch_empty(app.code_epoch()).unwrap_err();
    assert!(app.invoke_handler(b_handler, route).is_err());

    let extension_c = finish(
        ExtensionManifest::new(EXTENSION_C, "new-extension", ExtensionVersion::new(1, 0, 0)),
        |_| {},
    );
    assert!(matches!(
        app.install_extension(extension_c).unwrap_err().reason(),
        ExtensionError::RuntimeUnavailable(actual)
            if actual.restart_reason() == Some(&fret_runtime::RuntimeRestartReason::Extension(reason.clone()))
    ));

    let replacement_b = finish(
        ExtensionManifest::new(
            EXTENSION_B,
            "unaffected-extension-v2",
            ExtensionVersion::new(1, 1, 0),
        ),
        |_| {},
    );
    assert!(matches!(
        support::replace(&mut app, replacement_b)
            .unwrap_err()
            .reason(),
        ExtensionError::RuntimeUnavailable(actual)
            if actual.restart_reason() == Some(&fret_runtime::RuntimeRestartReason::Extension(reason.clone()))
    ));
    assert!(matches!(
        support::uninstall(&mut app, EXTENSION_B),
        Err(ExtensionError::RuntimeUnavailable(actual))
            if actual.restart_reason() == Some(&fret_runtime::RuntimeRestartReason::Extension(reason.clone()))
    ));

    assert_eq!(app.extension_restart_reason(), Some(reason));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert_eq!(app.check_epoch_empty(app.code_epoch()), Err(census));
}

#[test]
fn replacement_invalidates_v1_activation_and_opens_a_fresh_v2_handler_capability() {
    let mut app = Application::new();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let v1 = finish(manifest(0), |registrar| {
        registrar
            .declare_owned_handler(HANDLER_CONTRIBUTION, HandlerCategory::Event)
            .unwrap();
    });
    let mut v1_commit = app.install_extension(v1).unwrap();
    let stale_activation = v1_commit.take_activation(EXTENSION_A).unwrap();
    let v1_owner = stale_activation.owner();
    let v1_handler = app
        .activate_extension(stale_activation, |cx| {
            cx.register_handler(HANDLER_CONTRIBUTION, route, |_| {})
        })
        .unwrap();

    let v2 = finish(manifest(1), |registrar| {
        registrar
            .declare_owned_handler(HANDLER_CONTRIBUTION, HandlerCategory::Event)
            .unwrap();
    });
    let mut v2_commit = support::replace(&mut app, v2).unwrap();

    let v2_activation = v2_commit.take_activation(EXTENSION_A).unwrap();
    assert_eq!(app.census().owner_total(v1_owner), 0);
    assert!(matches!(
        app.invoke_handler(v1_handler, route),
        Err(fret_runtime::handler::HandlerError::Stale { .. })
    ));
    let v2_handler = app
        .activate_extension(v2_activation, |cx| {
            cx.register_handler(HANDLER_CONTRIBUTION, route, |_| {})
        })
        .unwrap();
    app.invoke_handler(v2_handler, route).unwrap();
}
