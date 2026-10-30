use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, Event, KeyCode, Point, Px, Rect, SemanticsRole, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{ActivateOutcome, ComponentCx, IntoElement, ParentElement, RenderOnce};
use fret_ui_primitives::{column, pressable, text};
use fret_ui_shadcn::vnext::dialog::{DialogDismissReason, dialog};

#[path = "support/fake_services.rs"]
mod fake_services;
use fake_services::FakeServices;

struct RecipeDialog {
    dismissals: Rc<Cell<u32>>,
    reason: Rc<Cell<Option<DialogDismissReason>>>,
}

impl RenderOnce for RecipeDialog {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        let dismissals = self.dismissals;
        let reason = self.reason;
        let dismiss = cx.listener(move |dismiss_reason: DialogDismissReason, _cx| {
            dismissals.set(dismissals.get() + 1);
            reason.set(Some(dismiss_reason));
            Ok(ActivateOutcome::none())
        });

        dialog(
            true,
            pressable()
                .test_id("recipe.dialog.trigger")
                .child(text("Open dialog")),
            column().child(
                pressable()
                    .test_id("recipe.dialog.action")
                    .child(text("Continue")),
            ),
        )
        .label("Account settings")
        .backdrop_test_id("recipe.dialog.overlay")
        .content_test_id("recipe.dialog.content")
        .on_dismiss(dismiss)
    }
}

#[test]
fn vnext_dialog_recipe_publishes_modal_semantics_and_typed_escape_dismissal() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x7d14_1001),
            "dialog vnext recipe",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    // SAFETY: this focused recipe test owns the complete Application/UI lifecycle.
    let mut windows = unsafe { WindowUiRuntime::attach_unchecked(&mut app) }.unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    );
    let dismissals = Rc::new(Cell::new(0));
    let reason = Rc::new(Cell::new(None));
    let mut services = FakeServices;

    windows
        .publish_window(
            &mut app,
            &mut FakeServices,
            window,
            bounds,
            "dialog-vnext-recipe",
            RecipeDialog {
                dismissals: Rc::clone(&dismissals),
                reason: Rc::clone(&reason),
            },
        )
        .unwrap();
    assert_eq!(
        windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .focused_test_id(),
        Some("recipe.dialog.action")
    );

    assert!(
        windows
            .request_window_semantics_snapshot(&app, window)
            .unwrap()
    );
    windows
        .layout_window(&mut app, window, &mut services, bounds, 1.0)
        .unwrap();
    let semantics = windows
        .current_window_semantics_snapshot(&app, window)
        .unwrap()
        .expect("current semantics publication");
    let dialog = semantics
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.test_id.as_deref() == Some("recipe.dialog.content"))
        .expect("the vNext recipe publishes its dialog content semantics");
    assert_eq!(dialog.role, SemanticsRole::Dialog);
    assert_eq!(dialog.label.as_deref(), Some("Account settings"));
    assert!(semantics.snapshot().barrier_root.is_some());
    assert_eq!(
        semantics.snapshot().focus_barrier_root,
        semantics.snapshot().barrier_root
    );

    windows
        .dispatch_window_event(
            &mut app,
            window,
            &mut services,
            &Event::KeyDown {
                key: KeyCode::Escape,
                modifiers: Default::default(),
                repeat: false,
            },
        )
        .unwrap();
    assert_eq!(dismissals.get(), 1);
    assert_eq!(reason.get(), Some(DialogDismissReason::Escape));
    windows.shutdown(&mut app, &mut FakeServices).unwrap();
}
