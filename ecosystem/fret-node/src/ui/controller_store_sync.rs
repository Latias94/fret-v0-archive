use super::*;
use crate::io::NodeGraphEditorConfig;

impl NodeGraphController {
    pub fn dispatch_transaction(
        &self,
        host: &mut fret_runtime::Application,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        self.dispatch_transaction_in_models(host.models_mut(), tx)
    }

    pub fn dispatch_transaction_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        self.dispatch_transaction_in_action_cx(cx, tx)
    }

    pub fn submit_transaction(
        &self,
        host: &mut fret_runtime::Application,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.submit_transaction_in_models(host.models_mut(), tx)
    }

    pub fn submit_transaction_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.dispatch_transaction_in_action_cx(cx, tx).map(|_| ())
    }

    pub fn submit_transaction_and_sync_models(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.submit_transaction_in_models(host.models_mut(), tx)?;
        let _ = self.sync_models_from_store_in_models(host.models_mut(), graph, view_state);
        Ok(())
    }

    pub fn submit_transaction_and_sync_graph_model(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.submit_transaction_in_models(host.models_mut(), tx)?;
        let _ = self.sync_graph_model_from_store_in_models(host.models_mut(), graph);
        Ok(())
    }

    pub fn sync_models_from_store(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        self.sync_models_from_store_in_models(host.models_mut(), graph, view_state)
    }

    pub fn sync_models_from_store_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        self.sync_models_from_store_in_action_cx(cx, graph, view_state)
    }

    pub fn sync_editor_config_model_from_store(
        &self,
        host: &mut fret_runtime::Application,
        editor_config: &Model<NodeGraphEditorConfig>,
    ) -> bool {
        self.sync_editor_config_model_from_store_in_models(host.models_mut(), editor_config)
    }

    pub fn sync_editor_config_model_from_store_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        editor_config: &Model<NodeGraphEditorConfig>,
    ) -> bool {
        self.sync_editor_config_model_from_store_in_action_cx(cx, editor_config)
    }

    pub fn dispatch_transaction_and_sync_models(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        let outcome = self.dispatch_transaction_in_models(host.models_mut(), tx)?;
        let _ = self.sync_models_from_store_in_models(host.models_mut(), graph, view_state);
        Ok(outcome)
    }

    pub fn dispatch_transaction_and_sync_models_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        let outcome = self.dispatch_transaction_in_action_cx(cx, tx)?;
        let _ = self.sync_models_from_store_in_action_cx(cx, graph, view_state);
        Ok(outcome)
    }

    pub fn undo(
        &self,
        host: &mut fret_runtime::Application,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        self.undo_in_models(host.models_mut())
    }

    pub fn undo_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        self.undo_in_action_cx(cx)
    }

    pub fn undo_and_sync_models(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.undo_in_models(host.models_mut())?;
        if outcome.is_some() {
            let _ = self.sync_models_from_store_in_models(host.models_mut(), graph, view_state);
        }
        Ok(outcome)
    }

    pub fn undo_and_sync_models_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.undo_in_action_cx(cx)?;
        if outcome.is_some() {
            let _ = self.sync_models_from_store_in_action_cx(cx, graph, view_state);
        }
        Ok(outcome)
    }

    pub fn redo(
        &self,
        host: &mut fret_runtime::Application,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        self.redo_in_models(host.models_mut())
    }

    pub fn redo_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        self.redo_in_action_cx(cx)
    }

    pub fn redo_and_sync_models(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.redo_in_models(host.models_mut())?;
        if outcome.is_some() {
            let _ = self.sync_models_from_store_in_models(host.models_mut(), graph, view_state);
        }
        Ok(outcome)
    }

    pub fn redo_and_sync_models_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        let outcome = self.redo_in_action_cx(cx)?;
        if outcome.is_some() {
            let _ = self.sync_models_from_store_in_action_cx(cx, graph, view_state);
        }
        Ok(outcome)
    }

    pub fn replace_graph(
        &self,
        host: &mut fret_runtime::Application,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_graph_in_models(host.models_mut(), graph)
    }

    pub fn replace_graph_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_graph_in_action_cx(cx, graph)
    }

    pub fn replace_document(
        &self,
        host: &mut fret_runtime::Application,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_in_models(host.models_mut(), graph, view_state)
    }

    pub fn replace_document_with_editor_config(
        &self,
        host: &mut fret_runtime::Application,
        graph: Graph,
        view_state: NodeGraphViewState,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_with_editor_config_in_models(
            host.models_mut(),
            graph,
            view_state,
            editor_config,
        )
    }

    pub fn replace_document_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_with_editor_config_in_action_cx(
            cx,
            graph,
            view_state,
            NodeGraphEditorConfig::default(),
        )
    }

    pub fn replace_document_with_editor_config_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: Graph,
        view_state: NodeGraphViewState,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_with_editor_config_in_action_cx(cx, graph, view_state, editor_config)
    }

    pub fn replace_graph_and_sync_models(
        &self,
        host: &mut fret_runtime::Application,
        graph_model: &Model<Graph>,
        view_state_model: &Model<NodeGraphViewState>,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_graph_in_models(host.models_mut(), graph)?;
        let _ =
            self.sync_models_from_store_in_models(host.models_mut(), graph_model, view_state_model);
        Ok(())
    }

    pub fn replace_graph_and_sync_models_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph_model: &Model<Graph>,
        view_state_model: &Model<NodeGraphViewState>,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_graph_in_action_cx(cx, graph)?;
        let _ = self.sync_models_from_store_in_action_cx(cx, graph_model, view_state_model);
        Ok(())
    }

    pub fn replace_document_and_sync_models(
        &self,
        host: &mut fret_runtime::Application,
        graph_model: &Model<Graph>,
        view_state_model: &Model<NodeGraphViewState>,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_in_models(host.models_mut(), graph, view_state)?;
        let _ =
            self.sync_models_from_store_in_models(host.models_mut(), graph_model, view_state_model);
        Ok(())
    }

    pub fn replace_document_and_sync_models_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph_model: &Model<Graph>,
        view_state_model: &Model<NodeGraphViewState>,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_with_editor_config_in_action_cx(
            cx,
            graph,
            view_state,
            NodeGraphEditorConfig::default(),
        )?;
        let _ = self.sync_models_from_store_in_action_cx(cx, graph_model, view_state_model);
        Ok(())
    }

    pub fn replace_view_state(
        &self,
        host: &mut fret_runtime::Application,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_view_state_in_models(host.models_mut(), view_state)
    }

    pub fn replace_editor_config(
        &self,
        host: &mut fret_runtime::Application,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_editor_config_in_models(host.models_mut(), editor_config)
    }

    pub fn replace_view_state_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_view_state_in_action_cx(cx, view_state)
    }

    pub fn replace_editor_config_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_editor_config_in_action_cx(cx, editor_config)
    }

    pub fn sync_view_state_model_from_store(
        &self,
        host: &mut fret_runtime::Application,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        self.sync_view_state_model_from_store_in_models(host.models_mut(), view_state)
    }

    pub fn sync_view_state_model_from_store_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        self.sync_view_state_model_from_store_in_action_cx(cx, view_state)
    }

    pub fn sync_graph_model_from_store(
        &self,
        host: &mut fret_runtime::Application,
        graph: &Model<Graph>,
    ) -> bool {
        self.sync_graph_model_from_store_in_models(host.models_mut(), graph)
    }

    pub fn sync_graph_model_from_store_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
    ) -> bool {
        self.sync_graph_model_from_store_in_action_cx(cx, graph)
    }

    pub fn replace_view_state_and_sync_model(
        &self,
        host: &mut fret_runtime::Application,
        view_state_model: &Model<NodeGraphViewState>,
        next_view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_view_state_in_models(host.models_mut(), next_view_state)?;
        let _ =
            self.sync_view_state_model_from_store_in_models(host.models_mut(), view_state_model);
        Ok(())
    }

    pub fn replace_editor_config_and_sync_model(
        &self,
        host: &mut fret_runtime::Application,
        editor_config_model: &Model<NodeGraphEditorConfig>,
        next_editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_editor_config_in_models(host.models_mut(), next_editor_config)?;
        let _ = self
            .sync_editor_config_model_from_store_in_models(host.models_mut(), editor_config_model);
        Ok(())
    }

    pub fn replace_view_state_and_sync_model_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        view_state_model: &Model<NodeGraphViewState>,
        next_view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_view_state_in_action_cx(cx, next_view_state)?;
        let _ = self.sync_view_state_model_from_store_in_action_cx(cx, view_state_model);
        Ok(())
    }

    pub fn replace_editor_config_and_sync_model_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        editor_config_model: &Model<NodeGraphEditorConfig>,
        next_editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_editor_config_in_action_cx(cx, next_editor_config)?;
        let _ = self.sync_editor_config_model_from_store_in_action_cx(cx, editor_config_model);
        Ok(())
    }

    pub fn set_selection(
        &self,
        host: &mut fret_runtime::Application,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<crate::core::GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        self.set_selection_in_models(host.models_mut(), nodes, edges, groups)
    }

    pub fn set_selection_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<crate::core::GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        self.set_selection_in_action_cx(cx, nodes, edges, groups)
    }

    pub fn set_selection_and_sync_view_model(
        &self,
        host: &mut fret_runtime::Application,
        view_state_model: &Model<NodeGraphViewState>,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<crate::core::GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        self.set_selection_in_models(host.models_mut(), nodes, edges, groups)?;
        let _ =
            self.sync_view_state_model_from_store_in_models(host.models_mut(), view_state_model);
        Ok(())
    }

    pub fn set_selection_and_sync_view_model_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        view_state_model: &Model<NodeGraphViewState>,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<crate::core::GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        self.set_selection_in_action_cx(cx, nodes, edges, groups)?;
        let _ = self.sync_view_state_model_from_store_in_action_cx(cx, view_state_model);
        Ok(())
    }

    fn dispatch_transaction_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        match cx.update_model(&self.store, |store| store.dispatch_transaction(tx)) {
            Some(Ok(outcome)) => Ok(outcome),
            Some(Err(err)) => Err(NodeGraphControllerError::Dispatch(err)),
            None => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn undo_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        match cx.update_model(&self.store, NodeGraphStore::undo) {
            Some(Ok(outcome)) => Ok(outcome),
            Some(Err(err)) => Err(NodeGraphControllerError::Dispatch(err)),
            None => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn redo_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        match cx.update_model(&self.store, NodeGraphStore::redo) {
            Some(Ok(outcome)) => Ok(outcome),
            Some(Err(err)) => Err(NodeGraphControllerError::Dispatch(err)),
            None => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn sync_graph_model_from_store_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
    ) -> bool {
        let Some(next_graph) = cx.read_model(&self.store, |store| store.graph().clone()) else {
            return false;
        };
        cx.update_model(graph, |graph_model| *graph_model = next_graph)
            .is_some()
    }

    fn sync_models_from_store_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        let Some((next_view_state, next_graph)) = cx.read_model(&self.store, |store| {
            (store.view_state().clone(), store.graph().clone())
        }) else {
            return false;
        };
        let graph_synced = cx
            .update_model(graph, |graph_model| *graph_model = next_graph)
            .is_some();
        let view_synced = cx
            .update_model(view_state, |state| *state = next_view_state)
            .is_some();
        graph_synced && view_synced
    }

    fn sync_editor_config_model_from_store_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        editor_config: &Model<NodeGraphEditorConfig>,
    ) -> bool {
        let Some(next_editor_config) = cx.read_model(&self.store, NodeGraphStore::editor_config)
        else {
            return false;
        };
        cx.update_model(editor_config, |state| *state = next_editor_config)
            .is_some()
    }

    fn sync_view_state_model_from_store_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        let Some(next_view_state) = cx.read_model(&self.store, |store| store.view_state().clone())
        else {
            return false;
        };
        cx.update_model(view_state, |state| *state = next_view_state)
            .is_some()
    }

    fn replace_graph_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        cx.update_model(&self.store, |store| store.replace_graph(graph))
            .ok_or(NodeGraphControllerError::StoreUnavailable)
    }

    fn replace_document_with_editor_config_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        graph: Graph,
        view_state: NodeGraphViewState,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        cx.update_model(&self.store, |store| {
            store.replace_document(graph, view_state, editor_config)
        })
        .ok_or(NodeGraphControllerError::StoreUnavailable)
    }

    fn replace_view_state_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        cx.update_model(&self.store, |store| store.replace_view_state(view_state))
            .ok_or(NodeGraphControllerError::StoreUnavailable)
    }

    fn replace_editor_config_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        cx.update_model(&self.store, |store| {
            store.replace_editor_config(editor_config)
        })
        .ok_or(NodeGraphControllerError::StoreUnavailable)
    }

    fn set_selection_in_action_cx(
        &self,
        cx: &mut ActionCx<'_>,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<crate::core::GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        cx.update_model(&self.store, |store| {
            store.set_selection(nodes, edges, groups)
        })
        .ok_or(NodeGraphControllerError::StoreUnavailable)
    }

    fn submit_transaction_in_models(
        &self,
        models: &mut ModelStore,
        tx: &GraphTransaction,
    ) -> Result<(), NodeGraphControllerError> {
        self.dispatch_transaction_in_models(models, tx).map(|_| ())
    }

    pub(super) fn dispatch_transaction_in_models(
        &self,
        models: &mut ModelStore,
        tx: &GraphTransaction,
    ) -> Result<DispatchOutcome, NodeGraphControllerError> {
        match models.update(&self.store, |store| store.dispatch_transaction(tx)) {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(err)) => Err(NodeGraphControllerError::Dispatch(err)),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn undo_in_models(
        &self,
        models: &mut ModelStore,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        match models.update(&self.store, NodeGraphStore::undo) {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(err)) => Err(NodeGraphControllerError::Dispatch(err)),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn redo_in_models(
        &self,
        models: &mut ModelStore,
    ) -> Result<Option<DispatchOutcome>, NodeGraphControllerError> {
        match models.update(&self.store, NodeGraphStore::redo) {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(err)) => Err(NodeGraphControllerError::Dispatch(err)),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn sync_graph_model_from_store_in_models(
        &self,
        models: &mut ModelStore,
        graph: &Model<Graph>,
    ) -> bool {
        let Ok(next_graph) = models.read(&self.store, |store| store.graph().clone()) else {
            return false;
        };

        models
            .update(graph, |graph_model| {
                *graph_model = next_graph;
            })
            .is_ok()
    }

    fn sync_models_from_store_in_models(
        &self,
        models: &mut ModelStore,
        graph: &Model<Graph>,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        let Ok((next_view_state, next_graph)) = models.read(&self.store, |store| {
            (store.view_state().clone(), store.graph().clone())
        }) else {
            return false;
        };

        let graph_synced = models
            .update(graph, |graph| {
                *graph = next_graph;
            })
            .is_ok();
        let view_synced = models
            .update(view_state, |state| {
                *state = next_view_state;
            })
            .is_ok();
        graph_synced && view_synced
    }

    fn sync_editor_config_model_from_store_in_models(
        &self,
        models: &mut ModelStore,
        editor_config: &Model<NodeGraphEditorConfig>,
    ) -> bool {
        let Ok(next_editor_config) = models.read(&self.store, NodeGraphStore::editor_config) else {
            return false;
        };

        models
            .update(editor_config, |state| {
                *state = next_editor_config;
            })
            .is_ok()
    }

    fn sync_view_state_model_from_store_in_models(
        &self,
        models: &mut ModelStore,
        view_state: &Model<NodeGraphViewState>,
    ) -> bool {
        let Ok(next_view_state) = models.read(&self.store, |store| store.view_state().clone())
        else {
            return false;
        };

        models
            .update(view_state, |state| {
                *state = next_view_state;
            })
            .is_ok()
    }

    fn replace_graph_in_models(
        &self,
        models: &mut ModelStore,
        graph: Graph,
    ) -> Result<(), NodeGraphControllerError> {
        match models.update(&self.store, |store| store.replace_graph(graph)) {
            Ok(()) => Ok(()),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn replace_document_in_models(
        &self,
        models: &mut ModelStore,
        graph: Graph,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        self.replace_document_with_editor_config_in_models(
            models,
            graph,
            view_state,
            NodeGraphEditorConfig::default(),
        )
    }

    fn replace_document_with_editor_config_in_models(
        &self,
        models: &mut ModelStore,
        graph: Graph,
        view_state: NodeGraphViewState,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        match models.update(&self.store, |store| {
            store.replace_document(graph, view_state, editor_config)
        }) {
            Ok(()) => Ok(()),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn replace_view_state_in_models(
        &self,
        models: &mut ModelStore,
        view_state: NodeGraphViewState,
    ) -> Result<(), NodeGraphControllerError> {
        match models.update(&self.store, |store| store.replace_view_state(view_state)) {
            Ok(()) => Ok(()),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn replace_editor_config_in_models(
        &self,
        models: &mut ModelStore,
        editor_config: NodeGraphEditorConfig,
    ) -> Result<(), NodeGraphControllerError> {
        match models.update(&self.store, |store| {
            store.replace_editor_config(editor_config)
        }) {
            Ok(()) => Ok(()),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }

    fn set_selection_in_models(
        &self,
        models: &mut ModelStore,
        nodes: Vec<NodeId>,
        edges: Vec<EdgeId>,
        groups: Vec<crate::core::GroupId>,
    ) -> Result<(), NodeGraphControllerError> {
        match models.update(&self.store, |store| {
            store.set_selection(nodes, edges, groups)
        }) {
            Ok(()) => Ok(()),
            Err(_) => Err(NodeGraphControllerError::StoreUnavailable),
        }
    }
}
