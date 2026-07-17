use super::*;

impl NodeGraphSurfaceBinding {
    /// Reads the current viewport from the authoritative store-backed controller.
    pub fn viewport(&self, host: &fret_runtime::Application) -> (CanvasPoint, f32) {
        self.controller().viewport(host)
    }

    /// Projects a screen-space point into canvas space using the authoritative store viewport.
    pub fn screen_to_canvas(
        &self,
        host: &fret_runtime::Application,
        bounds: Rect,
        screen: Point,
    ) -> Option<CanvasPoint> {
        self.controller().screen_to_canvas(host, bounds, screen)
    }

    /// Projects a canvas-space point into screen space using the authoritative store viewport.
    pub fn canvas_to_screen(
        &self,
        host: &fret_runtime::Application,
        bounds: Rect,
        canvas: CanvasPoint,
    ) -> Option<Point> {
        self.controller().canvas_to_screen(host, bounds, canvas)
    }

    /// Clones the current graph snapshot from the authoritative store.
    pub fn graph_snapshot(&self, host: &fret_runtime::Application) -> Option<Graph> {
        self.controller().graph_snapshot(host)
    }

    /// Clones the current view-state snapshot from the authoritative store.
    pub fn view_state_snapshot(
        &self,
        host: &fret_runtime::Application,
    ) -> Option<NodeGraphViewState> {
        self.controller().view_state_snapshot(host)
    }

    /// Returns the outgoing neighbor node ids for the given node.
    pub fn outgoers(&self, host: &fret_runtime::Application, node: NodeId) -> Vec<NodeId> {
        self.controller().outgoers(host, node)
    }

    /// Returns the incoming neighbor node ids for the given node.
    pub fn incomers(&self, host: &fret_runtime::Application, node: NodeId) -> Vec<NodeId> {
        self.controller().incomers(host, node)
    }

    /// Returns the edge ids incident to the given node.
    pub fn connected_edges(&self, host: &fret_runtime::Application, node: NodeId) -> Vec<EdgeId> {
        self.controller().connected_edges(host, node)
    }

    /// Returns handle-level connections for the given node-side/port query.
    pub fn port_connections(
        &self,
        host: &fret_runtime::Application,
        query: NodeGraphPortConnectionsQuery,
    ) -> Vec<HandleConnection> {
        self.controller().port_connections(host, query)
    }

    /// Returns node-level connections for the given query.
    pub fn node_connections(
        &self,
        host: &fret_runtime::Application,
        query: NodeGraphNodeConnectionsQuery,
    ) -> Vec<HandleConnection> {
        self.controller().node_connections(host, query)
    }

    /// Returns whether the bound store currently has undo history.
    pub fn can_undo(&self, host: &fret_runtime::Application) -> bool {
        self.controller().can_undo(host)
    }

    /// Returns whether the bound store currently has redo history.
    pub fn can_redo(&self, host: &fret_runtime::Application) -> bool {
        self.controller().can_redo(host)
    }
}
