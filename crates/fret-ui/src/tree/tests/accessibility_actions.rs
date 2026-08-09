use super::*;
use crate::accessibility::{
    AccessibilityActionCapabilities, AccessibilityActionCx, AccessibilityActionQueryCx,
    AccessibilityValueKind,
};
use fret_core::{
    SemanticsAction, SemanticsActionOutcome, SemanticsActionRejectReason, SemanticsActionRequest,
    SemanticsActionValue, SemanticsNumericValue, SemanticsScrollDelta, SemanticsTextSelection,
};
use fret_runtime::{Application, CommandId, Effect, TickId};
use slotmap::{Key, KeyData};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Debug, Clone, PartialEq)]
struct ProbeState {
    handler_calls: usize,
    invokes: usize,
    text: String,
    numeric: f64,
    selection: (u32, u32),
    scroll: (f64, f64),
}

impl Default for ProbeState {
    fn default() -> Self {
        Self {
            handler_calls: 0,
            invokes: 0,
            text: "hello".to_string(),
            numeric: 4.0,
            selection: (0, 0),
            scroll: (0.0, 0.0),
        }
    }
}

#[derive(Clone)]
struct ActionProbe {
    state: Arc<Mutex<ProbeState>>,
    advertised: AccessibilityActionCapabilities,
    capabilities: AccessibilityActionCapabilities,
    disabled: bool,
    read_only: bool,
    composing: bool,
}

impl ActionProbe {
    fn text(state: Arc<Mutex<ProbeState>>) -> Self {
        let capabilities = AccessibilityActionCapabilities {
            focus: true,
            invoke: true,
            set_value: Some(AccessibilityValueKind::Text),
            decrement: true,
            increment: true,
            scroll_by: true,
            set_text_selection: true,
            replace_selected_text: true,
        };
        Self {
            state,
            advertised: capabilities,
            capabilities,
            disabled: false,
            read_only: false,
            composing: false,
        }
    }

    fn numeric(state: Arc<Mutex<ProbeState>>) -> Self {
        let capabilities = AccessibilityActionCapabilities {
            set_value: Some(AccessibilityValueKind::Numeric),
            decrement: true,
            increment: true,
            ..AccessibilityActionCapabilities::default()
        };
        Self {
            state,
            advertised: capabilities,
            capabilities,
            disabled: false,
            read_only: false,
            composing: false,
        }
    }
}

impl TestNodeBehavior for ActionProbe {
    fn is_focusable(&self) -> bool {
        self.capabilities.focus
    }

    fn is_text_input(&self) -> bool {
        self.capabilities.set_value == Some(AccessibilityValueKind::Text)
    }

    fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        let state = self.state.lock().expect("probe state lock").clone();
        cx.set_value(state.text);
        cx.set_numeric_value(Some(state.numeric));
        cx.set_numeric_range(Some(0.0), Some(100.0));
        cx.set_numeric_step(Some(1.0));
        cx.set_focusable(self.advertised.focus);
        cx.set_invokable(self.advertised.invoke);
        cx.set_value_editable(self.advertised.set_value.is_some());
        cx.set_decrement_supported(self.advertised.decrement);
        cx.set_increment_supported(self.advertised.increment);
        cx.set_scroll_by_supported(self.advertised.scroll_by);
        cx.set_text_selection_supported(self.advertised.set_text_selection);
        cx.set_replace_selected_text_supported(self.advertised.replace_selected_text);
        cx.set_disabled(self.disabled);
        cx.set_read_only(self.read_only);
        cx.set_text_selection(state.selection.0, state.selection.1);
        if self.composing {
            cx.set_text_composition(0, 1);
        }
    }

    fn accessibility_action_capabilities(
        &self,
        _cx: &mut AccessibilityActionQueryCx<'_>,
    ) -> AccessibilityActionCapabilities {
        self.capabilities
    }

    fn accessibility_action(
        &mut self,
        cx: &mut AccessibilityActionCx<'_>,
        action: &SemanticsAction,
    ) {
        let mut state = self.state.lock().expect("probe state lock");
        state.handler_calls += 1;
        match action {
            SemanticsAction::Invoke => state.invokes += 1,
            SemanticsAction::SetValue(SemanticsActionValue::Text(value)) => {
                state.text.clone_from(value);
                state.selection = (value.len() as u32, value.len() as u32);
            }
            SemanticsAction::SetValue(SemanticsActionValue::Numeric(value)) => {
                state.numeric = value.get();
            }
            SemanticsAction::Decrement => state.numeric -= 1.0,
            SemanticsAction::Increment => state.numeric += 1.0,
            SemanticsAction::ScrollBy(delta) => {
                state.scroll.0 += delta.x();
                state.scroll.1 += delta.y();
                cx.mark_handled();
            }
            SemanticsAction::SetTextSelection(selection) => {
                state.selection = (selection.anchor(), selection.focus());
            }
            SemanticsAction::ReplaceSelectedText(value) => {
                let start = state.selection.0.min(state.selection.1) as usize;
                let end = state.selection.0.max(state.selection.1) as usize;
                state.text.replace_range(start..end, value);
                let caret = (start + value.len()) as u32;
                state.selection = (caret, caret);
            }
            SemanticsAction::Focus => panic!("focus must be handled by UiTree"),
            _ => return,
        }
        drop(state);
        cx.app.push_effect(Effect::Command {
            window: Some(cx.window),
            command: CommandId::from("test.accessibility.direct"),
        });
        cx.invalidate_self(Invalidation::Paint);
        cx.request_redraw();
    }
}

struct NoOpScrollProbe;

impl TestNodeBehavior for NoOpScrollProbe {
    fn semantics(&mut self, cx: &mut SemanticsCx<'_>) {
        cx.set_scroll_by_supported(true);
    }

    fn can_scroll_by(&self) -> bool {
        true
    }

    fn scroll_by(
        &mut self,
        _cx: &mut crate::widget::ScrollByCx<'_>,
        _delta: Point,
    ) -> crate::widget::ScrollByResult {
        crate::widget::ScrollByResult::Handled { did_scroll: false }
    }
}

fn window(raw: u64) -> AppWindowId {
    AppWindowId::from(KeyData::from_ffi(raw))
}

fn publish(ui: &mut UiTree, app: &mut Application) {
    ui.request_semantics_snapshot();
    ui.refresh_semantics_snapshot(app);
    assert!(ui.published_semantics_snapshot().is_some());
}

fn request(ui: &UiTree, target: NodeId, action: SemanticsAction) -> SemanticsActionRequest {
    let publication = ui
        .published_semantics_snapshot()
        .expect("published semantics snapshot");
    SemanticsActionRequest {
        window: publication.window(),
        tree: publication.tree(),
        revision: publication.revision(),
        target,
        action,
    }
}

fn tree_with_probes(
    app: &mut Application,
) -> (
    UiTree,
    NodeId,
    NodeId,
    Arc<Mutex<ProbeState>>,
    Arc<Mutex<ProbeState>>,
) {
    let text_state = Arc::new(Mutex::new(ProbeState::default()));
    let numeric_state = Arc::new(Mutex::new(ProbeState::default()));
    let mut ui = UiTree::new();
    ui.set_window(window(1));
    let root = ui.create_node(TestStack);
    let text = ui.create_node_for_element(
        crate::GlobalElementId(11),
        ActionProbe::text(Arc::clone(&text_state)),
    );
    let numeric = ui.create_node_for_element(
        crate::GlobalElementId(12),
        ActionProbe::numeric(Arc::clone(&numeric_state)),
    );
    ui.set_children(root, vec![text, numeric]);
    ui.set_root(root);
    publish(&mut ui, app);
    (ui, text, numeric, text_state, numeric_state)
}

#[test]
fn direct_actions_cover_the_complete_portable_vocabulary() {
    let mut app = Application::new();
    let (mut ui, text, numeric, text_state, numeric_state) = tree_with_probes(&mut app);
    app.flush_effects();

    let focus_request = request(&ui, text, SemanticsAction::Focus);
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, focus_request),
        SemanticsActionOutcome::Handled
    );
    assert_eq!(ui.focus(), Some(text));
    assert_eq!(
        text_state.lock().expect("probe state lock").handler_calls,
        0,
        "focus is a UiTree operation and must not call the widget handler"
    );

    let actions = [
        SemanticsAction::Invoke,
        SemanticsAction::SetValue(SemanticsActionValue::Text("world".to_string())),
        SemanticsAction::Decrement,
        SemanticsAction::Increment,
        SemanticsAction::ScrollBy(
            SemanticsScrollDelta::new(3.0, -2.0).expect("finite scroll delta"),
        ),
        SemanticsAction::SetTextSelection(SemanticsTextSelection::new(1, 4)),
        SemanticsAction::ReplaceSelectedText("i".to_string()),
    ];
    for action in actions {
        publish(&mut ui, &mut app);
        let action_request = request(&ui, text, action);
        assert_eq!(
            ui.dispatch_accessibility_action(&mut app, action_request),
            SemanticsActionOutcome::Handled
        );
        app.flush_effects();
    }

    publish(&mut ui, &mut app);
    let numeric_request = request(
        &ui,
        numeric,
        SemanticsAction::SetValue(SemanticsActionValue::Numeric(
            SemanticsNumericValue::new(42.0).expect("finite numeric value"),
        )),
    );
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, numeric_request),
        SemanticsActionOutcome::Handled
    );

    let text_state = text_state.lock().expect("probe state lock").clone();
    assert_eq!(text_state.invokes, 1);
    assert_eq!(text_state.text, "wid");
    assert_eq!(text_state.selection, (2, 2));
    assert_eq!(text_state.numeric, 4.0);
    assert_eq!(text_state.scroll, (3.0, -2.0));
    assert_eq!(
        numeric_state.lock().expect("probe state lock").numeric,
        42.0
    );
}

#[test]
fn same_tick_actions_from_one_publication_are_all_dispatched() {
    let mut app = Application::new();
    let (mut ui, _text, numeric, _text_state, numeric_state) = tree_with_probes(&mut app);
    app.flush_effects();

    let first = request(&ui, numeric, SemanticsAction::Increment);
    let second = request(&ui, numeric, SemanticsAction::Increment);

    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, first),
        SemanticsActionOutcome::Handled
    );
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, second),
        SemanticsActionOutcome::Handled
    );

    let state = numeric_state.lock().expect("probe state lock");
    assert_eq!(state.numeric, 6.0);
    assert_eq!(state.handler_calls, 2);
}

#[test]
fn external_semantics_dirtying_ends_same_tick_action_admission() {
    let mut app = Application::new();
    let (mut ui, _text, numeric, _text_state, _numeric_state) = tree_with_probes(&mut app);

    let first = request(&ui, numeric, SemanticsAction::Increment);
    let second = request(&ui, numeric, SemanticsAction::Increment);
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, first),
        SemanticsActionOutcome::Handled
    );

    ui.mark_semantics_dirty();
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, second),
        SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::StaleSnapshot)
    );
}

#[test]
fn dirty_action_admission_expires_after_the_current_tick() {
    let mut app = Application::new();
    app.set_tick_id(TickId(41));
    let (mut ui, _text, numeric, _text_state, numeric_state) = tree_with_probes(&mut app);

    let first = request(&ui, numeric, SemanticsAction::Increment);
    let next_tick = request(&ui, numeric, SemanticsAction::Increment);
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, first),
        SemanticsActionOutcome::Handled
    );
    app.flush_effects();
    let state_after_first = numeric_state.lock().expect("probe state lock").clone();

    app.set_tick_id(TickId(42));
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, next_tick),
        SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::StaleSnapshot)
    );
    assert_eq!(
        *numeric_state.lock().expect("probe state lock"),
        state_after_first,
        "an expired admission must not call the handler"
    );
}

#[test]
fn accessibility_focus_publishes_window_runtime_snapshots_before_returning() {
    let mut app = Application::new();
    let (mut ui, text, _numeric, _text_state, _numeric_state) = tree_with_probes(&mut app);
    let window = window(1);
    ui.publish_window_runtime_snapshots(&mut app);
    let before = app
        .global::<fret_runtime::WindowInputContextService>()
        .and_then(|service| service.snapshot(window))
        .expect("initial window input context");
    assert!(!before.focus_is_text_input);

    let focus_request = request(&ui, text, SemanticsAction::Focus);
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, focus_request),
        SemanticsActionOutcome::Handled
    );

    let after = app
        .global::<fret_runtime::WindowInputContextService>()
        .and_then(|service| service.snapshot(window))
        .expect("window input context after accessibility focus");
    assert!(
        after.focus_is_text_input,
        "same-turn platform consumers must observe the accessibility focus mutation"
    );
}

fn assert_rejected_without_side_effects(
    ui: &mut UiTree,
    app: &mut Application,
    state: &Arc<Mutex<ProbeState>>,
    request: SemanticsActionRequest,
    expected: SemanticsActionRejectReason,
) {
    let node_ids: Vec<_> = ui.nodes.keys().collect();
    for node in node_ids {
        ui.test_clear_node_invalidations(node);
    }
    ui.layout_invalidations_count = 0;
    ui.invalidated_layout_nodes = 0;
    ui.invalidated_paint_nodes = 0;
    ui.invalidated_hit_test_nodes = 0;

    assert!(
        app.take_changed_entities().is_empty(),
        "test fixture must start without changed entities"
    );
    assert!(
        app.take_changed_models().is_empty(),
        "test fixture must start without changed models"
    );
    assert!(
        app.take_changed_globals().is_empty(),
        "test fixture must start without changed globals"
    );
    assert!(
        app.take_resource_changes().is_empty(),
        "test fixture must start without changed resources"
    );
    assert!(
        app.flush_effects().is_empty(),
        "test fixture must start without queued effects"
    );

    let state_before = state.lock().expect("probe state lock").clone();
    let ui_before = rejection_ui_snapshot(ui);
    let epoch_blockers_before = app.ui_epoch_blocker_census();
    let root_carriers_before = app.census().owner_total(app.origin().owner());
    let publication_before = ui
        .published_semantics_snapshot()
        .expect("publication before rejection")
        .clone();

    assert_eq!(
        ui.dispatch_accessibility_action(app, request),
        SemanticsActionOutcome::Rejected(expected)
    );
    assert_eq!(
        *state.lock().expect("probe state lock"),
        state_before,
        "rejection must not call the direct widget handler"
    );
    assert_eq!(
        rejection_ui_snapshot(ui),
        ui_before,
        "rejection must preserve focus, invalidation, semantics, scroll, and redraw state"
    );
    assert_eq!(
        app.ui_epoch_blocker_census(),
        epoch_blockers_before,
        "rejection must preserve UI epoch blockers"
    );
    assert_eq!(
        app.census().owner_total(app.origin().owner()),
        root_carriers_before,
        "rejection must preserve runtime entity/resource carrier state"
    );
    let publication_after = ui
        .published_semantics_snapshot()
        .expect("publication after rejection");
    assert_eq!(publication_after.tree(), publication_before.tree());
    assert_eq!(publication_after.revision(), publication_before.revision());
    assert!(
        app.flush_effects().is_empty(),
        "rejection must not enqueue effects or redraw"
    );
    assert!(
        app.take_changed_entities().is_empty(),
        "rejection must not change runtime entities"
    );
    assert!(
        app.take_changed_models().is_empty(),
        "rejection must not change legacy models"
    );
    assert!(
        app.take_changed_globals().is_empty(),
        "rejection must not change legacy globals"
    );
    assert!(
        app.take_resource_changes().is_empty(),
        "rejection must not change resources"
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RejectionUiSnapshot {
    focus: Option<NodeId>,
    pending_focus_target: Option<crate::GlobalElementId>,
    semantics_dirty: bool,
    semantics_dirty_all: bool,
    semantics_requested: bool,
    last_redraw_request_tick: Option<fret_runtime::TickId>,
    invalidation_counters: (u32, u32, u32, u32),
    pending_invalidations: Vec<(NodeId, u8)>,
    scroll_fallback_nodes: Vec<NodeId>,
    nodes: Vec<RejectionNodeSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RejectionNodeSnapshot {
    id: NodeId,
    invalidation: InvalidationFlags,
    semantics_dirty: bool,
    subtree_semantics_dirty_count: u32,
    subtree_layout_dirty_count: u32,
    paint_invalidated_by_hit_test_only: bool,
}

fn rejection_ui_snapshot(ui: &UiTree) -> RejectionUiSnapshot {
    let mut pending_invalidations: Vec<_> = ui
        .scratch_pending_invalidations
        .iter()
        .map(|(node, flags)| (*node, *flags))
        .collect();
    pending_invalidations.sort_by_key(|(node, _)| node.data().as_ffi());
    let mut nodes: Vec<_> = ui
        .nodes
        .iter()
        .map(|(id, node)| RejectionNodeSnapshot {
            id,
            invalidation: node.invalidation,
            semantics_dirty: node.semantics_dirty,
            subtree_semantics_dirty_count: node.subtree_semantics_dirty_count,
            subtree_layout_dirty_count: node.subtree_layout_dirty_count,
            paint_invalidated_by_hit_test_only: node.paint_invalidated_by_hit_test_only,
        })
        .collect();
    nodes.sort_by_key(|node| node.id.data().as_ffi());

    RejectionUiSnapshot {
        focus: ui.focus,
        pending_focus_target: ui.pending_focus_target,
        semantics_dirty: ui.semantics_dirty,
        semantics_dirty_all: ui.semantics_dirty_all,
        semantics_requested: ui.semantics_requested,
        last_redraw_request_tick: ui.last_redraw_request_tick,
        invalidation_counters: (
            ui.layout_invalidations_count,
            ui.invalidated_layout_nodes,
            ui.invalidated_paint_nodes,
            ui.invalidated_hit_test_nodes,
        ),
        pending_invalidations,
        scroll_fallback_nodes: ui.clean_geometry_scroll_side_effect_fallback_nodes.clone(),
        nodes,
    }
}

#[test]
fn coordinate_target_and_payload_rejections_are_fail_closed() {
    let mut app = Application::new();
    let (mut ui, text, _numeric, text_state, _) = tree_with_probes(&mut app);

    let mut wrong_window = request(&ui, text, SemanticsAction::Invoke);
    wrong_window.window = window(2);
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        wrong_window,
        SemanticsActionRejectReason::WrongWindow,
    );

    let mut stale_tree = request(&ui, text, SemanticsAction::Invoke);
    stale_tree.tree = fret_core::SemanticsTreeId::from_raw(stale_tree.tree.get() + 1)
        .expect("non-zero stale tree");
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        stale_tree,
        SemanticsActionRejectReason::StaleTree,
    );

    let mut stale_revision = request(&ui, text, SemanticsAction::Invoke);
    stale_revision.revision =
        fret_core::SemanticsRevision::from_raw(stale_revision.revision.get() + 1)
            .expect("non-zero stale revision");
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        stale_revision,
        SemanticsActionRejectReason::StaleSnapshot,
    );

    let mut stale_target = request(&ui, text, SemanticsAction::Invoke);
    stale_target.target = NodeId::default();
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        stale_target,
        SemanticsActionRejectReason::StaleTarget,
    );

    let invalid_selection = request(
        &ui,
        text,
        SemanticsAction::SetTextSelection(SemanticsTextSelection::new(0, 99)),
    );
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        invalid_selection,
        SemanticsActionRejectReason::InvalidPayload,
    );

    let mismatched_value = request(
        &ui,
        text,
        SemanticsAction::SetValue(SemanticsActionValue::Numeric(
            SemanticsNumericValue::new(5.0).expect("finite numeric value"),
        )),
    );
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        mismatched_value,
        SemanticsActionRejectReason::InvalidPayload,
    );
}

#[test]
fn capability_intersection_rejects_semantics_only_actions_as_unsupported() {
    let mut app = Application::new();
    let state = Arc::new(Mutex::new(ProbeState::default()));
    let mut probe = ActionProbe::text(Arc::clone(&state));
    probe.capabilities.invoke = false;
    let mut ui = UiTree::new();
    ui.set_window(window(1));
    let target = ui.create_node(probe);
    ui.set_root(target);
    publish(&mut ui, &mut app);

    let published = ui
        .published_semantics_snapshot()
        .expect("published semantics snapshot");
    let published_target = published
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == target)
        .expect("published target");
    assert!(
        !published_target.actions.invoke,
        "publication must intersect semantics declarations with direct capabilities"
    );

    let unsupported = request(&ui, target, SemanticsAction::Invoke);
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &state,
        unsupported,
        SemanticsActionRejectReason::UnsupportedAction,
    );
}

#[test]
fn scroll_action_without_an_actual_offset_change_is_not_handled() {
    let mut app = Application::new();
    let mut ui = UiTree::new();
    ui.set_window(window(1));
    let target = ui.create_node(NoOpScrollProbe);
    ui.set_root(target);
    publish(&mut ui, &mut app);
    app.flush_effects();

    let request = request(
        &ui,
        target,
        SemanticsAction::ScrollBy(
            SemanticsScrollDelta::new(0.0, 20.0).expect("finite scroll delta"),
        ),
    );
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, request),
        SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::UnsupportedAction)
    );
}

#[derive(Debug, Default, Clone, PartialEq)]
struct NumericHookState {
    value: f64,
    set_calls: usize,
    increment_calls: usize,
    decrement_calls: usize,
}

fn render_declarative_invoke_probe(
    ui: &mut UiTree,
    app: &mut Application,
    services: &mut FakeUiServices,
    window: AppWindowId,
    bounds: Rect,
    install_hook: bool,
    calls: &Arc<AtomicUsize>,
) -> GlobalElementId {
    let target_element = std::cell::Cell::new(None);
    let calls = Arc::clone(calls);
    let root = crate::declarative::render_root(
        ui,
        app,
        services,
        window,
        bounds,
        "accessibility-invoke-hook-removal",
        |cx| {
            let pressable = cx.pressable(
                crate::element::PressableProps::default(),
                move |cx, _state| {
                    if install_hook {
                        let calls = Arc::clone(&calls);
                        cx.pressable_on_activate_focus(Arc::new(move |_action_cx, _reason| {
                            calls.fetch_add(1, Ordering::Relaxed);
                        }));
                    }
                    Vec::<crate::element::AnyElement>::new()
                },
            );
            target_element.set(Some(pressable.id));
            vec![pressable]
        },
    );
    ui.set_root(root);
    target_element.get().expect("invoke probe element")
}

#[test]
fn declarative_invoke_hook_removal_republishes_without_a_stale_binding() {
    let mut app = Application::new();
    let mut services = FakeUiServices;
    let mut ui = UiTree::new();
    let window = window(1);
    ui.set_window(window);
    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(240.0), Px(80.0)));
    let calls = Arc::new(AtomicUsize::new(0));

    let element = render_declarative_invoke_probe(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        true,
        &calls,
    );
    ui.request_semantics_snapshot();
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    app.flush_effects();

    let target =
        crate::elements::node_for_element(&mut app, window, element).expect("invoke probe node");
    let first_publication = ui
        .published_semantics_snapshot()
        .expect("first invoke publication")
        .clone();
    let stale_request = request(&ui, target, SemanticsAction::Invoke);
    let first_target = first_publication
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == target)
        .expect("first invoke target");
    assert!(first_target.actions.invoke);

    let rebuilt_element = render_declarative_invoke_probe(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        false,
        &calls,
    );
    assert_eq!(rebuilt_element, element);
    assert!(
        ui.request_semantics_snapshot_if_dirty(),
        "removing the current-frame hook must dirty semantics"
    );
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    app.flush_effects();

    let next_publication = ui
        .published_semantics_snapshot()
        .expect("invoke publication after hook removal");
    assert_eq!(next_publication.tree(), first_publication.tree());
    assert!(
        next_publication.revision() > first_publication.revision(),
        "hook removal must advance the semantics revision"
    );
    let next_target = next_publication
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == target)
        .expect("invoke target after hook removal");
    assert!(!next_target.actions.invoke);
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, stale_request),
        SemanticsActionOutcome::Rejected(SemanticsActionRejectReason::StaleSnapshot)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn declarative_numeric_hooks_converge_without_keyboard_simulation() {
    let mut app = Application::new();
    let mut services = FakeUiServices;
    let mut ui = UiTree::new();
    let window = window(1);
    ui.set_window(window);
    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(240.0), Px(80.0)));
    let state = Arc::new(Mutex::new(NumericHookState {
        value: 10.0,
        ..NumericHookState::default()
    }));
    let target_element = std::cell::Cell::new(None);

    let root = crate::declarative::render_root(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "accessibility-numeric-hooks",
        |cx| {
            let props = crate::element::SemanticsProps {
                role: fret_core::SemanticsRole::Slider,
                numeric_value: Some(10.0),
                min_numeric_value: Some(0.0),
                max_numeric_value: Some(100.0),
                numeric_value_step: Some(1.0),
                value_editable: Some(true),
                increment_supported: true,
                decrement_supported: true,
                ..crate::element::SemanticsProps::default()
            };
            vec![cx.semantics_with_id(props, |cx, element| {
                target_element.set(Some(element));

                let set_state = Arc::clone(&state);
                cx.accessibility_on_set_numeric_value_for(
                    element,
                    Arc::new(move |_action_cx, value| {
                        let mut state = set_state.lock().expect("numeric hook state lock");
                        state.value = value.get();
                        state.set_calls += 1;
                    }),
                );

                let increment_state = Arc::clone(&state);
                cx.accessibility_on_increment_for(
                    element,
                    Arc::new(move |_action_cx| {
                        let mut state = increment_state.lock().expect("numeric hook state lock");
                        state.value += 1.0;
                        state.increment_calls += 1;
                    }),
                );

                let decrement_state = Arc::clone(&state);
                cx.accessibility_on_decrement_for(
                    element,
                    Arc::new(move |_action_cx| {
                        let mut state = decrement_state.lock().expect("numeric hook state lock");
                        state.value -= 1.0;
                        state.decrement_calls += 1;
                    }),
                );

                Vec::<crate::element::AnyElement>::new()
            })]
        },
    );
    ui.set_root(root);
    ui.request_semantics_snapshot();
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    app.flush_effects();

    let target = crate::elements::node_for_element(
        &mut app,
        window,
        target_element.get().expect("numeric target element"),
    )
    .expect("numeric target node");
    let published_target = ui
        .published_semantics_snapshot()
        .expect("published semantics snapshot")
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == target)
        .expect("published numeric target");
    assert!(published_target.actions.set_value);
    assert!(published_target.actions.increment);
    assert!(published_target.actions.decrement);

    for action in [
        SemanticsAction::SetValue(SemanticsActionValue::Numeric(
            SemanticsNumericValue::new(42.0).expect("finite numeric value"),
        )),
        SemanticsAction::Increment,
        SemanticsAction::Decrement,
    ] {
        let action_request = request(&ui, target, action);
        assert_eq!(
            ui.dispatch_accessibility_action(&mut app, action_request),
            SemanticsActionOutcome::Handled
        );
        assert!(
            app.flush_effects()
                .into_iter()
                .all(|effect| matches!(effect, Effect::Redraw(_))),
            "direct numeric actions must not synthesize keyboard or command effects"
        );
        publish(&mut ui, &mut app);
    }

    assert_eq!(
        *state.lock().expect("numeric hook state lock"),
        NumericHookState {
            value: 42.0,
            set_calls: 1,
            increment_calls: 1,
            decrement_calls: 1,
        }
    );
}

#[test]
fn text_input_region_selection_hook_is_the_direct_accessibility_binding() {
    let mut app = Application::new();
    let mut services = FakeUiServices;
    let mut ui = UiTree::new();
    let window = window(1);
    ui.set_window(window);
    let bounds = Rect::new(Point::new(Px(0.0), Px(0.0)), Size::new(Px(240.0), Px(80.0)));
    let selections = Arc::new(Mutex::new(Vec::new()));
    let target_element = std::cell::Cell::new(None);

    let root = crate::declarative::render_root(
        &mut ui,
        &mut app,
        &mut services,
        window,
        bounds,
        "accessibility-text-input-region-selection",
        |cx| {
            let props = crate::element::TextInputRegionProps {
                a11y_value: Some(Arc::from("hello")),
                a11y_text_selection: Some((0, 0)),
                ..crate::element::TextInputRegionProps::default()
            };
            let selections = Arc::clone(&selections);
            let region = cx.text_input_region(props, move |cx| {
                let selections = Arc::clone(&selections);
                cx.text_input_region_on_set_selection(Arc::new(
                    move |_action_cx, anchor, focus| {
                        selections
                            .lock()
                            .expect("text selection hook state lock")
                            .push((anchor, focus));
                        true
                    },
                ));
                Vec::<crate::element::AnyElement>::new()
            });
            target_element.set(Some(region.id));
            vec![region]
        },
    );
    ui.set_root(root);
    ui.request_semantics_snapshot();
    ui.layout_all(&mut app, &mut services, bounds, 1.0);
    app.flush_effects();

    let target = crate::elements::node_for_element(
        &mut app,
        window,
        target_element.get().expect("text input region element"),
    )
    .expect("text input region node");
    let published_target = ui
        .published_semantics_snapshot()
        .expect("published semantics snapshot")
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == target)
        .expect("published text input region target");
    assert!(published_target.actions.set_text_selection);

    let action_request = request(
        &ui,
        target,
        SemanticsAction::SetTextSelection(SemanticsTextSelection::new(1, 4)),
    );
    assert_eq!(
        ui.dispatch_accessibility_action(&mut app, action_request),
        SemanticsActionOutcome::Handled
    );
    assert_eq!(
        *selections.lock().expect("text selection hook state lock"),
        vec![(1, 4)]
    );
    assert!(
        app.flush_effects()
            .into_iter()
            .all(|effect| matches!(effect, Effect::Redraw(_))),
        "direct selection action must not synthesize keyboard or command effects"
    );
}

#[test]
fn policy_binding_and_lifetime_rejections_are_fail_closed() {
    let mut app = Application::new();
    let (mut ui, text, _numeric, text_state, _) = tree_with_probes(&mut app);

    let dirty_snapshot = request(&ui, text, SemanticsAction::Focus);
    let detached = ui.create_node(TestStack);
    let _ = detached;
    ui.mark_semantics_dirty();
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        dirty_snapshot,
        SemanticsActionRejectReason::StaleSnapshot,
    );

    publish(&mut ui, &mut app);
    let stale_binding = request(&ui, text, SemanticsAction::Invoke);
    ui.set_node_element(text, Some(crate::GlobalElementId(77)));
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        stale_binding,
        SemanticsActionRejectReason::StaleHandler,
    );

    publish(&mut ui, &mut app);
    let removed_target = request(&ui, text, SemanticsAction::Invoke);
    let mut services = FakeUiServices;
    ui.remove_subtree(&mut services, text);
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &text_state,
        removed_target,
        SemanticsActionRejectReason::StaleTarget,
    );
}

#[test]
fn typed_activation_accessibility_focus_request_obeys_active_focus_barrier() {
    let mut app = Application::new();
    let (mut ui, base, _, _, _) = tree_with_probes(&mut app);
    let window = window(1);

    let base_element = ui.node_element(base).expect("base probe element");
    let overlay_element = crate::GlobalElementId(0x3444_4102);
    let overlay_target_element = crate::GlobalElementId(0x3444_4103);
    let overlay = ui.create_node_for_element(overlay_element, TestStack);
    let overlay_target = ui.create_node_for_element(overlay_target_element, TestStack);
    ui.add_child(overlay, overlay_target);
    ui.push_overlay_root(overlay, true);
    ui.set_focus(Some(overlay));

    let mut phase = crate::window_phase::WindowUiPhase::legacy(Some(window));
    ui.apply_accessibility_focus_request_in_phase(&mut app, &mut phase, Some(base_element));
    assert_eq!(
        ui.focus(),
        Some(overlay),
        "an accessibility activation must not move focus below the active barrier",
    );

    ui.apply_accessibility_focus_request_in_phase(
        &mut app,
        &mut phase,
        Some(overlay_target_element),
    );
    assert_eq!(
        ui.focus(),
        Some(overlay_target),
        "an accessibility activation may move focus within the active focus layer",
    );
}

#[test]
fn disabled_read_only_composition_and_barrier_rejections_are_typed() {
    for (disabled, read_only, composing, action, expected) in [
        (
            true,
            false,
            false,
            SemanticsAction::Invoke,
            SemanticsActionRejectReason::Disabled,
        ),
        (
            false,
            true,
            false,
            SemanticsAction::SetValue(SemanticsActionValue::Text("next".to_string())),
            SemanticsActionRejectReason::ReadOnly,
        ),
        (
            false,
            false,
            true,
            SemanticsAction::ReplaceSelectedText("next".to_string()),
            SemanticsActionRejectReason::ActiveComposition,
        ),
    ] {
        let mut app = Application::new();
        let state = Arc::new(Mutex::new(ProbeState::default()));
        let mut probe = ActionProbe::text(Arc::clone(&state));
        probe.disabled = disabled;
        probe.read_only = read_only;
        probe.composing = composing;
        let mut ui = UiTree::new();
        ui.set_window(window(1));
        let target = ui.create_node(probe);
        ui.set_root(target);
        publish(&mut ui, &mut app);
        let action_request = request(&ui, target, action);
        assert_rejected_without_side_effects(&mut ui, &mut app, &state, action_request, expected);
    }

    let mut app = Application::new();
    let state = Arc::new(Mutex::new(ProbeState::default()));
    let mut ui = UiTree::new();
    ui.set_window(window(1));
    let base = ui.create_node(ActionProbe::text(Arc::clone(&state)));
    ui.set_root(base);
    let overlay = ui.create_node(TestStack);
    ui.push_overlay_root(overlay, true);
    publish(&mut ui, &mut app);
    let blocked = request(&ui, base, SemanticsAction::Invoke);
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &state,
        blocked,
        SemanticsActionRejectReason::BarrierRejected,
    );
}

#[test]
fn same_node_id_from_another_tree_is_rejected_by_tree_identity() {
    let mut app = Application::new();
    let (ui_a, target_a, _, state_a, _) = tree_with_probes(&mut app);
    let (mut ui_b, target_b, _, state_b, _) = tree_with_probes(&mut app);
    assert_eq!(
        target_a, target_b,
        "fixture must exercise the NodeId ABA case"
    );
    let foreign = request(&ui_a, target_a, SemanticsAction::Invoke);
    assert_rejected_without_side_effects(
        &mut ui_b,
        &mut app,
        &state_b,
        foreign,
        SemanticsActionRejectReason::StaleTree,
    );
    assert_eq!(state_a.lock().expect("probe state lock").handler_calls, 0);
}

#[test]
fn changing_a_tree_window_rotates_semantics_identity_and_rejects_old_requests() {
    let mut app = Application::new();
    let (mut ui, target, _, state, _) = tree_with_probes(&mut app);
    let original = request(&ui, target, SemanticsAction::Invoke);
    let original_tree = original.tree;

    ui.set_window(window(2));
    assert!(
        ui.published_semantics_snapshot().is_none(),
        "a Window change must clear the old publication"
    );
    publish(&mut ui, &mut app);
    let replacement = ui
        .published_semantics_snapshot()
        .expect("replacement Window publication");
    assert_ne!(replacement.tree(), original_tree);

    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &state,
        original.clone(),
        SemanticsActionRejectReason::WrongWindow,
    );
    let mut rebased_window = original;
    rebased_window.window = window(2);
    assert_rejected_without_side_effects(
        &mut ui,
        &mut app,
        &state,
        rebased_window,
        SemanticsActionRejectReason::StaleTree,
    );
}
