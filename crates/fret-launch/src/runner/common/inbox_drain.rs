use fret_core::AppWindowId;
use fret_runtime::{Application, InboxDrainRegistry};

pub(crate) fn drain_application_inboxes(
    app: &mut Application,
    window: Option<AppWindowId>,
) -> bool {
    app.with_global_mut_untracked(InboxDrainRegistry::default, |registry, app| {
        registry.drain_all(app, window)
    })
}
