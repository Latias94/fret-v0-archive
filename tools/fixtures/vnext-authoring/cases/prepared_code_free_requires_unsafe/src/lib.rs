use fret_runtime::Application;
use fret_runtime::resource::ScopeId;

pub fn forbidden(app: &mut Application, window: ScopeId) {
    let authority = unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap();
    let draft = app.begin_window_publication(&authority, window).unwrap();
    let prepared = app
        .prepare_window_publication(&authority, draft, Vec::new())
        .unwrap();

    let _swap = prepared.publish_code_free();
}
