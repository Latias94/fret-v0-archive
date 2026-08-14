use fret_runtime::Application;

pub fn ordinary_code_cannot_acquire_window_ui_authority(app: &mut Application) {
    let _ = app.acquire_window_ui_authority();
}
