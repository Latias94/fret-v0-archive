use fret_runtime::Application;
use fret_ui::publication::WindowUiRuntime;

pub fn legacy_window_runtime_requires_an_explicit_unsafe_owner_boundary(app: &mut Application) {
    let _ = WindowUiRuntime::attach_unchecked(app);
}
