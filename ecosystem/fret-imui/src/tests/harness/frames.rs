use super::*;

pub(crate) fn advance_app_frame(app: &mut Application) {
    app.set_tick_id(fret_runtime::TickId(app.tick_id().0.saturating_add(1)));
    app.set_frame_id(fret_runtime::FrameId(app.frame_id().0.saturating_add(1)));
}

pub(crate) fn run_frame(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeTextService,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    render: impl FnOnce(&mut ElementContext<'_>) -> crate::Elements,
) -> fret_core::NodeId {
    OverlayController::begin_frame(app, window);
    let root = render_root(ui, app, services, window, bounds, root_name, render);
    OverlayController::render(ui, app, services, window, bounds);
    ui.layout_all(app, services, bounds, 1.0);
    root
}

pub(crate) fn advance_and_run_frame<R>(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeTextService,
    window: AppWindowId,
    bounds: Rect,
    root_name: &str,
    render: &R,
) -> fret_core::NodeId
where
    R: for<'a> Fn(&mut ElementContext<'a>) -> crate::Elements,
{
    advance_app_frame(app);
    run_frame(ui, app, services, window, bounds, root_name, |cx| {
        render(cx)
    })
}
