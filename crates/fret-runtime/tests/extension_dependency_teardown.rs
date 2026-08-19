use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

mod support;

use fret_runtime::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use fret_runtime::owner::OwnerState;
use fret_runtime::restart::RuntimeRestartReason;
use fret_runtime::{
    Application, Cascade, ContributionMode, Extension, ExtensionError, ExtensionId,
    ExtensionManifest, ExtensionPoint, ExtensionPointCardinality, ExtensionPointId,
    ExtensionRegistrar, ExtensionScopeTarget, ExtensionVersion, LocalContributionKey, Resource,
    ResourceId, ResourceRetention, ResourceSchema, ResourceScopes,
};
use serde::{Deserialize, Serialize};

const EXTENSION_A: ExtensionId = ExtensionId::from_u128(0xa);
const EXTENSION_B: ExtensionId = ExtensionId::from_u128(0xb);
const EXTENSION_C: ExtensionId = ExtensionId::from_u128(0xc);
const EXTENSION_D: ExtensionId = ExtensionId::from_u128(0xd);
const POINT_OWNER: LocalContributionKey = LocalContributionKey::from_u128(0x501);
const PANELS: ExtensionPoint<PanelDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x502),
    "test-panels",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);
const EXCLUSIVE_PANEL: ExtensionPoint<PanelDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x503),
    "test-exclusive-panel",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Exclusive,
);
const PANICKING_DECODE_POINT_OWNER: LocalContributionKey = LocalContributionKey::from_u128(0x504);
const PANICKING_DECODE_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x506);
const PANICKING_DECODE_PANELS: ExtensionPoint<PanickingDecodeDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x507),
    "test-panicking-decode-panels",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);
const PANICKING_DROP_POINT_OWNER: LocalContributionKey = LocalContributionKey::from_u128(0x508);
const PANICKING_DROP_ENTRY: LocalContributionKey = LocalContributionKey::from_u128(0x509);
const PANICKING_DROP_PANELS: ExtensionPoint<PanickingDropDescriptor> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x50a),
    "test-panicking-drop-panels",
    1,
    ResourceScopes::APP,
    ExtensionPointCardinality::Multiple,
);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PanelDescriptor {
    name: String,
}

#[derive(Debug, Serialize)]
struct PanickingDecodeDescriptor {
    name: String,
}

impl<'de> Deserialize<'de> for PanickingDecodeDescriptor {
    fn deserialize<D>(_deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        panic!("intentional public ExtensionPoint decode panic")
    }
}

static PANIC_ON_DECODED_DROP: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Serialize, Deserialize)]
struct PanickingDropDescriptor {
    name: String,
}

impl Drop for PanickingDropDescriptor {
    fn drop(&mut self) {
        if PANIC_ON_DECODED_DROP.load(Ordering::SeqCst) {
            panic!("intentional public ExtensionPoint value drop panic");
        }
    }
}

struct DropRecord {
    name: &'static str,
    order: Rc<RefCell<Vec<&'static str>>>,
}

impl Drop for DropRecord {
    fn drop(&mut self) {
        self.order.borrow_mut().push(self.name);
    }
}

fn resource(id: u128, name: &'static str) -> Resource<DropRecord> {
    Resource::new(
        ResourceId::from_u128(id),
        name,
        ResourceSchema::new(name, 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    )
}

fn extension_resource(
    extension: ExtensionId,
    id: u128,
    name: &'static str,
) -> Resource<DropRecord> {
    resource(id, name).provided_by_extension(extension)
}

fn manifest(id: ExtensionId, name: &'static str, priority: i32) -> ExtensionManifest {
    ExtensionManifest::new(id, name, ExtensionVersion::new(1, 0, 0)).priority(priority)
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
fn uninstall_without_cascade_names_dependents_and_mutates_nothing() {
    let mut app = Application::new();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |_| {});
    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).required_dependency(EXTENSION_A),
        |_| {},
    );
    let _ = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let error = support::uninstall(&mut app, EXTENSION_A).unwrap_err();

    assert_eq!(
        error,
        ExtensionError::ActiveDependents {
            extension: EXTENSION_A,
            dependents: vec![EXTENSION_B],
        }
    );
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
}

#[test]
fn retained_extension_point_entries_revalidate_their_provider_origin_on_decode() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar.extension_point(POINT_OWNER, PANELS).unwrap();
        registrar
            .contribute(
                LocalContributionKey::from_u128(0x505),
                ExtensionScopeTarget::App,
                PANELS,
                0,
                ContributionMode::Multiple,
                &PanelDescriptor {
                    name: "panel".to_owned(),
                },
            )
            .unwrap();
    });
    let _ = app.install_extension(extension).unwrap();
    let entry = app
        .extension_point_contributions(scope, PANELS)
        .unwrap()
        .pop()
        .unwrap();

    assert!(entry.decode(&Application::new()).is_err());
    let decoded = entry.decode(&app).unwrap();
    assert_eq!(decoded.as_ref().name, "panel");
    assert_eq!(
        app.census().count(
            entry.origin(),
            fret_runtime::census::CodeCarrierKind::ActiveExecution
        ),
        1
    );
    drop(decoded);
    assert_eq!(
        app.census().count(
            entry.origin(),
            fret_runtime::census::CodeCarrierKind::ActiveExecution
        ),
        0
    );
    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert!(matches!(
        entry.decode(&app),
        Err(fret_runtime::ExtensionPointDecodeError::Point(
            fret_runtime::ExtensionPointError::EntryUnavailable {
                point,
                provider,
                local_key,
            }
        )) if point == PANELS.id()
            && provider == EXTENSION_A
            && local_key == LocalContributionKey::from_u128(0x505)
    ));
}

#[test]
fn public_extension_point_decode_panic_poisons_the_exact_provider_and_releases_execution() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let extension = finish(
        manifest(EXTENSION_A, "panicking-decode-provider", 0),
        |registrar| {
            registrar
                .extension_point(PANICKING_DECODE_POINT_OWNER, PANICKING_DECODE_PANELS)
                .unwrap();
            registrar
                .contribute(
                    PANICKING_DECODE_ENTRY,
                    ExtensionScopeTarget::App,
                    PANICKING_DECODE_PANELS,
                    0,
                    ContributionMode::Multiple,
                    &PanickingDecodeDescriptor {
                        name: "panel".to_owned(),
                    },
                )
                .unwrap();
        },
    );
    let _ = app.install_extension(extension).unwrap();
    let entry = app
        .extension_point_contributions(scope, PANICKING_DECODE_PANELS)
        .unwrap()
        .pop()
        .unwrap();
    let origin = entry.origin();

    let decoded = catch_unwind(AssertUnwindSafe(|| entry.decode(&app)));

    assert!(decoded.is_err());
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::Extension(
            fret_runtime::ExtensionRestartReason::ExtensionPointDecodePanicked {
                extension: EXTENSION_A,
                local_key: PANICKING_DECODE_ENTRY,
            }
        ))
    );
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Poisoned
    );
    assert_eq!(
        app.census().count(
            origin,
            fret_runtime::census::CodeCarrierKind::ActiveExecution
        ),
        0
    );
}

#[test]
fn public_decoded_extension_point_drop_panic_is_isolated_and_releases_execution() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let extension = finish(
        manifest(EXTENSION_A, "panicking-drop-provider", 0),
        |registrar| {
            registrar
                .extension_point(PANICKING_DROP_POINT_OWNER, PANICKING_DROP_PANELS)
                .unwrap();
            let contribution = PanickingDropDescriptor {
                name: "panel".to_owned(),
            };
            registrar
                .contribute(
                    PANICKING_DROP_ENTRY,
                    ExtensionScopeTarget::App,
                    PANICKING_DROP_PANELS,
                    0,
                    ContributionMode::Multiple,
                    &contribution,
                )
                .unwrap();
            drop(contribution);
        },
    );
    let _ = app.install_extension(extension).unwrap();
    let entry = app
        .extension_point_contributions(scope, PANICKING_DROP_PANELS)
        .unwrap()
        .pop()
        .unwrap();
    let origin = entry.origin();
    let decoded = entry.decode(&app).unwrap();

    PANIC_ON_DECODED_DROP.store(true, Ordering::SeqCst);
    let dropped = catch_unwind(AssertUnwindSafe(|| drop(decoded)));
    PANIC_ON_DECODED_DROP.store(false, Ordering::SeqCst);

    assert!(dropped.is_ok());
    assert_eq!(
        app.restart_reason(),
        Some(RuntimeRestartReason::CarrierValueDropPanicked {
            owner: origin.owner(),
        })
    );
    assert_eq!(
        app.owner_state(origin.owner()).unwrap(),
        OwnerState::Poisoned
    );
    assert_eq!(
        app.census().count(
            origin,
            fret_runtime::census::CodeCarrierKind::ActiveExecution
        ),
        0
    );
}

#[test]
fn cascade_tears_down_reverse_topology_and_restores_empty_fingerprint() {
    let order = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new();
    let initial = app.extension_graph_fingerprint();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                LocalContributionKey::from_u128(0x510),
                ExtensionScopeTarget::App,
                extension_resource(EXTENSION_A, 0x610, "resource-a"),
                DropRecord {
                    name: "a",
                    order: order.clone(),
                },
            )
            .unwrap();
    });
    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).required_dependency(EXTENSION_A),
        |registrar| {
            registrar
                .provide_resource(
                    LocalContributionKey::from_u128(0x511),
                    ExtensionScopeTarget::App,
                    extension_resource(EXTENSION_B, 0x611, "resource-b"),
                    DropRecord {
                        name: "b",
                        order: order.clone(),
                    },
                )
                .unwrap();
            registrar
                .declare_owned_handler(
                    LocalContributionKey::from_u128(0x513),
                    HandlerCategory::Event,
                )
                .unwrap();
        },
    );
    let extension_c = finish(
        manifest(EXTENSION_C, "extension-c", 0).required_dependency(EXTENSION_B),
        |registrar| {
            registrar
                .provide_resource(
                    LocalContributionKey::from_u128(0x512),
                    ExtensionScopeTarget::App,
                    extension_resource(EXTENSION_C, 0x612, "resource-c"),
                    DropRecord {
                        name: "c",
                        order: order.clone(),
                    },
                )
                .unwrap();
        },
    );
    let mut commit = app
        .install_extensions(vec![extension_c, extension_a, extension_b])
        .unwrap();
    assert!(commit.take_activation(EXTENSION_A).is_none());
    let activation_b = commit.take_activation(EXTENSION_B).unwrap();
    assert!(commit.take_activation(EXTENSION_C).is_none());
    let owner = activation_b.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app
        .activate_extension(activation_b, |cx| {
            cx.register_handler(LocalContributionKey::from_u128(0x513), route, |_| {})
        })
        .unwrap();
    app.take_resource_changes();

    let _ = support::uninstall_cascade(&mut app, EXTENSION_A, Cascade::Dependents).unwrap();

    assert_eq!(&*order.borrow(), &["c", "b", "a"]);
    assert_eq!(app.extension_graph_fingerprint(), initial);
    assert_eq!(app.take_resource_changes().len(), 3);
    assert!(app.invoke_handler(handler, route).is_err());
    assert_eq!(app.census().owner_total(owner), 0);

    let extension_a = finish(manifest(EXTENSION_A, "extension-a-v2", 0), |_| {});
    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b-v2", 0).required_dependency(EXTENSION_A),
        |registrar| {
            registrar
                .declare_owned_handler(
                    LocalContributionKey::from_u128(0x513),
                    HandlerCategory::Event,
                )
                .unwrap();
        },
    );
    let mut commit = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap();
    let activation = commit.take_activation(EXTENSION_B).unwrap();
    let activation_owner = activation.owner();
    let replacement_handler = app
        .activate_extension(activation, |cx| {
            cx.register_handler(LocalContributionKey::from_u128(0x513), route, |_| {})
        })
        .unwrap();
    app.invoke_handler(replacement_handler, route).unwrap();
    let _ = support::uninstall_cascade(&mut app, EXTENSION_A, Cascade::Dependents).unwrap();
    assert_eq!(app.census().owner_total(activation_owner), 0);
}

#[test]
fn typed_multi_provider_point_order_is_independent_of_batch_input_order() {
    fn extensions() -> [Extension; 4] {
        let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
            registrar.extension_point(POINT_OWNER, PANELS).unwrap();
            registrar
                .contribute(
                    LocalContributionKey::from_u128(0x51f),
                    ExtensionScopeTarget::App,
                    PANELS,
                    10,
                    ContributionMode::Multiple,
                    &PanelDescriptor {
                        name: "a-low-id".to_owned(),
                    },
                )
                .unwrap();
            registrar
                .contribute(
                    LocalContributionKey::from_u128(0x520),
                    ExtensionScopeTarget::App,
                    PANELS,
                    10,
                    ContributionMode::Multiple,
                    &PanelDescriptor {
                        name: "a-high-id".to_owned(),
                    },
                )
                .unwrap();
            registrar
                .contribute(
                    LocalContributionKey::from_u128(0x523),
                    ExtensionScopeTarget::App,
                    PANELS,
                    20,
                    ContributionMode::Multiple,
                    &PanelDescriptor {
                        name: "a-high-priority".to_owned(),
                    },
                )
                .unwrap();
        });
        let extension_b = finish(
            manifest(EXTENSION_B, "extension-b", 20).required_dependency(EXTENSION_A),
            |registrar| {
                registrar
                    .contribute(
                        LocalContributionKey::from_u128(0x521),
                        ExtensionScopeTarget::App,
                        PANELS,
                        0,
                        ContributionMode::Multiple,
                        &PanelDescriptor {
                            name: "b".to_owned(),
                        },
                    )
                    .unwrap();
            },
        );
        let extension_c = finish(
            manifest(EXTENSION_C, "extension-c", 10).required_dependency(EXTENSION_A),
            |registrar| {
                registrar
                    .contribute(
                        LocalContributionKey::from_u128(0x521),
                        ExtensionScopeTarget::App,
                        PANELS,
                        0,
                        ContributionMode::Multiple,
                        &PanelDescriptor {
                            name: "c".to_owned(),
                        },
                    )
                    .unwrap();
            },
        );
        let extension_d = finish(
            manifest(EXTENSION_D, "extension-d", 20).required_dependency(EXTENSION_A),
            |registrar| {
                registrar
                    .contribute(
                        LocalContributionKey::from_u128(0x521),
                        ExtensionScopeTarget::App,
                        PANELS,
                        0,
                        ContributionMode::Multiple,
                        &PanelDescriptor {
                            name: "d".to_owned(),
                        },
                    )
                    .unwrap();
            },
        );
        [extension_a, extension_b, extension_c, extension_d]
    }

    fn install_and_read(order: [usize; 4]) -> Vec<(ExtensionId, LocalContributionKey, String)> {
        let mut extensions: Vec<Option<Extension>> = extensions().into_iter().map(Some).collect();
        let batch = order.map(|index| {
            extensions[index]
                .take()
                .expect("each batch index must be unique")
        });
        let mut app = Application::new();
        let scope = app.app_scope();
        let _ = app.install_extensions(batch.into()).unwrap();
        app.extension_point_contributions(scope, PANELS)
            .unwrap()
            .into_iter()
            .map(|entry| {
                (
                    entry.provider(),
                    entry.local_key(),
                    entry.decode(&app).unwrap().as_ref().name.clone(),
                )
            })
            .collect()
    }

    let forward = install_and_read([0, 1, 2, 3]);
    let reverse = install_and_read([3, 2, 1, 0]);
    let names: Vec<_> = forward.iter().map(|(_, _, name)| name.as_str()).collect();

    assert_eq!(forward, reverse);
    assert_eq!(
        names,
        ["a-high-priority", "a-low-id", "a-high-id", "b", "d", "c",]
    );
    assert_eq!(
        forward
            .iter()
            .map(|(provider, _, _)| *provider)
            .collect::<Vec<_>>(),
        [
            EXTENSION_A,
            EXTENSION_A,
            EXTENSION_A,
            EXTENSION_B,
            EXTENSION_D,
            EXTENSION_C,
        ]
    );
    assert!(
        forward[3..]
            .iter()
            .all(|(_, local_key, _)| *local_key == LocalContributionKey::from_u128(0x521))
    );
}

#[test]
fn exclusive_point_override_replaces_visibility_and_uninstall_restores_provider() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .extension_point(POINT_OWNER, EXCLUSIVE_PANEL)
            .unwrap();
        registrar
            .contribute(
                LocalContributionKey::from_u128(0x530),
                ExtensionScopeTarget::App,
                EXCLUSIVE_PANEL,
                0,
                ContributionMode::Exclusive,
                &PanelDescriptor {
                    name: "a".to_owned(),
                },
            )
            .unwrap();
    });
    let _ = app.install_extension(extension_a).unwrap();
    let mut visible = app
        .extension_point_contributions(scope, EXCLUSIVE_PANEL)
        .unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].decode(&app).unwrap().as_ref().name, "a");
    let retained_a = visible.pop().unwrap();

    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).required_dependency(EXTENSION_A),
        |registrar| {
            registrar
                .contribute(
                    LocalContributionKey::from_u128(0x530),
                    ExtensionScopeTarget::App,
                    EXCLUSIVE_PANEL,
                    0,
                    ContributionMode::Override {
                        provider: EXTENSION_A,
                    },
                    &PanelDescriptor {
                        name: "b".to_owned(),
                    },
                )
                .unwrap();
        },
    );
    let _ = app.install_extension(extension_b).unwrap();
    let visible = app
        .extension_point_contributions(scope, EXCLUSIVE_PANEL)
        .unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].provider(), EXTENSION_B);
    assert_eq!(
        visible[0].local_key(),
        LocalContributionKey::from_u128(0x530)
    );
    assert_eq!(visible[0].decode(&app).unwrap().as_ref().name, "b");
    assert!(matches!(
        retained_a.decode(&app),
        Err(fret_runtime::ExtensionPointDecodeError::Point(
            fret_runtime::ExtensionPointError::EntryUnavailable {
                point,
                provider,
                local_key,
            }
        )) if point == EXCLUSIVE_PANEL.id()
            && provider == EXTENSION_A
            && local_key == LocalContributionKey::from_u128(0x530)
    ));

    let _ = support::uninstall(&mut app, EXTENSION_B).unwrap();
    let visible = app
        .extension_point_contributions(scope, EXCLUSIVE_PANEL)
        .unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].provider(), EXTENSION_A);
    assert_eq!(
        visible[0].local_key(),
        LocalContributionKey::from_u128(0x530)
    );
    assert_eq!(visible[0].decode(&app).unwrap().as_ref().name, "a");
}

#[test]
fn dependency_cycle_is_rejected_before_any_owner_or_point_is_visible() {
    let mut app = Application::new();
    let before = app.extension_graph_fingerprint();
    let extension_a = finish(
        manifest(EXTENSION_A, "extension-a", 0).required_dependency(EXTENSION_B),
        |_| {},
    );
    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).required_dependency(EXTENSION_A),
        |_| {},
    );

    let rejected = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap_err();

    assert!(matches!(
        rejected.reason(),
        ExtensionError::DependencyCycle { extensions }
            if extensions == &[EXTENSION_A, EXTENSION_B]
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
}

#[test]
fn optional_dependency_does_not_block_provider_uninstall() {
    let mut app = Application::new();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |_| {});
    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).optional_dependency(EXTENSION_A),
        |_| {},
    );
    let _ = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap();

    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert_eq!(app.extension_graph_fingerprint().extension_count(), 1);
}
