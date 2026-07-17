use super::*;
impl NodeGraphSurfaceBinding {
    /// Re-syncs the store-derived projection models from the authoritative store.
    pub fn sync_from_store(&self, host: &mut fret_runtime::Application) -> bool {
        let controller = self.controller();
        let graph_view_synced = controller.sync_models_from_store(
            host,
            &self.projections.graph,
            &self.projections.view_state,
        );
        let config_synced =
            controller.sync_editor_config_model_from_store(host, &self.projections.editor_config);
        graph_view_synced && config_synced
    }

    /// Re-syncs the store-derived projection models from the authoritative store.
    pub fn sync_from_store_action_cx(&self, host: &mut ActionCx<'_>) -> bool {
        let controller = self.controller();
        let graph_view_synced = controller.sync_models_from_store_action_cx(
            host,
            &self.projections.graph,
            &self.projections.view_state,
        );
        let config_synced = controller
            .sync_editor_config_model_from_store_action_cx(host, &self.projections.editor_config);
        graph_view_synced && config_synced
    }

    /// Dispatches a transaction and keeps store-derived projection models in sync.
    pub fn dispatch_transaction(
        &self,
        host: &mut fret_runtime::Application,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        let outcome = self.controller().dispatch_transaction(host, tx)?;
        let _ = self.sync_from_store(host);
        Ok(outcome)
    }

    /// Dispatches a transaction from an object-safe action hook and keeps store-derived projection
    /// models in sync.
    pub fn dispatch_transaction_action_cx(
        &self,
        host: &mut ActionCx<'_>,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        let outcome = self.controller().dispatch_transaction_action_cx(host, tx)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(outcome)
    }

    /// Submits a transaction and keeps store-derived projection models in sync.
    pub fn submit_transaction(
        &self,
        host: &mut fret_runtime::Application,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller().submit_transaction(host, tx)?;
        let _ = self.sync_from_store(host);
        Ok(())
    }

    /// Submits a transaction from an object-safe action hook and keeps store-derived projection
    /// models in sync.
    pub fn submit_transaction_action_cx(
        &self,
        host: &mut ActionCx<'_>,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller().submit_transaction_action_cx(host, tx)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(())
    }

    /// Replaces the authoritative graph and keeps store-derived projection models in sync.
    pub fn replace_graph(
        &self,
        host: &mut fret_runtime::Application,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller().replace_graph(host, graph)?;
        let _ = self.sync_from_store(host);
        Ok(())
    }

    /// Replaces the authoritative graph from an object-safe action hook and keeps the external
    /// projection models in sync.
    pub fn replace_graph_action_cx(
        &self,
        host: &mut ActionCx<'_>,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller().replace_graph_action_cx(host, graph)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(())
    }

    /// Replaces the entire document snapshot (graph + view state), clears history, and keeps
    /// store-derived projection models in sync.
    pub fn replace_document(
        &self,
        host: &mut fret_runtime::Application,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        let editor_config = self
            .projections
            .editor_config
            .read_ref(host, |config| config.clone())
            .expect("binding editor-config model must stay readable");
        self.controller().replace_document_with_editor_config(
            host,
            graph,
            view_state,
            editor_config,
        )?;
        let _ = self.sync_from_store(host);
        Ok(())
    }

    /// Replaces the entire document snapshot from an object-safe action hook, clears history, and
    /// keeps store-derived projection models in sync.
    pub fn replace_document_action_cx(
        &self,
        host: &mut ActionCx<'_>,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        let editor_config = host
            .read_model(&self.projections.editor_config, Clone::clone)
            .expect("binding editor-config model must stay readable");
        self.controller()
            .replace_document_with_editor_config_action_cx(
                host,
                graph,
                view_state,
                editor_config,
            )?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(())
    }

    /// Replaces the authoritative view state and keeps the view projection model in sync.
    pub fn replace_view_state(
        &self,
        host: &mut fret_runtime::Application,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller().replace_view_state(host, view_state)?;
        let _ = self.sync_from_store(host);
        Ok(())
    }

    /// Replaces the authoritative view state from an object-safe action hook and keeps the
    /// view projection model in sync.
    pub fn replace_view_state_action_cx(
        &self,
        host: &mut ActionCx<'_>,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller()
            .replace_view_state_action_cx(host, view_state)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(())
    }

    /// Replaces the authoritative selection and keeps the view projection model in sync.
    pub fn set_selection(
        &self,
        host: &mut fret_runtime::Application,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller()
            .set_selection(host, nodes, edges, groups)?;
        let _ = self.sync_from_store(host);
        Ok(())
    }

    /// Replaces the authoritative selection from an object-safe action hook and keeps the view
    /// projection model in sync.
    pub fn set_selection_action_cx(
        &self,
        host: &mut ActionCx<'_>,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        self.controller()
            .set_selection_action_cx(host, nodes, edges, groups)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(())
    }

    /// Undoes the last committed transaction and keeps store-derived projection models in sync.
    pub fn undo(
        &self,
        host: &mut fret_runtime::Application,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.controller().undo(host)?;
        if outcome.is_some() {
            let _ = self.sync_from_store(host);
        }
        Ok(outcome)
    }

    /// Undoes the last committed transaction from an object-safe action hook and keeps the external
    /// projection models in sync.
    pub fn undo_action_cx(
        &self,
        host: &mut ActionCx<'_>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.controller().undo_action_cx(host)?;
        if outcome.is_some() {
            let _ = self.sync_from_store_action_cx(host);
        }
        Ok(outcome)
    }

    /// Redoes the last undone transaction and keeps store-derived projection models in sync.
    pub fn redo(
        &self,
        host: &mut fret_runtime::Application,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.controller().redo(host)?;
        if outcome.is_some() {
            let _ = self.sync_from_store(host);
        }
        Ok(outcome)
    }

    /// Redoes the last undone transaction from an object-safe action hook and keeps the external
    /// projection models in sync.
    pub fn redo_action_cx(
        &self,
        host: &mut ActionCx<'_>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.controller().redo_action_cx(host)?;
        if outcome.is_some() {
            let _ = self.sync_from_store_action_cx(host);
        }
        Ok(outcome)
    }

    /// Applies a non-structural node update and keeps store-derived projection models in sync.
    pub fn update_node<F>(
        &self,
        host: &mut fret_runtime::Application,
        node_id: NodeId,
        update: F,
    ) -> Result<DispatchOutcome, NodeGraphControllerError>
    where
        F: FnOnce(&mut NodeGraphNodeUpdate),
    {
        let outcome = self.controller().update_node(host, node_id, update)?;
        let _ = self.sync_from_store(host);
        Ok(outcome)
    }

    /// Applies a non-structural node update from an object-safe action hook and keeps the external
    /// projection models in sync.
    pub fn update_node_action_cx<F>(
        &self,
        host: &mut ActionCx<'_>,
        node_id: NodeId,
        update: F,
    ) -> Result<DispatchOutcome, NodeGraphControllerError>
    where
        F: FnOnce(&mut NodeGraphNodeUpdate),
    {
        let outcome = self
            .controller()
            .update_node_action_cx(host, node_id, update)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(outcome)
    }

    /// Applies an edge update and keeps store-derived projection models in sync.
    pub fn update_edge<F>(
        &self,
        host: &mut fret_runtime::Application,
        edge_id: EdgeId,
        update: F,
    ) -> Result<DispatchOutcome, NodeGraphControllerError>
    where
        F: FnOnce(&mut NodeGraphEdgeUpdate),
    {
        let outcome = self.controller().update_edge(host, edge_id, update)?;
        let _ = self.sync_from_store(host);
        Ok(outcome)
    }

    /// Applies an edge update from an object-safe action hook and keeps store-derived projection
    /// models in sync.
    pub fn update_edge_action_cx<F>(
        &self,
        host: &mut ActionCx<'_>,
        edge_id: EdgeId,
        update: F,
    ) -> Result<DispatchOutcome, NodeGraphControllerError>
    where
        F: FnOnce(&mut NodeGraphEdgeUpdate),
    {
        let outcome = self
            .controller()
            .update_edge_action_cx(host, edge_id, update)?;
        let _ = self.sync_from_store_action_cx(host);
        Ok(outcome)
    }
}
