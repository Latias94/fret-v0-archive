mod support;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{Fragment, ParentElement};

fn fragment(keys: [&'static str; 2]) -> impl fret_ui::IntoElement {
    Fragment::new().keyed_children(keys.map(|key| (key, TextProps::new(key))))
}

#[test]
fn keyed_fragment_mounts_every_root_and_preserves_identity_across_frames() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let window_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8402), "fragment window", None)
        .unwrap();
    app.bind_platform_window(window, window_scope).unwrap();
    let mut windows = attach_window_ui(&mut app).unwrap();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );

    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "fragment-root",
            fragment(["first", "second"]),
        )
        .unwrap();
    let first = windows.current_snapshot(&app, window).unwrap().unwrap();
    let first_children = first.children();
    assert_eq!(first_children.len(), 2);
    assert_ne!(first_children[0], first_children[1]);
    let first_elements = first
        .child_elements()
        .iter()
        .copied()
        .map(Option::unwrap)
        .collect::<Vec<_>>();
    assert_ne!(first_elements[0], first_elements[1]);

    app.advance_frame();
    windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            window,
            bounds,
            "fragment-root",
            fragment(["second", "first"]),
        )
        .unwrap();
    let second = windows.current_snapshot(&app, window).unwrap().unwrap();
    let second_children = second.children();
    let second_elements = second
        .child_elements()
        .iter()
        .copied()
        .map(Option::unwrap)
        .collect::<Vec<_>>();

    assert_eq!(second_children.len(), 2);
    assert_eq!(second_elements, vec![first_elements[1], first_elements[0]]);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}
