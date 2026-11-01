//! Ordinary controlled-text continuation through the private Window publication owner.

use super::storage_safety_tests::TrackedServices;
use super::*;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fret_core::{
    ImeEvent, MouseButton, Point, PointerEvent, PointerId, PointerType, Px, Scene, Size,
};
use fret_runtime::resource::ScopeKey;
use fret_runtime::{
    Effect, PlatformTextInputQuery, PlatformTextInputQueryResult, TextInteractionSettings, TickId,
    TimerToken, Utf16Range, WindowTextInputSnapshot, WindowTextInputSnapshotService,
};

use crate::ViewCx;
use crate::authoring::{
    ActionFailure, ElementNode, ParentElement, TextEdit, UiHandlerBinding, text_input,
};
use crate::declarative::ElementInstance;
use crate::element::{ColumnProps, ElementKind, Length, SpacerProps, TextInputProps};
use crate::elements::TimerTarget;

const ROOT_NAME: &str = "controlled-text-custody";

struct ControlledTextReceiverPanic;

#[test]
fn committed_text_install_failure_fences_before_and_after_the_first_editor_move() {
    use super::text_continuation::{TextContinuationInstallFault, inject_install_fault};
    for fault in [
        TextContinuationInstallFault::BeforeFirstMove,
        TextContinuationInstallFault::AfterFirstMove,
    ] {
        let mut h = Harness::new();
        h.dispatch(Event::TextInput("a😀z".into()));
        h.start_preedit();
        let before = h.custody();
        let scope = h.current().window_scope;
        let injected = inject_install_fault(fault);
        let error = h.publish().unwrap_err();
        drop(injected);
        let target = h.app.window_publication_head(scope).unwrap().unwrap();
        assert_ne!(target, before.publication);
        assert!(matches!(error,
            AuthoringError::WindowPublicationRetirementRestartRequired { publication, retired }
            if publication == target && retired == before.publication
        ));
        assert!(!h.ui.publications.contains_key(&before.publication));
        assert_eq!(h.services.live, before.live);
        assert_eq!(h.services.released, before.released);
        assert_eq!(h.services.release_calls, before.release_calls);
        assert!(h.app.flush_effects().iter().all(|effect|
            !matches!(effect, Effect::CancelTimer { token } if before.timers.contains(&Some(*token)))
        ));
        assert_eq!(
            h.app.restart_reason(),
            Some(
                fret_runtime::RuntimeRestartReason::UiPublicationRetirementFailed {
                    window: scope,
                    publication: before.publication,
                }
            )
        );
        for phase in [
            UiWindowExecutionPhase::Layout,
            UiWindowExecutionPhase::Paint,
            UiWindowExecutionPhase::Dispatch,
            UiWindowExecutionPhase::PlatformTextInput,
        ] {
            let entered = Cell::new(false);
            assert!(
                with_current_product_phase(
                    &mut h.ui.publications,
                    &mut h.app,
                    h.ui.authority.as_ref().unwrap(),
                    h.window,
                    phase,
                    None,
                    |_, _, _| entered.set(true),
                )
                .is_err()
            );
            assert!(!entered.get());
        }
        if fault == TextContinuationInstallFault::AfterFirstMove {
            let product = &h.ui.publications[&target];
            let node = product
                .candidate
                .frame
                .instances
                .node_for_element(before.element)
                .unwrap();
            assert_eq!(
                product.candidate.tree.controlled_text_state(node).unwrap() as *const _,
                before.address,
                "an interrupted installation keeps the moved editor in fenced target custody"
            );
        }
        // Recovery owns the ambiguous retired fragments. This test must not retry their cleanup.
        std::mem::forget(h);
    }
}

#[test]
fn platform_mark_is_active_in_the_payload_free_structural_snapshot_before_republication() {
    let mut h = Harness::new();
    h.app.set_tick_id(TickId(12));
    assert_eq!(
        h.ui.replace_and_mark_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            Utf16Range::new(0, 0),
            "文",
            Some(Utf16Range::new(0, 1)),
            None,
        )
        .unwrap(),
        Some(true)
    );
    let source = h.current();
    let snapshot = source.capture_interaction_snapshot(h.window, source.window_scope, source.id);
    assert!(snapshot.ime_preedit_disposition().is_active());
    assert_eq!(
        h.ui.replace_and_mark_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            Utf16Range::new(0, 1),
            "",
            None,
            None,
        )
        .unwrap(),
        Some(true)
    );
    let source = h.current();
    assert!(
        !source
            .capture_interaction_snapshot(h.window, source.window_scope, source.id)
            .ime_preedit_disposition()
            .is_active()
    );
    h.close();
}

#[test]
fn idle_external_replacement_with_an_owned_timer_rejects_before_retiring_the_source() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("abc".into()));
    h.paint();
    let before = h.custody();
    assert!(before.timers[0].is_some());
    h.editor
        .update(&mut h.app, |view, _| view.value = "reset".into())
        .unwrap();
    assert!(matches!(
        h.publish(),
        Err(AuthoringError::ControlledTextContinuationRejected { .. })
    ));
    assert_eq!(h.custody(), before);
    assert_eq!(h.app.restart_reason(), None);
    h.close();
}

struct EditorView {
    value: String,
    edits: usize,
    renders: Cell<usize>,
    panic_after_edit: bool,
    retired_value: Rc<RefCell<Option<(String, usize)>>>,
}

impl EditorView {
    fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            edits: 0,
            renders: Cell::new(0),
            panic_after_edit: false,
            retired_value: Rc::default(),
        }
    }
}

impl Drop for EditorView {
    fn drop(&mut self) {
        self.retired_value
            .replace(Some((self.value.clone(), self.edits)));
    }
}

impl View for EditorView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let mut props = TextInputProps::controlled(self.value.clone());
        props.layout.size.width = Length::Px(Px(280.0));
        props.layout.size.height = Length::Px(Px(40.0));
        props.layout.flex.shrink = 0.0;
        props.test_id = Some(Arc::from("custody.editor"));
        text_input(props).on_edit(cx.listener(|view, edit: TextEdit, _| {
            if view.value.as_str() != edit.previous.as_ref() {
                return Err(ActionFailure::new(
                    "custody.stale",
                    "Unexpected accepted editor bytes",
                ));
            }
            view.value = edit.value;
            view.edits += 1;
            if view.panic_after_edit {
                std::panic::panic_any(ControlledTextReceiverPanic);
            }
            Ok(())
        }))
    }
}

#[test]
fn panicking_text_receiver_keeps_entered_entity_mutation_without_installing_the_proposal() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a".into()));
    h.paint();
    h.editor
        .update(&mut h.app, |view, _| view.panic_after_edit = true)
        .unwrap();
    let before = h.custody();
    let entity_revision = h.editor.revision(&h.app).unwrap();
    let retired_value = h
        .editor
        .read(&h.app, |view| Rc::clone(&view.retired_value))
        .unwrap();
    let scope = h.current().window_scope;
    h.app.flush_effects();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = h.ui.dispatch_window_event(
            &mut h.app,
            h.window,
            &mut h.services,
            &Event::TextInput("X".into()),
        );
    }))
    .expect_err("the author panic escapes through the exact execution fault boundary");
    assert!(panic.is::<ControlledTextReceiverPanic>());
    assert_eq!(h.editor.revision(&h.app).unwrap(), entity_revision + 1);
    assert!(
        h.editor.read(&h.app, |_| ()).is_err(),
        "ordinary Entity reads are fenced after the panic"
    );
    let source = &h.ui.publications[&before.publication];
    let input = source
        .candidate
        .tree
        .controlled_text_state(before.node)
        .unwrap();
    assert_eq!(input as *const _, before.address);
    assert_eq!(input.base_text(), before.text);
    assert_eq!(input.revision(), before.revision);
    assert_eq!(input.timers(), before.timers);
    assert_eq!(
        input.input().platform_text_input_snapshot(),
        Some(before.snapshot)
    );
    assert_eq!(h.services.live, before.live);
    assert!(
        h.app.flush_effects().is_empty(),
        "the rejected kernel candidate emits no edit effects"
    );
    assert_eq!(
        h.app.restart_reason(),
        Some(
            fret_runtime::RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication: before.publication,
                phase: UiWindowExecutionPhase::Dispatch,
            }
        )
    );
    assert!(
        h.ui.query_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            &PlatformTextInputQuery::SelectedTextRange
        )
        .is_err()
    );
    let closed = h.ui.shutdown(&mut h.app, &mut h.services).unwrap();
    assert_eq!(closed.closed_windows(), 1);
    assert!(h.services.live.is_empty());
    assert_eq!(h.services.release_calls, h.services.released.len());
    drop(h);
    assert_eq!(
        *retired_value.borrow(),
        Some(("aX".into(), 2)),
        "actual Entity retirement observes the entered mutation rather than a rolled-back value"
    );
}

struct SiblingView {
    height: f32,
    renders: Cell<usize>,
}

impl View for SiblingView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        let mut props = SpacerProps::default();
        props.layout.size.height = Length::Px(Px(self.height));
        props.layout.flex.grow = 0.0;
        props.layout.flex.shrink = 0.0;
        props.layout.flex.basis = Length::Auto;
        ElementNode::new(ElementKind::Spacer(props))
    }
}

struct RootView {
    editor: Entity<EditorView>,
    sibling: Entity<SiblingView>,
    renders: Cell<usize>,
}

impl View for RootView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        ElementNode::new(ElementKind::Column(ColumnProps::default()))
            .child(self.sibling.clone())
            .child(self.editor.clone())
    }
}

#[derive(Debug, PartialEq)]
struct SourceCustody {
    publication: WindowPublicationId,
    node: NodeId,
    element: crate::GlobalElementId,
    address: *const crate::text_input::ControlledTextInput,
    revision: u64,
    text: String,
    composed_text: String,
    focus: Option<NodeId>,
    binding: UiHandlerBinding,
    timers: [Option<TimerToken>; 2],
    routes: [Option<TimerTarget>; 2],
    snapshot: WindowTextInputSnapshot,
    live: HashSet<fret_core::TextBlobId>,
    released: HashSet<fret_core::TextBlobId>,
    release_calls: usize,
}

struct Harness {
    app: Application,
    ui: WindowUiRuntime,
    services: TrackedServices,
    reporters: Vec<(WindowPublicationId, WindowPublicationSiblingCleanupReporter)>,
    window: AppWindowId,
    bounds: Rect,
    editor: Entity<EditorView>,
    sibling: Entity<SiblingView>,
    root: Entity<RootView>,
}

impl Harness {
    fn new() -> Self {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0x26_c057_0001), ROOT_NAME, None)
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        app.set_global(TextInteractionSettings {
            caret_blink: true,
            ..Default::default()
        });
        let editor = app.new_entity(EditorView::new("")).unwrap();
        let sibling = app
            .new_entity(SiblingView {
                height: 20.0,
                renders: Cell::new(0),
            })
            .unwrap();
        let root = app
            .new_entity(RootView {
                editor: editor.clone(),
                sibling: sibling.clone(),
                renders: Cell::new(0),
            })
            .unwrap();
        let ui = WindowUiRuntime::attach(&mut app).unwrap();
        let mut h = Self {
            app,
            ui,
            services: TrackedServices::default(),
            reporters: Vec::new(),
            window,
            bounds: Rect::new(Point::default(), Size::new(Px(320.0), Px(180.0))),
            editor,
            sibling,
            root,
        };
        h.publish().unwrap();
        h.ui.layout_window(&mut h.app, window, &mut h.services, h.bounds, 1.0)
            .unwrap();
        let node_bounds = h
            .current()
            .candidate
            .tree
            .node_bounds(h.editor_node())
            .unwrap();
        let position = Point::new(
            Px(node_bounds.origin.x.0 + 12.0),
            Px(node_bounds.origin.y.0 + node_bounds.size.height.0 / 2.0),
        );
        h.dispatch(Event::Pointer(PointerEvent::Down {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_id: PointerId(26),
            pointer_type: PointerType::Mouse,
        }));
        h.dispatch(Event::Pointer(PointerEvent::Up {
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_id: PointerId(26),
            pointer_type: PointerType::Mouse,
        }));
        assert_eq!(h.current().candidate.tree.focus(), Some(h.editor_node()));
        h
    }

    fn current(&self) -> &WindowUiPublication {
        self.ui
            .current_product(&self.app, self.window)
            .unwrap()
            .unwrap()
    }

    fn editor_node(&self) -> NodeId {
        self.current()
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(
                    &record.instance,
                    ElementInstance::TextInput(props) if props.controlled_value().is_some()
                )
                .then_some(node)
            })
            .unwrap()
    }

    fn publish(&mut self) -> Result<WindowPublicationId, AuthoringError> {
        self.publish_named(ROOT_NAME)
    }

    fn publish_named(&mut self, root_name: &str) -> Result<WindowPublicationId, AuthoringError> {
        // Retain the real cleanup reporters, including for the later partial publication.
        publish_window_into(
            &mut self.ui.publications,
            Some(&mut self.reporters),
            &mut self.ui.placement_authoring_routes,
            &mut self.app,
            &mut self.services,
            self.ui.authority.as_ref(),
            self.window,
            self.bounds,
            root_name,
            None,
            self.root.clone(),
        )
    }

    fn dispatch(&mut self, event: Event) {
        self.ui
            .dispatch_window_event(&mut self.app, self.window, &mut self.services, &event)
            .unwrap();
    }

    fn query(&mut self, query: PlatformTextInputQuery) -> Option<PlatformTextInputQueryResult> {
        self.ui
            .query_window_platform_text_input(
                &mut self.app,
                self.window,
                &mut self.services,
                1.0,
                &query,
            )
            .unwrap()
    }

    fn paint(&mut self) {
        let mut scene = Scene::default();
        self.ui
            .paint_window(
                &mut self.app,
                self.window,
                &mut self.services,
                self.bounds,
                &mut scene,
                1.0,
            )
            .unwrap();
        assert!(!scene.text_blob_ids().is_empty());
    }

    fn start_preedit(&mut self) {
        self.dispatch(Event::SetTextSelection {
            anchor: 5,
            focus: 1,
        });
        assert_eq!(self.custody().snapshot.selection_utf16, Some((3, 1)));
        assert_eq!(
            self.query(PlatformTextInputQuery::SelectedTextRange),
            Some(PlatformTextInputQueryResult::Range(Some(Utf16Range::new(
                1, 3,
            )))),
        );
        assert_eq!(
            self.custody().snapshot.selection_utf16,
            Some((3, 1)),
            "the platform query normalizes the range without changing its direction",
        );
        self.app.set_tick_id(TickId(10));
        self.dispatch(Event::Ime(ImeEvent::Preedit {
            text: "文".into(),
            cursor: Some((3, 0)),
        }));
        self.paint();
        let state = self.custody();
        assert!(state.snapshot.is_composing);
        assert_eq!(state.text, "a😀z");
        assert_eq!(state.composed_text, "a文😀z");
        assert_eq!(state.snapshot.selection_utf16, Some((2, 1)));
        assert_eq!(state.snapshot.marked_utf16, Some((1, 2)));
        assert!(state.timers[0].is_some());
        assert_eq!(state.routes[0], Some(TimerTarget::Node(state.node)));
        assert!(!state.live.is_empty());
        self.app.flush_effects();
    }

    fn custody(&self) -> SourceCustody {
        let current = self.current();
        let node = self.editor_node();
        let element = current.candidate.frame.instances.get(node).unwrap().element;
        let input = current.candidate.tree.controlled_text_state(node).unwrap();
        let timers = input.timers();
        SourceCustody {
            publication: current.id,
            node,
            element,
            address: input,
            revision: input.revision(),
            text: input.base_text().into(),
            composed_text: input
                .input()
                .platform_text_input_text_for_range_utf16(Utf16Range::new(0, u32::MAX))
                .unwrap(),
            focus: current.candidate.tree.focus(),
            binding: current
                .candidate
                .tree
                .text_edit_handler_for_element(element)
                .unwrap(),
            timers,
            routes: timers.map(|token| {
                token.and_then(|token| current._element_state.controlled_text_timer_target(token))
            }),
            snapshot: input.input().platform_text_input_snapshot().unwrap(),
            live: self.services.live.clone(),
            released: self.services.released.clone(),
            release_calls: self.services.release_calls,
        }
    }

    fn assert_continued(&mut self, before: &SourceCustody) {
        let after = self.custody();
        assert_ne!(after.publication, before.publication);
        assert_eq!(after.element, before.element);
        assert_eq!(
            after.address, before.address,
            "move the exact Box, not a copied editor",
        );
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.text, before.text);
        assert_eq!(after.composed_text, before.composed_text);
        assert_eq!(after.focus, Some(after.node));
        assert_eq!(after.timers, before.timers);
        assert_eq!(
            after.routes,
            after
                .timers
                .map(|token| token.map(|_| TimerTarget::Node(after.node))),
        );
        assert_eq!(after.snapshot.is_composing, before.snapshot.is_composing);
        assert_eq!(
            after.snapshot.selection_utf16,
            before.snapshot.selection_utf16,
        );
        assert_eq!(after.snapshot.marked_utf16, before.snapshot.marked_utf16);
        assert_eq!(
            after.snapshot.surrounding_text,
            before.snapshot.surrounding_text,
        );
        assert_ne!(
            after.binding.runtime_binding(),
            before.binding.runtime_binding(),
        );
        assert_eq!(
            after.binding.runtime_binding().publication_id(),
            after.publication,
        );
        assert!(!self.ui.publications.contains_key(&before.publication));
        assert!(
            self.app.flush_effects().iter().all(|effect| {
                !matches!(effect, Effect::CancelTimer { token } if before.timers.contains(&Some(*token)))
            }),
            "retiring the source must not cancel a moved editor timer",
        );

        let error = fret_runtime::ui_integration::validate_handler_request_admission(
            &self.app,
            before.binding.runtime_binding(),
            crate::authoring::TEXT_EDIT_HANDLER_KIND,
        )
        .err()
        .expect("an old publication binding cannot obtain fresh admission");
        assert!(matches!(
            error,
            WindowPublicationError::StalePublication { publication } if publication == before.publication
        ));
    }

    fn commit_preedit(&mut self) {
        self.app.set_tick_id(TickId(11));
        self.dispatch(Event::Ime(ImeEvent::Commit("文".into())));
        assert_eq!(
            self.editor
                .read(&self.app, |view| (view.value.clone(), view.edits))
                .unwrap(),
            ("a文z".into(), 2),
            "the installed handler commits exactly the original replacement range",
        );
        let state = self.custody();
        assert_eq!(state.text, "a文z");
        assert!(!state.snapshot.is_composing);
        assert_eq!(state.snapshot.selection_utf16, Some((2, 2)));
        assert_eq!(state.snapshot.marked_utf16, None);
    }

    fn close(mut self) {
        let live = self.services.live.clone();
        let release_calls = self.services.release_calls;
        let status = self
            .ui
            .close_window(&mut self.app, &mut self.services, self.window)
            .unwrap();
        assert_eq!(status.retired_publications(), 1);
        assert!(!status.recovery_required());
        assert!(self.services.live.is_empty());
        assert_eq!(self.services.release_calls - release_calls, live.len());
        assert!(live.is_subset(&self.services.released));
        assert_eq!(self.services.release_calls, self.services.released.len());
        let release_calls = self.services.release_calls;
        self.ui.shutdown(&mut self.app, &mut self.services).unwrap();
        assert_eq!(self.services.release_calls, release_calls);
        assert_eq!(self.app.restart_reason(), None);
    }
}

#[test]
fn full_republication_moves_active_editor_and_timer_then_uses_the_new_text_binding() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀z".into()));
    h.start_preedit();
    let before = h.custody();
    let token = before.timers[0].unwrap();
    h.publish().unwrap();
    h.assert_continued(&before);

    // No explicit target layout or paint precedes this first platform query.
    assert_eq!(
        h.query(PlatformTextInputQuery::SelectedTextRange),
        Some(PlatformTextInputQueryResult::Range(Some(Utf16Range::new(
            1, 2,
        )))),
    );
    let geometry = h
        .app
        .global::<WindowTextInputSnapshotService>()
        .unwrap()
        .snapshot(h.window)
        .unwrap();
    assert_eq!(geometry.selection_utf16, Some((2, 1)));
    assert!(geometry.ime_cursor_area.is_some());
    assert_eq!(
        geometry.visual.unwrap().offset_x_px,
        before.snapshot.visual.unwrap().offset_x_px,
    );
    assert_eq!(
        h.query(PlatformTextInputQuery::TextForRange {
            range: Utf16Range::new(0, u32::MAX),
        }),
        Some(PlatformTextInputQueryResult::Text(Some("a文😀z".into()))),
    );

    h.app.flush_effects();
    h.dispatch(Event::Timer { token });
    assert_eq!(h.custody().timers[0], None);
    assert_eq!(
        h.current()
            ._element_state
            .controlled_text_timer_target(token),
        None,
    );
    assert_eq!(
        h.app
            .flush_effects()
            .iter()
            .filter(|effect| {
                matches!(effect, Effect::CancelTimer { token: cancelled } if *cancelled == token)
            })
            .count(),
        1,
    );
    h.dispatch(Event::Timer { token });
    assert!(h.app.flush_effects().iter().all(|effect| {
        !matches!(effect, Effect::CancelTimer { token: cancelled } if *cancelled == token)
    }));
    h.commit_preedit();

    // The same-tick host echo remains a duplicate even across another full publication.
    h.publish().unwrap();
    h.dispatch(Event::TextInput("文".into()));
    assert_eq!(
        h.editor
            .read(&h.app, |view| (view.value.clone(), view.edits))
            .unwrap(),
        ("a文z".into(), 2),
    );
    h.close();
}

#[test]
fn changed_candidate_value_during_preedit_refuses_before_touching_source_custody() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀z".into()));
    h.start_preedit();
    let before = h.custody();
    h.editor
        .update(&mut h.app, |view, _| {
            view.value = "external replacement".into()
        })
        .unwrap();
    let error = h.publish().unwrap_err();
    assert!(matches!(
        error,
        AuthoringError::ControlledTextContinuationRejected { window } if window == h.window
    ));
    assert_eq!(h.custody(), before);
    assert_eq!(h.ui.publications.len(), 1);
    assert_eq!(h.app.restart_reason(), None);
    assert!(
        h.app
            .flush_effects()
            .iter()
            .all(|effect| !matches!(effect, Effect::CancelTimer { .. }))
    );

    // Withdraw the external candidate value without republishing the still-current source.
    h.editor
        .update(&mut h.app, |view, _| view.value = "a😀z".into())
        .unwrap();
    h.commit_preedit();
    assert_eq!(h.current().id, before.publication);
    h.close();
}

#[test]
fn foreign_entity_or_root_provenance_cannot_claim_an_active_editor() {
    for replace_entity in [true, false] {
        let mut h = Harness::new();
        h.dispatch(Event::TextInput("a😀z".into()));
        h.start_preedit();
        let before = h.custody();
        let foreign = h.app.new_entity(EditorView::new("a😀z")).unwrap();
        let error = if replace_entity {
            h.root
                .update(&mut h.app, |view, _| view.editor = foreign.clone())
                .unwrap();
            h.publish().unwrap_err()
        } else {
            h.publish_named("foreign-controlled-text-root").unwrap_err()
        };
        assert!(matches!(
            error,
            AuthoringError::ControlledTextContinuationRejected { window } if window == h.window
        ));
        assert_eq!(h.custody(), before);
        assert_eq!(h.ui.publications.len(), 1);
        assert_eq!(foreign.read(&h.app, |view| view.edits).unwrap(), 0);
        assert_eq!(h.app.restart_reason(), None);
        h.commit_preedit();
        assert_eq!(h.current().id, before.publication);
        h.close();
    }
}

#[test]
fn wrong_epoch_and_aborted_prepared_continuation_leave_the_live_source_owned() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀z".into()));
    h.start_preedit();
    let before = h.custody();
    let scope = h.current().window_scope;
    let mut frame = h.app.begin_window_publication_frame_scope();
    let authority = h.ui.authority.as_ref().unwrap();
    let draft = h.app.begin_window_publication(authority, scope).unwrap();
    h.app
        .bind_window_publication_frame_scope(authority, &draft, &mut frame)
        .unwrap();
    let cleanup = draft
        .sibling_cleanup_guard_from_publication_frame(&mut frame)
        .unwrap();
    let source = &h.ui.publications[&before.publication];
    let mut build = build_detached_window_ui(
        &mut h.app,
        &draft,
        h.window,
        scope,
        h.bounds,
        ROOT_NAME,
        cleanup,
        h.root.clone(),
        &source.placements,
        source._element_state.canonical_key_identities(),
        &source.capture_virtual_window_render_seeds().unwrap(),
        None,
    )
    .unwrap();
    let epoch = build.product_mut().code_epoch;
    build.product_mut().code_epoch = epoch.checked_next().unwrap();
    let error =
        PreparedControlledTextContinuation::authenticate(&h.app, source, build.product_mut())
            .err()
            .expect("an ordinary continuation cannot cross a code epoch");
    assert!(matches!(
        error,
        AuthoringError::ControlledTextContinuationRejected { window } if window == h.window
    ));
    assert_eq!(h.custody(), before);
    build.product_mut().code_epoch = epoch;
    let text_authority =
        PreparedControlledTextContinuation::authenticate(&h.app, source, build.product_mut())
            .unwrap();
    let (attempts, handlers, subscriptions, advertisements) = build.take_runtime_parts();
    let cleanup = build.take_cleanup_guard();
    let (runtime, build, cleanup) = h
        .app
        .prepare_window_publication_with_sibling_cleanup(
            authority,
            draft,
            attempts,
            handlers,
            subscriptions,
            build,
            cleanup,
        )
        .unwrap();
    let mut prepared = PreparedDetachedWindowUiBuild::from_parts(build, runtime, cleanup);
    prepared.flush_owner_reaping().unwrap();
    {
        let (build, runtime) = prepared.split_mut();
        build
            .product_mut()
            .candidate
            .tree
            .seal_handler_bindings(advertisements, runtime.handler_bindings())
            .unwrap();
    }
    let plan = PreparedControlledTextContinuation::prepare(
        text_authority,
        source,
        prepared.build_mut().product_mut(),
    )
    .unwrap();
    assert_eq!(
        source
            .candidate
            .tree
            .controlled_text_state(before.node)
            .unwrap() as *const _,
        before.address,
        "successful preparation must not take the source Box",
    );
    let target = prepared.build_mut().product_mut();
    let target_node = target
        .candidate
        .frame
        .instances
        .node_for_element(before.element)
        .unwrap();
    assert!(
        target
            .candidate
            .tree
            .controlled_text_state(target_node)
            .unwrap()
            .is_cold_staging()
    );
    assert_eq!(
        target
            .element_state
            .controlled_text_timer_target(before.timers[0].unwrap()),
        None,
    );
    drop(plan);
    drop(prepared);
    frame.finish().unwrap();
    assert_eq!(h.custody(), before);
    assert_eq!(h.ui.publications.len(), 1);
    assert_eq!(h.app.restart_reason(), None);
    assert!(
        h.app
            .flush_effects()
            .iter()
            .all(|effect| !matches!(effect, Effect::CancelTimer { .. }))
    );
    h.commit_preedit();
    h.close();
}

#[test]
fn unrelated_partial_placement_keeps_active_text_and_invokes_its_rebound_handler() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀z".into()));
    // A preserved description must advertise the live accepted value before composition starts.
    h.publish().unwrap();
    h.start_preedit();
    let before = h.custody();
    let old_bounds = h.current().candidate.tree.node_bounds(before.node).unwrap();
    let renders = (
        h.root.read(&h.app, |view| view.renders.get()).unwrap(),
        h.editor.read(&h.app, |view| view.renders.get()).unwrap(),
        h.sibling.read(&h.app, |view| view.renders.get()).unwrap(),
    );
    let placement = h
        .current()
        .placements
        .values()
        .find(|binding| binding.entity == h.sibling.id())
        .unwrap()
        .placement;
    h.sibling
        .update(&mut h.app, |view, _| view.height = 60.0)
        .unwrap();
    let authority = h.ui.authority.as_ref().unwrap();
    let mut store = LifecycleWindowUiStore::new();
    std::mem::swap(&mut store.publications, &mut h.ui.publications);
    std::mem::swap(
        &mut store.placement_authoring_routes,
        &mut h.ui.placement_authoring_routes,
    );
    std::mem::swap(&mut store.recovery_reporters, &mut h.reporters);
    let result = store.republish_window_exact(
        &mut h.app,
        &mut h.services,
        authority,
        h.window,
        before.publication,
        &[placement],
    );
    std::mem::swap(&mut store.publications, &mut h.ui.publications);
    std::mem::swap(
        &mut store.placement_authoring_routes,
        &mut h.ui.placement_authoring_routes,
    );
    std::mem::swap(&mut store.recovery_reporters, &mut h.reporters);
    result.unwrap();
    h.assert_continued(&before);
    assert_eq!(
        (
            h.root.read(&h.app, |view| view.renders.get()).unwrap(),
            h.editor.read(&h.app, |view| view.renders.get()).unwrap(),
            h.sibling.read(&h.app, |view| view.renders.get()).unwrap(),
        ),
        (renders.0, renders.1, renders.2 + 1),
        "only the unrelated nested View renders during the partial publication",
    );
    assert_eq!(
        h.query(PlatformTextInputQuery::SelectedTextRange),
        Some(PlatformTextInputQueryResult::Range(Some(Utf16Range::new(
            1, 2,
        )))),
    );
    let state = h.custody();
    let bounds = h.current().candidate.tree.node_bounds(state.node).unwrap();
    assert!(bounds.origin.y.0 > old_bounds.origin.y.0);
    assert!(state.snapshot.visual.unwrap().viewport_bounds.origin.y.0 >= bounds.origin.y.0);
    h.commit_preedit();
    h.dispatch(Event::TextInput("文".into()));
    assert_eq!(h.editor.read(&h.app, |view| view.edits).unwrap(), 2);
    h.close();
}

#[test]
fn frozen_u26_typing_ime_script_preserves_real_editor_state_across_two_cycles() {
    use fret_core::{KeyCode, Modifiers};

    let mut h = Harness::new();
    let owner = h.custody();
    // Independent literals describe base/composed text, composition, UTF-16 length,
    // directed selection, marked range, normalized platform selection, and accepted edits.
    let oracles = [
        ("a😀z", "a😀z", false, 4, (4, 4), None, (4, 4), 1),
        ("a😀z", "a😀z", false, 4, (4, 3), None, (3, 4), 1),
        ("a😀z", "a😀文z", true, 5, (3, 4), Some((3, 4)), (3, 4), 1),
        ("a😀文", "a😀文", false, 4, (4, 4), None, (4, 4), 2),
        ("a😀文", "a😀文候", true, 5, (4, 5), Some((4, 5)), (4, 5), 2),
        ("a😀文", "a😀文", false, 4, (4, 4), None, (4, 4), 2),
        ("a😀文!", "a😀文!", false, 5, (5, 5), None, (5, 5), 3),
        ("", "", false, 0, (0, 0), None, (0, 0), 4),
    ];

    for cycle in 0..2 {
        // Keep the frozen app script's literal inputs without importing the app or its oracle.
        let requests = [
            ("type", vec![Event::TextInput("a😀z".into())]),
            (
                "reverse_selection",
                vec![
                    Event::SetTextSelection {
                        anchor: 6,
                        focus: 1,
                    },
                    Event::KeyDown {
                        key: KeyCode::ArrowRight,
                        modifiers: Modifiers {
                            shift: true,
                            ..Default::default()
                        },
                        repeat: false,
                    },
                ],
            ),
            (
                "preedit",
                vec![
                    Event::Ime(ImeEvent::Preedit {
                        text: "文".into(),
                        cursor: Some((0, 3)),
                    }),
                    Event::TextInput("uncommitted".into()),
                ],
            ),
            (
                "commit_echo",
                vec![
                    Event::Ime(ImeEvent::Commit("文".into())),
                    Event::TextInput("文".into()),
                ],
            ),
            (
                "preedit_for_cancel",
                vec![
                    Event::Ime(ImeEvent::Preedit {
                        text: "候".into(),
                        cursor: Some((0, 3)),
                    }),
                    Event::TextInput("uncommitted".into()),
                ],
            ),
            (
                "cancel",
                vec![Event::Ime(ImeEvent::Preedit {
                    text: "".into(),
                    cursor: None,
                })],
            ),
            ("post_cancel_input", vec![Event::TextInput("!".into())]),
            (
                "clear",
                vec![
                    Event::SetTextSelection {
                        anchor: 0,
                        focus: 9,
                    },
                    Event::KeyDown {
                        key: KeyCode::Backspace,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    },
                ],
            ),
        ];
        assert_eq!(requests.len(), oracles.len());
        for (step, ((name, events), oracle)) in requests.into_iter().zip(&oracles).enumerate() {
            let &(base, composed, composing, len, selection, marked, platform_selection, edits) =
                oracle;
            let before = h.custody();
            let edits_before = h.editor.read(&h.app, |view| view.edits).unwrap();
            // All events in one request share a tick, including commit and its host echo.
            h.app.set_tick_id(TickId((cycle * 8 + step + 1) as u64));
            for event in events {
                h.dispatch(event);
            }
            let (value, accepted_edits) = h
                .editor
                .read(&h.app, |view| (view.value.clone(), view.edits))
                .unwrap();
            assert_eq!(value, base, "cycle {cycle}, step {name}: View value");
            assert_eq!(
                accepted_edits,
                cycle * 4 + edits,
                "cycle {cycle}, step {name}: accepted edits"
            );
            if accepted_edits != edits_before {
                let publication = h.publish().unwrap();
                assert_ne!(publication, before.publication);
                h.ui.layout_window(&mut h.app, h.window, &mut h.services, h.bounds, 1.0)
                    .unwrap();
            } else {
                assert_eq!(h.current().id, before.publication);
            }
            h.paint();

            let state = h.custody();
            assert_eq!(
                (state.text.as_str(), state.composed_text.as_str()),
                (base, composed),
                "cycle {cycle}, step {name}: actual editor buffers"
            );
            assert!(state.snapshot.focus_is_text_input);
            assert_eq!(
                (
                    state.snapshot.is_composing,
                    state.snapshot.text_len_utf16,
                    state.snapshot.selection_utf16,
                    state.snapshot.marked_utf16,
                ),
                (composing, len, Some(selection), marked),
                "cycle {cycle}, step {name}: direct editor snapshot"
            );
            assert_eq!(
                state.address, owner.address,
                "the same editor owns both cycles"
            );
            assert_eq!(state.element, owner.element);
            assert_eq!(state.focus, Some(state.node));
            assert_eq!(
                h.app
                    .window_publication_head(h.current().window_scope)
                    .unwrap(),
                Some(state.publication)
            );
            assert_eq!(
                state.binding.runtime_binding().publication_id(),
                state.publication
            );

            let painted = h
                .app
                .global::<WindowTextInputSnapshotService>()
                .unwrap()
                .snapshot(h.window)
                .unwrap();
            assert_eq!(
                painted, &state.snapshot,
                "paint publishes the current editor"
            );
            let visual = painted.visual.unwrap();
            let cursor = painted.ime_cursor_area.unwrap();
            let bounds = h.current().candidate.tree.node_bounds(state.node).unwrap();
            // TrackedServices supplies synthetic metrics: this proves geometry consistency,
            // not exact glyph widths, font coverage, or GPU rendering.
            for rect in [bounds, visual.viewport_bounds, visual.clip_bounds, cursor] {
                assert!(rect.origin.x.0.is_finite() && rect.origin.y.0.is_finite());
                assert!(rect.size.width.0.is_finite() && rect.size.width.0 > 0.0);
                assert!(rect.size.height.0.is_finite() && rect.size.height.0 > 0.0);
            }
            for (inner, outer) in [
                (visual.viewport_bounds, bounds),
                (visual.clip_bounds, visual.viewport_bounds),
                (cursor, bounds),
                (cursor, visual.clip_bounds),
            ] {
                assert!(
                    inner.origin.x.0 >= outer.origin.x.0
                        && inner.origin.y.0 >= outer.origin.y.0
                        && inner.origin.x.0 + inner.size.width.0
                            <= outer.origin.x.0 + outer.size.width.0
                        && inner.origin.y.0 + inner.size.height.0
                            <= outer.origin.y.0 + outer.size.height.0,
                    "cycle {cycle}, step {name}: {inner:?} must stay inside {outer:?}"
                );
            }

            assert_eq!(
                h.query(PlatformTextInputQuery::SelectedTextRange),
                Some(PlatformTextInputQueryResult::Range(Some(Utf16Range::new(
                    platform_selection.0,
                    platform_selection.1,
                )))),
                "cycle {cycle}, step {name}: normalized platform selection"
            );
            assert_eq!(
                h.custody().snapshot,
                state.snapshot,
                "the platform query must preserve the directed editor snapshot"
            );
        }
    }
    h.close();
}
