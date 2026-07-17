use fret_core::{AppWindowId, Point, PointerId};
use fret_runtime::{Application, TickId};
use fret_ui::action::PointerActionCx;

use super::{DndActivationProbe, SensorOutput};

/// Clears probe tracking and upgrades a runtime drag session started via the application runtime.
pub fn complete_cross_window_drag_activation<F>(
    host: &mut Application,
    activation_probe: &DndActivationProbe,
    window: AppWindowId,
    pointer_id: PointerId,
    begin_drag: F,
) where
    F: FnOnce(&mut Application),
{
    begin_drag(host);
    activation_probe.clear(host.models_mut(), window, pointer_id);
    if let Some(drag) = host.drag_mut(pointer_id) {
        drag.dragging = true;
    }
}

/// Clears probe tracking and upgrades a runtime drag session started in a pointer action.
pub fn complete_cross_window_drag_activation_for_pointer_action<F>(
    host: &mut PointerActionCx<'_>,
    activation_probe: &DndActivationProbe,
    pointer_id: PointerId,
    begin_drag: F,
) where
    F: FnOnce(&mut PointerActionCx<'_>),
{
    begin_drag(host);
    activation_probe.clear_action(host.as_action(), pointer_id);
    if let Some(drag) = host.drag_mut(pointer_id) {
        drag.dragging = true;
    }
}

/// Probes activation and, once the sensor crosses its threshold, starts the runtime drag session.
pub fn try_begin_cross_window_drag_on_activation<F>(
    host: &mut Application,
    activation_probe: &DndActivationProbe,
    window: AppWindowId,
    pointer_id: PointerId,
    start_tick: TickId,
    start_position: Point,
    position: Point,
    tick_id: TickId,
    begin_drag: F,
) -> SensorOutput
where
    F: FnOnce(&mut Application),
{
    let sensor = activation_probe.move_or_init(
        host.models_mut(),
        window,
        pointer_id,
        start_tick,
        start_position,
        position,
        tick_id,
    );
    if matches!(sensor, SensorOutput::DragStart { .. }) {
        complete_cross_window_drag_activation(
            host,
            activation_probe,
            window,
            pointer_id,
            begin_drag,
        );
    }
    sensor
}
