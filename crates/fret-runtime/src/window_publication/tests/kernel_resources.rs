use std::cell::Cell;

use crate::extension::ExtensionId;
use crate::resource::{
    Resource, ResourceDependency, ResourceError, ResourceId, ResourceObservationState,
    ResourceProviderAuthority, ResourceScopes, ScopeKey,
};
use crate::restart::RuntimeEntryError;
use crate::window_publication::WindowPublicationError;

use super::{test_application, window, window_with_raw};

const KERNEL_RESOURCE: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_b100),
    "tests.publication-kernel-resource",
    ResourceScopes::ALL,
);
const EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_b101);

#[test]
fn current_draft_resolves_nearest_kernel_provider_and_records_exact_dependency() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let app_scope = app.app_scope();
    let workspace = app
        .create_workspace_scope(ScopeKey::from_u128(0x3444_b102), "workspace")
        .unwrap();
    let window = window(&mut app);
    app.reattach_window_scope(window, Some(workspace)).unwrap();
    let sibling = window_with_raw(&mut app, 0x3444_b103);
    let app_slot = app
        .provide_resource(app_scope, KERNEL_RESOURCE, 10)
        .unwrap();
    let workspace_slot = app
        .provide_resource(workspace, KERNEL_RESOURCE, 20)
        .unwrap();
    let window_slot = app.provide_resource(window, KERNEL_RESOURCE, 30).unwrap();
    app.provide_resource(sibling, KERNEL_RESOURCE, 99).unwrap();
    let initial_revision = window_slot.revision(&app).unwrap();
    app.update_resource(window, KERNEL_RESOURCE, |value, _| *value = 31)
        .unwrap();
    assert_ne!(window_slot.revision(&app).unwrap(), initial_revision);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let reads = Cell::new(0);

    for (scope, slot, expected) in [
        (window, window_slot, 31),
        (workspace, workspace_slot, 20),
        (app_scope, app_slot, 10),
    ] {
        let revision = slot.revision(&app).unwrap();
        let (dependency, value) = app
            .read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
                reads.set(reads.get() + 1);
                *value
            })
            .unwrap();

        assert_eq!(value, Some(expected));
        assert_eq!(
            dependency,
            ResourceDependency::new(
                window,
                KERNEL_RESOURCE.id(),
                ResourceObservationState::resolved(slot.id(), revision),
            )
        );
        assert_eq!(slot.revision(&app).unwrap(), revision);
        app.remove_resource(scope, KERNEL_RESOURCE).unwrap();
    }

    let (dependency, value) = app
        .read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            reads.set(reads.get() + 1);
            *value
        })
        .unwrap();
    assert_eq!(value, None);
    assert_eq!(reads.get(), 3);
    assert_eq!(
        dependency,
        ResourceDependency::new(
            window,
            KERNEL_RESOURCE.id(),
            ResourceObservationState::Missing,
        )
    );

    drop(draft);
    app.close_window_scope(window).unwrap();
    app.close_window_scope(sibling).unwrap();
}

#[test]
fn foreign_application_rejects_the_draft_before_reading() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 1).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let mut foreign = test_application();
    let foreign_authority = foreign.acquire_window_ui_authority().unwrap();
    let foreign_window = super::window(&mut foreign);
    foreign
        .provide_resource(foreign_window, KERNEL_RESOURCE, 2)
        .unwrap();
    let foreign_draft = foreign
        .begin_window_publication(&foreign_authority, foreign_window)
        .unwrap();
    let called = Cell::new(false);

    for (reader, draft) in [(&app, &foreign_draft), (&foreign, &draft)] {
        let result =
            reader.read_optional_kernel_resource_for_publication(draft, KERNEL_RESOURCE, |value| {
                called.set(true);
                *value
            });
        assert_eq!(
            result,
            Err(WindowPublicationError::ForeignPublication {
                publication: draft.id(),
            })
        );
    }
    assert!(!called.get());

    drop(draft);
    drop(foreign_draft);
    app.close_window_scope(window).unwrap();
    foreign.close_window_scope(foreign_window).unwrap();
}

#[test]
fn aborted_draft_stays_stale_after_a_replacement_draft_is_created() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    app.runtime().abort_window_publication(publication);
    let replacement = app.begin_window_publication(&authority, window).unwrap();
    assert_ne!(replacement.id(), publication);
    let reads = Cell::new(0);

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            reads.set(reads.get() + 1);
            *value
        });
    assert_eq!(
        result,
        Err(WindowPublicationError::StalePublication { publication })
    );
    assert_eq!(reads.get(), 0);
    let (_, value) = app
        .read_optional_kernel_resource_for_publication(&replacement, KERNEL_RESOURCE, |value| {
            reads.set(reads.get() + 1);
            *value
        })
        .unwrap();
    assert_eq!(value, Some(7));
    assert_eq!(reads.get(), 1);

    drop(draft);
    drop(replacement);
    app.close_window_scope(window).unwrap();
}

#[test]
fn consumed_draft_rejects_kernel_reads_before_the_closure() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    // Keep the draft handle to test the store's real consumption transition independently of sealing.
    app.runtime()
        .window_publications
        .borrow_mut()
        .mark_prepared(publication, Vec::new(), Vec::new(), Vec::new(), &[])
        .unwrap();
    let called = Cell::new(false);

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            called.set(true);
            *value
        });
    assert_eq!(
        result,
        Err(WindowPublicationError::DraftAlreadyConsumed { publication })
    );
    assert!(!called.get());

    drop(draft);
    app.close_window_scope(window).unwrap();
}

#[test]
fn sealed_cleanup_rejects_kernel_reads_before_the_closure() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    draft.cleanup_barrier().seal();
    let called = Cell::new(false);

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            called.set(true);
            *value
        });
    assert_eq!(
        result,
        Err(WindowPublicationError::PublicationDeclarationsClosed { publication })
    );
    assert!(!called.get());

    drop(draft);
    app.close_window_scope(window).unwrap();
}

#[test]
fn extension_provider_declaration_is_rejected_even_without_a_provider() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let resource = KERNEL_RESOURCE.provided_by_extension(EXTENSION);
    let called = Cell::new(false);

    for provider_present in [false, true] {
        if provider_present {
            app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
        }
        let result = app.read_optional_kernel_resource_for_publication(&draft, resource, |value| {
            called.set(true);
            *value
        });
        assert_eq!(
            result,
            Err(WindowPublicationError::Resource(
                ResourceError::ProviderAuthorityMismatch {
                    resource: resource.id(),
                    expected: ResourceProviderAuthority::Extension(EXTENSION),
                    actual: ResourceProviderAuthority::Runtime,
                }
            ))
        );
    }
    assert!(!called.get());

    drop(draft);
    app.close_window_scope(window).unwrap();
}

#[test]
fn extension_close_keeps_ordinary_draft_and_resource_reads_closed() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let close = app.begin_extension_close_guard(Vec::new()).unwrap();
    let called = Cell::new(false);

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            called.set(true);
            *value
        });
    assert_eq!(
        result,
        Err(WindowPublicationError::Runtime(
            RuntimeEntryError::ExtensionClosing
        ))
    );
    assert_eq!(
        app.read_resource(window, KERNEL_RESOURCE, |value| {
            called.set(true);
            *value
        }),
        Err(ResourceError::Runtime(RuntimeEntryError::ExtensionClosing))
    );
    assert_eq!(
        app.read_optional_resource(window, KERNEL_RESOURCE, |value| {
            called.set(true);
            *value
        }),
        Err(ResourceError::Runtime(RuntimeEntryError::ExtensionClosing))
    );
    assert!(!called.get());

    close.finish();
    assert_eq!(
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| *value)
            .unwrap()
            .1,
        Some(7)
    );
    drop(draft);
    app.close_window_scope(window).unwrap();
}

#[test]
fn kernel_read_revalidates_draft_after_the_closure_aborts_it() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let called = Cell::new(false);

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            called.set(true);
            app.runtime().abort_window_publication(publication);
            *value
        });
    assert!(called.get());
    assert_eq!(
        result,
        Err(WindowPublicationError::StalePublication { publication })
    );
    assert_eq!(
        app.read_resource(window, KERNEL_RESOURCE, |value| *value)
            .unwrap(),
        7
    );

    drop(draft);
    app.close_window_scope(window).unwrap();
}

#[test]
fn kernel_read_revalidates_cleanup_after_the_closure_seals_it() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let publication = draft.id();
    let called = Cell::new(false);

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            called.set(true);
            draft.cleanup_barrier().seal();
            *value
        });
    assert!(called.get());
    assert_eq!(
        result,
        Err(WindowPublicationError::PublicationDeclarationsClosed { publication })
    );

    drop(draft);
    app.close_window_scope(window).unwrap();
}

#[test]
fn kernel_read_revalidates_admission_after_the_closure_closes_dispatch() {
    let mut app = test_application();
    let authority = app.acquire_window_ui_authority().unwrap();
    let window = window(&mut app);
    app.provide_resource(window, KERNEL_RESOURCE, 7).unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let mut close = None;

    let result =
        app.read_optional_kernel_resource_for_publication(&draft, KERNEL_RESOURCE, |value| {
            close = Some(app.begin_extension_close_guard(Vec::new()).unwrap());
            *value
        });
    assert_eq!(
        result,
        Err(WindowPublicationError::Runtime(
            RuntimeEntryError::ExtensionClosing
        ))
    );
    close
        .expect("the read closure must have closed dispatch")
        .finish();
    assert_eq!(
        app.read_resource(window, KERNEL_RESOURCE, |value| *value)
            .unwrap(),
        7
    );

    drop(draft);
    app.close_window_scope(window).unwrap();
}
