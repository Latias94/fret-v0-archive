use fret_render::{
    SurfaceBindingGeneration, SurfaceClockTick, SurfaceMetrics, SurfaceRecoveryAction,
    SurfaceReleaseDeadline, SurfaceReleaseDisposition, SurfaceTargetGeneration, SurfaceTargetOwner,
};
use std::cell::Cell;
use std::rc::Rc;

struct DropProbe(Rc<Cell<u32>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn unacknowledged_release_keeps_target_alive_through_coordinator_boundary() {
    let drops = Rc::new(Cell::new(0));
    let mut owner = SurfaceTargetOwner::new_opaque(
        DropProbe(Rc::clone(&drops)),
        SurfaceMetrics::initial(320, 200),
        SurfaceRecoveryAction::WebFullReload,
    );
    let lease = owner.lease().expect("lease");
    let ticket = owner
        .begin_release(
            SurfaceReleaseDisposition::CloseTarget,
            SurfaceReleaseDeadline::at(SurfaceClockTick::new(2)),
        )
        .expect("release ticket");
    assert_eq!(
        ticket.coordinates().target_generation(),
        SurfaceTargetGeneration::first()
    );
    assert_eq!(
        ticket.coordinates().binding_generation(),
        SurfaceBindingGeneration::first()
    );
    drop(lease);
    drop(owner);
    assert_eq!(drops.get(), 0);
}
