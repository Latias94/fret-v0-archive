use fret_runtime::Application;
use fret_runtime::entity::Entity;
use fret_runtime::resource::ScopeId;

pub fn forbidden(app: &mut Application, window: ScopeId, entity: &Entity<u64>) {
    let authority = unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let placement = app.create_view_placement(&draft, entity.id()).unwrap();
    let attempt = app.begin_view_render(&draft, placement).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, vec![attempt.seal()])
        .unwrap();
    let (prepared, _retention) = prepared.register_external_ui_retention().unwrap();
    let swap = prepared.publish().unwrap();

    let _competing = app.begin_window_publication(&authority, window).unwrap();
    drop(swap);
}
