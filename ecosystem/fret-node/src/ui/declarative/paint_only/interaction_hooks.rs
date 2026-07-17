use std::cell::RefCell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point};
use fret_ui::GlobalElementId;
use fret_ui::action::{ActionCx, FocusActionCx, KeyDownCx, PointerActionCx};

use crate::core::Graph;
use crate::io::NodeGraphViewState;
use crate::ops::GraphTransaction;
use crate::runtime::events::ConnectEnd;
use crate::runtime::store::DispatchOutcome;
use crate::ui::{NodeGraphControllerError, NodeGraphSurfaceBinding};

/// Outcome returned by a declarative node-graph interaction hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeGraphDeclarativeInteractionOutcome {
    /// Continue to the built-in declarative surface behavior.
    NotHandled,
    /// Stop propagation at the node-graph surface.
    Handled,
}

impl NodeGraphDeclarativeInteractionOutcome {
    pub fn is_handled(self) -> bool {
        matches!(self, Self::Handled)
    }
}

/// Request emitted when declarative connection policy should open an insert-node picker.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeGraphDeclarativeInsertNodePickerRequest {
    /// Connection-end event that caused the picker request.
    pub connect_end: ConnectEnd,
    /// Drop position in window/surface screen coordinates.
    pub screen_position: Point,
    /// Drop position mapped through the current node-graph viewport into canvas coordinates.
    pub canvas_position: Point,
}

/// Store-first context passed to declarative interaction hooks.
///
/// This context deliberately exposes snapshots and binding/controller commit helpers instead of a
/// mutable `Graph` or raw model store. Hooks can intercept UI input, but graph edits must still
/// flow through `NodeGraphStore` via the binding/controller path.
enum InteractionCapabilityCx<'a, 'cx> {
    Focus(&'a mut FocusActionCx<'cx>),
    Pointer(&'a mut PointerActionCx<'cx>),
}

pub struct NodeGraphDeclarativeInteractionContext<'a, 'cx> {
    cx: InteractionCapabilityCx<'a, 'cx>,
    binding: &'a NodeGraphSurfaceBinding,
}

impl<'a, 'cx> NodeGraphDeclarativeInteractionContext<'a, 'cx> {
    pub(crate) fn from_focus(
        cx: &'a mut FocusActionCx<'cx>,
        binding: &'a NodeGraphSurfaceBinding,
    ) -> Self {
        Self {
            cx: InteractionCapabilityCx::Focus(cx),
            binding,
        }
    }

    pub(crate) fn from_pointer(
        cx: &'a mut PointerActionCx<'cx>,
        binding: &'a NodeGraphSurfaceBinding,
    ) -> Self {
        Self {
            cx: InteractionCapabilityCx::Pointer(cx),
            binding,
        }
    }

    /// Returns the app-facing binding without exposing raw model-store mutation.
    pub fn binding(&self) -> &NodeGraphSurfaceBinding {
        self.binding
    }

    pub fn action_cx(&mut self) -> &mut ActionCx<'cx> {
        match &mut self.cx {
            InteractionCapabilityCx::Focus(cx) => cx.as_action(),
            InteractionCapabilityCx::Pointer(cx) => cx.as_action(),
        }
    }

    pub fn window(&self) -> AppWindowId {
        match &self.cx {
            InteractionCapabilityCx::Focus(cx) => cx.window(),
            InteractionCapabilityCx::Pointer(cx) => cx.window(),
        }
    }

    pub fn surface_target(&self) -> GlobalElementId {
        match &self.cx {
            InteractionCapabilityCx::Focus(cx) => cx.target(),
            InteractionCapabilityCx::Pointer(cx) => cx.target(),
        }
    }

    pub fn graph_snapshot(&mut self) -> Option<Graph> {
        let store = self.binding.store_model();
        self.action_cx()
            .read_model(&store, |store| store.graph().clone())
    }

    pub fn view_state_snapshot(&mut self) -> Option<NodeGraphViewState> {
        let store = self.binding.store_model();
        self.action_cx()
            .read_model(&store, |store| store.view_state().clone())
    }

    pub fn dispatch_transaction(
        &mut self,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        let binding = self.binding;
        binding.dispatch_transaction_action_cx(self.action_cx(), tx)
    }

    pub fn replace_view_state(
        &mut self,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        let binding = self.binding;
        binding.replace_view_state_action_cx(self.action_cx(), view_state)
    }

    pub fn request_focus_to_surface(&mut self) {
        let target = self.surface_target();
        match &mut self.cx {
            InteractionCapabilityCx::Focus(cx) => cx.request_focus(target),
            InteractionCapabilityCx::Pointer(cx) => cx.request_focus(target),
        }
    }

    pub fn request_redraw(&mut self) {
        match &mut self.cx {
            InteractionCapabilityCx::Focus(cx) => cx.request_redraw(),
            InteractionCapabilityCx::Pointer(cx) => cx.request_redraw(),
        }
    }

    pub fn notify(&mut self) {
        match &mut self.cx {
            InteractionCapabilityCx::Focus(cx) => cx.notify(),
            InteractionCapabilityCx::Pointer(cx) => cx.notify(),
        }
    }
}

/// Declarative surface interaction hook.
///
/// Hooks are policy seams over the default declarative surface. Graph edits must still flow through
/// the store-first context instead of raw model mutation.
pub trait NodeGraphDeclarativeInteractionHook: 'static {
    fn handle_key_down(
        &mut self,
        _ctx: &mut NodeGraphDeclarativeInteractionContext<'_, '_>,
        _key: KeyDownCx,
    ) -> NodeGraphDeclarativeInteractionOutcome {
        NodeGraphDeclarativeInteractionOutcome::NotHandled
    }

    fn handle_insert_node_picker_request(
        &mut self,
        _ctx: &mut NodeGraphDeclarativeInteractionContext<'_, '_>,
        _request: NodeGraphDeclarativeInsertNodePickerRequest,
    ) -> NodeGraphDeclarativeInteractionOutcome {
        NodeGraphDeclarativeInteractionOutcome::NotHandled
    }
}

pub type NodeGraphDeclarativeInteractionHookRef =
    Rc<RefCell<dyn NodeGraphDeclarativeInteractionHook>>;
