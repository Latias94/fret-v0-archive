use std::any::TypeId;
use std::panic::{AssertUnwindSafe, catch_unwind};

use fret_core::{AppWindowId, FrameId, Point, PointerId};
#[cfg(feature = "legacy-model")]
use fret_runtime::ModelHost;
use fret_runtime::census::EpochCensusError;
use fret_runtime::{
    Application, ClipboardToken, CommandId, CommandMeta, DragKindId, Effect, ImageUploadToken,
    ShareSheetToken, TickId, TimerToken,
};
use slotmap::KeyData;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Counter(u32);

fn window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

#[test]
fn portable_application_constructor_does_not_install_composition_defaults() {
    let app = Application::new();
    let scope = app.app_scope();

    assert!(
        app.read_optional_resource(scope, fret_runtime::ui_resources::KEYMAP, |_| ())
            .unwrap()
            .is_none()
    );
    assert!(
        app.read_optional_resource(
            scope,
            fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS,
            |_| (),
        )
        .unwrap()
        .is_none()
    );
    assert!(
        app.read_optional_resource(scope, fret_runtime::ui_resources::I18N, |_| ())
            .unwrap()
            .is_none()
    );
    assert_eq!(app.commands().iter().count(), 0);
}

#[test]
fn concrete_application_owns_global_and_command_services() {
    let mut app = Application::new();
    let counter_type = TypeId::of::<Counter>();

    assert_eq!(app.global_revision(counter_type), None);
    app.set_global(Counter(1));
    let first_revision = app.global_revision(counter_type).unwrap();

    app.with_global_mut_untracked(Counter::default, |counter, _app| counter.0 += 1);
    assert_eq!(app.global::<Counter>(), Some(&Counter(2)));
    assert_eq!(app.global_revision(counter_type), Some(first_revision));

    app.with_global_mut(Counter::default, |counter, app| {
        assert_eq!(app.global::<Counter>(), None);
        counter.0 += 1;
    });
    assert_eq!(app.global::<Counter>(), Some(&Counter(3)));
    assert!(app.global_revision(counter_type).unwrap() > first_revision);

    let command = CommandId::from("app.runtime-service-test");
    app.register_command(command.clone(), CommandMeta::new("Runtime service test"));
    assert_eq!(
        app.commands().get(command).unwrap().title.as_ref(),
        "Runtime service test"
    );
    assert_eq!(app.commands_mut().revision(), 1);
}

#[cfg(feature = "legacy-model")]
#[test]
fn concrete_application_owns_legacy_model_services() {
    let mut app = Application::new();
    let model = app.models_mut().insert(1_u32);
    model.update(&mut app, |value, _cx| *value += 1).unwrap();
    assert_eq!(app.models().get_copied(&model), Some(2));
    assert_eq!(app.take_changed_models(), vec![model.id()]);
    assert!(app.take_changed_models().is_empty());
    fn requires_model_host(_: &impl ModelHost) {}
    requires_model_host(&app);
}

#[test]
fn global_lease_restores_mutation_after_unwind_and_defers_reentrant_set() {
    let mut app = Application::new();
    app.set_global(Counter(1));

    let panicked = catch_unwind(AssertUnwindSafe(|| {
        app.with_global_mut(Counter::default, |counter, app| {
            assert_eq!(app.global::<Counter>(), None);
            counter.0 = 7;
            panic!("expected test panic");
        });
    }))
    .is_err();
    assert!(panicked);
    assert_eq!(app.global::<Counter>(), Some(&Counter(7)));

    app.with_global_mut(Counter::default, |counter, app| {
        counter.0 = 8;
        app.set_global(Counter(9));
    });
    assert_eq!(app.global::<Counter>(), Some(&Counter(9)));
}

#[test]
fn global_change_tracking_preserves_tracked_and_untracked_mutation() {
    let mut app = Application::new();
    let counter_type = TypeId::of::<Counter>();

    app.with_global_mut_untracked(Counter::default, |counter, _app| counter.0 = 1);
    assert!(app.take_changed_globals().is_empty());
    assert_eq!(app.global_revision(counter_type), None);
    assert_eq!(
        app.global_type_name(counter_type),
        Some(std::any::type_name::<Counter>())
    );

    app.with_global_mut(Counter::default, |counter, _app| counter.0 += 1);
    let tracked_revision = app.global_revision(counter_type).unwrap();
    assert_eq!(app.take_changed_globals(), vec![counter_type]);
    assert!(app.take_changed_globals().is_empty());

    app.set_global(Counter(3));
    app.set_global(Counter(4));
    assert!(app.global_revision(counter_type).unwrap() > tracked_revision);
    assert_eq!(app.take_changed_globals(), vec![counter_type]);

    app.with_global_mut_untracked(Counter::default, |_counter, app| {
        app.set_global(Counter(5));
    });
    assert_eq!(app.global::<Counter>(), Some(&Counter(5)));
    assert_eq!(app.take_changed_globals(), vec![counter_type]);

    #[cfg(debug_assertions)]
    assert!(app.global_changed_at(counter_type).is_some());
    #[cfg(not(debug_assertions))]
    assert!(app.global_changed_at(counter_type).is_none());
}

#[test]
fn effect_conveniences_keep_origin_and_flush_coalesces_redraws() {
    let mut app = Application::new();
    let origin = app.origin();
    let first = window(1);
    let second = window(2);

    app.push_effect(Effect::QuitApp);
    let queued = app.take_effects();
    assert!(queued.rejected().is_empty());
    assert_eq!(queued.accepted().len(), 1);
    assert_eq!(queued.accepted()[0].origin(), origin);
    drop(queued);

    app.request_redraw(first);
    let queued = app.take_effects();
    assert!(queued.rejected().is_empty());
    assert_eq!(queued.accepted()[0].origin(), origin);
    assert!(matches!(
        queued.accepted()[0].payload(),
        Effect::Redraw(window) if *window == first
    ));
    drop(queued);

    app.request_redraw(first);
    app.request_redraw(first);
    app.push_effect(Effect::Redraw(first));
    app.request_redraw(second);
    app.push_effect(Effect::QuitApp);

    let effects = app.flush_effects();
    assert_eq!(
        effects
            .iter()
            .filter(|effect| matches!(effect, Effect::Redraw(window) if *window == first))
            .count(),
        1
    );
    assert_eq!(
        effects
            .iter()
            .filter(|effect| matches!(effect, Effect::Redraw(window) if *window == second))
            .count(),
        1
    );
    assert_eq!(
        effects
            .iter()
            .filter(|effect| matches!(effect, Effect::QuitApp))
            .count(),
        1
    );
    assert!(app.take_effects().accepted().is_empty());
}

#[test]
fn application_owns_tick_frame_tokens_and_drag_sessions() {
    let mut app = Application::new();

    assert_eq!(app.tick_id(), TickId(0));
    assert_eq!(app.frame_id(), FrameId(0));
    app.set_tick_id(TickId(41));
    app.set_frame_id(FrameId(9));
    app.advance_frame();
    assert_eq!(app.tick_id(), TickId(41));
    assert_eq!(app.frame_id(), FrameId(10));

    assert_eq!(app.next_timer_token(), TimerToken(1));
    assert_eq!(app.next_timer_token(), TimerToken(2));
    assert_eq!(app.next_clipboard_token(), ClipboardToken(1));
    assert_eq!(app.next_clipboard_token(), ClipboardToken(2));
    assert_eq!(app.next_share_sheet_token(), ShareSheetToken(1));
    assert_eq!(app.next_share_sheet_token(), ShareSheetToken(2));
    assert_eq!(app.next_image_upload_token(), ImageUploadToken(1));
    assert_eq!(app.next_image_upload_token(), ImageUploadToken(2));

    let first_pointer = PointerId(7);
    let second_pointer = PointerId(8);
    let source = window(7);
    let kind = DragKindId(19);
    app.begin_drag_with_kind(first_pointer, kind, source, Point::default(), 23_u32);
    app.begin_cross_window_drag_with_kind(
        second_pointer,
        kind,
        source,
        Point::default(),
        "cross-window",
    );

    let first = app.drag(first_pointer).unwrap();
    assert_eq!(first.session_id.0, 1);
    assert_eq!(first.payload::<u32>(), Some(&23));
    assert!(!first.cross_window_hover);
    assert!(app.drag(second_pointer).unwrap().cross_window_hover);
    assert!(app.any_drag_session(|session| session.kind == kind));
    assert!(matches!(
        app.find_drag_pointer_id(|session| session.pointer_id == second_pointer),
        Some(pointer) if pointer == second_pointer
    ));

    let canceled = app.cancel_drag_sessions(|session| session.kind == kind);
    assert_eq!(canceled.len(), 2);
    assert!(canceled.contains(&first_pointer));
    assert!(canceled.contains(&second_pointer));
    assert!(app.drag(first_pointer).is_none());
    assert!(app.drag(second_pointer).is_none());
}

#[cfg(feature = "legacy-model")]
#[test]
fn unowned_ui_epoch_blockers_prevent_a_false_zero_epoch_census() {
    let mut app = Application::new();
    assert!(app.ui_epoch_blocker_census().is_empty());
    app.check_epoch_empty(app.code_epoch()).unwrap();

    app.set_global(Counter(1));
    let _model = app.models_mut().insert(2_u32);
    app.begin_drag_with_kind(
        PointerId(3),
        DragKindId(4),
        window(5),
        Point::default(),
        String::from("typed payload"),
    );

    let census = app.ui_epoch_blocker_census();
    assert_eq!(census.legacy_global_value_count(), 1);
    assert_eq!(census.legacy_model_count(), 1);
    assert_eq!(census.active_drag_payload_count(), 1);
    assert_eq!(census.total(), 3);
    assert!(matches!(
        app.check_epoch_empty(app.code_epoch()),
        Err(EpochCensusError::UiEpochBlockersLive {
            legacy_global_value_count: 1,
            legacy_model_count: 1,
            active_drag_payload_count: 1,
            ..
        })
    ));
}

#[cfg(feature = "legacy-model")]
#[test]
fn one_legacy_model_alone_blocks_epoch_zero_until_its_last_handle_drops() {
    let mut app = Application::new();
    let epoch = app.code_epoch();
    let model = app.models_mut().insert(2_u32);
    let census = app.ui_epoch_blocker_census();
    assert_eq!(census.legacy_global_value_count(), 0);
    assert_eq!(census.legacy_model_count(), 1);
    assert_eq!(census.active_drag_payload_count(), 0);
    assert!(matches!(
        app.check_epoch_empty(epoch),
        Err(EpochCensusError::UiEpochBlockersLive {
            legacy_global_value_count: 0,
            legacy_model_count: 1,
            active_drag_payload_count: 0,
            ..
        })
    ));
    drop(model);
    assert!(app.ui_epoch_blocker_census().is_empty());
    app.check_epoch_empty(epoch).unwrap();
}

#[test]
fn active_drag_payload_blocks_only_until_the_session_ends_or_is_canceled() {
    let mut app = Application::new();
    let pointer = PointerId(3);
    let epoch = app.code_epoch();

    app.begin_drag_with_kind(
        pointer,
        DragKindId(4),
        window(5),
        Point::default(),
        String::from("typed payload"),
    );
    assert_eq!(app.ui_epoch_blocker_census().active_drag_payload_count(), 1);
    assert!(matches!(
        app.check_epoch_empty(epoch),
        Err(EpochCensusError::UiEpochBlockersLive {
            legacy_global_value_count: 0,
            legacy_model_count: 0,
            active_drag_payload_count: 1,
            ..
        })
    ));

    let ended = app.end_drag(pointer).expect("active drag session");
    assert_eq!(
        ended.payload::<String>().map(String::as_str),
        Some("typed payload")
    );
    assert!(app.ui_epoch_blocker_census().is_empty());
    app.check_epoch_empty(epoch).unwrap();

    app.begin_drag_with_kind(pointer, DragKindId(4), window(5), Point::default(), 7_u32);
    app.cancel_drag(pointer);
    assert!(app.ui_epoch_blocker_census().is_empty());
    app.check_epoch_empty(epoch).unwrap();
}
