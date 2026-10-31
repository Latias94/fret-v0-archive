use super::prelude::*;
use crate::publication::WindowUiFrameStorage;
use slotmap::SecondaryMap;
use std::sync::Arc;

#[path = "frame/frame_element_record_store.rs"]
mod frame_element_record_store;
pub(crate) use frame_element_record_store::{DescriptionSealError, FrameElementRecordStore};
#[path = "frame/fixed_topology_projection.rs"]
mod fixed_topology_projection;
mod shared_descriptions;
pub(crate) use shared_descriptions::FrameRecordHandle;
mod sealed_owner;
pub(crate) use sealed_owner::{FrameDataProof, WindowFrame};

#[derive(Default)]
pub(crate) struct ElementFrame {
    pub(super) windows: HashMap<AppWindowId, WindowFrame>,
}

pub(crate) struct WindowFrameData {
    pub(super) frame_id: FrameId,
    pub(super) revision: u64,
    // Legacy/unmounted frames have no capture; published builders install it before mounting.
    pub(crate) environment: Option<crate::environment::PublishedEnvironment>,
    pub(crate) instances: FrameElementRecordStore,
    pub(crate) children: SecondaryMap<NodeId, Arc<[NodeId]>>,
    pub(crate) accessibility_hook_stamps: SecondaryMap<NodeId, AccessibilityHookStamp>,
}

impl Default for WindowFrameData {
    fn default() -> Self {
        Self {
            frame_id: FrameId(0),
            revision: 0,
            environment: None,
            instances: FrameElementRecordStore::default(),
            children: SecondaryMap::new(),
            accessibility_hook_stamps: SecondaryMap::new(),
        }
    }
}

impl WindowFrame {
    pub(crate) fn storage_measurements(&self) -> WindowUiFrameStorage {
        WindowUiFrameStorage {
            records: self.instances.storage_measurements(),
            child_directories: u64::try_from(self.children.len()).unwrap_or(u64::MAX),
            child_directory_slots_capacity: u64::try_from(self.children.capacity())
                .unwrap_or(u64::MAX),
            accessibility_stamps: u64::try_from(self.accessibility_hook_stamps.len())
                .unwrap_or(u64::MAX),
            accessibility_stamp_slots_capacity: u64::try_from(
                self.accessibility_hook_stamps.capacity(),
            )
            .unwrap_or(u64::MAX),
        }
    }
}

impl WindowFrameData {
    /// Exhaustive production retained-field audit for the detached frame product.
    ///
    /// Every retained field is named here and nested retained products continue their own
    /// exhaustive audit. Adding a field to this product therefore fails compilation until its
    /// retention provenance is classified.
    pub(crate) fn retained_product_is_code_free(&self, record_visits: Option<&mut u64>) -> bool {
        let Self {
            frame_id,
            revision,
            environment,
            instances,
            children,
            accessibility_hook_stamps,
        } = self;
        let _ = (frame_id, revision);

        environment
            .as_ref()
            .is_none_or(crate::environment::PublishedEnvironment::retained_product_is_code_free)
            && instances.retained_product_is_code_free(record_visits)
            && children.iter().all(|(parent, children)| {
                let _ = parent;
                children.iter().all(|child| {
                    let _ = child;
                    true
                })
            })
            && accessibility_hook_stamps.iter().all(|(node, stamp)| {
                let _ = node;
                stamp.retained_product_is_code_free()
            })
    }

    pub(crate) fn contains_legacy_model_binding(
        &self,
        mut record_visits: Option<&mut u64>,
    ) -> bool {
        self.retained_instances().iter().any(|(_, record)| {
            if let Some(visits) = record_visits.as_deref_mut() {
                *visits = visits.saturating_add(1);
            }
            record.instance.contains_legacy_model_binding()
        })
    }

    pub(crate) fn contains_unattributed_static_pointer(
        &self,
        mut record_visits: Option<&mut u64>,
    ) -> bool {
        self.retained_instances().iter().any(|(_, record)| {
            if let Some(visits) = record_visits.as_deref_mut() {
                *visits = visits.saturating_add(1);
            }
            record.instance.contains_unattributed_static_pointer()
        })
    }

    fn retained_instances(&self) -> &FrameElementRecordStore {
        let Self {
            frame_id: _,
            revision: _,
            environment: _,
            instances,
            children: _,
            accessibility_hook_stamps: _,
        } = self;
        instances
    }
}

impl WindowFrame {
    pub(crate) fn prepare_detached_virtual_row_subtree(
        &self,
        tree: &crate::tree::PreparedUiSubtreeDetachment,
    ) -> Result<Option<PreparedFrameSubtreeDetachment>, ()> {
        let mut nodes = Vec::new();
        nodes
            .try_reserve_exact(tree.nodes().len())
            .map_err(|_| ())?;
        let mut detached = Vec::new();
        detached
            .try_reserve_exact(tree.nodes().len())
            .map_err(|_| ())?;

        for (index, &node) in tree.nodes().iter().enumerate() {
            let Some(record) = self.instances.get(node) else {
                return Ok(None);
            };
            let frame_children = self.children.get(node).map_or(&[][..], AsRef::as_ref);
            if self.instances.is_shared(node)
                || !record.supports_virtual_row_subtree_custody()
                || !record.retained_product_is_code_free()
                || frame_children != tree.children_at(index)
            {
                return Ok(None);
            }
            nodes.push(node);
        }

        Ok(Some(PreparedFrameSubtreeDetachment { nodes, detached }))
    }

    fn prepared_detachment_still_matches(&self, prepared: &PreparedFrameSubtreeDetachment) -> bool {
        prepared.nodes.iter().all(|node| {
            self.instances.get(*node).is_some_and(|record| {
                !self.instances.is_shared(*node)
                    && record.supports_virtual_row_subtree_custody()
                    && record.retained_product_is_code_free()
            })
        })
    }

    pub(crate) fn take_detached_virtual_row_subtree(
        &mut self,
        prepared: PreparedFrameSubtreeDetachment,
    ) -> DetachedFrameSubtree {
        assert!(
            self.prepared_detachment_still_matches(&prepared),
            "a detached virtual row frame subtree must still match its prepared proof"
        );
        let PreparedFrameSubtreeDetachment {
            nodes,
            mut detached,
        } = prepared;
        for node in nodes {
            let data = self.staging_mut();
            detached.push(DetachedFrameSubtreeNode {
                original_node: node,
                record: data
                    .instances
                    .remove(node)
                    .expect("a prepared detached virtual row retains its exact frame record")
                    .into_owned(),
                children: data.children.remove(node),
                accessibility_hook_stamp: data.accessibility_hook_stamps.remove(node),
            });
        }
        DetachedFrameSubtree { nodes: detached }
    }

    pub(crate) fn can_reattach_virtual_row_subtree(
        &self,
        prepared: &crate::tree::PreparedUiSubtreeReattachment,
        detached: &DetachedFrameSubtree,
    ) -> bool {
        prepared.targets().len() == detached.nodes.len()
            && prepared.targets().iter().enumerate().all(|(index, &node)| {
                let Some(current) = self.instances.get(node) else {
                    return false;
                };
                let previous = &detached.nodes[index];
                let current_children = self.children.get(node).map_or(&[][..], AsRef::as_ref);
                !self.instances.is_shared(node)
                    && current.compatible_virtual_row_subtree_state(&previous.record)
                    && current_children == prepared.children_at(index)
                    && current_children.len()
                        == previous.children.as_deref().map_or(0, <[NodeId]>::len)
            })
    }
}

impl ElementInstance {
    /// Reconstructs the move-only authoring shell for one sealed frame record.
    ///
    /// The internal layer-interaction root is mounted through the overlay publication path and is
    /// deliberately not representable as an ordinary authoring element.
    pub(crate) fn clone_publication_shell_kind(&self) -> Option<crate::element::ElementKind> {
        use crate::element::ElementKind;
        Some(match self {
            Self::Container(props) => ElementKind::Container(*props),
            Self::Semantics(props) => ElementKind::Semantics(props.clone()),
            Self::SemanticFlex(props) => ElementKind::SemanticFlex(*props),
            Self::FocusScope(props) => ElementKind::FocusScope(*props),
            Self::LayoutQueryRegion(props) => ElementKind::LayoutQueryRegion(props.clone()),
            Self::InteractivityGate(props) => ElementKind::InteractivityGate(*props),
            Self::HitTestGate(props) => ElementKind::HitTestGate(*props),
            Self::FocusTraversalGate(props) => ElementKind::FocusTraversalGate(*props),
            Self::ForegroundScope(props) => ElementKind::ForegroundScope(*props),
            Self::Opacity(props) => ElementKind::Opacity(*props),
            Self::EffectLayer(props) => ElementKind::EffectLayer(*props),
            Self::BackdropSourceGroup(props) => ElementKind::BackdropSourceGroup(*props),
            Self::MaskLayer(props) => ElementKind::MaskLayer(*props),
            Self::CompositeGroup(props) => ElementKind::CompositeGroup(*props),
            Self::ViewCache(props) => ElementKind::ViewCache(*props),
            Self::VisualTransform(props) => ElementKind::VisualTransform(*props),
            Self::RenderTransform(props) => ElementKind::RenderTransform(*props),
            Self::FractionalRenderTransform(props) => {
                ElementKind::FractionalRenderTransform(*props)
            }
            Self::Anchored(props) => ElementKind::Anchored(props.clone()),
            Self::Pressable(props) => ElementKind::Pressable(props.clone()),
            Self::PointerRegion(props) => ElementKind::PointerRegion(*props),
            Self::TextInputRegion(props) => ElementKind::TextInputRegion(props.clone()),
            Self::InternalDragRegion(props) => ElementKind::InternalDragRegion(*props),
            Self::ExternalDragRegion(props) => ElementKind::ExternalDragRegion(*props),
            Self::LayerInteractionRoot(_) => return None,
            Self::RovingFlex(props) => ElementKind::RovingFlex(props.clone()),
            Self::Stack(props) => ElementKind::Stack(*props),
            Self::Spacer(props) => ElementKind::Spacer(*props),
            Self::Text(props) => ElementKind::Text(props.clone()),
            Self::StyledText(props) => ElementKind::StyledText(props.clone()),
            Self::SelectableText(props) => ElementKind::SelectableText(props.clone()),
            Self::TextInput(props) => ElementKind::TextInput(props.clone()),
            Self::TextArea(props) => ElementKind::TextArea(props.clone()),
            Self::ResizablePanelGroup(props) => ElementKind::ResizablePanelGroup(props.clone()),
            Self::VirtualList(props) => ElementKind::VirtualList(props.clone()),
            Self::Flex(props) => ElementKind::Flex(*props),
            Self::Grid(props) => ElementKind::Grid(props.clone()),
            Self::Image(props) => ElementKind::Image(*props),
            Self::Canvas(props) => ElementKind::Canvas(*props),
            Self::ManagedSurface(props) => ElementKind::ManagedSurface(*props),
            Self::ViewportSurface(props) => ElementKind::ViewportSurface(*props),
            Self::SvgIcon(props) => ElementKind::SvgIcon(props.clone()),
            Self::SvgImage(props) => ElementKind::SvgImage(props.clone()),
            Self::Spinner(props) => ElementKind::Spinner(*props),
            Self::HoverRegion(props) => ElementKind::HoverRegion(*props),
            Self::WheelRegion(props) => ElementKind::WheelRegion(props.clone()),
            Self::ScrollContentTransform(props) => {
                ElementKind::ScrollContentTransform(props.clone())
            }
            Self::Scroll(props) => ElementKind::Scroll(props.clone()),
            Self::Scrollbar(props) => ElementKind::Scrollbar(props.clone()),
        })
    }
}

pub(crate) struct PreparedFrameSubtreeDetachment {
    nodes: Vec<NodeId>,
    detached: Vec<DetachedFrameSubtreeNode>,
}

/// Exact frame-local half of one move-only detached row subtree.
pub(crate) struct DetachedFrameSubtree {
    nodes: Vec<DetachedFrameSubtreeNode>,
}

struct DetachedFrameSubtreeNode {
    original_node: NodeId,
    record: FrameElementRecord,
    children: Option<Arc<[NodeId]>>,
    accessibility_hook_stamp: Option<AccessibilityHookStamp>,
}

impl DetachedFrameSubtree {
    pub(crate) fn original_root(&self) -> NodeId {
        self.nodes
            .first()
            .expect("a detached virtual row frame subtree retains one root")
            .original_node
    }

    pub(crate) fn element(&self) -> GlobalElementId {
        self.nodes
            .first()
            .expect("a detached virtual row frame subtree retains one root")
            .record
            .element
    }

    pub(crate) fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        !self.nodes.is_empty()
            && self.nodes.iter().all(|node| {
                let DetachedFrameSubtreeNode {
                    original_node: _,
                    record,
                    children,
                    accessibility_hook_stamp,
                } = node;
                record.retained_product_is_code_free()
                    && children.as_deref().is_none_or(|children| {
                        children.iter().all(|child| {
                            let _: &NodeId = child;
                            true
                        })
                    })
                    && accessibility_hook_stamp
                        .as_ref()
                        .is_none_or(AccessibilityHookStamp::retained_product_is_code_free)
            })
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AccessibilityHookStamp {
    pub(crate) invoke: bool,
    pub(crate) set_numeric_value: bool,
    pub(crate) increment: bool,
    pub(crate) decrement: bool,
    pub(crate) set_text_selection: bool,
}

impl AccessibilityHookStamp {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            invoke,
            set_numeric_value,
            increment,
            decrement,
            set_text_selection,
        } = self;
        let _ = (
            invoke,
            set_numeric_value,
            increment,
            decrement,
            set_text_selection,
        );
        true
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub(crate) enum ElementInstance {
    Container(ContainerProps),
    Semantics(crate::element::SemanticsProps),
    SemanticFlex(crate::element::SemanticFlexProps),
    FocusScope(FocusScopeProps),
    LayoutQueryRegion(crate::element::LayoutQueryRegionProps),
    InteractivityGate(crate::element::InteractivityGateProps),
    HitTestGate(crate::element::HitTestGateProps),
    FocusTraversalGate(crate::element::FocusTraversalGateProps),
    ForegroundScope(crate::element::ForegroundScopeProps),
    Opacity(crate::element::OpacityProps),
    EffectLayer(crate::element::EffectLayerProps),
    BackdropSourceGroup(crate::element::BackdropSourceGroupProps),
    MaskLayer(crate::element::MaskLayerProps),
    CompositeGroup(crate::element::CompositeGroupProps),
    ViewCache(crate::element::ViewCacheProps),
    VisualTransform(VisualTransformProps),
    RenderTransform(crate::element::RenderTransformProps),
    FractionalRenderTransform(crate::element::FractionalRenderTransformProps),
    Anchored(crate::element::AnchoredProps),
    Pressable(PressableProps),
    PointerRegion(PointerRegionProps),
    TextInputRegion(crate::element::TextInputRegionProps),
    InternalDragRegion(crate::element::InternalDragRegionProps),
    ExternalDragRegion(crate::element::ExternalDragRegionProps),
    LayerInteractionRoot(LayerInteractionRootProps),
    RovingFlex(crate::element::RovingFlexProps),
    Stack(StackProps),
    Spacer(SpacerProps),
    Text(TextProps),
    StyledText(crate::element::StyledTextProps),
    SelectableText(crate::element::SelectableTextProps),
    TextInput(crate::element::TextInputProps),
    TextArea(crate::element::TextAreaProps),
    ResizablePanelGroup(crate::element::ResizablePanelGroupProps),
    VirtualList(crate::element::VirtualListProps),
    Flex(FlexProps),
    Grid(crate::element::GridProps),
    Image(crate::element::ImageProps),
    Canvas(crate::element::CanvasProps),
    ManagedSurface(crate::element::ManagedSurfaceProps),
    ViewportSurface(crate::element::ViewportSurfaceProps),
    SvgIcon(crate::element::SvgIconProps),
    SvgImage(crate::element::SvgImageProps),
    Spinner(SpinnerProps),
    HoverRegion(HoverRegionProps),
    WheelRegion(crate::element::WheelRegionProps),
    ScrollContentTransform(crate::element::ScrollContentTransformProps),
    Scroll(crate::element::ScrollProps),
    Scrollbar(crate::element::ScrollbarProps),
}

impl ElementInstance {
    const fn contains_legacy_model_binding(&self) -> bool {
        match self {
            Self::Anchored(props) => props.layout_out.is_some(),
            Self::TextInput(props) => props.model_id().is_some(),
            Self::TextArea(_) | Self::ResizablePanelGroup(_) => true,
            Self::Container(_)
            | Self::Semantics(_)
            | Self::SemanticFlex(_)
            | Self::FocusScope(_)
            | Self::LayoutQueryRegion(_)
            | Self::InteractivityGate(_)
            | Self::HitTestGate(_)
            | Self::FocusTraversalGate(_)
            | Self::ForegroundScope(_)
            | Self::Opacity(_)
            | Self::EffectLayer(_)
            | Self::BackdropSourceGroup(_)
            | Self::MaskLayer(_)
            | Self::CompositeGroup(_)
            | Self::ViewCache(_)
            | Self::VisualTransform(_)
            | Self::RenderTransform(_)
            | Self::FractionalRenderTransform(_)
            | Self::Pressable(_)
            | Self::PointerRegion(_)
            | Self::TextInputRegion(_)
            | Self::InternalDragRegion(_)
            | Self::ExternalDragRegion(_)
            | Self::LayerInteractionRoot(_)
            | Self::RovingFlex(_)
            | Self::Stack(_)
            | Self::Spacer(_)
            | Self::Text(_)
            | Self::StyledText(_)
            | Self::SelectableText(_)
            | Self::VirtualList(_)
            | Self::Flex(_)
            | Self::Grid(_)
            | Self::Image(_)
            | Self::Canvas(_)
            | Self::ManagedSurface(_)
            | Self::ViewportSurface(_)
            | Self::SvgIcon(_)
            | Self::SvgImage(_)
            | Self::Spinner(_)
            | Self::HoverRegion(_)
            | Self::WheelRegion(_)
            | Self::ScrollContentTransform(_)
            | Self::Scroll(_)
            | Self::Scrollbar(_) => false,
        }
    }

    const fn contains_unattributed_static_pointer(&self) -> bool {
        match self {
            Self::SvgIcon(props) => matches!(props.svg, crate::SvgSource::Static(_)),
            Self::SvgImage(props) => matches!(props.svg, crate::SvgSource::Static(_)),
            Self::Container(_)
            | Self::Semantics(_)
            | Self::SemanticFlex(_)
            | Self::FocusScope(_)
            | Self::LayoutQueryRegion(_)
            | Self::InteractivityGate(_)
            | Self::HitTestGate(_)
            | Self::FocusTraversalGate(_)
            | Self::ForegroundScope(_)
            | Self::Opacity(_)
            | Self::EffectLayer(_)
            | Self::BackdropSourceGroup(_)
            | Self::MaskLayer(_)
            | Self::CompositeGroup(_)
            | Self::ViewCache(_)
            | Self::VisualTransform(_)
            | Self::RenderTransform(_)
            | Self::FractionalRenderTransform(_)
            | Self::Anchored(_)
            | Self::Pressable(_)
            | Self::PointerRegion(_)
            | Self::TextInputRegion(_)
            | Self::InternalDragRegion(_)
            | Self::ExternalDragRegion(_)
            | Self::LayerInteractionRoot(_)
            | Self::RovingFlex(_)
            | Self::Stack(_)
            | Self::Spacer(_)
            | Self::Text(_)
            | Self::StyledText(_)
            | Self::SelectableText(_)
            | Self::TextInput(_)
            | Self::TextArea(_)
            | Self::ResizablePanelGroup(_)
            | Self::VirtualList(_)
            | Self::Flex(_)
            | Self::Grid(_)
            | Self::Image(_)
            | Self::Canvas(_)
            | Self::ManagedSurface(_)
            | Self::ViewportSurface(_)
            | Self::Spinner(_)
            | Self::HoverRegion(_)
            | Self::WheelRegion(_)
            | Self::ScrollContentTransform(_)
            | Self::Scroll(_)
            | Self::Scrollbar(_) => false,
        }
    }

    fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Container(props) => props.retained_product_is_code_free(),
            Self::Semantics(props) => props.retained_product_is_code_free(),
            Self::SemanticFlex(props) => props.retained_product_is_code_free(),
            Self::FocusScope(props) => props.retained_product_is_code_free(),
            Self::LayoutQueryRegion(props) => props.retained_product_is_code_free(),
            Self::InteractivityGate(props) => props.retained_product_is_code_free(),
            Self::HitTestGate(props) => props.retained_product_is_code_free(),
            Self::FocusTraversalGate(props) => props.retained_product_is_code_free(),
            Self::ForegroundScope(props) => props.retained_product_is_code_free(),
            Self::Opacity(props) => props.retained_product_is_code_free(),
            Self::EffectLayer(props) => props.retained_product_is_code_free(),
            Self::BackdropSourceGroup(props) => props.retained_product_is_code_free(),
            Self::MaskLayer(props) => props.retained_product_is_code_free(),
            Self::CompositeGroup(props) => props.retained_product_is_code_free(),
            Self::ViewCache(props) => props.retained_product_is_code_free(),
            Self::VisualTransform(props) => props.retained_product_is_code_free(),
            Self::RenderTransform(props) => props.retained_product_is_code_free(),
            Self::FractionalRenderTransform(props) => props.retained_product_is_code_free(),
            Self::Anchored(props) => props.retained_product_is_code_free(),
            Self::Pressable(props) => props.retained_product_is_code_free(),
            Self::PointerRegion(props) => props.retained_product_is_code_free(),
            Self::TextInputRegion(props) => props.retained_product_is_code_free(),
            Self::InternalDragRegion(props) => props.retained_product_is_code_free(),
            Self::ExternalDragRegion(props) => props.retained_product_is_code_free(),
            Self::LayerInteractionRoot(props) => props.retained_product_is_code_free(),
            Self::RovingFlex(props) => props.retained_product_is_code_free(),
            Self::Stack(props) => props.retained_product_is_code_free(),
            Self::Spacer(props) => props.retained_product_is_code_free(),
            Self::Text(props) => props.retained_product_is_code_free(),
            Self::StyledText(props) => props.retained_product_is_code_free(),
            Self::SelectableText(props) => props.retained_product_is_code_free(),
            Self::TextInput(props) => props.retained_product_is_code_free(),
            Self::TextArea(props) => props.retained_product_is_code_free(),
            Self::ResizablePanelGroup(props) => props.retained_product_is_code_free(),
            Self::VirtualList(props) => props.retained_product_is_code_free(),
            Self::Flex(props) => props.retained_product_is_code_free(),
            Self::Grid(props) => props.retained_product_is_code_free(),
            Self::Image(props) => props.retained_product_is_code_free(),
            Self::Canvas(props) => props.retained_product_is_code_free(),
            Self::ManagedSurface(props) => props.retained_product_is_code_free(),
            Self::ViewportSurface(props) => props.retained_product_is_code_free(),
            Self::SvgIcon(props) => props.retained_product_is_code_free(),
            Self::SvgImage(props) => props.retained_product_is_code_free(),
            Self::Spinner(props) => props.retained_product_is_code_free(),
            Self::HoverRegion(props) => props.retained_product_is_code_free(),
            Self::WheelRegion(props) => props.retained_product_is_code_free(),
            Self::ScrollContentTransform(props) => props.retained_product_is_code_free(),
            Self::Scroll(props) => props.retained_product_is_code_free(),
            Self::Scrollbar(props) => props.retained_product_is_code_free(),
        }
    }

    pub(crate) const fn kernel_kind(&self) -> super::KernelElementKind {
        use super::KernelElementKind;

        match self {
            Self::Container(_) => KernelElementKind::Container,
            Self::Semantics(_) => KernelElementKind::Semantics,
            Self::SemanticFlex(_) => KernelElementKind::SemanticFlex,
            Self::FocusScope(_) => KernelElementKind::FocusScope,
            Self::LayoutQueryRegion(_) => KernelElementKind::LayoutQueryRegion,
            Self::InteractivityGate(_) => KernelElementKind::InteractivityGate,
            Self::HitTestGate(_) => KernelElementKind::HitTestGate,
            Self::FocusTraversalGate(_) => KernelElementKind::FocusTraversalGate,
            Self::ForegroundScope(_) => KernelElementKind::ForegroundScope,
            Self::Opacity(_) => KernelElementKind::Opacity,
            Self::EffectLayer(_) => KernelElementKind::EffectLayer,
            Self::BackdropSourceGroup(_) => KernelElementKind::BackdropSourceGroup,
            Self::MaskLayer(_) => KernelElementKind::MaskLayer,
            Self::CompositeGroup(_) => KernelElementKind::CompositeGroup,
            Self::ViewCache(_) => KernelElementKind::ViewCache,
            Self::VisualTransform(_) => KernelElementKind::VisualTransform,
            Self::RenderTransform(_) => KernelElementKind::RenderTransform,
            Self::FractionalRenderTransform(_) => KernelElementKind::FractionalRenderTransform,
            Self::Anchored(_) => KernelElementKind::Anchored,
            Self::Pressable(_) => KernelElementKind::Pressable,
            Self::PointerRegion(_) => KernelElementKind::PointerRegion,
            Self::TextInputRegion(_) => KernelElementKind::TextInputRegion,
            Self::InternalDragRegion(_) => KernelElementKind::InternalDragRegion,
            Self::ExternalDragRegion(_) => KernelElementKind::ExternalDragRegion,
            Self::LayerInteractionRoot(_) => KernelElementKind::LayerInteractionRoot,
            Self::RovingFlex(_) => KernelElementKind::RovingFlex,
            Self::Stack(_) => KernelElementKind::Stack,
            Self::Spacer(_) => KernelElementKind::Spacer,
            Self::Text(_) => KernelElementKind::Text,
            Self::StyledText(_) => KernelElementKind::StyledText,
            Self::SelectableText(_) => KernelElementKind::SelectableText,
            Self::TextInput(_) => KernelElementKind::TextInput,
            Self::TextArea(_) => KernelElementKind::TextArea,
            Self::ResizablePanelGroup(_) => KernelElementKind::ResizablePanelGroup,
            Self::VirtualList(_) => KernelElementKind::VirtualList,
            Self::Flex(_) => KernelElementKind::Flex,
            Self::Grid(_) => KernelElementKind::Grid,
            Self::Image(_) => KernelElementKind::Image,
            Self::Canvas(_) => KernelElementKind::Canvas,
            Self::ManagedSurface(_) => KernelElementKind::ManagedSurface,
            Self::ViewportSurface(_) => KernelElementKind::ViewportSurface,
            Self::SvgIcon(_) => KernelElementKind::SvgIcon,
            Self::SvgImage(_) => KernelElementKind::SvgImage,
            Self::Spinner(_) => KernelElementKind::Spinner,
            Self::HoverRegion(_) => KernelElementKind::HoverRegion,
            Self::WheelRegion(_) => KernelElementKind::WheelRegion,
            Self::ScrollContentTransform(_) => KernelElementKind::ScrollContentTransform,
            Self::Scroll(_) => KernelElementKind::Scroll,
            Self::Scrollbar(_) => KernelElementKind::Scrollbar,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        self.kernel_kind().name()
    }

    /// Whether this exact node may receive the focus-only ordinary-publication patch.
    ///
    /// This is intentionally narrower than general programmatic focus. Text editing and
    /// selectable-text targets remain excluded until ADR 0344's caret, selection, and IME
    /// disposition patch is complete. `PressableProps::focusable` controls traversal only, so a
    /// roving-focus pressable remains an eligible programmatic target.
    pub(crate) const fn allows_focus_only_interaction_patch_target(&self) -> bool {
        match self {
            Self::Pressable(props) => props.enabled,
            Self::Semantics(props) => props.focusable && !props.disabled && !props.hidden,
            _ => false,
        }
    }

    /// Whether an ordinary-publication interaction patch may cross this ancestor.
    ///
    /// Traversal-only and event-hook gates do not block programmatic focus. The explicit
    /// presence/interactivity gate is the one declarative inert boundary that does.
    pub(crate) const fn allows_interaction_patch_descendant(&self) -> bool {
        match self {
            Self::InteractivityGate(props) => props.present && props.interactive,
            _ => true,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FrameElementRecord {
    pub element: GlobalElementId,
    pub instance: ElementInstance,
    pub inherited_foreground: Option<Color>,
    pub inherited_text_style: Option<fret_core::TextStyleRefinement>,
    pub semantics_decoration: Option<crate::element::SemanticsDecoration>,
    pub key_context: Option<Arc<str>>,
    pub layout_direction: fret_core::LayoutDirection,
}

impl FrameElementRecord {
    /// The initial stable-classifier slice deliberately does not grow with general sharing.
    fn supports_stable_frame_data(&self) -> bool {
        let Self {
            element,
            instance,
            inherited_foreground,
            inherited_text_style,
            semantics_decoration,
            key_context,
            layout_direction,
        } = self;
        let _ = (
            element,
            inherited_foreground,
            inherited_text_style,
            semantics_decoration,
            key_context,
            layout_direction,
        );
        match instance {
            ElementInstance::Container(_)
            | ElementInstance::Flex(_)
            | ElementInstance::Stack(_)
            | ElementInstance::Text(_) => true,
            ElementInstance::Pressable(props) => props.a11y.active_descendant.is_none(),
            _ => false,
        }
    }

    pub(crate) fn supports_shared_description(&self) -> bool {
        match &self.instance {
            // Container/Flex have only layout/chrome data and add no inherited scope or
            // mutable row custody. Descendants still require an entirely admitted path.
            ElementInstance::Container(_)
            | ElementInstance::Flex(_)
            | ElementInstance::Stack(_)
            | ElementInstance::Text(_) => true,
            ElementInstance::Pressable(props) => props.a11y.active_descendant.is_none(),
            _ => false,
        }
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            element,
            instance,
            inherited_foreground,
            inherited_text_style,
            semantics_decoration,
            key_context,
            layout_direction,
        } = self;
        let _ = (
            element,
            inherited_foreground,
            inherited_text_style,
            semantics_decoration,
            key_context,
            layout_direction,
        );
        instance.retained_product_is_code_free()
    }

    fn supports_virtual_row_subtree_custody(&self) -> bool {
        self.semantics_decoration.is_none()
            && matches!(
                self.instance,
                ElementInstance::Stack(_) | ElementInstance::Spacer(_)
            )
    }

    fn compatible_virtual_row_subtree_state(&self, previous: &Self) -> bool {
        let metadata_compatible = self.element == previous.element
            && self.inherited_foreground == previous.inherited_foreground
            && self.inherited_text_style == previous.inherited_text_style
            && self.semantics_decoration.is_none()
            && previous.semantics_decoration.is_none()
            && self.key_context == previous.key_context
            && self.layout_direction == previous.layout_direction;
        let instance_compatible = match (&self.instance, &previous.instance) {
            (ElementInstance::Stack(current), ElementInstance::Stack(previous)) => {
                current == previous
            }
            (ElementInstance::Spacer(current), ElementInstance::Spacer(previous)) => {
                current == previous
            }
            _ => false,
        };
        metadata_compatible && instance_compatible
    }
}

#[derive(Clone)]
pub(crate) struct LayerInteractionRootProps {
    pub layout: LayoutStyle,
    pub enabled: bool,
}

impl LayerInteractionRootProps {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self { layout, enabled } = self;
        let _ = (layout, enabled);
        true
    }
}

impl std::fmt::Debug for LayerInteractionRootProps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = f.debug_struct("LayerInteractionRootProps");
        out.field("layout", &self.layout)
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl Default for LayerInteractionRootProps {
    fn default() -> Self {
        let mut layout = LayoutStyle::default();
        layout.size.width = Length::Fill;
        layout.size.height = Length::Fill;
        Self {
            layout,
            enabled: true,
        }
    }
}

pub(crate) fn frame_element_record_for_node(
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
) -> Option<FrameRecordHandle> {
    app.global::<ElementFrame>()
        .and_then(|frame| frame.windows.get(&window))
        .and_then(|w| w.instances.pin(node))
}

pub(crate) fn with_frame_element_record_for_node<R>(
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
    f: impl FnOnce(&FrameElementRecord) -> R,
) -> Option<R> {
    app.global::<ElementFrame>()
        .and_then(|frame| frame.windows.get(&window))
        .and_then(|w| w.instances.get(node))
        .map(f)
}

pub(crate) fn accessibility_hook_stamp_for_node(
    app: &Application,
    window: AppWindowId,
    node: NodeId,
) -> AccessibilityHookStamp {
    app.global::<ElementFrame>()
        .and_then(|frame| frame.windows.get(&window))
        .and_then(|window_frame| window_frame.accessibility_hook_stamps.get(node))
        .copied()
        .unwrap_or_default()
}

pub(crate) fn inherited_text_style_for_node(
    app: &mut Application,
    window: AppWindowId,
    node: NodeId,
) -> Option<fret_core::TextStyleRefinement> {
    with_frame_element_record_for_node(app, window, node, |record| {
        record.inherited_text_style.clone()
    })
    .flatten()
}

pub(crate) fn effective_test_id_arc_for_record(record: &FrameElementRecord) -> Option<&Arc<str>> {
    let instance_test_id = match &record.instance {
        ElementInstance::Semantics(props) => props.test_id.as_ref(),
        ElementInstance::TextInput(props) => props.test_id.as_ref(),
        ElementInstance::TextArea(props) => props.test_id.as_ref(),
        ElementInstance::Pressable(props) => props.a11y.test_id.as_ref(),
        _ => None,
    };

    record
        .semantics_decoration
        .as_ref()
        .and_then(|decoration| decoration.test_id.as_ref())
        .or(instance_test_id)
}

pub(crate) fn effective_test_id_for_record(record: &FrameElementRecord) -> Option<&str> {
    effective_test_id_arc_for_record(record).map(AsRef::as_ref)
}

#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveTestIdMatch {
    pub node: NodeId,
    pub element: GlobalElementId,
    pub instance_kind: &'static str,
}

#[cfg(feature = "diagnostics")]
pub fn live_test_id_matches_for_window(
    app: &Application,
    window: AppWindowId,
    test_id: &str,
) -> Vec<LiveTestIdMatch> {
    let Some(frame) = app.global::<ElementFrame>() else {
        return Vec::new();
    };
    let Some(window_frame) = frame.windows.get(&window) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (node, record) in window_frame.instances.iter() {
        if effective_test_id_for_record(record) == Some(test_id) {
            out.push(LiveTestIdMatch {
                node,
                element: record.element,
                instance_kind: record.instance.kind_name(),
            });
        }
    }
    out
}

#[allow(dead_code)]
pub(crate) fn with_window_frame_mut<R>(
    app: &mut Application,
    window: AppWindowId,
    f: impl FnOnce(&mut WindowFrame) -> R,
) -> R {
    app.with_global_mut_untracked(ElementFrame::default, |frame, _app| {
        let window_frame = frame.windows.entry(window).or_default();
        f(window_frame)
    })
}

#[derive(Debug, Clone)]
pub(crate) struct ScrollHandleBinding {
    pub handle_key: usize,
    pub element: GlobalElementId,
    pub handle: crate::scroll::ScrollHandle,
    pub role: ScrollHandleBindingRole,
}

impl ScrollHandleBinding {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            handle_key: _,
            element: _,
            handle,
            role,
        } = self;
        handle.retained_product_is_code_free() && role.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollHandleBindingRole {
    PublicationOwnedScroll { axis: crate::element::ScrollAxis },
    ExternalScroll { axis: crate::element::ScrollAxis },
    VirtualList,
    Accessory,
}

impl ScrollHandleBindingRole {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::PublicationOwnedScroll { axis: _ }
            | Self::ExternalScroll { axis: _ }
            | Self::VirtualList
            | Self::Accessory => true,
        }
    }
}

#[derive(Default)]
pub(crate) struct ScrollHandleRegistry {
    pub(super) windows: HashMap<AppWindowId, WindowScrollHandleRegistry>,
}

pub(crate) struct WindowScrollHandleRegistry {
    pub(super) frame_id: FrameId,
    pub(super) by_handle: HashMap<usize, Vec<GlobalElementId>>,
    pub(super) handles: HashMap<usize, crate::scroll::ScrollHandle>,
    pub(super) last_revision: HashMap<usize, u64>,
    pub(super) last_offset: HashMap<usize, fret_core::Point>,
    pub(super) last_viewport: HashMap<usize, fret_core::Size>,
    pub(super) last_content: HashMap<usize, fret_core::Size>,
}

impl Default for WindowScrollHandleRegistry {
    fn default() -> Self {
        Self {
            frame_id: FrameId(0),
            by_handle: HashMap::new(),
            handles: HashMap::new(),
            last_revision: HashMap::new(),
            last_offset: HashMap::new(),
            last_viewport: HashMap::new(),
            last_content: HashMap::new(),
        }
    }
}

fn prepare_window_scroll_registry_for_frame(
    registry: &mut WindowScrollHandleRegistry,
    frame_id: FrameId,
) {
    if registry.frame_id != frame_id {
        registry.frame_id = frame_id;
        registry.by_handle.clear();
        registry.handles.clear();
    }
}

pub(crate) fn register_scroll_handle_bindings_batch(
    app: &mut Application,
    window: AppWindowId,
    frame_id: FrameId,
    bindings: impl IntoIterator<Item = ScrollHandleBinding>,
) {
    app.with_global_mut_untracked(ScrollHandleRegistry::default, |registry, _app| {
        let window_registry = registry.windows.entry(window).or_default();
        prepare_window_scroll_registry_for_frame(window_registry, frame_id);

        for binding in bindings {
            let handle_key = binding.handle_key;
            let element = binding.element;
            let handle = binding.handle;
            let bound = window_registry.by_handle.entry(handle_key).or_default();
            if !bound.contains(&element) {
                bound.push(element);
            }
            window_registry.handles.entry(handle_key).or_insert(handle);
        }
    });
}

pub(crate) fn bound_elements_for_scroll_handle(
    app: &mut Application,
    window: AppWindowId,
    handle_key: usize,
) -> Vec<GlobalElementId> {
    app.with_global_mut_untracked(ScrollHandleRegistry::default, |registry, _app| {
        registry
            .windows
            .get(&window)
            .and_then(|window_registry| window_registry.by_handle.get(&handle_key))
            .cloned()
            .unwrap_or_default()
    })
}

pub(crate) fn take_changed_scroll_handle_keys(
    app: &mut Application,
    window: AppWindowId,
) -> Vec<ScrollHandleChange> {
    app.with_global_mut_untracked(ScrollHandleRegistry::default, |registry, _app| {
        let Some(window_registry) = registry.windows.get_mut(&window) else {
            return Vec::new();
        };

        let mut changed: Vec<ScrollHandleChange> = Vec::new();
        for (&handle_key, handle) in window_registry.handles.iter() {
            let revision = handle.revision();

            // Always keep the last-seen value baselines up-to-date, even when the handle revision
            // did not change.
            //
            // The runtime can mutate scroll handles during layout passes (e.g. clamping or
            // consuming a deferred scroll-to-item request) without bumping the external revision.
            // If we only updated baselines when `revision` changed, the next "revision-only" bump
            // would appear as an offset change and get misclassified as `HitTestOnly`, which can
            // prevent the layout-driven consumption path from running.
            let offset = handle.offset();
            let viewport = handle.viewport_size();
            let content = handle.content_size();

            let prev_revision = window_registry.last_revision.get(&handle_key).copied();
            let prev_offset = window_registry.last_offset.get(&handle_key).copied();
            let prev_viewport = window_registry.last_viewport.get(&handle_key).copied();
            let prev_content = window_registry.last_content.get(&handle_key).copied();

            if prev_revision != Some(revision) {
                let offset_changed = prev_offset != Some(offset);
                let viewport_changed = prev_viewport != Some(viewport);
                let content_changed = prev_content != Some(content);

                // Classify as `Layout` when the scroll offset did not change. This includes the
                // "revision-only" bumps used by deferred scroll-to-item requests (consumed during
                // layout), as well as viewport/content updates.
                //
                // When the offset changed, treat it as `HitTestOnly` even if viewport/content also
                // changed: the runtime already recomputed layout in the frame that updated
                // viewport/content sizes, and under view-cache reuse we want to avoid triggering an
                // additional layout-driven rerender wave for steady scrolling.
                let kind = if !offset_changed {
                    ScrollHandleChangeKind::Layout
                } else {
                    ScrollHandleChangeKind::HitTestOnly
                };

                changed.push(ScrollHandleChange {
                    handle_key,
                    kind,
                    revision,
                    prev_revision,
                    offset,
                    prev_offset,
                    viewport,
                    prev_viewport,
                    content,
                    prev_content,
                    offset_changed,
                    viewport_changed,
                    content_changed,
                });
            }

            window_registry.last_revision.insert(handle_key, revision);
            window_registry.last_offset.insert(handle_key, offset);
            window_registry.last_viewport.insert(handle_key, viewport);
            window_registry.last_content.insert(handle_key, content);
        }
        changed
    })
}

pub(crate) fn peek_changed_scroll_handle_keys(
    app: &mut Application,
    window: AppWindowId,
) -> Vec<ScrollHandleChange> {
    app.with_global_mut_untracked(ScrollHandleRegistry::default, |registry, _app| {
        let Some(window_registry) = registry.windows.get(&window) else {
            return Vec::new();
        };

        let mut changed: Vec<ScrollHandleChange> = Vec::new();
        for (&handle_key, handle) in window_registry.handles.iter() {
            let revision = handle.revision();
            let offset = handle.offset();
            let viewport = handle.viewport_size();
            let content = handle.content_size();

            let prev_revision = window_registry.last_revision.get(&handle_key).copied();
            let prev_offset = window_registry.last_offset.get(&handle_key).copied();
            let prev_viewport = window_registry.last_viewport.get(&handle_key).copied();
            let prev_content = window_registry.last_content.get(&handle_key).copied();

            if prev_revision != Some(revision) {
                let offset_changed = prev_offset != Some(offset);
                let viewport_changed = prev_viewport != Some(viewport);
                let content_changed = prev_content != Some(content);

                let kind = if !offset_changed {
                    ScrollHandleChangeKind::Layout
                } else {
                    ScrollHandleChangeKind::HitTestOnly
                };

                changed.push(ScrollHandleChange {
                    handle_key,
                    kind,
                    revision,
                    prev_revision,
                    offset,
                    prev_offset,
                    viewport,
                    prev_viewport,
                    content,
                    prev_content,
                    offset_changed,
                    viewport_changed,
                    content_changed,
                });
            }
        }
        changed
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollHandleChangeKind {
    Layout,
    HitTestOnly,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScrollHandleChange {
    pub handle_key: usize,
    pub kind: ScrollHandleChangeKind,
    pub revision: u64,
    pub prev_revision: Option<u64>,
    pub offset: Point,
    pub prev_offset: Option<Point>,
    pub viewport: Size,
    pub prev_viewport: Option<Size>,
    pub content: Size,
    pub prev_content: Option<Size>,
    pub offset_changed: bool,
    pub viewport_changed: bool,
    pub content_changed: bool,
}

pub(crate) fn layout_style_for_instance(instance: &ElementInstance) -> LayoutStyle {
    match instance {
        ElementInstance::Container(p) => p.layout,
        ElementInstance::Semantics(p) => p.layout,
        ElementInstance::SemanticFlex(p) => p.flex.layout,
        ElementInstance::FocusScope(p) => p.layout,
        ElementInstance::LayoutQueryRegion(p) => p.layout,
        ElementInstance::InteractivityGate(p) => p.layout,
        ElementInstance::HitTestGate(p) => p.layout,
        ElementInstance::FocusTraversalGate(p) => p.layout,
        ElementInstance::ForegroundScope(p) => p.layout,
        ElementInstance::Opacity(p) => p.layout,
        ElementInstance::EffectLayer(p) => p.layout,
        ElementInstance::BackdropSourceGroup(p) => p.layout,
        ElementInstance::MaskLayer(p) => p.layout,
        ElementInstance::CompositeGroup(p) => p.layout,
        ElementInstance::ViewCache(p) => p.layout,
        ElementInstance::VisualTransform(p) => p.layout,
        ElementInstance::RenderTransform(p) => p.layout,
        ElementInstance::FractionalRenderTransform(p) => p.layout,
        ElementInstance::Anchored(p) => p.layout,
        ElementInstance::Pressable(p) => p.layout,
        ElementInstance::PointerRegion(p) => p.layout,
        ElementInstance::TextInputRegion(p) => p.layout,
        ElementInstance::InternalDragRegion(p) => p.layout,
        ElementInstance::ExternalDragRegion(p) => p.layout,
        ElementInstance::LayerInteractionRoot(p) => p.layout,
        ElementInstance::RovingFlex(p) => p.flex.layout,
        ElementInstance::Stack(p) => p.layout,
        ElementInstance::Spacer(p) => p.layout,
        ElementInstance::Text(p) => p.layout,
        ElementInstance::StyledText(p) => p.layout,
        ElementInstance::SelectableText(p) => p.layout,
        ElementInstance::TextInput(p) => p.layout,
        ElementInstance::TextArea(p) => p.layout,
        ElementInstance::ResizablePanelGroup(p) => p.layout,
        ElementInstance::VirtualList(p) => p.layout,
        ElementInstance::Flex(p) => p.layout,
        ElementInstance::Grid(p) => p.layout,
        ElementInstance::Image(p) => p.layout,
        ElementInstance::Canvas(p) => p.layout,
        ElementInstance::ManagedSurface(p) => p.layout,
        ElementInstance::ViewportSurface(p) => p.layout,
        ElementInstance::SvgIcon(p) => p.layout,
        ElementInstance::SvgImage(p) => p.layout,
        ElementInstance::Spinner(p) => p.layout,
        ElementInstance::HoverRegion(p) => p.layout,
        ElementInstance::WheelRegion(p) => p.layout,
        ElementInstance::ScrollContentTransform(p) => p.layout,
        ElementInstance::Scroll(p) => p.layout,
        ElementInstance::Scrollbar(p) => p.layout,
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    #[test]
    fn anchored_layout_output_is_classified_as_a_legacy_model_binding() {
        let without_output = ElementInstance::Anchored(crate::element::AnchoredProps::default());
        assert!(!without_output.contains_legacy_model_binding());
        assert!(without_output.retained_product_is_code_free());

        let mut app = crate::test_host::TestHost::new();
        let layout_out = app
            .models_mut()
            .insert(crate::overlay_placement::AnchoredPanelLayout {
                rect: Rect::default(),
                side: crate::overlay_placement::Side::Bottom,
                align: crate::overlay_placement::Align::Start,
                arrow: None,
            });
        let with_output = ElementInstance::Anchored(crate::element::AnchoredProps {
            layout_out: Some(layout_out),
            ..crate::element::AnchoredProps::default()
        });

        assert!(with_output.contains_legacy_model_binding());
        assert!(!with_output.retained_product_is_code_free());
    }

    #[test]
    fn scroll_handle_changes_classify_value_changes_as_hit_test_only() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let handle = crate::scroll::ScrollHandle::default();

        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(1),
            [ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let _ = take_changed_scroll_handle_keys(&mut app, window);

        handle.set_viewport_size(Size::new(Px(100.0), Px(200.0)));
        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(2),
            [ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let changes = take_changed_scroll_handle_keys(&mut app, window);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ScrollHandleChangeKind::Layout);

        handle.set_content_size(Size::new(Px(100.0), Px(500.0)));
        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(3),
            [ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let changes = take_changed_scroll_handle_keys(&mut app, window);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ScrollHandleChangeKind::Layout);

        handle.set_offset(Point::new(Px(0.0), Px(32.0)));
        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(4),
            [ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let changes = take_changed_scroll_handle_keys(&mut app, window);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ScrollHandleChangeKind::HitTestOnly);

        handle.bump_revision();
        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(5),
            [ScrollHandleBinding {
                handle_key: handle.binding_key(),
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let changes = take_changed_scroll_handle_keys(&mut app, window);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, ScrollHandleChangeKind::Layout);
    }

    #[test]
    fn scroll_handle_revision_only_bumps_after_internal_offset_updates_classify_as_layout() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let handle = crate::scroll::ScrollHandle::default();
        let handle_key = handle.binding_key();

        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(1),
            [ScrollHandleBinding {
                handle_key,
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let _ = take_changed_scroll_handle_keys(&mut app, window);

        // Simulate a runtime-driven update (e.g. clamping) that doesn't bump the revision.
        let rev0 = handle.revision();
        handle.set_offset_internal(fret_core::Point::new(Px(0.0), Px(42.0)));
        assert_eq!(handle.revision(), rev0);

        // Even without a revision bump, the registry should learn the updated baselines.
        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(2),
            [ScrollHandleBinding {
                handle_key,
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let _ = take_changed_scroll_handle_keys(&mut app, window);

        // Now bump the revision without changing any values (e.g. deferred scroll-to-item).
        handle.bump_revision();
        register_scroll_handle_bindings_batch(
            &mut app,
            window,
            FrameId(3),
            [ScrollHandleBinding {
                handle_key,
                element: GlobalElementId(1),
                handle: handle.clone(),
                role: ScrollHandleBindingRole::Accessory,
            }],
        );
        let changes = take_changed_scroll_handle_keys(&mut app, window);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].handle_key, handle_key);
        assert_eq!(changes[0].kind, ScrollHandleChangeKind::Layout);
    }

    #[test]
    fn scroll_handle_registry_dedupes_same_frame_duplicate_element_bindings() {
        let mut app = crate::test_host::TestHost::new();
        let window = AppWindowId::default();
        let handle = crate::scroll::ScrollHandle::default();
        let handle_key = handle.binding_key();
        let element = GlobalElementId(1);
        let binding = ScrollHandleBinding {
            handle_key,
            element,
            handle: handle.clone(),
            role: ScrollHandleBindingRole::Accessory,
        };

        register_scroll_handle_bindings_batch(&mut app, window, FrameId(1), [binding.clone()]);
        register_scroll_handle_bindings_batch(&mut app, window, FrameId(1), [binding]);

        let bound = bound_elements_for_scroll_handle(&mut app, window, handle_key);
        assert_eq!(
            bound,
            vec![element],
            "same-frame rebuilds must not accumulate duplicate element registrations for one scroll handle"
        );
    }
}
