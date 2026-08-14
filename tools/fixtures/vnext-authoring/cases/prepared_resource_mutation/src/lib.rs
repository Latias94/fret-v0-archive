use fret_runtime::Application;
use fret_runtime::entity::Entity;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId};

const COUNTER: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x8601),
    "fixture.prepared-counter",
    ResourceScopes::ALL,
);

pub fn forbidden(app: &mut Application, window: ScopeId, entity: &Entity<u64>) {
    let authority = unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();
    app.update_resource(window, COUNTER, |value, _| *value += 1)
        .unwrap();
    drop(prepared);
}
