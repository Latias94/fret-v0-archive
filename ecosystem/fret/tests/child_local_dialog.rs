use fret::application::{self, WindowKey};
use fret::authoring::{ActivateOutcome, ParentElement, column, container, dialog, pressable, text};
use fret::commands::{KeyCode, Modifiers};
use fret::style::{LayoutStyle, Length, Px, SizeStyle};
use fret::testing::{
    TestApp, TestExitOutcome, TestFrameOutcome, TestPressOutcome, TestWindowCloseOutcome,
};
use fret::{Entity, IntoElement, View, ViewCx};

fn sized(width: f32, height: f32) -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Px(Px(width)),
            height: Length::Px(Px(height)),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(Default)]
struct Child {
    open: bool,
    renders: Rc<Cell<usize>>,
}

impl View for Child {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        dialog(
            self.open,
            pressable()
                .layout(sized(200.0, 40.0))
                .test_id("child-dialog-trigger")
                .on_activate(cx.listener(|child, _, _| {
                    child.open = true;
                    Ok(ActivateOutcome::none())
                }))
                .child(text("Open child Dialog")),
            container().fill().test_id("child-dialog-backdrop"),
            column()
                .layout(sized(300.0, 200.0))
                .test_id("child-dialog-content")
                .child(
                    pressable()
                        .layout(sized(200.0, 40.0))
                        .test_id("child-dialog-close")
                        .on_activate(cx.listener(|child, _, _| {
                            child.open = false;
                            Ok(ActivateOutcome::none())
                        }))
                        .child(text("Close child Dialog")),
                ),
        )
        .dismiss_on_escape(true)
        .dismiss_on_outside_press(false)
        .on_dismiss(cx.listener(|child, _, _| {
            child.open = false;
            Ok(ActivateOutcome::none())
        }))
    }
}

#[derive(Default)]
struct Parent {
    child: Option<Entity<Child>>,
    renders: Rc<Cell<usize>>,
    child_renders: Rc<Cell<usize>>,
}

impl View for Parent {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        column()
            .layout(sized(640.0, 480.0))
            .child(
                pressable()
                    .layout(sized(200.0, 40.0))
                    .test_id("add-child-dialog")
                    .on_activate(cx.listener(|parent, _, cx| {
                        parent.child = Some(
                            cx.try_new_entity(Child {
                                open: false,
                                renders: Rc::clone(&parent.child_renders),
                            })
                            .map_err(|failure| {
                                fret::authoring::ActionFailure::from_entity_error(
                                    failure.into_parts().0,
                                )
                            })?,
                        );
                        Ok(ActivateOutcome::none())
                    }))
                    .child(text("Add child")),
            )
            .optional_child(self.child.clone())
    }
}

#[test]
fn event_created_child_opens_its_own_dialog_and_restores_its_trigger() {
    let key = WindowKey::new("child-local-dialog");
    let root_renders = Rc::new(Cell::new(0));
    let child_renders = Rc::new(Cell::new(0));
    let mut app = TestApp::start(application::new({
        let renders = Rc::clone(&root_renders);
        let child_renders = Rc::clone(&child_renders);
        move |cx| {
            cx.window(
                key,
                Parent {
                    child: None,
                    renders,
                    child_renders,
                },
            )
        }
    }))
    .unwrap_or_else(|failure| panic!("parent startup failed: {failure:?}"));
    let window = app.window(key).unwrap();
    assert_eq!(app.press_at(window, 90.0, 20.0), TestPressOutcome::Pressed);
    assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });

    for escape in [false, true] {
        let before = (root_renders.get(), child_renders.get());
        assert_eq!(app.press_at(window, 90.0, 60.0), TestPressOutcome::Pressed);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert_eq!(
            (root_renders.get(), child_renders.get()),
            (before.0, before.1 + 1),
            "fresh overlays consume one nested render without rerendering the root",
        );
        assert!(
            app.published_test_ids(window)
                .iter()
                .any(|id| id.as_ref() == "child-dialog-content")
        );
        assert_eq!(
            app.focused_test_id(window).as_deref(),
            Some("child-dialog-close")
        );
        if escape {
            assert_eq!(
                app.press_key(window, KeyCode::Escape, Modifiers::default()),
                TestPressOutcome::Pressed
            );
        } else {
            assert_eq!(app.press_at(window, 90.0, 20.0), TestPressOutcome::Pressed);
        }
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        assert!(
            !app.published_test_ids(window)
                .iter()
                .any(|id| id.as_ref() == "child-dialog-content")
        );
        assert_eq!(
            app.focused_test_id(window).as_deref(),
            Some("child-dialog-trigger")
        );
    }
    assert_eq!(app.close_window(window), TestWindowCloseOutcome::Closed);
    assert_eq!(app.begin_final_exit().poll(), TestExitOutcome::Exited);
}
use std::cell::Cell;
use std::rc::Rc;
