use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

mod support;

use fret_core::{KeyCode, Modifiers};
use fret_runtime::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use fret_runtime::keymap::{Binding, PlatformFilter};
use fret_runtime::menu::{Menu, MenuRole};
use fret_runtime::resource::{ResourceError, ScopeKey, WorkspaceClosePolicy};
use fret_runtime::window_publication::{WindowPublicationError, WindowUiAuthority};
use fret_runtime::{
    Application, CommandId, CommandMeta, ContributionMode, Extension, ExtensionError, ExtensionId,
    ExtensionManifest, ExtensionPoint, ExtensionPointCardinality, ExtensionPointId,
    ExtensionRegistrar, ExtensionReplacementPolicy, ExtensionRestartReason, ExtensionScopeTarget,
    ExtensionStageError, ExtensionVersion, ExtensionVersionReq, KeyChord, LocalContributionKey,
    Resource, ResourceId, ResourceRetention, ResourceSchema, ResourceScopes,
};
use serde::{Deserialize, Serialize};
use support::PublishCodeFreeForTest;

fn acquire_window_ui_authority(app: &mut Application) -> WindowUiAuthority {
    // SAFETY: this mechanism test owns the complete Application/Window publication lifecycle.
    unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap()
}

const EXTENSION_A: ExtensionId = ExtensionId::from_u128(0xa);
const EXTENSION_B: ExtensionId = ExtensionId::from_u128(0xb);
const COMMAND_CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x101);
const RESOURCE_CONTRIBUTION: LocalContributionKey = LocalContributionKey::from_u128(0x102);
const COUNTER: Resource<Counter> = Resource::new(
    ResourceId::from_u128(0x200),
    "extension-test-counter",
    ResourceSchema::new("extension-test-counter", 1),
    ResourceScopes::APP,
    ResourceRetention::Transient,
)
.provided_by_extension(EXTENSION_A);
const WORKSPACE_COUNTER: Resource<Counter> = Resource::new(
    ResourceId::from_u128(0x201),
    "extension-workspace-counter",
    ResourceSchema::new("extension-workspace-counter", 1),
    ResourceScopes::WORKSPACE,
    ResourceRetention::Transient,
)
.provided_by_extension(EXTENSION_A);
const WINDOW_COUNTER: Resource<Counter> = Resource::new(
    ResourceId::from_u128(0x202),
    "extension-window-counter",
    ResourceSchema::new("extension-window-counter", 1),
    ResourceScopes::WINDOW,
    ResourceRetention::Transient,
)
.provided_by_extension(EXTENSION_A);
const WINDOW_POINT: ExtensionPoint<PointPayload> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x203),
    "extension-window-point",
    1,
    ResourceScopes::WINDOW,
    ExtensionPointCardinality::Multiple,
);
const WORKSPACE_POINT: ExtensionPoint<PointPayload> = ExtensionPoint::new(
    ExtensionPointId::from_u128(0x204),
    "extension-workspace-point",
    1,
    ResourceScopes::WORKSPACE,
    ExtensionPointCardinality::Multiple,
);

#[derive(Debug, PartialEq, Eq)]
struct Counter(u32);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PointPayload {
    label: String,
}

struct DropProbe(Rc<Cell<u32>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct PanicHandlerDrop;

impl Drop for PanicHandlerDrop {
    fn drop(&mut self) {
        panic!("injected activation cleanup panic");
    }
}

struct PanicTaskOutput;

impl Drop for PanicTaskOutput {
    fn drop(&mut self) {
        panic!("injected activation task cleanup panic");
    }
}

fn manifest(id: ExtensionId, name: &'static str, version: u16) -> ExtensionManifest {
    ExtensionManifest::new(id, name, ExtensionVersion::new(1, version, 0))
}

fn finish(
    manifest: ExtensionManifest,
    configure: impl FnOnce(&mut ExtensionRegistrar),
) -> Extension {
    let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
    configure(&mut registrar);
    registrar.finish()
}

fn keymap(command: &'static str) -> Binding {
    Binding {
        platform: PlatformFilter::All,
        sequence: vec![KeyChord::new(
            KeyCode::KeyK,
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        )],
        when: None,
        command: Some(CommandId::from(command)),
    }
}

fn menu(title: &'static str, role: MenuRole) -> Menu {
    Menu {
        title: title.into(),
        role: Some(role),
        mnemonic: None,
        items: Vec::new(),
    }
}

#[test]
fn local_contribution_keys_are_namespaced_by_extension() {
    let mut app = Application::new();
    let shared_local_key = LocalContributionKey::from_u128(0x100);
    let command_a = CommandId::from("test.local-key.extension-a");
    let command_b = CommandId::from("test.local-key.extension-b");
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .command(
                shared_local_key,
                command_a.clone(),
                CommandMeta::new("Extension A"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .command(
                shared_local_key,
                command_b.clone(),
                CommandMeta::new("Extension B"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });

    let _commit = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap();

    let installed_a = app.extension_command(&command_a).unwrap();
    assert_eq!(installed_a.provider(), EXTENSION_A);
    assert_eq!(installed_a.local_key(), shared_local_key);
    let installed_b = app.extension_command(&command_b).unwrap();
    assert_eq!(installed_b.provider(), EXTENSION_B);
    assert_eq!(installed_b.local_key(), shared_local_key);
}

#[test]
fn duplicate_local_contribution_key_is_rejected_with_exact_provider() {
    let shared_local_key = LocalContributionKey::from_u128(0x103);
    let mut registrar = ExtensionRegistrar::new(manifest(EXTENSION_A, "extension-a", 0)).unwrap();
    registrar
        .command(
            shared_local_key,
            CommandId::from("test.local-key.duplicate"),
            CommandMeta::new("First declaration"),
            ContributionMode::Exclusive,
        )
        .unwrap();

    assert_eq!(
        registrar.declare_owned_capability(
            shared_local_key,
            fret_runtime::ExtensionContributionKind::Handler,
        ),
        Err(ExtensionStageError::DuplicateLocalContributionKey {
            extension: EXTENSION_A,
            local_key: shared_local_key,
        })
    );
}

#[test]
fn same_local_capability_key_activates_independently_per_extension() {
    let mut app = Application::new();
    let shared_local_key = LocalContributionKey::from_u128(0x108);
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                shared_local_key,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .declare_owned_capability(
                shared_local_key,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let mut commit = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap();
    let activation_a = commit.take_activation(EXTENSION_A).unwrap();
    let activation_b = commit.take_activation(EXTENSION_B).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let calls_a = Rc::new(Cell::new(0));
    let calls_b = Rc::new(Cell::new(0));
    let handler_a = app
        .activate_extension(activation_a, |cx| {
            let calls = Rc::clone(&calls_a);
            cx.register_handler(shared_local_key, route, move |_| {
                calls.set(calls.get() + 1);
            })
        })
        .unwrap();
    let handler_b = app
        .activate_extension(activation_b, |cx| {
            let calls = Rc::clone(&calls_b);
            cx.register_handler(shared_local_key, route, move |_| {
                calls.set(calls.get() + 1);
            })
        })
        .unwrap();

    app.invoke_handler(handler_a, route).unwrap();
    app.invoke_handler(handler_b, route).unwrap();
    assert_eq!(calls_a.get(), 1);
    assert_eq!(calls_b.get(), 1);

    let _commit = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert!(app.invoke_handler(handler_a, route).is_err());
    app.invoke_handler(handler_b, route).unwrap();
    assert_eq!(calls_b.get(), 2);
    let _commit = support::uninstall(&mut app, EXTENSION_B).unwrap();
}

#[test]
fn same_local_resource_key_keeps_exact_provider_scope_and_uninstall_path() {
    const RESOURCE_A: Resource<Counter> = Resource::new(
        ResourceId::from_u128(0x104),
        "extension-a-local-key-resource",
        ResourceSchema::new("extension-a-local-key-resource", 1),
        ResourceScopes::APP,
        ResourceRetention::Transient,
    )
    .provided_by_extension(EXTENSION_A);
    const RESOURCE_B: Resource<Counter> = Resource::new(
        ResourceId::from_u128(0x105),
        "extension-b-local-key-resource",
        ResourceSchema::new("extension-b-local-key-resource", 1),
        ResourceScopes::WORKSPACE,
        ResourceRetention::Transient,
    )
    .provided_by_extension(EXTENSION_B);

    let mut app = Application::new();
    let app_scope = app.app_scope();
    let workspace_key = ScopeKey::from_u128(0x106);
    let workspace = app
        .create_workspace_scope(workspace_key, "local-key-workspace")
        .unwrap();
    let shared_local_key = LocalContributionKey::from_u128(0x107);
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                shared_local_key,
                ExtensionScopeTarget::App,
                RESOURCE_A,
                Counter(41),
            )
            .unwrap();
    });
    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .provide_resource(
                shared_local_key,
                ExtensionScopeTarget::Workspace(workspace_key),
                RESOURCE_B,
                Counter(99),
            )
            .unwrap();
    });

    let _commit = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap();
    assert_eq!(
        app.read_resource(app_scope, RESOURCE_A, |counter| counter.0)
            .unwrap(),
        41
    );
    assert_eq!(
        app.read_resource(workspace, RESOURCE_B, |counter| counter.0)
            .unwrap(),
        99
    );

    let _commit = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert_eq!(
        app.read_optional_resource(app_scope, RESOURCE_A, |counter| counter.0)
            .unwrap(),
        None
    );
    assert_eq!(
        app.read_resource(workspace, RESOURCE_B, |counter| counter.0)
            .unwrap(),
        99
    );
    let _commit = support::uninstall(&mut app, EXTENSION_B).unwrap();
    app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        .unwrap();
}

#[test]
fn managed_extension_builder_installs_pure_data_resource_without_activation_ceremony() {
    let mut app = Application::new();
    let app_scope = app.app_scope();
    let mut builder = Extension::builder(
        EXTENSION_A,
        "managed-pure-data-extension",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    builder
        .provide_app_resource(RESOURCE_CONTRIBUTION, COUNTER, Counter(73))
        .unwrap();

    let mut commit = app.install_extension(builder.finish().unwrap()).unwrap();

    assert!(commit.take_activation(EXTENSION_A).is_none());
    assert_eq!(
        app.read_resource(app_scope, COUNTER, |counter| counter.0)
            .unwrap(),
        73
    );
    let removed = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert_eq!(removed.removed(), &[EXTENSION_A]);
}

#[test]
fn conflicting_batch_is_invisible_to_every_live_surface() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(1),
            )
            .unwrap();
        registrar
            .command(
                COMMAND_CONTRIBUTION,
                CommandId::from("test.shared"),
                CommandMeta::new("A"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .command(
                COMMAND_CONTRIBUTION,
                CommandId::from("test.shared"),
                CommandMeta::new("B"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });

    let rejected = app
        .install_extensions(vec![extension_a, extension_b])
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        ExtensionError::ExclusiveConflict { .. }
    ));
    assert_eq!(rejected.extensions().len(), 2);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert!(
        app.extension_command(&CommandId::from("test.shared"))
            .is_none()
    );
    assert_eq!(
        app.read_optional_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        None
    );
    assert!(app.take_resource_changes().is_empty());
}

#[test]
fn unrelated_extension_cannot_shadow_an_active_resource_declaration() {
    const SHARED_RESOURCE_ID: ResourceId = ResourceId::from_u128(0x205);
    const SHARED_RESOURCE_A: Resource<Counter> = Resource::new(
        SHARED_RESOURCE_ID,
        "extension-shared-resource-authority",
        ResourceSchema::new("extension-shared-resource-authority", 1),
        ResourceScopes::ALL,
        ResourceRetention::Transient,
    )
    .provided_by_extension(EXTENSION_A);
    const SHARED_RESOURCE_B: Resource<Counter> = Resource::new(
        SHARED_RESOURCE_ID,
        "extension-shared-resource-authority",
        ResourceSchema::new("extension-shared-resource-authority", 1),
        ResourceScopes::ALL,
        ResourceRetention::Transient,
    )
    .provided_by_extension(EXTENSION_B);

    let mut app = Application::new();
    let app_scope = app.app_scope();
    let window_key = ScopeKey::from_u128(0x206);
    let window = app
        .create_window_scope(window_key, "provider-authority-window", None)
        .unwrap();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                LocalContributionKey::from_u128(0x207),
                ExtensionScopeTarget::App,
                SHARED_RESOURCE_A,
                Counter(41),
            )
            .unwrap();
    });
    let _ = app.install_extension(extension_a).unwrap();
    app.take_resource_changes();
    let before_fingerprint = app.extension_graph_fingerprint();
    let before_revision = app.extension_graph_revision();

    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .provide_resource(
                LocalContributionKey::from_u128(0x208),
                ExtensionScopeTarget::Window(window_key),
                SHARED_RESOURCE_B,
                Counter(99),
            )
            .unwrap();
    });
    let rejected = app.install_extension(extension_b).unwrap_err();

    assert!(matches!(
        rejected.reason(),
        ExtensionError::Resource(ResourceError::DeclarationConflict { resource })
            if *resource == SHARED_RESOURCE_ID
    ));
    assert_eq!(rejected.extensions().len(), 1);
    assert_eq!(app.extension_graph_fingerprint(), before_fingerprint);
    assert_eq!(app.extension_graph_revision(), before_revision);
    assert_eq!(
        app.read_resource(app_scope, SHARED_RESOURCE_A, |counter| counter.0)
            .unwrap(),
        41
    );
    assert_eq!(
        app.read_resource(window, SHARED_RESOURCE_A, |counter| counter.0)
            .unwrap(),
        41
    );
    assert!(app.take_resource_changes().is_empty());
}

#[test]
fn required_missing_retry_waits_for_extension_resource_commit() {
    let mut app = Application::new();
    let authority: WindowUiAuthority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(
            ScopeKey::from_u128(0x230),
            "Extension Resource retry window",
            None,
        )
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let initial = app.begin_window_publication(&authority, window).unwrap();
    let publication = initial.id();
    let placement = app.create_view_placement(&initial, entity.id()).unwrap();
    let initial_attempt = app.begin_view_render(&initial, placement).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, initial, vec![initial_attempt.seal()])
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    let failed = app.begin_window_publication(&authority, window).unwrap();
    let mut failed_attempt = app.begin_view_render(&failed, placement).unwrap();
    assert!(matches!(
        failed_attempt.read_resource(COUNTER, |counter| counter.0),
        Err(WindowPublicationError::Resource(ResourceError::Missing {
            resource,
            scope,
        })) if resource == COUNTER.id() && scope == window
    ));
    drop(failed_attempt);
    drop(failed);

    let resource_provider = finish(manifest(EXTENSION_A, "resource-provider", 0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(7),
            )
            .unwrap();
        registrar
            .command(
                COMMAND_CONTRIBUTION,
                CommandId::from("test.required-resource-conflict"),
                CommandMeta::new("Provider"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let conflicting = finish(
        manifest(EXTENSION_B, "conflicting-provider", 0),
        |registrar| {
            registrar
                .command(
                    LocalContributionKey::from_u128(0x231),
                    CommandId::from("test.required-resource-conflict"),
                    CommandMeta::new("Conflict"),
                    ContributionMode::Exclusive,
                )
                .unwrap();
        },
    );

    let rejected = app
        .install_extensions(vec![resource_provider, conflicting])
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        ExtensionError::ExclusiveConflict { .. }
    ));
    assert!(app.take_invalidated_view_placements().is_empty());

    let mut returned = rejected.into_extensions();
    let provider_index = returned
        .iter()
        .position(|extension| extension.id() == EXTENSION_A)
        .expect("the rejected provider Extension must be returned unchanged");
    let provider = returned.remove(provider_index);
    let _ = app.install_extension(provider).unwrap();

    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), window);
    assert_eq!(invalidated[0].placement_id(), placement);
    assert_eq!(invalidated[0].publication_id(), publication);
}

#[test]
fn extension_resource_replace_and_remove_retry_only_the_exact_current_placement() {
    let mut app = Application::new();
    let base = finish(
        manifest(EXTENSION_A, "resource-provider", 0)
            .replacement_policy(ExtensionReplacementPolicy::Reset),
        |_| {},
    );
    let _ = app.install_extension(base).unwrap();
    let authority = acquire_window_ui_authority(&mut app);
    let window = app
        .create_window_scope(
            ScopeKey::from_u128(0x232),
            "Extension Resource replacement retry window",
            None,
        )
        .unwrap();
    let entity = app.new_entity(0_u64).unwrap();
    let control_entity = app.new_entity(1_u64).unwrap();
    let initial = app.begin_window_publication(&authority, window).unwrap();
    let initial_publication = initial.id();
    let placement = app.create_view_placement(&initial, entity.id()).unwrap();
    let control_placement = app
        .create_view_placement(&initial, control_entity.id())
        .unwrap();
    let initial_attempt = app.begin_view_render(&initial, placement).unwrap();
    let initial_control_attempt = app.begin_view_render(&initial, control_placement).unwrap();
    let prepared = app
        .prepare_window_publication(
            &authority,
            initial,
            vec![initial_attempt.seal(), initial_control_attempt.seal()],
        )
        .unwrap();
    drop(unsafe { prepared.publish_code_free_for_test() });

    let missing = app.begin_window_publication(&authority, window).unwrap();
    let mut missing_attempt = app.begin_view_render(&missing, placement).unwrap();
    assert!(matches!(
        missing_attempt.read_resource(COUNTER, |counter| counter.0),
        Err(WindowPublicationError::Resource(ResourceError::Missing {
            resource,
            scope,
        })) if resource == COUNTER.id() && scope == window
    ));
    let missing_control_attempt = app.begin_view_render(&missing, control_placement).unwrap();
    drop(missing_attempt);
    drop(missing_control_attempt);
    drop(missing);

    let provider = finish(
        manifest(EXTENSION_A, "resource-provider", 1)
            .replacement_policy(ExtensionReplacementPolicy::Reset),
        |registrar| {
            registrar
                .provide_resource(
                    RESOURCE_CONTRIBUTION,
                    ExtensionScopeTarget::App,
                    COUNTER,
                    Counter(7),
                )
                .unwrap();
        },
    );
    let install = support::replace(&mut app, provider).unwrap();
    assert_eq!(install.replaced(), &[EXTENSION_A]);
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), window);
    assert_eq!(invalidated[0].placement_id(), placement);
    assert_eq!(invalidated[0].publication_id(), initial_publication);
    assert!(
        invalidated
            .iter()
            .all(|entry| entry.placement_id() != control_placement)
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(initial_publication)
    );

    let abandoned_retry = app.begin_window_publication(&authority, window).unwrap();
    let mut abandoned_attempt = app.begin_view_render(&abandoned_retry, placement).unwrap();
    assert_eq!(
        abandoned_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        7
    );
    let abandoned_control_attempt = app
        .begin_view_render(&abandoned_retry, control_placement)
        .unwrap();
    let abandoned_retry = app
        .prepare_window_publication(
            &authority,
            abandoned_retry,
            vec![abandoned_attempt.seal(), abandoned_control_attempt.seal()],
        )
        .unwrap();
    drop(abandoned_retry);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(initial_publication)
    );

    let retry = app.begin_window_publication(&authority, window).unwrap();
    let retry_publication = retry.id();
    let mut retry_attempt = app.begin_view_render(&retry, placement).unwrap();
    assert_eq!(
        retry_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        7
    );
    let retry_control_attempt = app.begin_view_render(&retry, control_placement).unwrap();
    let retry = app
        .prepare_window_publication(
            &authority,
            retry,
            vec![retry_attempt.seal(), retry_control_attempt.seal()],
        )
        .unwrap();
    drop(unsafe { retry.publish_code_free_for_test() });
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(retry_publication)
    );

    let replacement = finish(
        manifest(EXTENSION_A, "resource-provider", 2)
            .replacement_policy(ExtensionReplacementPolicy::Reset),
        |registrar| {
            registrar
                .provide_resource(
                    RESOURCE_CONTRIBUTION,
                    ExtensionScopeTarget::App,
                    COUNTER,
                    Counter(8),
                )
                .unwrap();
        },
    );
    let replace = support::replace(&mut app, replacement).unwrap();
    assert_eq!(replace.replaced(), &[EXTENSION_A]);
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), window);
    assert_eq!(invalidated[0].placement_id(), placement);
    assert_eq!(invalidated[0].publication_id(), retry_publication);
    assert!(
        invalidated
            .iter()
            .all(|entry| entry.placement_id() != control_placement)
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(retry_publication)
    );

    let abandoned_replacement = app.begin_window_publication(&authority, window).unwrap();
    let mut abandoned_replacement_attempt = app
        .begin_view_render(&abandoned_replacement, placement)
        .unwrap();
    assert_eq!(
        abandoned_replacement_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        8
    );
    let abandoned_replacement_control_attempt = app
        .begin_view_render(&abandoned_replacement, control_placement)
        .unwrap();
    let abandoned_replacement = app
        .prepare_window_publication(
            &authority,
            abandoned_replacement,
            vec![
                abandoned_replacement_attempt.seal(),
                abandoned_replacement_control_attempt.seal(),
            ],
        )
        .unwrap();
    drop(abandoned_replacement);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(retry_publication)
    );

    let replacement_retry = app.begin_window_publication(&authority, window).unwrap();
    let replacement_publication = replacement_retry.id();
    let mut replacement_attempt = app
        .begin_view_render(&replacement_retry, placement)
        .unwrap();
    assert_eq!(
        replacement_attempt
            .read_resource(COUNTER, |counter| counter.0)
            .unwrap(),
        8
    );
    let replacement_control_attempt = app
        .begin_view_render(&replacement_retry, control_placement)
        .unwrap();
    let replacement_retry = app
        .prepare_window_publication(
            &authority,
            replacement_retry,
            vec![
                replacement_attempt.seal(),
                replacement_control_attempt.seal(),
            ],
        )
        .unwrap();
    drop(unsafe { replacement_retry.publish_code_free_for_test() });
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(replacement_publication)
    );

    let uninstall = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert_eq!(uninstall.removed(), &[EXTENSION_A]);
    let invalidated = app.take_invalidated_view_placements();
    assert_eq!(invalidated.len(), 1);
    assert_eq!(invalidated[0].window_scope(), window);
    assert_eq!(invalidated[0].placement_id(), placement);
    assert_eq!(invalidated[0].publication_id(), replacement_publication);
    assert!(
        invalidated
            .iter()
            .all(|entry| entry.placement_id() != control_placement)
    );
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(replacement_publication)
    );

    let failed_retry = app.begin_window_publication(&authority, window).unwrap();
    let mut failed_attempt = app.begin_view_render(&failed_retry, placement).unwrap();
    assert!(matches!(
        failed_attempt.read_resource(COUNTER, |counter| counter.0),
        Err(WindowPublicationError::Resource(ResourceError::Missing {
            resource,
            scope,
        })) if resource == COUNTER.id() && scope == window
    ));
    let failed_control_attempt = app
        .begin_view_render(&failed_retry, control_placement)
        .unwrap();
    drop(failed_attempt);
    drop(failed_control_attempt);
    drop(failed_retry);
    assert_eq!(
        app.window_publication_head(window).unwrap(),
        Some(replacement_publication)
    );

    app.shutdown_ui_managed_window_scopes(&authority, &[window])
        .unwrap();
    drop(authority);
}

#[test]
fn duplicate_active_extension_id_is_rejected_without_revision_change() {
    let mut app = Application::new();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |_| {});
    let _ = app.install_extension(extension).unwrap();
    let fingerprint = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let duplicate = finish(manifest(EXTENSION_A, "extension-a-v2", 1), |_| {});
    let rejected = app.install_extension(duplicate).unwrap_err();

    assert_eq!(
        rejected.reason(),
        &ExtensionError::DuplicateExtension {
            extension: EXTENSION_A,
        }
    );
    assert_eq!(app.extension_graph_fingerprint(), fingerprint);
    assert_eq!(app.extension_graph_revision(), revision);
}

#[test]
fn one_provider_cannot_repeat_an_exclusive_identity() {
    let mut app = Application::new();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        for (contribution, title) in [
            (LocalContributionKey::from_u128(0x105), "First"),
            (LocalContributionKey::from_u128(0x106), "Second"),
        ] {
            registrar
                .command(
                    contribution,
                    CommandId::from("test.repeated"),
                    CommandMeta::new(title),
                    ContributionMode::Exclusive,
                )
                .unwrap();
        }
    });

    let rejected = app.install_extension(extension).unwrap_err();

    assert!(matches!(
        rejected.reason(),
        ExtensionError::ContributionIdentityConflict {
            identity,
        } if matches!(
            identity.as_ref(),
            fret_runtime::ExtensionConflictIdentity::Command(command)
                if command.as_str() == "test.repeated"
        )
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert!(
        app.extension_command(&CommandId::from("test.repeated"))
            .is_none()
    );
}

#[test]
fn empty_and_duplicate_batch_fail_without_graph_or_revision_change() {
    let mut app = Application::new();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let empty = app.install_extensions(Vec::<Extension>::new()).unwrap_err();
    assert_eq!(empty.reason(), &ExtensionError::EmptyBatch);
    assert!(empty.into_extensions().is_empty());

    let first = finish(manifest(EXTENSION_A, "extension-a", 0), |_| {});
    let duplicate = finish(manifest(EXTENSION_A, "extension-a-again", 0), |_| {});
    let rejected = app.install_extensions(vec![first, duplicate]).unwrap_err();
    assert_eq!(
        rejected.reason(),
        &ExtensionError::DuplicateExtension {
            extension: EXTENSION_A,
        }
    );
    assert_eq!(rejected.into_extensions().len(), 2);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
}

#[test]
fn dependency_version_and_runtime_contract_mismatches_are_atomic() {
    let mut app = Application::new();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();

    let provider = finish(manifest(EXTENSION_A, "provider", 0), |_| {});
    let dependent = finish(
        manifest(EXTENSION_B, "dependent", 0).required_dependency_version(
            EXTENSION_A,
            ExtensionVersionReq::AtLeast(ExtensionVersion::new(2, 0, 0)),
        ),
        |_| {},
    );
    let rejected = app
        .install_extensions(vec![dependent, provider])
        .unwrap_err();
    assert_eq!(
        rejected.reason(),
        &ExtensionError::DependencyVersionMismatch {
            extension: EXTENSION_B,
            dependency: EXTENSION_A,
        }
    );
    assert_eq!(rejected.into_extensions().len(), 2);

    let incompatible = finish(
        manifest(EXTENSION_A, "incompatible", 0).runtime_contract(4, 4),
        |_| {},
    );
    let rejected = app.install_extension(incompatible).unwrap_err();
    assert_eq!(
        rejected.reason(),
        &ExtensionError::RuntimeContractMismatch {
            extension: EXTENSION_A,
        }
    );
    assert_eq!(rejected.into_extensions().len(), 1);

    let obsolete = finish(
        manifest(EXTENSION_A, "obsolete", 0).runtime_contract(2, 2),
        |_| {},
    );
    let rejected = app.install_extension(obsolete).unwrap_err();
    assert_eq!(
        rejected.reason(),
        &ExtensionError::RuntimeContractMismatch {
            extension: EXTENSION_A,
        }
    );
    assert_eq!(rejected.into_extensions().len(), 1);
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
}

#[test]
fn optional_dependencies_allow_absence_but_reject_an_incompatible_present_provider() {
    let mut app = Application::new();
    let optional = finish(
        manifest(EXTENSION_B, "optional-consumer", 0).optional_dependency_version(
            EXTENSION_A,
            ExtensionVersionReq::AtLeast(ExtensionVersion::new(2, 0, 0)),
        ),
        |_| {},
    );
    let _ = app.install_extension(optional).unwrap();
    let _ = support::uninstall(&mut app, EXTENSION_B).unwrap();

    let provider = finish(manifest(EXTENSION_A, "provider", 0), |_| {});
    let optional = finish(
        manifest(EXTENSION_B, "optional-consumer", 0).optional_dependency_version(
            EXTENSION_A,
            ExtensionVersionReq::AtLeast(ExtensionVersion::new(2, 0, 0)),
        ),
        |_| {},
    );
    let rejected = app
        .install_extensions(vec![optional, provider])
        .unwrap_err();
    assert_eq!(
        rejected.reason(),
        &ExtensionError::DependencyVersionMismatch {
            extension: EXTENSION_B,
            dependency: EXTENSION_A,
        }
    );
}

#[test]
fn optional_dependency_does_not_grant_override_authority() {
    let mut app = Application::new();
    let provider = finish(manifest(EXTENSION_A, "provider", 0), |registrar| {
        registrar
            .command(
                LocalContributionKey::from_u128(0x280),
                CommandId::from("test.optional-override"),
                CommandMeta::new("Provider"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let consumer = finish(
        manifest(EXTENSION_B, "consumer", 0).optional_dependency(EXTENSION_A),
        |registrar| {
            registrar
                .command(
                    LocalContributionKey::from_u128(0x281),
                    CommandId::from("test.optional-override"),
                    CommandMeta::new("Consumer"),
                    ContributionMode::Override {
                        provider: EXTENSION_A,
                    },
                )
                .unwrap();
        },
    );

    let rejected = app
        .install_extensions(vec![provider, consumer])
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        ExtensionError::InvalidOverride {
            provider: EXTENSION_A,
            ..
        }
    ));
}

#[test]
fn explicit_override_is_one_commit_and_uninstall_restores_the_prior_provider() {
    let mut app = Application::new();
    let initial = app.extension_graph_fingerprint();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .command(
                COMMAND_CONTRIBUTION,
                CommandId::from("test.shared"),
                CommandMeta::new("A"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let _ = app.install_extension(extension_a).unwrap();
    let after_a = app.extension_graph_revision();

    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).required_dependency(EXTENSION_A),
        |registrar| {
            registrar
                .command(
                    LocalContributionKey::from_u128(0x301),
                    CommandId::from("test.shared"),
                    CommandMeta::new("B"),
                    ContributionMode::Override {
                        provider: EXTENSION_A,
                    },
                )
                .unwrap();
        },
    );
    let _ = app.install_extension(extension_b).unwrap();
    assert_eq!(app.extension_graph_revision(), after_a + 1);
    assert_eq!(
        app.extension_command(&CommandId::from("test.shared"))
            .unwrap()
            .metadata()
            .title
            .as_ref(),
        "B"
    );

    let _ = support::uninstall(&mut app, EXTENSION_B).unwrap();
    assert_eq!(
        app.extension_command(&CommandId::from("test.shared"))
            .unwrap()
            .metadata()
            .title
            .as_ref(),
        "A"
    );
    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert_eq!(app.extension_graph_fingerprint(), initial);
}

#[test]
fn undeclared_override_is_rejected_before_any_provider_changes() {
    let mut app = Application::new();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .command(
                COMMAND_CONTRIBUTION,
                CommandId::from("test.shared"),
                CommandMeta::new("A"),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let _ = app.install_extension(extension_a).unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .command(
                LocalContributionKey::from_u128(0x302),
                CommandId::from("test.shared"),
                CommandMeta::new("B"),
                ContributionMode::Override {
                    provider: EXTENSION_A,
                },
            )
            .unwrap();
    });

    let rejected = app.install_extension(extension_b).unwrap_err();
    assert!(matches!(
        rejected.reason(),
        ExtensionError::InvalidOverride {
            provider: EXTENSION_A,
            ..
        }
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert_eq!(
        app.extension_command(&CommandId::from("test.shared"))
            .unwrap()
            .provider(),
        EXTENSION_A
    );
}

#[test]
fn keymap_and_menu_overrides_publish_only_the_winner_then_restore_the_provider() {
    let mut app = Application::new();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .keymap_binding(
                LocalContributionKey::from_u128(0x310),
                0,
                keymap("test.command-a"),
                ContributionMode::Exclusive,
            )
            .unwrap();
        registrar
            .menu(
                LocalContributionKey::from_u128(0x311),
                0,
                menu("File", MenuRole::File),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let _ = app.install_extension(extension_a).unwrap();
    let extension_b = finish(
        manifest(EXTENSION_B, "extension-b", 0).required_dependency(EXTENSION_A),
        |registrar| {
            registrar
                .keymap_binding(
                    LocalContributionKey::from_u128(0x312),
                    0,
                    keymap("test.command-b"),
                    ContributionMode::Override {
                        provider: EXTENSION_A,
                    },
                )
                .unwrap();
            registrar
                .menu(
                    LocalContributionKey::from_u128(0x313),
                    0,
                    menu("File", MenuRole::File),
                    ContributionMode::Override {
                        provider: EXTENSION_A,
                    },
                )
                .unwrap();
        },
    );
    let _ = app.install_extension(extension_b).unwrap();

    let keymaps = app.extension_keymap_entries();
    assert_eq!(keymaps.len(), 1);
    assert_eq!(keymaps[0].provider(), EXTENSION_B);
    assert_eq!(
        keymaps[0].binding().command.as_ref().unwrap().as_str(),
        "test.command-b"
    );
    let menus = app.extension_menu_entries();
    assert_eq!(menus.len(), 1);
    assert_eq!(menus[0].provider(), EXTENSION_B);

    let _ = support::uninstall(&mut app, EXTENSION_B).unwrap();
    let keymaps = app.extension_keymap_entries();
    assert_eq!(keymaps.len(), 1);
    assert_eq!(keymaps[0].provider(), EXTENSION_A);
    assert_eq!(
        keymaps[0].binding().command.as_ref().unwrap().as_str(),
        "test.command-a"
    );
    let menus = app.extension_menu_entries();
    assert_eq!(menus.len(), 1);
    assert_eq!(menus[0].provider(), EXTENSION_A);
}

#[test]
fn keymap_and_menu_conflicts_fail_as_one_invisible_batch() {
    let mut app = Application::new();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let extension_a = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .keymap_binding(
                LocalContributionKey::from_u128(0x320),
                0,
                keymap("test.command-a"),
                ContributionMode::Exclusive,
            )
            .unwrap();
        registrar
            .menu(
                LocalContributionKey::from_u128(0x321),
                0,
                menu("File", MenuRole::File),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });
    let extension_b = finish(manifest(EXTENSION_B, "extension-b", 0), |registrar| {
        registrar
            .keymap_binding(
                LocalContributionKey::from_u128(0x322),
                0,
                keymap("test.command-b"),
                ContributionMode::Exclusive,
            )
            .unwrap();
        registrar
            .menu(
                LocalContributionKey::from_u128(0x323),
                0,
                menu("File", MenuRole::File),
                ContributionMode::Exclusive,
            )
            .unwrap();
    });

    let rejected = app
        .install_extensions(vec![extension_b, extension_a])
        .unwrap_err();
    assert!(matches!(
        rejected.reason(),
        ExtensionError::ExclusiveConflict { .. }
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert!(app.extension_keymap_entries().is_empty());
    assert!(app.extension_menu_entries().is_empty());
}

#[test]
fn staging_panic_has_no_application_capability_or_live_effect() {
    let app = Application::new();
    let before = app.extension_graph_fingerprint();
    let staged = catch_unwind(AssertUnwindSafe(|| {
        let mut registrar =
            ExtensionRegistrar::new(manifest(EXTENSION_A, "extension-a", 0)).unwrap();
        registrar
            .command(
                COMMAND_CONTRIBUTION,
                CommandId::from("test.never-visible"),
                CommandMeta::new("Never visible"),
                ContributionMode::Exclusive,
            )
            .unwrap();
        panic!("staging failed");
    }));

    assert!(staged.is_err());
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert!(
        app.extension_command(&CommandId::from("test.never-visible"))
            .is_none()
    );
}

#[test]
fn invalid_manifest_fails_before_any_typed_resource_can_be_staged() {
    let invalid = ExtensionManifest::new(
        ExtensionId::from_u128(0),
        "invalid",
        ExtensionVersion::new(1, 0, 0),
    );
    assert!(ExtensionRegistrar::new(invalid).is_err());
}

#[test]
fn rejected_resource_batch_returns_typed_value_for_retry_and_one_final_drop() {
    const DROP_RESOURCE: Resource<DropProbe> = Resource::transient(
        ResourceId::from_u128(0x210),
        "drop-probe",
        ResourceScopes::WORKSPACE,
    )
    .provided_by_extension(EXTENSION_A);
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let missing_target = ExtensionScopeTarget::Workspace(ScopeKey::from_u128(0xdead));
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                missing_target,
                DROP_RESOURCE,
                DropProbe(drops.clone()),
            )
            .unwrap();
    });

    let rejected = app.install_extension(extension).unwrap_err();
    assert_eq!(drops.get(), 0);
    assert!(matches!(
        rejected.reason(),
        ExtensionError::Resource(ResourceError::Scope(_))
    ));
    let extension = rejected
        .into_extensions()
        .pop()
        .expect("the rejected typed Extension must be returned to its caller");
    let workspace = app
        .create_workspace_scope(ScopeKey::from_u128(0xdead), "late-workspace")
        .unwrap();
    let _ = app.install_extension(extension).unwrap();
    assert_eq!(drops.get(), 0);
    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert_eq!(drops.get(), 1);
    app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        .unwrap();
}

#[test]
fn invalid_local_contribution_does_not_reserve_its_identity() {
    use fret_runtime::keymap::{Binding, PlatformFilter};

    let mut registrar = ExtensionRegistrar::new(manifest(EXTENSION_A, "extension-a", 0)).unwrap();
    let invalid = Binding {
        platform: PlatformFilter::All,
        sequence: Vec::new(),
        when: None,
        command: Some(CommandId::from("test.command")),
    };
    assert!(matches!(
        registrar.keymap_binding(
            COMMAND_CONTRIBUTION,
            0,
            invalid,
            ContributionMode::Exclusive,
        ),
        Err(ExtensionStageError::InvalidKeymapBinding { .. })
    ));
    registrar
        .command(
            COMMAND_CONTRIBUTION,
            CommandId::from("test.command"),
            CommandMeta::new("Command"),
            ContributionMode::Exclusive,
        )
        .unwrap();
}

#[test]
fn public_resource_removal_cannot_desynchronize_an_extension_graph() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::App,
                COUNTER,
                Counter(7),
            )
            .unwrap();
    });
    let _ = app.install_extension(extension).unwrap();
    let fingerprint = app.extension_graph_fingerprint();

    assert_eq!(
        app.remove_resource(scope, COUNTER),
        Err(ResourceError::ExtensionOwned {
            resource: COUNTER.id(),
        })
    );
    assert_eq!(app.extension_graph_fingerprint(), fingerprint);
    assert_eq!(
        app.read_resource(scope, COUNTER, |counter| counter.0)
            .unwrap(),
        7
    );
}

#[test]
fn exact_scope_contribution_uses_stable_target_and_must_be_uninstalled_before_scope_close() {
    let mut app = Application::new();
    let workspace_key = ScopeKey::from_u128(0x220);
    let workspace = app
        .create_workspace_scope(workspace_key, "workspace")
        .unwrap();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::Workspace(workspace_key),
                WORKSPACE_COUNTER,
                Counter(9),
            )
            .unwrap();
    });
    let _ = app.install_extension(extension).unwrap();

    assert_eq!(
        app.close_workspace_scope(
            workspace,
            fret_runtime::resource::WorkspaceClosePolicy::CloseWindows,
        ),
        Err(ResourceError::ExtensionContributions { scope: workspace })
    );
    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    app.close_workspace_scope(
        workspace,
        fret_runtime::resource::WorkspaceClosePolicy::CloseWindows,
    )
    .unwrap();
}

#[test]
fn rejected_exact_window_resource_close_leaves_the_window_open() {
    let mut app = Application::new();
    let window_key = ScopeKey::from_u128(0x221);
    let window = app.create_window_scope(window_key, "window", None).unwrap();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .provide_resource(
                RESOURCE_CONTRIBUTION,
                ExtensionScopeTarget::Window(window_key),
                WINDOW_COUNTER,
                Counter(11),
            )
            .unwrap();
    });
    let _ = app.install_extension(extension).unwrap();

    assert_eq!(
        app.close_window_scope(window),
        Err(ResourceError::ExtensionContributions { scope: window })
    );
    assert_eq!(
        app.read_resource(window, WINDOW_COUNTER, |counter| counter.0)
            .unwrap(),
        11
    );
    app.reattach_window_scope(window, None).unwrap();

    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    app.close_window_scope(window).unwrap();
}

#[test]
fn rejected_window_point_workspace_close_leaves_every_scope_open() {
    let mut app = Application::new();
    let workspace_key = ScopeKey::from_u128(0x222);
    let window_key = ScopeKey::from_u128(0x223);
    let workspace = app
        .create_workspace_scope(workspace_key, "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key, "window", Some(workspace))
        .unwrap();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .extension_point(LocalContributionKey::from_u128(0x224), WINDOW_POINT)
            .unwrap();
        registrar
            .contribute(
                LocalContributionKey::from_u128(0x225),
                ExtensionScopeTarget::Window(window_key),
                WINDOW_POINT,
                0,
                ContributionMode::Multiple,
                &PointPayload {
                    label: "window".to_owned(),
                },
            )
            .unwrap();
    });
    let _ = app.install_extension(extension).unwrap();

    assert_eq!(
        app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows),
        Err(ResourceError::ExtensionContributions { scope: window })
    );
    assert_eq!(app.window_workspace(window).unwrap(), Some(workspace));
    app.reattach_window_scope(window, Some(workspace)).unwrap();

    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    app.close_workspace_scope(workspace, WorkspaceClosePolicy::CloseWindows)
        .unwrap();
}

#[test]
fn rejected_workspace_point_detach_leaves_window_attachment_unchanged() {
    let mut app = Application::new();
    let workspace_key = ScopeKey::from_u128(0x226);
    let window_key = ScopeKey::from_u128(0x227);
    let workspace = app
        .create_workspace_scope(workspace_key, "workspace")
        .unwrap();
    let window = app
        .create_window_scope(window_key, "window", Some(workspace))
        .unwrap();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .extension_point(LocalContributionKey::from_u128(0x228), WORKSPACE_POINT)
            .unwrap();
        registrar
            .contribute(
                LocalContributionKey::from_u128(0x229),
                ExtensionScopeTarget::Workspace(workspace_key),
                WORKSPACE_POINT,
                0,
                ContributionMode::Multiple,
                &PointPayload {
                    label: "workspace".to_owned(),
                },
            )
            .unwrap();
    });
    let _ = app.install_extension(extension).unwrap();

    assert_eq!(
        app.close_workspace_scope(workspace, WorkspaceClosePolicy::DetachWindows),
        Err(ResourceError::ExtensionContributions { scope: workspace })
    );
    assert_eq!(app.window_workspace(window).unwrap(), Some(workspace));
    assert_eq!(app.attached_windows(workspace).unwrap(), vec![window]);
    app.reattach_window_scope(window, Some(workspace)).unwrap();

    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    app.close_workspace_scope(workspace, WorkspaceClosePolicy::DetachWindows)
        .unwrap();
    assert_eq!(app.window_workspace(window).unwrap(), None);
    app.close_window_scope(window).unwrap();
}

#[test]
fn extension_handler_activation_requires_a_declared_single_use_capability() {
    let mut app = Application::new();
    let handler_contribution = LocalContributionKey::from_u128(0x230);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                handler_contribution,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit
        .take_activation(EXTENSION_A)
        .expect("a fresh install opens one exact Extension generation");
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let handler = app
        .activate_extension(activation, |cx| {
            let handler = cx.register_handler(handler_contribution, route, |_| {})?;
            assert!(
                cx.register_handler(handler_contribution, route, |_| {})
                    .is_err()
            );
            assert!(
                cx.register_handler(LocalContributionKey::from_u128(0x231), route, |_| {})
                    .is_err()
            );
            Ok(handler)
        })
        .unwrap();
    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert!(app.invoke_handler(handler, route).is_err());
}

#[test]
fn activation_requires_every_declared_runtime_capability() {
    let mut app = Application::new();
    let handler_contribution = LocalContributionKey::from_u128(0x232);
    let task_contribution = LocalContributionKey::from_u128(0x233);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                handler_contribution,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
        registrar
            .declare_owned_capability(
                task_contribution,
                fret_runtime::ExtensionContributionKind::Task,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(EXTENSION_A).unwrap();
    let owner = activation.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let error = app
        .activate_extension(activation, |cx| {
            cx.register_handler(handler_contribution, route, |_| {})
                .map(|_| ())
        })
        .unwrap_err();

    assert!(matches!(
        error,
        fret_runtime::ExtensionActivationError::Extension(
            ExtensionError::RequiredActivationIncomplete { extension, pending }
        ) if extension == EXTENSION_A && pending == vec![task_contribution]
    ));
    assert_eq!(
        app.extension_restart_reason(),
        Some(ExtensionRestartReason::ActivationFailed {
            extension: EXTENSION_A,
        })
    );
    assert_eq!(app.census().owner_total(owner), 0);
}

#[test]
fn activation_error_removes_partial_handlers_and_closes_user_dispatch() {
    let mut app = Application::new();
    let handler_contribution = LocalContributionKey::from_u128(0x238);
    let undeclared_contribution = LocalContributionKey::from_u128(0x239);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                handler_contribution,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(EXTENSION_A).unwrap();
    let owner = activation.owner();
    let registered = Cell::new(None);
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let result = app.activate_extension(activation, |cx| {
        registered.set(Some(cx.register_handler(
            handler_contribution,
            route,
            |_| {},
        )?));
        cx.register_handler(undeclared_contribution, route, |_| {})
            .map(|_| ())
    });

    assert!(matches!(
        result,
        Err(fret_runtime::ExtensionActivationError::Extension(
            ExtensionError::CapabilityNotDeclared { local_key, .. }
        )) if local_key == undeclared_contribution
    ));
    assert!(!app.user_dispatch_open());
    assert_eq!(
        app.extension_restart_reason(),
        Some(ExtensionRestartReason::ActivationFailed {
            extension: EXTENSION_A
        })
    );
    assert_eq!(app.census().owner_total(owner), 0);
    assert!(matches!(
        app.invoke_handler(registered.get().unwrap(), route),
        Err(fret_runtime::handler::HandlerError::Runtime(_))
    ));
}

#[test]
fn activation_panic_removes_partial_handlers_before_resuming_unwind() {
    let mut app = Application::new();
    let handler_contribution = LocalContributionKey::from_u128(0x23a);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                handler_contribution,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(EXTENSION_A).unwrap();
    let owner = activation.owner();
    let registered = Cell::new(None);
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _: Result<(), fret_runtime::ExtensionActivationError> =
            app.activate_extension(activation, |cx| {
                registered.set(Some(cx.register_handler(
                    handler_contribution,
                    route,
                    |_| {},
                )?));
                panic!("activation panic");
            });
    }));

    assert!(panic.is_err());
    assert!(!app.user_dispatch_open());
    assert_eq!(
        app.extension_restart_reason(),
        Some(ExtensionRestartReason::ActivationPanic {
            extension: EXTENSION_A
        })
    );
    assert_eq!(app.census().owner_total(owner), 0);
    assert!(matches!(
        app.invoke_handler(registered.get().unwrap(), route),
        Err(fret_runtime::handler::HandlerError::Runtime(_))
    ));
}

#[test]
fn activation_cleanup_panic_cannot_replace_the_first_restart_reason() {
    let mut app = Application::new();
    let handler_contribution = LocalContributionKey::from_u128(0x23b);
    let undeclared_contribution = LocalContributionKey::from_u128(0x23c);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                handler_contribution,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(EXTENSION_A).unwrap();
    let owner = activation.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let result = app.activate_extension(activation, |cx| {
        let probe = PanicHandlerDrop;
        cx.register_handler(handler_contribution, route, move |_| {
            let _ = &probe;
        })?;
        cx.register_handler(undeclared_contribution, route, |_| {})
            .map(|_| ())
    });

    assert!(matches!(
        result,
        Err(fret_runtime::ExtensionActivationError::Extension(
            ExtensionError::CapabilityNotDeclared { local_key, .. }
        )) if local_key == undeclared_contribution
    ));
    assert_eq!(
        app.extension_restart_reason(),
        Some(ExtensionRestartReason::ActivationFailed {
            extension: EXTENSION_A
        })
    );
    assert_eq!(
        app.owner_state(owner),
        Ok(fret_runtime::owner::OwnerState::Poisoned)
    );
}

#[test]
fn activation_task_cleanup_panic_preserves_the_primary_typed_error() {
    let mut app = Application::new();
    let task_contribution = LocalContributionKey::from_u128(0x23d);
    let undeclared_contribution = LocalContributionKey::from_u128(0x23e);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                task_contribution,
                fret_runtime::ExtensionContributionKind::Task,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(EXTENSION_A).unwrap();
    let owner = activation.owner();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let result = app.activate_extension(activation, |cx| {
        let (_task, ticket) =
            cx.register_task::<PanicTaskOutput>(task_contribution, "activation cleanup task")?;
        support::run_task_inline(ticket, |_| PanicTaskOutput);
        cx.register_handler(undeclared_contribution, route, |_| {})
            .map(|_| ())
    });

    assert!(matches!(
        result,
        Err(fret_runtime::ExtensionActivationError::Extension(
            ExtensionError::CapabilityNotDeclared { local_key, .. }
        )) if local_key == undeclared_contribution
    ));
    assert_eq!(
        app.extension_restart_reason(),
        Some(ExtensionRestartReason::ActivationFailed {
            extension: EXTENSION_A
        })
    );
    assert_eq!(
        app.owner_state(owner),
        Ok(fret_runtime::owner::OwnerState::Poisoned)
    );
}

#[test]
fn fresh_install_requires_a_safe_point_before_opening_an_owner() {
    let mut app = Application::new();
    let frame = app
        .begin_frame(app.origin(), "extension safe point test")
        .unwrap();
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |_| {});

    let rejected = app.install_extension(extension).unwrap_err();

    assert!(matches!(
        rejected.reason(),
        ExtensionError::SafePointBusy { .. }
    ));
    assert!(app.user_dispatch_open());
    assert_eq!(app.extension_graph_revision(), 0);
    drop(frame);
}

#[test]
fn public_unregister_cannot_reopen_an_extension_generation_capability() {
    let mut app = Application::new();
    let handler_contribution = LocalContributionKey::from_u128(0x240);
    let extension = finish(manifest(EXTENSION_A, "extension-a", 0), |registrar| {
        registrar
            .declare_owned_capability(
                handler_contribution,
                fret_runtime::ExtensionContributionKind::Handler,
            )
            .unwrap();
    });
    let mut commit = app.install_extension(extension).unwrap();
    let activation = commit.take_activation(EXTENSION_A).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);

    let first = app
        .activate_extension(activation, |cx| {
            cx.register_handler(handler_contribution, route, |_| {})
        })
        .unwrap();
    assert_eq!(
        app.unregister_handler(first),
        Err(fret_runtime::handler::HandlerError::ExtensionCapabilityRequired)
    );
    app.invoke_handler(first, route).unwrap();
    let _ = support::uninstall(&mut app, EXTENSION_A).unwrap();
    assert!(app.invoke_handler(first, route).is_err());
}
