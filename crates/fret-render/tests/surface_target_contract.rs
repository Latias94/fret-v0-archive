use fret_render::{
    SurfaceBindingGeneration, SurfaceMetrics, SurfaceRecoveryAction, SurfaceTargetGeneration,
    SurfaceTargetId, SurfaceTargetOwner,
};

static_assertions::assert_not_impl_any!(fret_render::TargetThreadToken<'static>: Send, Sync);
static_assertions::assert_not_impl_any!(fret_render::SurfaceTargetOwner: Send, Sync);
static_assertions::assert_not_impl_any!(fret_render::SurfaceTargetLease: Send, Sync);
static_assertions::assert_not_impl_any!(fret_render::SurfaceReleaseTicket: Clone, Copy);
static_assertions::assert_not_impl_any!(fret_render::SurfaceReleaseAck: Clone, Copy);
static_assertions::assert_not_impl_any!(fret_render::PresentationTicket: Clone, Copy);

#[test]
fn coordinates_keep_target_and_binding_generations_independent() {
    let target = SurfaceTargetId::allocate();
    let first = fret_render::SurfaceCoordinates::new(
        target,
        SurfaceTargetGeneration::first(),
        SurfaceBindingGeneration::first(),
    );
    let rebound = fret_render::SurfaceCoordinates::new(
        target,
        SurfaceTargetGeneration::first(),
        SurfaceBindingGeneration::first().next(),
    );
    let recreated = fret_render::SurfaceCoordinates::new(
        target,
        SurfaceTargetGeneration::first().next(),
        SurfaceBindingGeneration::first().next(),
    );

    assert_ne!(first, rebound);
    assert_ne!(rebound, recreated);
    assert_eq!(first.target(), rebound.target());
    assert_ne!(first.binding_generation(), rebound.binding_generation());
    assert_ne!(rebound.target_generation(), recreated.target_generation());

    let owner = SurfaceTargetOwner::new_opaque(
        (),
        SurfaceMetrics::initial(800, 600),
        SurfaceRecoveryAction::NativeSupervisedRestart,
    );
    assert_eq!(owner.target_generation(), SurfaceTargetGeneration::first());
}
