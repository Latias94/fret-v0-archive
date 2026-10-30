mod support;

use std::cell::Cell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::resource::ScopeKey;
use fret_ui::authoring::{self, Element, ElementLoweringCx, ElementOutput};
use fret_ui::element::{ElementKind, StackProps, TextProps};
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{ComponentCx, Fragment, IntoElement, ParentElement, RenderOnce};

struct StyledParent<C = authoring::children::Empty> {
    children: C,
    accented: bool,
}

impl StyledParent {
    fn new() -> Self {
        Self {
            children: authoring::children::Empty,
            accented: false,
        }
    }
}

impl<C> StyledParent<C> {
    fn accented(mut self) -> Self {
        self.accented = true;
        self
    }

    fn is_accented(&self) -> bool {
        self.accented
    }
}

impl<C> ParentElement for StyledParent<C>
where
    C: authoring::children::Children,
{
    type Children = C;

    type WithChildren<N>
        = StyledParent<N>
    where
        N: authoring::children::Children;

    fn map_children<N>(self, map: impl FnOnce(Self::Children) -> N) -> Self::WithChildren<N>
    where
        N: authoring::children::Children,
    {
        StyledParent {
            children: map(self.children),
            accented: self.accented,
        }
    }
}

impl<C> IntoElement for StyledParent<C>
where
    C: authoring::children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for StyledParent<C>
where
    C: authoring::children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let mut children = Vec::new();
        self.children.lower(cx, &mut children);
        output.emit(cx.element(ElementKind::Stack(StackProps::default()), children));
    }
}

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

#[test]
fn render_once_children_lower_and_drop_exactly_once_during_detached_mount() {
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
        .children([badge(1, "first"), badge(2, "second")]);

    for (renders, drops) in &counters {
        assert_eq!(renders.get(), 0);
        assert_eq!(drops.get(), 0);
    }

    let mut app = Application::new();
    let window = AppWindowId::default();
    let window_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8401), "render-once window", None)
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
            "render-once-root",
            authored,
        )
        .unwrap();

    let current = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(current.children().len(), 3);
    for (renders, drops) in &counters {
        assert_eq!(renders.get(), 1);
        assert_eq!(drops.get(), 1);
    }
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}

#[test]
fn child_preserves_the_concrete_parent_builder_surface() {
    let authored = StyledParent::new()
        .child(TextProps::new("child"))
        .accented();
    assert!(authored.is_accented());

    let mut app = Application::new();
    let window = AppWindowId::default();
    let window_scope = app
        .create_window_scope(ScopeKey::from_u128(0x8403), "typed parent window", None)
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
            "typed-parent-root",
            authored,
        )
        .unwrap();
    let current = windows.current_snapshot(&app, window).unwrap().unwrap();
    assert_eq!(current.children().len(), 1);
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}
