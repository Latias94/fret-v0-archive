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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KernelCommandRoute {
    SelectableText,
    TextInput,
    TextArea,
    FocusScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KernelPlatformTextInputRoute {
    Input,
    Area,
    Region,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KernelStaticRoutes {
    command: Option<KernelCommandRoute>,
    platform_text_input: Option<KernelPlatformTextInputRoute>,
}

impl KernelStaticRoutes {
    const NONE: Self = Self {
        command: None,
        platform_text_input: None,
    };
}

impl KernelElementKind {
    pub(crate) const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::Container
            | Self::Semantics
            | Self::SemanticFlex
            | Self::FocusScope
            | Self::LayoutQueryRegion
            | Self::InteractivityGate
            | Self::HitTestGate
            | Self::FocusTraversalGate
            | Self::ForegroundScope
            | Self::Opacity
            | Self::EffectLayer
            | Self::BackdropSourceGroup
            | Self::MaskLayer
            | Self::CompositeGroup
            | Self::ViewCache
            | Self::VisualTransform
            | Self::RenderTransform
            | Self::FractionalRenderTransform
            | Self::Anchored
            | Self::Pressable
            | Self::PointerRegion
            | Self::TextInputRegion
            | Self::InternalDragRegion
            | Self::ExternalDragRegion
            | Self::LayerInteractionRoot
            | Self::RovingFlex
            | Self::Stack
            | Self::Spacer
            | Self::Text
            | Self::StyledText
            | Self::SelectableText
            | Self::TextInput
            | Self::TextArea
            | Self::ResizablePanelGroup
            | Self::VirtualList
            | Self::Flex
            | Self::Grid
            | Self::Image
            | Self::Canvas
            | Self::ManagedSurface
            | Self::ViewportSurface
            | Self::SvgIcon
            | Self::SvgImage
            | Self::Spinner
            | Self::HoverRegion
            | Self::WheelRegion
            | Self::ScrollContentTransform
            | Self::Scroll
            | Self::Scrollbar => true,
        }
    }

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

    pub(crate) const fn command_route(self) -> Option<KernelCommandRoute> {
        self.static_routes().command
    }

    pub(crate) const fn platform_text_input_route(self) -> Option<KernelPlatformTextInputRoute> {
        self.static_routes().platform_text_input
    }

    const fn static_routes(self) -> KernelStaticRoutes {
        match self {
            Self::FocusScope => KernelStaticRoutes {
                command: Some(KernelCommandRoute::FocusScope),
                platform_text_input: None,
            },
            Self::TextInputRegion => KernelStaticRoutes {
                command: None,
                platform_text_input: Some(KernelPlatformTextInputRoute::Region),
            },
            Self::SelectableText => KernelStaticRoutes {
                command: Some(KernelCommandRoute::SelectableText),
                platform_text_input: None,
            },
            Self::TextInput => KernelStaticRoutes {
                command: Some(KernelCommandRoute::TextInput),
                platform_text_input: Some(KernelPlatformTextInputRoute::Input),
            },
            Self::TextArea => KernelStaticRoutes {
                command: Some(KernelCommandRoute::TextArea),
                platform_text_input: Some(KernelPlatformTextInputRoute::Area),
            },
            Self::Container
            | Self::Semantics
            | Self::SemanticFlex
            | Self::LayoutQueryRegion
            | Self::InteractivityGate
            | Self::HitTestGate
            | Self::FocusTraversalGate
            | Self::ForegroundScope
            | Self::Opacity
            | Self::EffectLayer
            | Self::BackdropSourceGroup
            | Self::MaskLayer
            | Self::CompositeGroup
            | Self::ViewCache
            | Self::VisualTransform
            | Self::RenderTransform
            | Self::FractionalRenderTransform
            | Self::Anchored
            | Self::Pressable
            | Self::PointerRegion
            | Self::InternalDragRegion
            | Self::ExternalDragRegion
            | Self::LayerInteractionRoot
            | Self::RovingFlex
            | Self::Stack
            | Self::Spacer
            | Self::Text
            | Self::StyledText
            | Self::ResizablePanelGroup
            | Self::VirtualList
            | Self::Flex
            | Self::Grid
            | Self::Image
            | Self::Canvas
            | Self::ManagedSurface
            | Self::ViewportSurface
            | Self::SvgIcon
            | Self::SvgImage
            | Self::Spinner
            | Self::HoverRegion
            | Self::WheelRegion
            | Self::ScrollContentTransform
            | Self::Scroll
            | Self::Scrollbar => KernelStaticRoutes::NONE,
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

    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            element: _,
            kind: _,
        } = self;
        true
    }
}
