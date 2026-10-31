mod support;

use std::cell::Cell;
use std::rc::Rc;
use std::task::Poll;

use fret_host_winit::NativeRenderDriver;
use fret_render::{
    SurfaceClockTick, SurfaceMetrics, SurfaceReleaseDeadline, SurfaceReleaseDisposition,
};

use support::{MockBackend, frame_for};

struct DropProbe(Rc<Cell<usize>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_add(1));
    }
}

#[test]
fn target_value_outlives_pending_renderer_release() {
    let drops = Rc::new(Cell::new(0));
    let metrics = SurfaceMetrics::initial(64, 64);
    let mut driver =
        NativeRenderDriver::new_opaque(DropProbe(drops.clone()), metrics, MockBackend::new(1));
    driver.bind().expect("bind");
    let coordinates = driver.coordinates().expect("coordinates");
    driver
        .render_present(frame_for(coordinates, metrics, 1))
        .expect("render");
    driver
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(4)),
            SurfaceClockTick::new(0),
        )
        .expect("release");

    assert!(matches!(
        driver.poll_release(SurfaceClockTick::new(1)),
        Poll::Pending
    ));
    assert_eq!(drops.get(), 0, "pending release retains the target");

    let ack = driver.poll_release(SurfaceClockTick::new(2));
    assert!(matches!(
        ack,
        Poll::Ready(Ok(SurfaceReleaseDisposition::CloseTarget))
    ));
    let target = driver.into_target().expect("acknowledged release");
    assert_eq!(
        drops.get(),
        0,
        "taking the acknowledged owner keeps its value"
    );
    drop(target);
    assert_eq!(
        drops.get(),
        1,
        "the target drops once after acknowledgement"
    );
}
