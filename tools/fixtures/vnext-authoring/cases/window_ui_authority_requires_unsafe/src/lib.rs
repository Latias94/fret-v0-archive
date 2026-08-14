use fret_runtime::Application;

pub fn owner_crate_authority_requires_an_explicit_unsafe_boundary(app: &mut Application) {
    let _ = app.acquire_window_ui_authority_unchecked();
}
