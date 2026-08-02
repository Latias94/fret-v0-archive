use std::{cell::Cell, rc::Rc};

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput};
use fret_ui::element::{ElementKind, TextProps};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{ComponentCx, Fragment, IntoElement, ParentElement, RenderOnce};

struct DirectElement {
    label: &'static str,
    lowers: Rc<Cell<u32>>,
}

impl IntoElement for DirectElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for DirectElement {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        self.lowers.set(self.lowers.get() + 1);
        output.emit(cx.element(ElementKind::Text(TextProps::new(self.label)), Vec::new()));
    }
}

struct Badge {
    label: &'static str,
    renders: Rc<Cell<u32>>,
}

impl Badge {
    fn new(label: &'static str, renders: &Rc<Cell<u32>>) -> Self {
        Self {
            label,
            renders: Rc::clone(renders),
        }
    }
}

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(self.label)
    }
}

fn main() {
    let direct_renders = Rc::new(Cell::new(0));
    let first_renders = Rc::new(Cell::new(0));
    let second_renders = Rc::new(Cell::new(0));
    let advanced_lowers = Rc::new(Cell::new(0));
    let authored = Fragment::new()
        .child(TextProps::new("primitive"))
        .child(DirectElement {
            label: "advanced",
            lowers: advanced_lowers.clone(),
        })
        .child(Badge::new("direct", &direct_renders))
        .children([
            Badge::new("first", &first_renders),
            Badge::new("second", &second_renders),
        ]);

    let mut app = Application::new();
    let window = AppWindowId::default();
    let scope = app
        .create_window_scope(ScopeKey::from_u128(0x8501), "fixture window", None)
        .expect("the fixture Window scope must be valid");
    app.bind_platform_window(window, scope)
        .expect("the fixture platform Window must bind exactly once");
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let mut windows = WindowUiRuntime::attach(&mut app)
        .expect("the fixture must acquire the sole Window UI authority");
    windows
        .publish_window(&mut app, window, bounds, "fixture-root", authored)
        .expect("the downstream RenderOnce tree must publish");

    let publication = windows
        .current_snapshot(&app, window)
        .expect("the current publication lookup must succeed")
        .expect("the downstream tree must be current");
    assert_eq!(publication.children().len(), 5);
    assert_eq!(advanced_lowers.get(), 1);
    for renders in [&direct_renders, &first_renders, &second_renders] {
        assert_eq!(renders.get(), 1);
    }

    windows
        .shutdown(&mut app)
        .expect("the fixture must close every managed Window before exit");
}
