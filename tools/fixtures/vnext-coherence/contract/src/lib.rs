#[derive(Debug, Default, PartialEq, Eq)]
pub struct ComponentCx {
    render_once_lowerings: usize,
}

impl ComponentCx {
    pub fn render_once_lowerings(&self) -> usize {
        self.render_once_lowerings
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct MountedElement {
    pub kind: &'static str,
    pub key: Option<&'static str>,
    pub children: Vec<MountedElement>,
}

impl MountedElement {
    pub const fn leaf(kind: &'static str) -> Self {
        Self {
            kind,
            key: None,
            children: Vec::new(),
        }
    }

    fn branch(kind: &'static str, children: Vec<MountedElement>) -> Self {
        Self {
            kind,
            key: None,
            children,
        }
    }
}

pub trait Element: 'static {
    fn lower(self, cx: &mut ComponentCx) -> MountedElement;
}

trait ErasedElement {
    fn lower(self: Box<Self>, cx: &mut ComponentCx) -> MountedElement;
}

impl<T> ErasedElement for T
where
    T: Element,
{
    fn lower(self: Box<Self>, cx: &mut ComponentCx) -> MountedElement {
        (*self).lower(cx)
    }
}

pub struct AnyElement(Box<dyn ErasedElement>);

impl AnyElement {
    fn new(element: impl Element) -> Self {
        Self(Box::new(element))
    }
}

impl Element for AnyElement {
    fn lower(self, cx: &mut ComponentCx) -> MountedElement {
        self.0.lower(cx)
    }
}

pub trait IntoElement: Sized {
    type Element: Element;

    fn into_element(self) -> Self::Element;

    fn into_any_element(self) -> AnyElement {
        AnyElement::new(self.into_element())
    }
}

impl IntoElement for AnyElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

pub trait RenderOnce: Sized + 'static {
    // Rust 2024 otherwise permits the opaque result to borrow `cx`, which would keep the context
    // borrowed while the framework immediately converts and lowers the returned element.
    fn render_once(self, cx: &mut ComponentCx) -> impl IntoElement + use<Self>;
}

#[doc(hidden)]
pub struct RenderOnceElement<T>(T);

impl<T> Element for RenderOnceElement<T>
where
    T: RenderOnce,
{
    fn lower(self, cx: &mut ComponentCx) -> MountedElement {
        cx.render_once_lowerings += 1;
        let rendered = self.0.render_once(cx);
        lower(rendered, cx)
    }
}

// This literal blanket is the preferred vNext contract. A RenderOnce-only downstream type enters
// the ordinary IntoElement lane without a derive or user-authored adapter.
impl<T> IntoElement for T
where
    T: RenderOnce,
{
    type Element = RenderOnceElement<T>;

    fn into_element(self) -> Self::Element {
        RenderOnceElement(self)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Text(pub &'static str);

impl Element for Text {
    fn lower(self, _cx: &mut ComponentCx) -> MountedElement {
        MountedElement::leaf(self.0)
    }
}

impl IntoElement for Text {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

pub struct Keyed<T> {
    key: &'static str,
    element: T,
}

pub fn keyed<T>(key: &'static str, element: T) -> Keyed<T> {
    Keyed { key, element }
}

pub struct KeyedElement<T> {
    key: &'static str,
    element: T,
}

impl<T> Element for KeyedElement<T>
where
    T: Element,
{
    fn lower(self, cx: &mut ComponentCx) -> MountedElement {
        let mut element = self.element.lower(cx);
        element.key = Some(self.key);
        element
    }
}

impl<T> IntoElement for Keyed<T>
where
    T: IntoElement,
{
    type Element = KeyedElement<T::Element>;

    fn into_element(self) -> Self::Element {
        KeyedElement {
            key: self.key,
            element: self.element.into_element(),
        }
    }
}

pub struct Fragment {
    children: Vec<AnyElement>,
}

impl Fragment {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
        }
    }

    pub fn children<T>(mut self, children: impl IntoIterator<Item = T>) -> Self
    where
        T: IntoElement,
    {
        self.children
            .extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl Default for Fragment {
    fn default() -> Self {
        Self::new()
    }
}

impl Element for Fragment {
    fn lower(self, cx: &mut ComponentCx) -> MountedElement {
        MountedElement::branch(
            "fragment",
            self.children
                .into_iter()
                .map(|child| child.lower(cx))
                .collect(),
        )
    }
}

impl IntoElement for Fragment {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

#[derive(Default)]
pub struct Container {
    children: Vec<AnyElement>,
}

impl Container {
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    pub fn children<T>(mut self, children: impl IntoIterator<Item = T>) -> Self
    where
        T: IntoElement,
    {
        self.children
            .extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl Element for Container {
    fn lower(self, cx: &mut ComponentCx) -> MountedElement {
        MountedElement::branch(
            "container",
            self.children
                .into_iter()
                .map(|child| child.lower(cx))
                .collect(),
        )
    }
}

impl IntoElement for Container {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

pub trait View: Sized + 'static {
    fn render(self, cx: &mut ComponentCx) -> impl IntoElement + use<Self>;
}

pub fn lower(element: impl IntoElement, cx: &mut ComponentCx) -> MountedElement {
    element.into_element().lower(cx)
}

pub fn mount(view: impl View, cx: &mut ComponentCx) -> MountedElement {
    let root = view.render(cx);
    lower(root, cx)
}
