use super::*;
use crate::ops::{GraphOp, normalize_transaction};

pub(super) fn build_node_drag_transaction(
    graph: &Graph,
    nodes: &[crate::core::NodeId],
    dx: f32,
    dy: f32,
) -> GraphTransaction {
    let mut tx = GraphTransaction::new();
    for id in nodes.iter().copied() {
        let Some(node) = graph.nodes.get(&id) else {
            continue;
        };
        let from = node.pos;
        let to = crate::core::CanvasPoint {
            x: from.x + dx,
            y: from.y + dy,
        };
        if from != to {
            tx.push(GraphOp::SetNodePos { id, from, to });
        }
    }

    let tx = normalize_transaction(tx);
    if tx.is_empty() {
        return tx;
    }

    let label = if tx.ops.len() == 1 {
        "Move Node"
    } else {
        "Move Nodes"
    };
    tx.with_label(label)
}

pub(super) fn commit_graph_transaction(
    host: &mut fret_ui::action::ActionCx<'_>,
    binding: &NodeGraphSurfaceBinding,
    tx: &GraphTransaction,
) -> bool {
    if tx.is_empty() {
        return true;
    }

    binding.dispatch_transaction_action_cx(host, tx).is_ok()
}

pub(super) fn commit_node_drag_transaction(
    host: &mut fret_ui::action::ActionCx<'_>,
    binding: &NodeGraphSurfaceBinding,
    tx: &GraphTransaction,
) -> bool {
    commit_graph_transaction(host, binding, tx)
}

pub(super) fn authoritative_graph_snapshot_action_cx(
    host: &mut fret_ui::action::ActionCx<'_>,
    binding: &NodeGraphSurfaceBinding,
) -> Option<Graph> {
    let store = binding.store_model();
    host.read_model(&store, |store| store.graph().clone())
}

pub(super) fn update_view_state_action_cx(
    host: &mut fret_ui::action::ActionCx<'_>,
    binding: &NodeGraphSurfaceBinding,
    f: impl FnOnce(&mut NodeGraphViewState),
) -> bool {
    let store = binding.store_model();
    if host
        .update_model(&store, move |store| store.update_view_state(f))
        .is_none()
    {
        return false;
    }
    let _ = binding.sync_from_store_action_cx(host);
    true
}

pub(super) fn update_view_state_application(
    host: &mut fret_runtime::Application,
    binding: &NodeGraphSurfaceBinding,
    f: impl FnOnce(&mut NodeGraphViewState),
) -> bool {
    let store = binding.store_model();
    if host
        .models_mut()
        .update(&store, move |store| store.update_view_state(f))
        .is_err()
    {
        return false;
    }
    let _ = binding.sync_from_store(host);
    true
}

pub(super) fn update_editor_config_action_cx(
    host: &mut fret_ui::action::ActionCx<'_>,
    binding: &NodeGraphSurfaceBinding,
    f: impl FnOnce(&mut crate::io::NodeGraphEditorConfig),
) -> bool {
    let store = binding.store_model();
    if host
        .update_model(&store, move |store| store.update_editor_config(f))
        .is_none()
    {
        return false;
    }
    let _ = binding.sync_from_store_action_cx(host);
    true
}
