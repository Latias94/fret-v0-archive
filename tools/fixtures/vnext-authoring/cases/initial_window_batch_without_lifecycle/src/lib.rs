use fret_runtime::Application;
use fret_ui::View;
use fret_ui::publication::{
    InitialWindowUiBatchMember, LifecycleWindowUiStore,
};

pub fn lifecycle_ui_batch_cannot_be_published_with_raw_runtime_authority<V: View>(
    store: &mut LifecycleWindowUiStore,
    app: &mut Application,
    members: Vec<InitialWindowUiBatchMember<V>>,
) {
    let authority = app.acquire_window_ui_authority().unwrap();
    let _ = store.publish_initial_window_batch(app, &authority, members);
}
