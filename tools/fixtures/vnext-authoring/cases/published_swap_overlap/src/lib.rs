use fret_runtime::Application;
use fret_runtime::entity::Entity;
use fret_runtime::resource::ScopeId;

pub fn forbidden(app: &mut Application, window: ScopeId, entity: &Entity<u64>) {
    let authority = app.acquire_window_ui_authority().unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let swap = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap()
        .publish();

    let _competing = app.begin_window_publication(&authority, window).unwrap();
    drop(swap);
}
