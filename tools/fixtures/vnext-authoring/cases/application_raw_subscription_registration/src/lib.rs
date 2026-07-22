use fret_runtime::Application;

pub fn forbidden(app: &mut Application) {
    let _ = app.register_subscription(app.origin(), "raw-downstream-subscription");
}
