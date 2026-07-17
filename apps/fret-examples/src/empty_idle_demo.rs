use fret::app::prelude::*;
use fret_runtime::Application;

struct EmptyIdleView;

fn install_demo_i18n(app: &mut Application) {
    fret_bootstrap::install_default_i18n_backend(app)
        .expect("empty idle demo must install the default i18n backend");
}

pub fn run() -> anyhow::Result<()> {
    FretApp::new("empty-idle-demo")
        .window("empty_idle_demo", (520.0, 240.0))
        .setup(install_demo_i18n)
        .view::<EmptyIdleView>()?
        .run()
        .map_err(anyhow::Error::from)
}

impl View for EmptyIdleView {
    fn init(_app: &mut Application, _window: WindowId) -> Self {
        Self
    }

    fn render(&mut self, _cx: &mut AppUi<'_, '_>) -> Ui {
        // Intentionally empty: this demo is used as a baseline for process/resource footprint.
        Vec::new().into()
    }
}
