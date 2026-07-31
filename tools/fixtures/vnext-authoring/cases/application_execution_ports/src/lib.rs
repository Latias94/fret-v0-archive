use fret_runtime::Application;

pub fn execution_ports_are_not_authoring_capabilities(app: &Application) {
    let _ = app.execution_ports();
}
