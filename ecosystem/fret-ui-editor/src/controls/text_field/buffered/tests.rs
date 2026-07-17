use std::sync::{Arc, Mutex};

use super::super::{TextFieldBlurBehavior, TextFieldOptions};
use super::{
    BufferedTextFieldFocusPlan, BufferedTextFieldPendingBlurPlan, BufferedTextFieldState,
    TextFieldDraftController, TextFieldDraftSnapshot, plan_buffered_text_field_focus_transition,
    sync_buffered_text_field_session, sync_draft_from_model_when_session_inactive,
};
use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::{Application, Effect};
use fret_ui::action::ActionCx;
use fret_ui::{GlobalElementId, Invalidation, UiTree, elements::with_element_cx};

fn invoke_action<R>(app: &mut Application, invoke: impl FnOnce(&mut ActionCx<'_>) -> R) -> R {
    let window = AppWindowId::default();
    let mut ui = UiTree::new();
    ui.set_window(window);
    ui.invoke_action(app, window, GlobalElementId(1), invoke)
}

fn take_redraws(app: &mut Application) -> Vec<AppWindowId> {
    app.flush_effects()
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Redraw(window) => Some(window),
            _ => None,
        })
        .collect()
}

fn bind_test_controller(
    app: &mut Application,
    controller: &TextFieldDraftController,
) -> (
    fret_runtime::Model<String>,
    fret_runtime::Model<String>,
    Arc<Mutex<BufferedTextFieldState>>,
) {
    bind_test_controller_values(app, controller, "before", "after")
}

fn bind_test_controller_values(
    app: &mut Application,
    controller: &TextFieldDraftController,
    committed: &str,
    draft: &str,
) -> (
    fret_runtime::Model<String>,
    fret_runtime::Model<String>,
    Arc<Mutex<BufferedTextFieldState>>,
) {
    let model = app.models_mut().insert(committed.to_string());
    let draft = app.models_mut().insert(draft.to_string());
    let buffered_state = Arc::new(Mutex::new(BufferedTextFieldState::default()));
    buffered_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .session
        .begin(committed.to_string());

    controller.bind(model.clone(), draft.clone(), buffered_state.clone(), None);

    (model, draft, buffered_state)
}

fn bind_equal_test_controller(
    app: &mut Application,
    controller: &TextFieldDraftController,
    text: &str,
) -> (
    fret_runtime::Model<String>,
    fret_runtime::Model<String>,
    Arc<Mutex<BufferedTextFieldState>>,
) {
    bind_test_controller_values(app, controller, text, text)
}

#[test]
fn focus_begin_starts_session_and_clears_pending_blur() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            false,
            false,
            true,
            TextFieldBlurBehavior::Commit,
            true,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: true,
            cancel_pending_blur: true,
            pending_blur: BufferedTextFieldPendingBlurPlan::Clear,
        }
    );
}

#[test]
fn refocus_cancels_pending_blur_without_restarting_active_session() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            false,
            true,
            true,
            TextFieldBlurBehavior::Commit,
            true,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: false,
            cancel_pending_blur: true,
            pending_blur: BufferedTextFieldPendingBlurPlan::Clear,
        }
    );
}

#[test]
fn blur_commit_arms_pending_commit() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            true,
            true,
            false,
            TextFieldBlurBehavior::Commit,
            false,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: false,
            cancel_pending_blur: false,
            pending_blur: BufferedTextFieldPendingBlurPlan::Arm(TextFieldBlurBehavior::Commit),
        }
    );
}

#[test]
fn blur_cancel_arms_pending_cancel() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            true,
            true,
            false,
            TextFieldBlurBehavior::Cancel,
            false,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: false,
            cancel_pending_blur: false,
            pending_blur: BufferedTextFieldPendingBlurPlan::Arm(TextFieldBlurBehavior::Cancel),
        }
    );
}

#[test]
fn blur_preserve_draft_clears_pending_blur_without_arming_timer() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            true,
            true,
            false,
            TextFieldBlurBehavior::PreserveDraft,
            true,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: false,
            cancel_pending_blur: true,
            pending_blur: BufferedTextFieldPendingBlurPlan::Clear,
        }
    );
}

#[test]
fn active_unfocused_session_keeps_existing_pending_blur_state() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            false,
            true,
            false,
            TextFieldBlurBehavior::Commit,
            true,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: false,
            cancel_pending_blur: false,
            pending_blur: BufferedTextFieldPendingBlurPlan::Keep,
        }
    );
}

#[test]
fn inactive_unfocused_state_clears_stale_pending_blur() {
    assert_eq!(
        plan_buffered_text_field_focus_transition(
            false,
            false,
            false,
            TextFieldBlurBehavior::Commit,
            true,
        ),
        BufferedTextFieldFocusPlan {
            begin_session: false,
            cancel_pending_blur: true,
            pending_blur: BufferedTextFieldPendingBlurPlan::Clear,
        }
    );
}

#[test]
fn text_field_defaults_to_stable_line_boxes() {
    assert!(TextFieldOptions::default().stable_line_boxes);
}

#[test]
fn draft_controller_commit_uses_bound_buffered_session() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();
    let (model, _draft, buffered_state) = bind_test_controller(&mut app, &controller);

    assert!(controller.is_bound());
    assert!(invoke_action(&mut app, |action_cx| {
        controller.commit(action_cx)
    }));

    assert_eq!(app.models().get_cloned(&model).as_deref(), Some("after"));
    assert!(
        !buffered_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session
            .is_active()
    );
    assert_eq!(take_redraws(&mut app), vec![AppWindowId::default()]);
}

#[test]
fn draft_controller_discard_reverts_bound_buffered_session() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();
    let (model, draft, buffered_state) = bind_test_controller(&mut app, &controller);

    assert!(invoke_action(&mut app, |action_cx| {
        controller.discard(action_cx)
    }));

    assert_eq!(app.models().get_cloned(&model).as_deref(), Some("before"));
    assert_eq!(app.models().get_cloned(&draft).as_deref(), Some("before"));
    assert!(
        !buffered_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session
            .is_active()
    );
    assert_eq!(take_redraws(&mut app), vec![AppWindowId::default()]);
}

#[test]
fn draft_controller_unbound_actions_are_noops() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();

    assert!(!controller.is_bound());
    assert_eq!(controller.snapshot(&app), TextFieldDraftSnapshot::Unbound);
    assert!(!invoke_action(&mut app, |action_cx| {
        controller.commit(action_cx)
    }));
    assert!(!invoke_action(&mut app, |action_cx| {
        controller.commit_if_dirty(action_cx)
    }));
    assert!(!invoke_action(&mut app, |action_cx| {
        controller.discard(action_cx)
    }));
    assert!(!invoke_action(&mut app, |action_cx| {
        controller.discard_if_dirty(action_cx)
    }));
    assert!(take_redraws(&mut app).is_empty());
}

#[test]
fn draft_controller_snapshot_distinguishes_clean_and_dirty_sessions() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();
    let (_model, draft, _buffered_state) =
        bind_equal_test_controller(&mut app, &controller, "before");

    assert_eq!(
        controller.snapshot(&app),
        TextFieldDraftSnapshot::Clean {
            committed: "before".to_string(),
        }
    );
    assert_eq!(controller.snapshot(&app).committed(), Some("before"));
    assert!(!invoke_action(&mut app, |action_cx| {
        controller.commit_if_dirty(action_cx)
    }));
    assert!(!invoke_action(&mut app, |action_cx| {
        controller.discard_if_dirty(action_cx)
    }));
    assert!(take_redraws(&mut app).is_empty());

    app.models_mut()
        .update(&draft, |draft| *draft = "after".to_string())
        .expect("update draft");
    assert_eq!(
        controller.snapshot(&app),
        TextFieldDraftSnapshot::Dirty {
            committed: "before".to_string(),
            draft: "after".to_string(),
        }
    );
    assert_eq!(controller.snapshot(&app).committed(), Some("before"));

    assert!(invoke_action(&mut app, |action_cx| {
        controller.commit_if_dirty(action_cx)
    }));
    assert_eq!(
        controller.snapshot(&app),
        TextFieldDraftSnapshot::Clean {
            committed: "after".to_string(),
        }
    );
}

#[test]
fn draft_controller_snapshot_in_reads_through_element_context() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(120.0), Px(48.0)));
    let model = app.models_mut().insert(String::from("before"));
    let draft = app.models_mut().insert(String::from("after"));
    let buffered_state = Arc::new(Mutex::new(BufferedTextFieldState::default()));
    buffered_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .session
        .begin(String::from("before"));
    let controller = TextFieldDraftController::new();
    controller.bind(model, draft, buffered_state, None);

    with_element_cx(
        &mut app,
        window,
        bounds,
        "draft-controller-snapshot-test",
        |cx| {
            assert_eq!(
                controller.snapshot_in(cx, Invalidation::Paint),
                TextFieldDraftSnapshot::Dirty {
                    committed: "before".to_string(),
                    draft: "after".to_string(),
                }
            );
        },
    );
}

#[test]
fn draft_controller_snapshot_is_clean_after_discard() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();
    let (_model, _draft, _buffered_state) = bind_test_controller(&mut app, &controller);

    assert!(matches!(
        controller.snapshot(&app),
        TextFieldDraftSnapshot::Dirty { .. }
    ));
    assert!(invoke_action(&mut app, |action_cx| {
        controller.discard_if_dirty(action_cx)
    }));
    assert_eq!(
        controller.snapshot(&app),
        TextFieldDraftSnapshot::Clean {
            committed: "before".to_string(),
        }
    );
}

#[test]
fn draft_controller_commit_skips_noop_model_write_when_text_matches() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();
    let (model, draft, _buffered_state) = bind_equal_test_controller(&mut app, &controller, "same");
    let model_revision = app.models().revision(&model);
    let draft_revision = app.models().revision(&draft);
    let _ = app.take_changed_models();

    assert!(invoke_action(&mut app, |action_cx| {
        controller.commit(action_cx)
    }));

    assert_eq!(model_revision, app.models().revision(&model));
    assert_eq!(draft_revision, app.models().revision(&draft));
    assert!(app.take_changed_models().is_empty());
    assert_eq!(take_redraws(&mut app), vec![AppWindowId::default()]);
}

#[test]
fn draft_controller_discard_skips_noop_model_write_when_text_matches() {
    let mut app = Application::new();
    let controller = TextFieldDraftController::new();
    let (model, draft, _buffered_state) = bind_equal_test_controller(&mut app, &controller, "same");
    let model_revision = app.models().revision(&model);
    let draft_revision = app.models().revision(&draft);
    let _ = app.take_changed_models();

    assert!(invoke_action(&mut app, |action_cx| {
        controller.discard(action_cx)
    }));

    assert_eq!(model_revision, app.models().revision(&model));
    assert_eq!(draft_revision, app.models().revision(&draft));
    assert!(app.take_changed_models().is_empty());
    assert_eq!(take_redraws(&mut app), vec![AppWindowId::default()]);
}

#[test]
fn inactive_draft_sync_skips_write_when_text_is_unchanged() {
    let mut host = Application::new();
    let window = AppWindowId::default();
    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(120.0), Px(48.0)));
    let draft = host.models_mut().insert(String::from("same"));
    let buffered_state = Arc::new(Mutex::new(BufferedTextFieldState::default()));
    let _ = host.take_changed_models();

    with_element_cx(
        &mut host,
        window,
        bounds,
        "buffered-draft-sync-test",
        |cx| {
            sync_draft_from_model_when_session_inactive(cx, &draft, &buffered_state, "same");
        },
    );

    assert!(host.take_changed_models().is_empty());
    assert_eq!(host.models().get_cloned(&draft).as_deref(), Some("same"));
}

#[test]
fn focus_begin_skips_write_when_text_matches() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(120.0), Px(48.0)));
    let draft = app.models_mut().insert(String::from("same"));
    let buffered_state = Arc::new(Mutex::new(BufferedTextFieldState::default()));
    let _ = app.take_changed_models();

    with_element_cx(
        &mut app,
        window,
        bounds,
        "buffered-focus-begin-test",
        |cx| {
            sync_buffered_text_field_session(
                cx,
                GlobalElementId(1),
                true,
                "same",
                &draft,
                &buffered_state,
                TextFieldBlurBehavior::Commit,
            );
        },
    );

    assert!(app.take_changed_models().is_empty());
    assert_eq!(app.models().get_cloned(&draft).as_deref(), Some("same"));
    assert!(
        buffered_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session
            .is_active()
    );
}
