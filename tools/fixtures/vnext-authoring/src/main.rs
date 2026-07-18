use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{ComponentCx, Fragment, IntoElement, ParentElement, RenderOnce};

struct Badge {
    label: &'static str,
    renders: Rc<Cell<u32>>,
    drops: Rc<Cell<u32>>,
}

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(self.label)
    }
}

impl Drop for Badge {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

struct AdvancedLabel(&'static str);

impl IntoElement for AdvancedLabel {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for AdvancedLabel {
    fn lower(
        self,
        cx: &mut ElementLoweringCx<'_, '_, '_>,
        output: &mut ElementOutput<'_>,
    ) {
        output.emit(cx.element(
            fret_ui::element::ElementKind::Text(TextProps::new(self.0)),
            Vec::new(),
        ));
    }
}

fn main() {
    let counters = (0..3)
        .map(|_| (Rc::new(Cell::new(0)), Rc::new(Cell::new(0))))
        .collect::<Vec<_>>();
    let badge = |index: usize, label| Badge {
        label,
        renders: counters[index].0.clone(),
        drops: counters[index].1.clone(),
    };
    let authored = Fragment::new()
        .child(badge(0, "direct"))
        .children([badge(1, "first"), badge(2, "second")])
        .child(AdvancedLabel("advanced"));
    for (renders, drops) in &counters {
        assert_eq!(renders.get(), 0);
        assert_eq!(drops.get(), 0);
    }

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
        .expect("the downstream authored tree must publish");
    let current = windows
        .current_snapshot(&app, window)
        .expect("the publication lookup must remain valid")
        .expect("publish must install one current product");
    assert_eq!(current.children().len(), 4);
    for (renders, drops) in &counters {
        assert_eq!(renders.get(), 1);
        assert_eq!(drops.get(), 1);
    }
    windows
        .shutdown(&mut app)
        .expect("the fixture must close every managed Window before exit");
}
