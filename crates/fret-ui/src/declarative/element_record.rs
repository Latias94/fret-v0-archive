use crate::elements::GlobalElementId;

/// Exhaustive retained classification for built-in element behavior.
///
/// This enum contains no frame-local properties or callbacks. Phase-specific data continues to
/// live in the current frame until each variant's sealed retained payload is migrated here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum KernelElementKind {
    Container,
    Semantics,
    SemanticFlex,
    FocusScope,
    LayoutQueryRegion,
    InteractivityGate,
    HitTestGate,
    FocusTraversalGate,
    ForegroundScope,
    Opacity,
    EffectLayer,
    BackdropSourceGroup,
    MaskLayer,
    CompositeGroup,
    ViewCache,
    VisualTransform,
    RenderTransform,
    FractionalRenderTransform,
    Anchored,
    Pressable,
    PointerRegion,
    TextInputRegion,
    InternalDragRegion,
    ExternalDragRegion,
    LayerInteractionRoot,
    RovingFlex,
    Stack,
    Spacer,
    Text,
    StyledText,
    SelectableText,
    TextInput,
    TextArea,
    ResizablePanelGroup,
    VirtualList,
    Flex,
    Grid,
    Image,
    Canvas,
    ManagedSurface,
    ViewportSurface,
    SvgIcon,
    SvgImage,
    Spinner,
    HoverRegion,
    WheelRegion,
    ScrollContentTransform,
    Scroll,
    Scrollbar,
}

impl KernelElementKind {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Container => "Container",
            Self::Semantics => "Semantics",
            Self::SemanticFlex => "SemanticFlex",
            Self::FocusScope => "FocusScope",
            Self::LayoutQueryRegion => "LayoutQueryRegion",
            Self::InteractivityGate => "InteractivityGate",
            Self::HitTestGate => "HitTestGate",
            Self::FocusTraversalGate => "FocusTraversalGate",
            Self::ForegroundScope => "ForegroundScope",
            Self::Opacity => "Opacity",
            Self::EffectLayer => "EffectLayer",
            Self::BackdropSourceGroup => "BackdropSourceGroup",
            Self::MaskLayer => "MaskLayer",
            Self::CompositeGroup => "CompositeGroup",
            Self::ViewCache => "ViewCache",
            Self::VisualTransform => "VisualTransform",
            Self::RenderTransform => "RenderTransform",
            Self::FractionalRenderTransform => "FractionalRenderTransform",
            Self::Anchored => "Anchored",
            Self::Pressable => "Pressable",
            Self::PointerRegion => "PointerRegion",
            Self::TextInputRegion => "TextInputRegion",
            Self::InternalDragRegion => "InternalDragRegion",
            Self::ExternalDragRegion => "ExternalDragRegion",
            Self::LayerInteractionRoot => "LayerInteractionRoot",
            Self::RovingFlex => "RovingFlex",
            Self::Stack => "Stack",
            Self::Spacer => "Spacer",
            Self::Text => "Text",
            Self::StyledText => "StyledText",
            Self::SelectableText => "SelectableText",
            Self::TextInput => "TextInput",
            Self::TextArea => "TextArea",
            Self::ResizablePanelGroup => "ResizablePanelGroup",
            Self::VirtualList => "VirtualList",
            Self::Flex => "Flex",
            Self::Grid => "Grid",
            Self::Image => "Image",
            Self::Canvas => "Canvas",
            Self::ManagedSurface => "ManagedSurface",
            Self::ViewportSurface => "ViewportSurface",
            Self::SvgIcon => "SvgIcon",
            Self::SvgImage => "SvgImage",
            Self::Spinner => "Spinner",
            Self::HoverRegion => "HoverRegion",
            Self::WheelRegion => "WheelRegion",
            Self::ScrollContentTransform => "ScrollContentTransform",
            Self::Scroll => "Scroll",
            Self::Scrollbar => "Scrollbar",
        }
    }
}

/// Code-free identity and behavior discriminator retained by one mounted element node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ElementRecord {
    element: GlobalElementId,
    kind: KernelElementKind,
}

impl ElementRecord {
    pub(crate) const fn new(element: GlobalElementId, kind: KernelElementKind) -> Self {
        Self { element, kind }
    }

    pub(crate) const fn element(self) -> GlobalElementId {
        self.element
    }

    pub(crate) const fn kind(self) -> KernelElementKind {
        self.kind
    }
}
