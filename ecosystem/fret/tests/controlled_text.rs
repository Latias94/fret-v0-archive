use std::cell::RefCell;
use std::rc::Rc;

use fret::application::{self, WindowKey};
use fret::authoring::{ActionFailure, ParentElement, TextEdit, column, text, text_input};
use fret::commands::{KeyCode, Modifiers};
use fret::style::{LayoutStyle, Length, Px, SizeStyle};
use fret::testing::{
    TestApp, TestExitOutcome, TestFrameOutcome, TestPressOutcome, TestWindowCloseOutcome,
};
use fret::{IntoElement, View, ViewCx};

struct Draft {
    value: String,
    accepted: Rc<RefCell<Vec<(String, String)>>>,
}

impl View for Draft {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(300.0)),
                height: Length::Px(Px(40.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        column()
            .child(
                text_input(self.value.clone())
                    .layout(layout)
                    .test_id("facade.draft")
                    .on_edit(cx.listener(|draft, edit: TextEdit, _| {
                        if draft.value.as_str() != edit.previous.as_ref() {
                            return Err(ActionFailure::new(
                                "draft.stale",
                                "Unexpected previous text",
                            ));
                        }
                        draft
                            .accepted
                            .borrow_mut()
                            .push((edit.previous.to_string(), edit.value.clone()));
                        draft.value = edit.value;
                        Ok(())
                    })),
            )
            .child(text(self.value.clone()).test_id(format!("facade.mirror.{}", self.value)))
    }
}

#[test]
fn ordinary_facade_field_edits_view_state_and_keeps_focus_across_echo() {
    let key = WindowKey::new("controlled-text-facade");
    let accepted = Rc::new(RefCell::new(Vec::new()));
    let mut app = TestApp::start(application::new({
        let accepted = Rc::clone(&accepted);
        move |cx| {
            cx.window(
                key,
                Draft {
                    value: "ab😀".into(),
                    accepted,
                },
            )
        }
    }))
    .unwrap_or_else(|failure| panic!("controlled field startup failed: {failure:?}"));
    let window = app.window(key).unwrap();
    assert_eq!(app.frame(), TestFrameOutcome::Idle);
    assert!(
        app.published_test_ids(window)
            .iter()
            .any(|id| id.as_ref() == "facade.mirror.ab😀")
    );
    assert_eq!(app.press_at(window, 280.0, 20.0), TestPressOutcome::Pressed);
    for (expected_previous, expected_value) in [("ab😀", "ab"), ("ab", "a")] {
        assert_eq!(
            app.press_key(window, KeyCode::End, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(
            app.press_key(window, KeyCode::Backspace, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(app.focused_test_id(window).as_deref(), Some("facade.draft"));
        assert_eq!(
            accepted.borrow().last(),
            Some(&(expected_previous.into(), expected_value.into()))
        );
        assert!(
            app.published_test_ids(window)
                .iter()
                .any(|id| id.as_ref() == format!("facade.mirror.{expected_value}"))
        );
    }
    assert_eq!(accepted.borrow().len(), 2);
    assert_eq!(app.close_window(window), TestWindowCloseOutcome::Closed);
    assert_eq!(app.begin_final_exit().poll(), TestExitOutcome::Exited);
}
