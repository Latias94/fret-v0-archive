use std::panic::{AssertUnwindSafe, catch_unwind};

use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::code_epoch::{CodeEpoch, CodeEpochError};
use fret_runtime::owner::{OwnerError, OwnerState};

#[test]
fn code_epoch_is_nonzero_monotonic_and_checked() {
    assert_eq!(CodeEpoch::initial().get(), 1);
    assert_eq!(CodeEpoch::initial().checked_next().unwrap().get(), 2);
    assert_eq!(CodeEpoch::new(0).unwrap_err(), CodeEpochError::Zero);
    assert_eq!(
        CodeEpoch::new(u64::MAX)
            .unwrap()
            .checked_next()
            .unwrap_err(),
        CodeEpochError::Overflow
    );
}

#[test]
fn active_code_census_is_unwind_safe() {
    let app = Application::new();
    let origin = app.origin();

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _lease = app.begin_frame(origin, "panic-canary").unwrap();
        assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 1);
        panic!("intentional handler panic");
    }));

    assert!(panic.is_err());
    assert_eq!(app.census().count(origin, CodeCarrierKind::FrameLocal), 0);
}

#[test]
fn closing_blocks_new_user_entry_until_active_frame_releases() {
    let mut app = Application::new();
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();

    let active = app.begin_frame(origin, "active-frame").unwrap();
    drop(owner_entity);
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Closing);
    assert!(matches!(
        app.begin_frame(origin, "late-user"),
        Err(fret_runtime::UserDispatchError::Owner(
            OwnerError::Closing { .. }
        ))
    ));

    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Closing);
    drop(active);
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn active_canary_prevents_false_epoch_zero_and_names_the_blocker() {
    let app = Application::new();
    let origin = app.origin();
    let lease = app.begin_frame(origin, "frame-canary").unwrap();

    let error = app.check_epoch_empty(origin.epoch()).unwrap_err();
    assert_eq!(error.epoch(), origin.epoch());
    assert_eq!(error.blockers().len(), 1);
    assert_eq!(error.blockers()[0].owner(), origin.owner());
    assert_eq!(error.blockers()[0].epoch(), origin.epoch());
    assert_eq!(error.blockers()[0].kind(), CodeCarrierKind::FrameLocal);
    assert_eq!(error.blockers()[0].label(), "frame-canary");

    drop(lease);
    assert!(app.check_epoch_empty(origin.epoch()).is_ok());
}
