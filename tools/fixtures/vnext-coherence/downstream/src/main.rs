use fret_vnext_coherence_contract::{
    ComponentCx, Container, Element, Fragment, IntoElement, MountedElement, RenderOnce, Text, View,
    keyed, lower, mount,
};

struct Badge(&'static str);

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx) -> impl IntoElement + use<> {
        Text(self.0)
    }
}

struct AdvancedElement(&'static str);

impl Element for AdvancedElement {
    fn lower(self, _cx: &mut ComponentCx) -> MountedElement {
        MountedElement::leaf(self.0)
    }
}

impl IntoElement for AdvancedElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

struct TwoSiblingView;

impl View for TwoSiblingView {
    fn render(self, _cx: &mut ComponentCx) -> impl IntoElement + use<> {
        Fragment::new().children([
            keyed("first-key", Text("first")),
            keyed("second-key", Text("second")),
        ])
    }
}

fn render_once_lane() {
    let mut cx = ComponentCx::default();
    let container = Container::default()
        .child(Badge("direct"))
        .children([Badge("first"), Badge("second")]);
    let mounted = lower(container, &mut cx);

    assert_eq!(cx.render_once_lowerings(), 3);
    assert_eq!(
        mounted.children,
        vec![
            MountedElement::leaf("direct"),
            MountedElement::leaf("first"),
            MountedElement::leaf("second"),
        ]
    );
}

fn primitive_lane() {
    let mut cx = ComponentCx::default();
    let container = Container::default()
        .child(Text("direct"))
        .children([Text("first"), Text("second")]);
    let mounted = lower(container, &mut cx);

    assert_eq!(cx.render_once_lowerings(), 0);
    assert_eq!(
        mounted.children,
        vec![
            MountedElement::leaf("direct"),
            MountedElement::leaf("first"),
            MountedElement::leaf("second"),
        ]
    );
}

fn advanced_lane() {
    let mut cx = ComponentCx::default();
    let container = Container::default()
        .child(AdvancedElement("direct"))
        .children([AdvancedElement("first"), AdvancedElement("second")]);
    let mounted = lower(container, &mut cx);

    assert_eq!(cx.render_once_lowerings(), 0);
    assert_eq!(
        mounted.children,
        vec![
            MountedElement::leaf("direct"),
            MountedElement::leaf("first"),
            MountedElement::leaf("second"),
        ]
    );
}

fn explicit_fragment_lane() {
    let mut cx = ComponentCx::default();
    let root = mount(TwoSiblingView, &mut cx);

    assert_eq!(root.kind, "fragment");
    assert_eq!(root.children.len(), 2);
    assert_eq!(root.children[0].key, Some("first-key"));
    assert_eq!(root.children[1].key, Some("second-key"));
}

fn main() {
    render_once_lane();
    primitive_lane();
    advanced_lane();
    explicit_fragment_lane();
}
