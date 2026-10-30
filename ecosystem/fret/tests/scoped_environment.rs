use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fret::application::{self, WindowKey};
use fret::authoring::{ActionFailure, ActivateOutcome, ParentElement, pressable, text};
use fret::resource::{TEXT_FONT_STACK, THEME, TextFontStackKey, Theme};
use fret::style::{LayoutStyle, Length, Px, SizeStyle};
use fret::testing::{
    TestApp, TestExitOutcome, TestFrameOutcome, TestPressOutcome, TestWindowCloseOutcome,
};
use fret::{IntoElement, View, ViewCx};

struct EnvironmentView {
    renders: Rc<Cell<usize>>,
    mutations: Rc<RefCell<Vec<(f32, u64)>>>,
}

impl View for EnvironmentView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        // No explicit Resource read: the kernel's text/layout environment is itself a dependency.
        pressable()
            .layout(LayoutStyle {
                size: SizeStyle {
                    width: Length::Px(Px(120.0)),
                    height: Length::Px(Px(48.0)),
                    ..Default::default()
                },
                ..Default::default()
            })
            .test_id("environment.update")
            .on_activate(cx.listener(|view, _reason, cx| {
                let size = cx
                    .update_resource(THEME, |theme| {
                        theme.metrics.font_size.0 += 1.0;
                        theme.metrics.font_size.0
                    })
                    .map_err(ActionFailure::from_resource_error)?;
                let key = cx
                    .update_resource(TEXT_FONT_STACK, |key| {
                        key.0 += 1;
                        key.0
                    })
                    .map_err(ActionFailure::from_resource_error)?;
                view.mutations.borrow_mut().push((size, key));
                Ok(ActivateOutcome::none())
            }))
            .child(text("environment"))
    }
}

#[test]
fn kernel_environment_republishes_only_its_window_without_explicit_view_reads() {
    let main_renders = Rc::new(Cell::new(0));
    let secondary_renders = Rc::new(Cell::new(0));
    let main_mutations = Rc::new(RefCell::new(Vec::new()));
    let secondary_mutations = Rc::new(RefCell::new(Vec::new()));
    let spec = application::new({
        let main_renders = main_renders.clone();
        let secondary_renders = secondary_renders.clone();
        let main_mutations = main_mutations.clone();
        let secondary_mutations = secondary_mutations.clone();
        move |cx| {
            let mut main_theme = Theme::default();
            main_theme.metrics.font_size = Px(13.0);
            let mut secondary_theme = Theme::default();
            secondary_theme.metrics.font_size = Px(27.0);
            (
                cx.window(
                    WindowKey::new("main"),
                    EnvironmentView {
                        renders: main_renders,
                        mutations: main_mutations,
                    },
                )
                .resource(THEME, main_theme)
                .resource(TEXT_FONT_STACK, TextFontStackKey(11)),
                cx.window(
                    WindowKey::new("secondary"),
                    EnvironmentView {
                        renders: secondary_renders,
                        mutations: secondary_mutations,
                    },
                )
                .resource(THEME, secondary_theme)
                .resource(TEXT_FONT_STACK, TextFontStackKey(31)),
            )
        }
    });
    let mut app = TestApp::start(spec).unwrap_or_else(|failure| panic!("{failure:?}"));
    let main = app.window(WindowKey::new("main")).unwrap();
    let secondary = app.window(WindowKey::new("secondary")).unwrap();
    assert_eq!((main_renders.get(), secondary_renders.get()), (1, 1));
    assert_eq!(app.frame(), TestFrameOutcome::Idle);

    assert_eq!(app.press_at(main, 24.0, 24.0), TestPressOutcome::Pressed);
    assert_eq!(&*main_mutations.borrow(), &[(14.0, 12)]);
    assert!(secondary_mutations.borrow().is_empty());
    // Input and its geometry use one immutable published environment until the explicit frame.
    // A second press must not be stranded behind the first press's environment invalidation.
    assert_eq!(app.press_at(main, 24.0, 24.0), TestPressOutcome::Pressed);
    assert_eq!(&*main_mutations.borrow(), &[(14.0, 12), (15.0, 13)]);
    assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
    assert_eq!((main_renders.get(), secondary_renders.get()), (2, 1));
    assert_eq!(app.frame(), TestFrameOutcome::Idle);

    assert_eq!(
        app.press_at(secondary, 24.0, 24.0),
        TestPressOutcome::Pressed
    );
    assert_eq!(&*secondary_mutations.borrow(), &[(28.0, 32)]);
    assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
    assert_eq!((main_renders.get(), secondary_renders.get()), (2, 2));

    let mut close = app.close_window(main);
    for _ in 0..32 {
        match close {
            TestWindowCloseOutcome::Pending => close = app.poll_window_close(main),
            TestWindowCloseOutcome::Closed => break,
            outcome => panic!("unexpected close outcome: {outcome:?}"),
        }
    }
    assert_eq!(close, TestWindowCloseOutcome::Closed);
    assert_eq!(app.frame(), TestFrameOutcome::Idle);

    let mut exit = app.begin_final_exit();
    for _ in 0..32 {
        match exit.poll() {
            TestExitOutcome::Pending { .. } => {}
            TestExitOutcome::Exited => return,
            outcome => panic!("unexpected final-exit outcome: {outcome:?}"),
        }
    }
    panic!("final exit did not complete");
}
