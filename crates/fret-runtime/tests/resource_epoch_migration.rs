use std::cell::Cell;
use std::rc::Rc;

use fret_runtime::ExtensionId;
use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::owner::OwnerState;
use fret_runtime::resource::{
    Resource, ResourceCodecError, ResourceError, ResourceId, ResourceMigrationError,
    ResourceMigrationRegistry, ResourceProviderAuthority, ResourceRestoreError, ResourceScopes,
    ResourceSnapshot, ResourceSnapshotError, ResourceSnapshotWireError, ScopeKey,
};
use static_assertions::assert_impl_all;

const SETTINGS_ID: ResourceId = ResourceId::from_u128(0x5001);

#[derive(Debug)]
struct OldSettings {
    draft: String,
    drops: Rc<Cell<u32>>,
}

impl Drop for OldSettings {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct NewSettings {
    draft: String,
    migrated: bool,
}

#[derive(Debug)]
struct SnapshotDropPanic {
    drops: Rc<Cell<u32>>,
}

impl Drop for SnapshotDropPanic {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
        panic!("snapshot value drop panic");
    }
}

const OLD_SETTINGS: Resource<OldSettings> =
    Resource::snapshot_bytes(SETTINGS_ID, "tests.settings", 1, ResourceScopes::APP);

const NEW_SETTINGS: Resource<NewSettings> =
    Resource::snapshot_bytes(SETTINGS_ID, "tests.settings", 2, ResourceScopes::APP);

const SNAPSHOT_DROP_PANIC: Resource<SnapshotDropPanic> = Resource::snapshot_bytes(
    ResourceId::from_u128(0x5004),
    "tests.snapshot-drop-panic",
    1,
    ResourceScopes::APP,
);

const WORKSPACE_SETTINGS_ID: ResourceId = ResourceId::from_u128(0x5002);

const OLD_WORKSPACE_SETTINGS: Resource<OldSettings> = Resource::snapshot_bytes(
    WORKSPACE_SETTINGS_ID,
    "tests.workspace-settings",
    1,
    ResourceScopes::WORKSPACE,
);

const NEW_WORKSPACE_SETTINGS: Resource<NewSettings> = Resource::snapshot_bytes(
    WORKSPACE_SETTINGS_ID,
    "tests.workspace-settings",
    2,
    ResourceScopes::WORKSPACE,
);

const WINDOW_SETTINGS_ID: ResourceId = ResourceId::from_u128(0x5003);

const OLD_WINDOW_SETTINGS: Resource<OldSettings> = Resource::snapshot_bytes(
    WINDOW_SETTINGS_ID,
    "tests.window-settings",
    1,
    ResourceScopes::WINDOW,
);

const NEW_WINDOW_SETTINGS: Resource<NewSettings> = Resource::snapshot_bytes(
    WINDOW_SETTINGS_ID,
    "tests.window-settings",
    2,
    ResourceScopes::WINDOW,
);

assert_impl_all!(ResourceSnapshot: Send, Sync);

#[test]
fn code_free_snapshot_reconstructs_a_distinct_rust_type_in_another_kernel() {
    let drops = Rc::new(Cell::new(0));
    let mut old_app = Application::new();
    let old_scope = old_app.app_scope();
    let old_slot = old_app
        .provide_resource(
            old_scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "unsaved".to_owned(),
                drops: drops.clone(),
            },
        )
        .unwrap();

    let snapshot = old_app
        .take_resource_snapshot(&old_slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();

    assert_eq!(drops.get(), 1);
    assert!(!old_slot.is_live(&old_app));
    assert_eq!(snapshot.resource_id(), SETTINGS_ID);
    assert_eq!(snapshot.source_schema().version(), 1);
    assert_eq!(
        snapshot.scope().key(),
        old_app.scope_key(old_scope).unwrap()
    );

    let bytes = snapshot.to_bytes().unwrap();
    let snapshot = ResourceSnapshot::from_bytes(&bytes).unwrap();
    drop(old_app);

    let mut new_app = Application::new();
    let new_scope = new_app.app_scope();
    let mut migrations = ResourceMigrationRegistry::new();
    migrations
        .register(OLD_SETTINGS.schema(), NEW_SETTINGS)
        .unwrap();
    let new_slot = new_app
        .restore_resource(
            new_scope,
            NEW_SETTINGS,
            &snapshot,
            &migrations,
            |source, payload| {
                assert_eq!(source.version(), 1);
                let draft = String::from_utf8(payload.to_vec())
                    .map_err(|error| ResourceCodecError::new(error.to_string()))?;
                Ok(NewSettings {
                    draft,
                    migrated: true,
                })
            },
        )
        .unwrap();

    assert_eq!(new_slot.resource_id(), SETTINGS_ID);
    assert_eq!(
        new_app
            .read_resource(new_scope, NEW_SETTINGS, |settings| (
                settings.draft.clone(),
                settings.migrated,
            ))
            .unwrap(),
        ("unsaved".to_owned(), true)
    );
}

#[test]
fn duplicate_snapshot_restore_rejects_before_decode_and_preserves_existing_target() {
    let drops = Rc::new(Cell::new(0));
    let mut old_app = Application::new();
    let old_scope = old_app.app_scope();
    let old_slot = old_app
        .provide_resource(
            old_scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "first".to_owned(),
                drops,
            },
        )
        .unwrap();
    let snapshot = old_app
        .take_resource_snapshot(&old_slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();

    let mut app = Application::new();
    let scope = app.app_scope();
    let mut migrations = ResourceMigrationRegistry::new();
    migrations
        .register(OLD_SETTINGS.schema(), NEW_SETTINGS)
        .unwrap();
    let decode_calls = Rc::new(Cell::new(0));
    let counted_decode = Rc::clone(&decode_calls);
    let slot = app
        .restore_resource(
            scope,
            NEW_SETTINGS,
            &snapshot,
            &migrations,
            move |_, payload| {
                counted_decode.set(counted_decode.get() + 1);
                Ok(NewSettings {
                    draft: String::from_utf8(payload.to_vec())
                        .map_err(|error| ResourceCodecError::new(error.to_string()))?,
                    migrated: true,
                })
            },
        )
        .unwrap();
    let slot_id = slot.id();
    let revision = slot.revision(&app).unwrap();
    assert_eq!(decode_calls.get(), 1);
    assert_eq!(app.take_resource_changes().len(), 1);
    assert!(app.take_changed_entities().is_empty());

    let duplicate_decode_calls = Rc::clone(&decode_calls);
    let duplicate =
        app.restore_resource(scope, NEW_SETTINGS, &snapshot, &migrations, move |_, _| {
            duplicate_decode_calls.set(duplicate_decode_calls.get() + 1);
            Ok(NewSettings {
                draft: "duplicate".to_owned(),
                migrated: true,
            })
        });

    assert!(matches!(
        duplicate,
        Err(ResourceRestoreError::Resource(
            ResourceError::DuplicateProvider {
                resource,
                scope: duplicate_scope,
            }
        )) if resource == SETTINGS_ID && duplicate_scope == scope
    ));
    assert_eq!(decode_calls.get(), 1);
    assert!(slot.is_live(&app));
    assert_eq!(slot.id(), slot_id);
    assert_eq!(slot.revision(&app).unwrap(), revision);
    assert_eq!(
        app.read_resource(scope, NEW_SETTINGS, |settings| (
            settings.draft.clone(),
            settings.migrated,
        ))
        .unwrap(),
        ("first".to_owned(), true)
    );
    assert!(app.take_resource_changes().is_empty());
    assert!(app.take_changed_entities().is_empty());
}

#[test]
fn snapshot_failure_leaves_the_typed_slot_live_and_unchanged() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let scope = app.app_scope();
    let slot = app
        .provide_resource(
            scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "live".to_owned(),
                drops: drops.clone(),
            },
        )
        .unwrap();
    let revision = slot.revision(&app).unwrap();
    let origin = app.origin();
    let entity = app.new_entity(()).unwrap();
    let dependency = app
        .observe_resource(scope, OLD_SETTINGS)
        .unwrap()
        .dependency();
    app.commit_resource_dependencies(entity.id(), [dependency])
        .unwrap();
    app.take_resource_changes();
    let typed_state_count = app.census().count(origin, CodeCarrierKind::TypedState);

    let result =
        app.take_resource_snapshot(&slot, |_| Err(ResourceCodecError::new("encode failed")));

    assert!(result.is_err());
    assert!(slot.is_live(&app));
    assert_eq!(slot.revision(&app).unwrap(), revision);
    assert_eq!(drops.get(), 0);
    assert!(app.take_resource_changes().is_empty());
    assert!(app.take_changed_entities().is_empty());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::TypedState),
        typed_state_count
    );
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(
        app.read_resource(scope, OLD_SETTINGS, |settings| settings.draft.clone())
            .unwrap(),
        "live"
    );
}

#[test]
fn snapshot_encode_panic_restores_a_poisoned_slot_without_notifications() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let scope = app.app_scope();
    let origin = app.origin();
    let slot = app
        .provide_resource(
            scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "panic".to_owned(),
                drops: drops.clone(),
            },
        )
        .unwrap();
    let entity = app.new_entity(()).unwrap();
    let dependency = app
        .observe_resource(scope, OLD_SETTINGS)
        .unwrap()
        .dependency();
    app.commit_resource_dependencies(entity.id(), [dependency])
        .unwrap();
    app.take_resource_changes();

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.take_resource_snapshot(&slot, |_| -> Result<Vec<u8>, ResourceCodecError> {
            panic!("snapshot encode panic")
        })
        .unwrap();
    }));

    assert!(panic.is_err());
    assert!(slot.is_live(&app));
    assert!(matches!(
        slot.revision(&app),
        Err(fret_runtime::resource::ResourceError::PoisonedSlot { slot: poisoned })
            if poisoned == slot.id()
    ));
    assert_eq!(app.owner_state(app.owner()).unwrap(), OwnerState::Poisoned);
    assert_eq!(drops.get(), 0);
    assert!(app.take_resource_changes().is_empty());
    assert!(app.take_changed_entities().is_empty());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 1);
}

#[test]
fn successful_snapshot_take_removes_the_slot_and_invalidates_dependents() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let scope = app.app_scope();
    let slot = app
        .provide_resource(
            scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "taken".to_owned(),
                drops: drops.clone(),
            },
        )
        .unwrap();
    let entity = app.new_entity(()).unwrap();
    let dependency = app
        .observe_resource(scope, OLD_SETTINGS)
        .unwrap()
        .dependency();
    app.commit_resource_dependencies(entity.id(), [dependency])
        .unwrap();
    app.take_resource_changes();

    let snapshot = app
        .take_resource_snapshot(&slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();

    assert_eq!(snapshot.payload(), b"taken");
    assert!(!slot.is_live(&app));
    assert_eq!(drops.get(), 1);
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), slot.id());
    assert_eq!(app.take_changed_entities(), [entity.id()]);
}

#[test]
fn snapshot_drop_panic_is_destructive_and_fail_closed() {
    let drops = Rc::new(Cell::new(0));
    let encoded = Cell::new(0);
    let mut app = Application::new();
    let provider = app.owner();
    let origin = app.origin();
    let scope = app.app_scope();
    let slot = app
        .provide_resource(
            scope,
            SNAPSHOT_DROP_PANIC,
            SnapshotDropPanic {
                drops: drops.clone(),
            },
        )
        .unwrap();
    let entity = app.new_entity(()).unwrap();
    let dependency = app
        .observe_resource(scope, SNAPSHOT_DROP_PANIC)
        .unwrap()
        .dependency();
    app.commit_resource_dependencies(entity.id(), [dependency])
        .unwrap();
    app.take_resource_changes();
    app.take_changed_entities();

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.take_resource_snapshot(&slot, |_| {
            encoded.set(encoded.get() + 1);
            Ok(vec![1])
        })
        .unwrap();
    }));

    assert!(panic.is_err());
    assert_eq!(encoded.get(), 1);
    assert_eq!(drops.get(), 1);
    assert!(!slot.is_live(&app));
    assert!(matches!(
        slot.revision(&app),
        Err(ResourceError::StaleSlot { slot: stale }) if stale == slot.id()
    ));
    assert_eq!(app.owner_state(provider).unwrap(), OwnerState::Poisoned);
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 1);
    let census = app.check_epoch_empty(origin.epoch()).unwrap_err();
    assert!(census.blockers().iter().any(|blocker| {
        blocker.owner() == origin.owner()
            && blocker.epoch() == origin.epoch()
            && blocker.kind() == CodeCarrierKind::TypedState
    }));
    let changes = app.take_resource_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].slot(), slot.id());
    assert_eq!(app.take_changed_entities(), [entity.id()]);
    assert!(app.take_resource_changes().is_empty());
    assert!(app.take_changed_entities().is_empty());
}

#[test]
fn resource_handles_reject_foreign_and_destroyed_applications_before_encoding() {
    let mut source = Application::new();
    let scope = source.app_scope();
    let slot = source
        .provide_resource(
            scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "isolated".to_owned(),
                drops: Rc::new(Cell::new(0)),
            },
        )
        .unwrap();
    let observation = source.observe_resource(scope, OLD_SETTINGS).unwrap();
    let revision = slot.revision(&source).unwrap();
    source.take_resource_changes();

    let mut foreign = Application::new();
    assert_eq!(
        slot.revision(&foreign),
        Err(ResourceError::WrongApplication)
    );
    assert_eq!(
        observation.is_stale(&foreign),
        Err(ResourceError::WrongApplication)
    );
    let encoded = Cell::new(false);
    assert!(matches!(
        foreign.take_resource_snapshot(&slot, |_| {
            encoded.set(true);
            Ok(Vec::new())
        }),
        Err(ResourceSnapshotError::Resource(
            ResourceError::WrongApplication
        ))
    ));
    assert!(!encoded.get());
    assert_eq!(slot.revision(&source).unwrap(), revision);
    assert!(source.take_resource_changes().is_empty());
    assert!(foreign.take_resource_changes().is_empty());

    let stale = slot.id();
    drop(source);
    assert!(matches!(
        slot.revision(&foreign),
        Err(ResourceError::StaleSlot { slot }) if slot == stale
    ));
    assert_eq!(
        observation.is_stale(&foreign),
        Err(ResourceError::WrongApplication)
    );
}

#[test]
fn failed_restores_leave_target_unchanged_and_preserve_snapshot_for_retry() {
    let drops = Rc::new(Cell::new(0));
    let mut old_app = Application::new();
    let old_scope = old_app.app_scope();
    let old_slot = old_app
        .provide_resource(
            old_scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "draft".to_owned(),
                drops: drops.clone(),
            },
        )
        .unwrap();
    let snapshot = old_app
        .take_resource_snapshot(&old_slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();

    let mut new_app = Application::new();
    let new_scope = new_app.app_scope();
    let new_origin = new_app.origin();
    let consumer = new_app.new_entity(()).unwrap();
    let absence = new_app
        .observe_optional_resource(new_scope, NEW_SETTINGS)
        .unwrap()
        .dependency();
    new_app
        .commit_resource_dependencies(consumer.id(), [absence])
        .unwrap();
    let missing_route = new_app.restore_resource(
        new_scope,
        NEW_SETTINGS,
        &snapshot,
        &ResourceMigrationRegistry::new(),
        |_, _| unreachable!("missing route must reject before decode"),
    );
    assert!(matches!(
        missing_route,
        Err(ResourceRestoreError::Migration(
            ResourceMigrationError::RouteMissing { .. }
        ))
    ));
    assert!(
        new_app
            .read_optional_resource(new_scope, NEW_SETTINGS, |_| ())
            .unwrap()
            .is_none()
    );
    assert!(new_app.take_resource_changes().is_empty());
    assert!(new_app.take_changed_entities().is_empty());
    assert_eq!(
        new_app
            .census()
            .count(new_origin, CodeCarrierKind::TypedState),
        0
    );

    let mut migrations = ResourceMigrationRegistry::new();
    migrations
        .register(OLD_SETTINGS.schema(), NEW_SETTINGS)
        .unwrap();
    let decode_failure =
        new_app.restore_resource(new_scope, NEW_SETTINGS, &snapshot, &migrations, |_, _| {
            Err(ResourceCodecError::new("decode failed"))
        });
    assert!(matches!(
        decode_failure,
        Err(ResourceRestoreError::Codec(_))
    ));
    assert!(
        new_app
            .read_optional_resource(new_scope, NEW_SETTINGS, |_| ())
            .unwrap()
            .is_none()
    );
    assert!(new_app.take_resource_changes().is_empty());
    assert!(new_app.take_changed_entities().is_empty());
    assert_eq!(
        new_app
            .census()
            .count(new_origin, CodeCarrierKind::ActiveExecution),
        0
    );

    new_app
        .restore_resource(
            new_scope,
            NEW_SETTINGS,
            &snapshot,
            &migrations,
            |_, payload| {
                Ok(NewSettings {
                    draft: String::from_utf8(payload.to_vec())
                        .map_err(|error| ResourceCodecError::new(error.to_string()))?,
                    migrated: true,
                })
            },
        )
        .unwrap();
    assert_eq!(
        new_app
            .read_resource(new_scope, NEW_SETTINGS, |settings| settings.draft.clone())
            .unwrap(),
        "draft"
    );
    assert_eq!(new_app.take_resource_changes().len(), 1);
    assert_eq!(new_app.take_changed_entities(), [consumer.id()]);
}

#[test]
fn restore_decode_panic_poisons_target_without_publishing_partial_state() {
    let drops = Rc::new(Cell::new(0));
    let mut old_app = Application::new();
    let old_scope = old_app.app_scope();
    let old_slot = old_app
        .provide_resource(
            old_scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "panic".to_owned(),
                drops,
            },
        )
        .unwrap();
    let snapshot = old_app
        .take_resource_snapshot(&old_slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();

    let mut app = Application::new();
    let scope = app.app_scope();
    let origin = app.origin();
    let consumer = app.new_entity(()).unwrap();
    let absence = app
        .observe_optional_resource(scope, NEW_SETTINGS)
        .unwrap()
        .dependency();
    app.commit_resource_dependencies(consumer.id(), [absence])
        .unwrap();
    let mut migrations = ResourceMigrationRegistry::new();
    migrations
        .register(OLD_SETTINGS.schema(), NEW_SETTINGS)
        .unwrap();

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.restore_resource(
            scope,
            NEW_SETTINGS,
            &snapshot,
            &migrations,
            |_, _| -> Result<NewSettings, ResourceCodecError> { panic!("restore decode panic") },
        )
        .unwrap();
    }));

    assert!(panic.is_err());
    assert_eq!(app.owner_state(app.owner()).unwrap(), OwnerState::Poisoned);
    assert!(
        app.read_optional_resource(scope, NEW_SETTINGS, |_| ())
            .unwrap()
            .is_none()
    );
    assert!(app.take_resource_changes().is_empty());
    assert!(app.take_changed_entities().is_empty());
    assert_eq!(
        app.census().count(origin, CodeCarrierKind::ActiveExecution),
        0
    );
    assert_eq!(app.census().count(origin, CodeCarrierKind::TypedState), 0);
}

#[test]
fn snapshot_wire_rejects_unknown_versions_without_typed_state() {
    let mut app = Application::new();
    let scope = app.app_scope();
    let slot = app
        .provide_resource(
            scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "wire".to_owned(),
                drops: Rc::new(Cell::new(0)),
            },
        )
        .unwrap();
    let snapshot = app
        .take_resource_snapshot(&slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let fixture = include_bytes!("fixtures/resource_snapshot_v2.json");
    let fixture = fixture.strip_suffix(b"\n").unwrap_or(fixture);
    assert_eq!(bytes, fixture);
    assert_eq!(ResourceSnapshot::from_bytes(fixture).unwrap(), snapshot);
    let legacy = include_bytes!("fixtures/resource_snapshot_v1.json");
    assert!(matches!(
        ResourceSnapshot::from_bytes(legacy),
        Err(ResourceSnapshotWireError::UnknownFormatVersion { found: 1 })
    ));
    let original: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let mut value = original.clone();
    value["format_version"] = serde_json::json!(999);

    assert!(ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).is_err());
    assert!(serde_json::from_value::<ResourceSnapshot>(value).is_err());

    let mut value = original.clone();
    value["unexpected"] = serde_json::json!(true);
    assert!(ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).is_err());

    let mut value = original;
    value["scope"]["key"] = serde_json::json!("00000000000000000000000000000001");
    assert!(ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).is_err());

    let encoded = serde_json::to_string(&snapshot).unwrap();
    assert!(!encoded.contains("TypeId"));
    assert!(!encoded.contains(std::any::type_name::<OldSettings>()));
}

#[test]
fn restore_rejects_tampered_provider_authority_before_decode() {
    let mut source = Application::new();
    let source_scope = source.app_scope();
    let slot = source
        .provide_resource(
            source_scope,
            OLD_SETTINGS,
            OldSettings {
                draft: "provider-authority".to_owned(),
                drops: Rc::new(Cell::new(0)),
            },
        )
        .unwrap();
    let snapshot = source
        .take_resource_snapshot(&slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();
    assert_eq!(
        snapshot.provider_authority(),
        ResourceProviderAuthority::Runtime
    );

    let extension = ExtensionId::from_u128(0x50ff);
    let mut wire: serde_json::Value =
        serde_json::from_slice(&snapshot.to_bytes().unwrap()).unwrap();
    wire["provider_authority"] =
        serde_json::to_value(ResourceProviderAuthority::Extension(extension)).unwrap();
    let tampered = ResourceSnapshot::from_bytes(&serde_json::to_vec(&wire).unwrap()).unwrap();

    let mut target = Application::new();
    let target_scope = target.app_scope();
    let decoded = Cell::new(false);
    let result = target.restore_resource(
        target_scope,
        NEW_SETTINGS,
        &tampered,
        &ResourceMigrationRegistry::new(),
        |_, _| {
            decoded.set(true);
            Ok(NewSettings {
                draft: String::new(),
                migrated: true,
            })
        },
    );

    assert!(matches!(
        result,
        Err(ResourceRestoreError::Resource(
            ResourceError::ProviderAuthorityMismatch {
                resource: SETTINGS_ID,
                expected: ResourceProviderAuthority::Runtime,
                actual: ResourceProviderAuthority::Extension(actual),
            }
        )) if actual == extension
    ));
    assert!(!decoded.get());
    assert!(
        target
            .read_optional_resource(target_scope, NEW_SETTINGS, |_| ())
            .unwrap()
            .is_none()
    );
    assert!(target.take_resource_changes().is_empty());
}

#[test]
fn window_snapshot_tampering_is_rejected_before_new_epoch_decode() {
    let workspace_key = ScopeKey::from_u128(0x5201);
    let window_key = ScopeKey::from_u128(0x5202);
    let mut old_app = Application::new();
    let old_workspace = old_app
        .create_workspace_scope(workspace_key, "workspace")
        .unwrap();
    let old_window = old_app
        .create_window_scope(window_key, "window", Some(old_workspace))
        .unwrap();
    let old_slot = old_app
        .provide_resource(
            old_window,
            OLD_WINDOW_SETTINGS,
            OldSettings {
                draft: "attached".to_owned(),
                drops: Rc::new(Cell::new(0)),
            },
        )
        .unwrap();
    let snapshot = old_app
        .take_resource_snapshot(&old_slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();
    let original: serde_json::Value =
        serde_json::from_slice(&snapshot.to_bytes().unwrap()).unwrap();

    let mut new_app = Application::new();
    let new_workspace = new_app
        .create_workspace_scope(workspace_key, "workspace")
        .unwrap();
    let new_window = new_app
        .create_window_scope(window_key, "window", Some(new_workspace))
        .unwrap();
    let mut migrations = ResourceMigrationRegistry::new();
    migrations
        .register(OLD_WINDOW_SETTINGS.schema(), NEW_WINDOW_SETTINGS)
        .unwrap();

    let mut tampered = Vec::new();
    let mut value = original.clone();
    value["resource_id"] = serde_json::json!(ResourceId::from_u128(0xdead).to_string());
    tampered.push(ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).unwrap());
    let mut value = original.clone();
    value["source_schema"]["version"] = serde_json::json!(99);
    tampered.push(ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).unwrap());
    let mut value = original.clone();
    value["scope"]["attached_workspace"] =
        serde_json::json!(ScopeKey::from_u128(0x5209).to_string());
    tampered.push(ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).unwrap());
    for snapshot in tampered {
        let decoded = Cell::new(false);
        let result = new_app.restore_resource(
            new_window,
            NEW_WINDOW_SETTINGS,
            &snapshot,
            &migrations,
            |_, _| {
                decoded.set(true);
                Ok(NewSettings {
                    draft: String::new(),
                    migrated: true,
                })
            },
        );
        assert!(result.is_err());
        assert!(!decoded.get());
    }

    let mut value = original;
    value["source_epoch"] = serde_json::json!(99);
    let future_snapshot =
        ResourceSnapshot::from_bytes(&serde_json::to_vec(&value).unwrap()).unwrap();
    let decoded = Cell::new(false);
    let result = new_app.restore_resource(
        new_window,
        NEW_WINDOW_SETTINGS,
        &future_snapshot,
        &migrations,
        |_, _| {
            decoded.set(true);
            Ok(NewSettings {
                draft: String::new(),
                migrated: true,
            })
        },
    );
    assert_eq!(
        result.unwrap_err(),
        ResourceRestoreError::SnapshotFromFutureEpoch {
            source_epoch: 99,
            current_epoch: new_app.code_epoch(),
        }
    );
    assert!(!decoded.get());

    new_app
        .restore_resource(
            new_window,
            NEW_WINDOW_SETTINGS,
            &snapshot,
            &migrations,
            |source, payload| {
                assert_eq!(source.version(), 1);
                Ok(NewSettings {
                    draft: String::from_utf8(payload.to_vec())
                        .map_err(|error| ResourceCodecError::new(error.to_string()))?,
                    migrated: true,
                })
            },
        )
        .unwrap();
    assert_eq!(
        new_app
            .read_resource(new_window, NEW_WINDOW_SETTINGS, |settings| settings
                .draft
                .clone())
            .unwrap(),
        "attached"
    );
}

#[test]
fn restore_rejects_a_different_scope_identity_before_decoding() {
    let mut old_app = Application::new();
    let old_scope = old_app
        .create_workspace_scope(ScopeKey::from_u128(0x5101), "old")
        .unwrap();
    let old_slot = old_app
        .provide_resource(
            old_scope,
            OLD_WORKSPACE_SETTINGS,
            OldSettings {
                draft: "scoped".to_owned(),
                drops: Rc::new(Cell::new(0)),
            },
        )
        .unwrap();
    let snapshot = old_app
        .take_resource_snapshot(&old_slot, |settings| Ok(settings.draft.as_bytes().to_vec()))
        .unwrap();

    let mut new_app = Application::new();
    let new_scope = new_app
        .create_workspace_scope(ScopeKey::from_u128(0x5102), "new")
        .unwrap();
    let mut migrations = ResourceMigrationRegistry::new();
    migrations
        .register(OLD_WORKSPACE_SETTINGS.schema(), NEW_WORKSPACE_SETTINGS)
        .unwrap();

    let restored = new_app.restore_resource(
        new_scope,
        NEW_WORKSPACE_SETTINGS,
        &snapshot,
        &migrations,
        |_, _| unreachable!("scope mismatch must reject before decode"),
    );

    assert!(matches!(
        restored,
        Err(ResourceRestoreError::Resource(
            fret_runtime::resource::ResourceError::SnapshotScopeMismatch { scope }
        )) if scope == new_scope
    ));
    assert!(
        new_app
            .read_optional_resource(new_scope, NEW_WORKSPACE_SETTINGS, |_| ())
            .unwrap()
            .is_none()
    );
}
