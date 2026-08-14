use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::element::{InsetStyle, Length, Overflow, PositionStyle};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{Fragment, ParentElement};
use fret_ui_primitives::{AspectRatio, VisuallyHidden};

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}

#[test]
fn production_primitives_publish_through_the_render_once_pipeline() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0xa001), "primitive publication", None)
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();

    let mut windows = attach_window_ui(&mut app).unwrap();
    let root = Fragment::new()
        .child(VisuallyHidden::new("screen reader text"))
        .child(AspectRatio::new(16.0 / 9.0, "visible content"));

    windows
        .publish_window(
            &mut app,
            window,
            Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(320.0), Px(180.0)),
            ),
            "primitive-root",
            root,
        )
        .unwrap();

    let current = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(current.children().len(), 2);
    assert!(current.child_elements().iter().all(Option::is_some));

    let inspection = windows
        .current_element_inspection(&app, window)
        .unwrap()
        .unwrap();
    assert_eq!(inspection.publication_id(), current.publication_id());
    let [hidden_root, ratio_root] = inspection.roots() else {
        panic!("expected the two Fragment roots");
    };

    let hidden = inspection.node(*hidden_root).unwrap();
    assert_eq!(hidden.kind(), "Semantics");
    assert_eq!(hidden.layout().size.width, Length::Px(Px(1.0)));
    assert_eq!(hidden.layout().size.height, Length::Px(Px(1.0)));
    assert_eq!(hidden.layout().overflow, Overflow::Clip);
    assert_eq!(hidden.layout().position, PositionStyle::Absolute);
    let [opacity] = hidden.children() else {
        panic!("expected the paint-suppression child");
    };
    let opacity = inspection.node(*opacity).unwrap();
    assert_eq!(opacity.kind(), "Opacity");
    assert_eq!(opacity.opacity(), Some(0.0));
    let [hidden_text] = opacity.children() else {
        panic!("expected the retained hidden content");
    };
    assert_eq!(inspection.node(*hidden_text).unwrap().kind(), "Text");

    let ratio = inspection.node(*ratio_root).unwrap();
    assert_eq!(ratio.kind(), "Container");
    assert_eq!(ratio.layout().size.width, Length::Fill);
    assert_eq!(ratio.layout().position, PositionStyle::Relative);
    assert_eq!(ratio.layout().aspect_ratio, Some(16.0 / 9.0));
    let [content_host] = ratio.children() else {
        panic!("expected the absolute ratio content host");
    };
    let content_host = inspection.node(*content_host).unwrap();
    assert_eq!(content_host.kind(), "Container");
    assert_eq!(content_host.layout().size.width, Length::Fill);
    assert_eq!(content_host.layout().size.height, Length::Fill);
    assert_eq!(content_host.layout().position, PositionStyle::Absolute);
    assert_eq!(
        content_host.layout().inset,
        InsetStyle {
            top: Px(0.0).into(),
            right: Px(0.0).into(),
            bottom: Px(0.0).into(),
            left: Px(0.0).into(),
        }
    );
    let [visible_text] = content_host.children() else {
        panic!("expected the visible content child");
    };
    assert_eq!(inspection.node(*visible_text).unwrap().kind(), "Text");
    windows.shutdown(&mut app).unwrap();
}
