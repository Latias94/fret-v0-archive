//! One-shot bootstrap custody. These tests use a drop sentinel, not a real GPU/OS surface.

use super::take_prebound_surface;
use fret_render::{
    SurfaceBindingGeneration, SurfaceCoordinates, SurfaceTargetError, SurfaceTargetGeneration,
    SurfaceTargetId,
};
use std::cell::Cell;
use std::rc::Rc;

struct SurfaceSentinel(Rc<Cell<usize>>);

impl Drop for SurfaceSentinel {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

fn coordinates() -> SurfaceCoordinates {
    SurfaceCoordinates::new(
        SurfaceTargetId::allocate(),
        SurfaceTargetGeneration::first(),
        SurfaceBindingGeneration::first(),
    )
}

#[test]
fn prebound_surface_consumes_its_coordinate_guard_with_the_exact_surface() {
    let original = coordinates();
    let drops = Rc::new(Cell::new(0));
    let mut surface = Some(SurfaceSentinel(Rc::clone(&drops)));
    let mut expected = Some(original);
    let taken = take_prebound_surface(&mut surface, &mut expected, original)
        .unwrap()
        .unwrap();
    assert!(surface.is_none());
    assert_eq!(
        expected, None,
        "the first binding's guard must not survive its one-shot surface"
    );
    assert_eq!(drops.get(), 0);
    drop(taken);
    assert_eq!(drops.get(), 1, "consumed custody releases exactly once");
}

#[test]
fn consumed_prebound_surface_allows_a_fresh_binding_to_request_a_new_surface() {
    let original = coordinates();
    let drops = Rc::new(Cell::new(0));
    let mut surface = Some(SurfaceSentinel(Rc::clone(&drops)));
    let mut expected = Some(original);
    let taken = take_prebound_surface(&mut surface, &mut expected, original)
        .unwrap()
        .unwrap();
    drop(taken);
    let rebound = SurfaceCoordinates::new(
        original.target(),
        original.target_generation(),
        original.binding_generation().next(),
    );
    let next = take_prebound_surface(&mut surface, &mut expected, rebound)
        .expect("a consumed bootstrap guard cannot reject a fresh target-thread binding");
    assert!(
        next.is_none(),
        "the caller must create a new surface from the current borrow"
    );
    assert_eq!(drops.get(), 1);
}

#[test]
fn prebound_surface_rejects_foreign_target_and_generations_without_consuming_custody() {
    let original = coordinates();
    let drops = Rc::new(Cell::new(0));
    let mut surface = Some(SurfaceSentinel(Rc::clone(&drops)));
    let mut expected = Some(original);
    for requested in [
        SurfaceCoordinates::new(
            SurfaceTargetId::allocate(),
            original.target_generation(),
            original.binding_generation(),
        ),
        SurfaceCoordinates::new(
            original.target(),
            original.target_generation().next(),
            original.binding_generation(),
        ),
        SurfaceCoordinates::new(
            original.target(),
            original.target_generation(),
            original.binding_generation().next(),
        ),
    ] {
        assert!(matches!(
            take_prebound_surface(&mut surface, &mut expected, requested),
            Err(SurfaceTargetError::CoordinatesMismatch)
        ));
        assert!(surface.is_some());
        assert_eq!(expected, Some(original));
        assert_eq!(drops.get(), 0);
    }
    let taken = take_prebound_surface(&mut surface, &mut expected, original)
        .unwrap()
        .unwrap();
    assert_eq!(drops.get(), 0);
    drop(taken);
    assert_eq!(drops.get(), 1);
}

#[test]
fn context_only_backend_has_no_bootstrap_coordinate_guard() {
    let mut surface: Option<SurfaceSentinel> = None;
    let mut expected = None;
    for requested in [coordinates(), coordinates()] {
        assert!(
            take_prebound_surface(&mut surface, &mut expected, requested)
                .unwrap()
                .is_none()
        );
        assert_eq!(expected, None);
    }
}
