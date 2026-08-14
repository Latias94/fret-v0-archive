use fret_runtime::Application;
use fret_runtime::resource::ScopeId;
use fret_runtime::window_publication::WindowPublicationPostCommit;

pub fn forbidden(app: &mut Application, window: ScopeId) {
    let authority = unsafe { app.acquire_window_ui_authority_unchecked() }.unwrap();
    let initial = app.begin_window_publication(&authority, window).unwrap();
    let initial = app
        .prepare_window_publication(&authority, initial, Vec::new())
        .unwrap();
    let (initial, _retired_retention) = initial.register_external_ui_retention().unwrap();
    let initial = match initial.publish().unwrap() {
        WindowPublicationPostCommit::Ready(activation) => activation,
        WindowPublicationPostCommit::RetirementRequired(_) => unreachable!(),
    };
    let _ = initial.complete();

    let replacement = app.begin_window_publication(&authority, window).unwrap();
    let replacement = app
        .prepare_window_publication(&authority, replacement, Vec::new())
        .unwrap();
    let (replacement, _current_retention) = replacement.register_external_ui_retention().unwrap();
    let replacement = match replacement.publish().unwrap() {
        WindowPublicationPostCommit::Ready(_) => unreachable!(),
        WindowPublicationPostCommit::RetirementRequired(swap) => swap,
    };

    let _ = replacement.complete();
}
