use crate::ui::snippets::sonner::*;

use std::sync::Arc;

use fret_core::{
    AppWindowId, Event, KeyCode, Modifiers, MouseButton, MouseButtons, NodeId, Point, PointerEvent,
    PointerId, PointerType, Px, Rect, Scene, SemanticsNode, SemanticsRole, Size,
};
use fret_runtime::{Application, Effect, FrameId, Model, TickId};
use fret_ui::UiTree;
use fret_ui_kit::{IntoUiElement, OverlayController, OverlayStackEntryKind};
use fret_ui_shadcn::facade as shadcn;

// Follow the shadcn overlay/render_flow frame sequence with deterministic service doubles.
// These tests exercise the retained UI tree and real input dispatch, without a native window/GPU.
#[derive(Default)]
struct FakeServices {
    registered_svgs: Vec<Vec<u8>>,
}

impl fret_core::TextService for FakeServices {
    fn prepare(
        &mut self,
        _input: &fret_core::TextInput,
        _constraints: fret_core::TextConstraints,
    ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
        (
            fret_core::TextBlobId::default(),
            fret_core::TextMetrics {
                size: Size::new(Px(10.0), Px(10.0)),
                baseline: Px(8.0),
            },
        )
    }

    fn release(&mut self, _blob: fret_core::TextBlobId) {}
}

impl fret_core::PathService for FakeServices {
    fn prepare(
        &mut self,
        _commands: &[fret_core::PathCommand],
        _style: fret_core::PathStyle,
        _constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        (
            fret_core::PathId::default(),
            fret_core::PathMetrics::default(),
        )
    }

    fn release(&mut self, _path: fret_core::PathId) {}
}

impl fret_core::SvgService for FakeServices {
    fn register_svg(&mut self, bytes: &[u8]) -> fret_core::SvgId {
        self.registered_svgs.push(bytes.to_vec());
        fret_core::SvgId::default()
    }

    fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
        true
    }
}

impl fret_core::MaterialService for FakeServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        Ok(fret_core::MaterialId::default())
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug)]
enum Snippet {
    Demo,
    Description,
    Usage,
    Extras,
    Types,
    Position,
}

#[derive(Clone, Copy, Debug)]
enum Activation {
    Pointer,
    Enter,
    Space,
}

const ACTIVATIONS: [Activation; 3] = [Activation::Pointer, Activation::Enter, Activation::Space];
const DEFAULT_OWNER: &str = "listener-test-default-owner";
const OTHER_OWNER: &str = "listener-test-other-owner";
const OTHER_TOASTER: &str = "listener-test-other-toaster";
const LOCAL_PROBE: &str = "listener-test-local-owner-probe";

struct RenderedSnippet {
    app: Application,
    ui: UiTree,
    services: FakeServices,
    window: AppWindowId,
    bounds: Rect,
    frame: u64,
    snippet: Snippet,
    last_action: Option<Model<Arc<str>>>,
    position: Option<Model<shadcn::ToastPosition>>,
    effects: Vec<Effect>,
}

impl RenderedSnippet {
    fn new(snippet: Snippet) -> Self {
        let mut app = Application::new();
        fret_app::install_default_ui_services(&mut app).expect("default UI services");
        shadcn::themes::apply_shadcn_new_york(
            &mut app,
            shadcn::themes::ShadcnBaseColor::Neutral,
            shadcn::themes::ShadcnColorScheme::Light,
        );
        app.with_global_mut(fret_icons::IconRegistry::default, |icons, _app| {
            fret_icons_lucide::register_icons(icons);
        });
        let window = AppWindowId::default();
        let sonner = shadcn::Sonner::global(&mut app);
        sonner.toast(
            &mut app,
            window,
            shadcn::ToastRequest::new("default owner sentinel").duration(None),
        );
        sonner.toast(
            &mut app,
            window,
            shadcn::ToastRequest::new("other owner sentinel")
                .toaster_id(OTHER_TOASTER)
                .duration(None),
        );
        // Address the expected owner independently of the snippet request helper/constant.
        sonner.toast(
            &mut app,
            window,
            shadcn::ToastRequest::new("local owner probe")
                .toaster_id("ui-gallery-sonner-local")
                .position(shadcn::ToastPosition::BottomCenter)
                .test_id(LOCAL_PROBE)
                .duration(None),
        );
        let mut ui = UiTree::new();
        ui.set_window(window);
        let mut rendered = Self {
            app,
            ui,
            services: FakeServices::default(),
            window,
            bounds: Rect::new(
                Point::new(Px(0.0), Px(0.0)),
                Size::new(Px(1000.0), Px(700.0)),
            ),
            frame: 0,
            snippet,
            last_action: None,
            position: None,
            effects: Vec::new(),
        };
        rendered.render_frame();
        rendered.render_frame();
        rendered.assert_sentinel(DEFAULT_OWNER, "default owner sentinel");
        rendered.assert_sentinel(OTHER_OWNER, "other owner sentinel");
        let local_root = rendered.owner_root("Notifications");
        assert!(
            rendered
                .ui
                .is_descendant(local_root, rendered.node(LOCAL_PROBE))
        );
        assert!(rendered.has_text(local_root, "local owner probe"));
        rendered.assert_counts(3, 0);
        rendered.assert_last_action("<none>");
        rendered.effects.clear();
        rendered.services.registered_svgs.clear();
        rendered.app.take_changed_models();
        rendered
    }

    fn render_frame(&mut self) {
        self.frame += 1;
        self.app.set_frame_id(FrameId(self.frame));
        self.app.set_tick_id(TickId(self.frame));
        OverlayController::begin_frame(&mut self.app, self.window);
        let snippet = self.snippet;
        let mut last_action = None;
        let mut position = None;
        let root = fret_ui::declarative::render_root(
            &mut self.ui,
            &mut self.app,
            &mut self.services,
            self.window,
            self.bounds,
            "sonner-listener-owner-tests",
            |cx| {
                last_action = Some(last_action_model(cx));
                position = Some(position_model(cx));
                let body = match snippet {
                    Snippet::Demo => demo::render(cx).into_element(cx),
                    Snippet::Description => description::render(cx).into_element(cx),
                    Snippet::Usage => usage::render(cx).into_element(cx),
                    Snippet::Extras => extras::render(cx).into_element(cx),
                    Snippet::Types => types::render(cx).into_element(cx),
                    Snippet::Position => position::render(cx).into_element(cx),
                };
                let local = local_toaster(cx).into_element(cx);
                let default = cx.keyed("default-toaster", |cx| {
                    shadcn::Toaster::new()
                        .position(shadcn::ToastPosition::BottomLeft)
                        .container_aria_label(DEFAULT_OWNER)
                        .into_element(cx)
                });
                let other = cx.keyed("other-toaster", |cx| {
                    shadcn::Toaster::new()
                        .id(OTHER_TOASTER)
                        .position(shadcn::ToastPosition::BottomRight)
                        .container_aria_label(OTHER_OWNER)
                        .into_element(cx)
                });
                vec![body, local, default, other]
            },
        );
        self.last_action = last_action;
        self.position = position;
        self.ui.set_root(root);
        OverlayController::render(
            &mut self.ui,
            &mut self.app,
            &mut self.services,
            self.window,
            self.bounds,
        );
        self.ui.request_semantics_snapshot();
        self.ui
            .layout_all(&mut self.app, &mut self.services, self.bounds, 1.0);
        // CPU scene construction also exercises status icon resource selection.
        self.ui.paint_all(
            &mut self.app,
            &mut self.services,
            self.bounds,
            &mut Scene::default(),
            1.0,
        );
        self.effects.extend(self.app.flush_effects());
    }

    fn dispatch(&mut self, event: Event) {
        self.ui
            .dispatch_event(&mut self.app, &mut self.services, &event);
        self.render_frame();
    }

    fn nodes(&self) -> &[SemanticsNode] {
        &self
            .ui
            .semantics_snapshot()
            .expect("rendered semantics")
            .nodes
    }

    fn node(&self, test_id: &str) -> NodeId {
        self.nodes()
            .iter()
            .find(|node| node.test_id.as_deref() == Some(test_id))
            .unwrap_or_else(|| panic!("missing control {test_id} in {:?}", self.snippet))
            .id
    }

    fn activate(&mut self, test_id: &str, activation: Activation) {
        let node = self.node(test_id);
        self.activate_node(node, activation);
    }

    fn activate_node(&mut self, node: NodeId, activation: Activation) {
        match activation {
            Activation::Pointer => {
                let bounds = self
                    .ui
                    .debug_node_visual_bounds(node)
                    .expect("control bounds");
                let position = Point::new(
                    Px(bounds.origin.x.0 + bounds.size.width.0 * 0.5),
                    Px(bounds.origin.y.0 + bounds.size.height.0 * 0.5),
                );
                self.dispatch(Event::Pointer(PointerEvent::Down {
                    position,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }));
                self.dispatch(Event::Pointer(PointerEvent::Up {
                    position,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    is_click: true,
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }));
            }
            Activation::Enter | Activation::Space => {
                self.ui.set_focus(Some(node));
                self.render_frame();
                assert_eq!(
                    self.ui.focus(),
                    Some(node),
                    "control must retain keyboard focus"
                );
                let key = match activation {
                    Activation::Enter => KeyCode::Enter,
                    Activation::Space => KeyCode::Space,
                    Activation::Pointer => unreachable!(),
                };
                self.dispatch(Event::KeyDown {
                    key,
                    modifiers: Modifiers::default(),
                    repeat: false,
                });
                self.dispatch(Event::KeyUp {
                    key,
                    modifiers: Modifiers::default(),
                });
            }
        }
    }

    fn owner_root(&mut self, label: &str) -> NodeId {
        let viewports: Vec<_> = self
            .nodes()
            .iter()
            .filter(|node| {
                node.role == SemanticsRole::Viewport && node.label.as_deref() == Some(label)
            })
            .map(|node| node.id)
            .collect();
        assert_eq!(viewports.len(), 1, "one live viewport for owner {label}");
        let layer = self.ui.node_layer(viewports[0]).expect("viewport layer");
        let root = self.ui.layer_root(layer).expect("owner layer root");
        let root_element = self
            .ui
            .debug_node_element(root)
            .expect("overlay root identity");
        let snapshot =
            OverlayController::stack_snapshot_for_window(&self.ui, &mut self.app, self.window);
        assert!(
            snapshot.stack.iter().any(|entry| {
                entry.kind == OverlayStackEntryKind::ToastLayer
                    && entry.visible
                    && entry.id.is_some_and(|id| {
                        fret_ui::elements::global_root(
                            self.window,
                            &OverlayController::toast_layer_root_name(id),
                        ) == root_element
                    })
            }),
            "viewport must belong to a visible toast owner: {label}"
        );
        root
    }

    fn alerts(&self, root: NodeId) -> Vec<NodeId> {
        self.nodes()
            .iter()
            .filter(|node| {
                node.role == SemanticsRole::Alert && self.ui.is_descendant(root, node.id)
            })
            .map(|node| node.id)
            .collect()
    }

    fn has_text(&self, root: NodeId, text: &str) -> bool {
        self.nodes()
            .iter()
            .any(|node| self.ui.is_descendant(root, node.id) && node.label.as_deref() == Some(text))
    }

    fn assert_sentinel(&mut self, owner: &str, title: &str) {
        let root = self.owner_root(owner);
        let alerts = self.alerts(root);
        assert_eq!(
            alerts.len(),
            1,
            "unrelated owner {owner} must keep only its sentinel"
        );
        assert!(
            self.has_text(alerts[0], title),
            "sentinel retained by owner {owner}"
        );
    }

    fn local_alert(&mut self) -> NodeId {
        self.assert_sentinel(DEFAULT_OWNER, "default owner sentinel");
        self.assert_sentinel(OTHER_OWNER, "other owner sentinel");
        // This is the real local_toaster above; the two control owners have distinct labels.
        let root = self.owner_root("Notifications");
        let alerts = self.alerts(root);
        let probe = self.node(LOCAL_PROBE);
        assert!(
            self.ui.is_descendant(root, probe),
            "literal local-owner probe shares the owner"
        );
        assert_eq!(
            alerts.len(),
            2,
            "the gallery local owner keeps its probe and one new toast"
        );
        self.assert_counts(4, 0);
        *alerts
            .iter()
            .find(|&&node| node != probe)
            .expect("activated snippet toast")
    }

    fn assert_counts(&mut self, open: usize, removing: usize) {
        // ToastStore exposes counts, but not per-toast request fields outside fret-ui-kit.
        let store = OverlayController::toast_store(&mut self.app);
        let counts = self
            .app
            .models()
            .read(&store, |store| store.window_counts(self.window))
            .expect("real toast store counts");
        assert_eq!(
            (counts.total, counts.open, counts.removing),
            (open + removing, open, removing)
        );
    }

    fn finish_dismissal(&mut self, dismissed_test_id: &str) {
        self.assert_counts(3, 1);
        let timers: Vec<_> = self
            .effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::SetTimer {
                    window,
                    token,
                    repeat: None,
                    ..
                } if *window == Some(self.window) => Some(*token),
                _ => None,
            })
            .collect();
        assert_eq!(timers.len(), 1, "one removal timer for the activated toast");
        self.dispatch(Event::Timer { token: timers[0] });
        self.assert_counts(3, 0);
        assert!(
            !self
                .nodes()
                .iter()
                .any(|node| node.test_id.as_deref() == Some(dismissed_test_id)),
            "the activated toast {dismissed_test_id} must leave the current publication; remaining alerts: {:?}",
            self.nodes()
                .iter()
                .filter(|node| node.role == SemanticsRole::Alert)
                .map(|node| (&node.test_id, &node.label, node.bounds))
                .collect::<Vec<_>>()
        );
        self.assert_sentinel(DEFAULT_OWNER, "default owner sentinel");
        self.assert_sentinel(OTHER_OWNER, "other owner sentinel");
        let owner = self.owner_root("Notifications");
        let probe = self.node(LOCAL_PROBE);
        assert!(self.ui.is_descendant(owner, probe));
        assert_eq!(
            self.alerts(owner),
            vec![probe],
            "the local owner must retain its probe after removing only the activated toast"
        );
    }

    fn assert_last_action(&self, expected: &str) {
        let actual = self
            .app
            .models()
            .get_cloned(self.last_action.as_ref().expect("last action model"))
            .expect("last action value");
        assert_eq!(actual.as_ref(), expected);
    }

    fn contains_kind(&mut self, root: NodeId, kind: &str) -> bool {
        let mut pending = vec![root];
        while let Some(node) = pending.pop() {
            if self
                .ui
                .debug_declarative_instance_kind(&mut self.app, self.window, node)
                == Some(kind)
            {
                return true;
            }
            pending.extend(self.ui.children(node));
        }
        false
    }

    fn assert_status_icon(&self, icon: &'static str) {
        let expected = self
            .app
            .global::<fret_icons::FrozenIconRegistry>()
            .expect("frozen icon registry")
            .resolve(&fret_icons::IconId::new(icon))
            .expect("registered status icon");
        assert!(
            self.services
                .registered_svgs
                .iter()
                .any(|bytes| bytes.as_slice() == expected.as_bytes()),
            "render must request the expected status SVG: {icon}"
        );
    }
}

#[test]
fn message_snippet_activations_preserve_local_owner_options_and_last_action() {
    let cases = [
        (
            Snippet::Demo,
            "ui-gallery-sonner-demo-show",
            "sonner.demo.show",
            "Event has been created",
            Some("Sunday, December 03, 2023 at 9:00 AM"),
            Some("Undo"),
        ),
        (
            Snippet::Description,
            "ui-gallery-sonner-description-show",
            "sonner.description.show",
            "Event has been created",
            Some("Monday, January 3rd at 6:00pm"),
            None,
        ),
        (
            Snippet::Usage,
            "ui-gallery-sonner-usage",
            "sonner.usage.show",
            "Event has been created.",
            None,
            None,
        ),
        (
            Snippet::Extras,
            "ui-gallery-sonner-extras-action",
            "sonner.extras.action",
            "Event has been created",
            None,
            Some("Undo"),
        ),
        (
            Snippet::Extras,
            "ui-gallery-sonner-extras-cancel",
            "sonner.extras.cancel",
            "Event has been created",
            None,
            Some("Cancel"),
        ),
        (
            Snippet::Extras,
            "ui-gallery-sonner-demo-show-swipe",
            "sonner.extras.swipe_dismiss",
            "Swipe to dismiss",
            Some("Drag up to dismiss (pinned)"),
            None,
        ),
    ];
    for activation in ACTIVATIONS {
        for (snippet, control, last_action, title, description, action_label) in cases {
            let mut rendered = RenderedSnippet::new(snippet);
            rendered.activate(control, activation);
            let alert = rendered.local_alert();
            let alert_test_id = rendered
                .nodes()
                .iter()
                .find(|node| node.id == alert)
                .and_then(|node| node.test_id.clone())
                .expect("toast's stable request identity");
            assert!(
                rendered.has_text(alert, title),
                "{snippet:?} {activation:?}: toast title"
            );
            if let Some(description) = description {
                assert!(
                    rendered.has_text(alert, description),
                    "retained request description"
                );
            }
            rendered.assert_last_action(last_action);
            assert!(!rendered.contains_kind(alert, "Spinner"));
            assert!(
                !rendered.contains_kind(alert, "SvgIcon"),
                "default message variant"
            );
            let buttons: Vec<_> = rendered
                .nodes()
                .iter()
                .filter(|node| {
                    node.role == SemanticsRole::Button && rendered.ui.is_descendant(alert, node.id)
                })
                .map(|node| (node.id, node.label.clone().expect("toast button label")))
                .collect();
            assert_eq!(
                buttons
                    .iter()
                    .map(|(_, label)| label.as_str())
                    .collect::<Vec<_>>(),
                action_label.into_iter().collect::<Vec<_>>()
            );
            let pinned = last_action == "sonner.extras.swipe_dismiss";
            assert_eq!(
                rendered
                    .effects
                    .iter()
                    .any(|effect| matches!(effect, Effect::SetTimer { .. })),
                !pinned,
                "request duration must preserve pinned/default timer behavior"
            );
            if pinned {
                assert_eq!(rendered.node("ui-gallery-sonner-demo-toast-swipe"), alert);
                for _ in 0..24 {
                    rendered.render_frame();
                }
                rendered.effects.clear();
                let bounds = rendered
                    .ui
                    .debug_node_visual_bounds(alert)
                    .expect("pinned toast bounds");
                let start = Point::new(
                    Px(bounds.origin.x.0 + bounds.size.width.0 * 0.5),
                    Px(bounds.origin.y.0 + bounds.size.height.0 * 0.5),
                );
                let end = Point::new(start.x, Px(start.y.0 - 160.0));
                rendered.dispatch(Event::Pointer(PointerEvent::Down {
                    position: start,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }));
                rendered.dispatch(Event::Pointer(PointerEvent::Move {
                    position: end,
                    buttons: MouseButtons {
                        left: true,
                        ..Default::default()
                    },
                    modifiers: Modifiers::default(),
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }));
                rendered.dispatch(Event::Pointer(PointerEvent::Up {
                    position: end,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    is_click: false,
                    click_count: 1,
                    pointer_id: PointerId(1),
                    pointer_type: PointerType::Mouse,
                }));
                rendered.finish_dismissal(&alert_test_id);
                rendered.assert_last_action(last_action);
            }
            if let Some((button, _)) = buttons.first() {
                rendered.effects.clear();
                rendered.activate_node(*button, Activation::Enter);
                let commands: Vec<_> = rendered
                    .effects
                    .iter()
                    .filter_map(|effect| match effect {
                        Effect::Command { window, command } => Some((*window, command.clone())),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    commands,
                    vec![(
                        Some(rendered.window),
                        fret_runtime::CommandId::from("ui_gallery.toast.action")
                    )],
                    "action/cancel must emit exactly the original command once"
                );
                rendered.finish_dismissal(&alert_test_id);
                rendered.assert_last_action(last_action);
            }
        }
    }
}

#[test]
fn status_activations_render_the_requested_variant_in_the_local_owner() {
    let cases = [
        ("default", "Event has been created", None),
        (
            "success",
            "Event has been created",
            Some("lucide.circle-check"),
        ),
        (
            "info",
            "Be at the area 10 minutes before the event time",
            Some("lucide.info"),
        ),
        (
            "warning",
            "Event start time cannot be earlier than 8am",
            Some("lucide.triangle-alert"),
        ),
        (
            "error",
            "Event has not been created",
            Some("lucide.octagon-x"),
        ),
    ];
    for activation in ACTIVATIONS {
        for (status, title, icon) in cases {
            let mut rendered = RenderedSnippet::new(Snippet::Types);
            rendered.activate(&format!("ui-gallery-sonner-types-{status}"), activation);
            let alert = rendered.local_alert();
            assert!(
                rendered.has_text(alert, title),
                "{status} {activation:?}: title"
            );
            rendered.assert_last_action(&format!("sonner.types.{status}"));
            assert!(!rendered.contains_kind(alert, "Spinner"));
            assert_eq!(rendered.contains_kind(alert, "SvgIcon"), icon.is_some());
            if let Some(icon) = icon {
                rendered.assert_status_icon(icon);
            }
            assert!(
                rendered
                    .effects
                    .iter()
                    .any(|effect| matches!(effect, Effect::SetTimer { .. }))
            );
        }
    }
}

#[test]
fn promise_resolves_the_original_local_toast_and_can_start_again() {
    for activation in ACTIVATIONS {
        let mut rendered = RenderedSnippet::new(Snippet::Types);
        rendered.activate("ui-gallery-sonner-types-promise", activation);
        let alert = rendered.local_alert();
        let identity = rendered
            .ui
            .debug_node_element(alert)
            .expect("loading toast identity");
        assert!(rendered.has_text(alert, "Loading..."));
        assert!(rendered.contains_kind(alert, "Spinner"));
        assert!(!rendered.contains_kind(alert, "SvgIcon"));
        rendered.assert_last_action("sonner.types.promise.start");
        assert!(
            !rendered
                .effects
                .iter()
                .any(|effect| matches!(effect, Effect::SetTimer { .. })),
            "loading toast must suppress auto-close"
        );

        // The callback changes the toast store, shared readout, and its private pending slot.
        let store = OverlayController::toast_store(&mut rendered.app);
        let last_action = rendered
            .last_action
            .as_ref()
            .expect("shared readout model")
            .id();
        let position = rendered
            .position
            .as_ref()
            .expect("shared position model")
            .id();
        let pending: Vec<_> = rendered
            .app
            .take_changed_models()
            .into_iter()
            .filter(|id| *id != store.id() && *id != last_action && *id != position)
            .collect();
        assert_eq!(
            pending.len(),
            1,
            "exactly one callback-owned pending model changed"
        );
        let pending_model = pending[0];
        let toast_id = rendered
            .app
            .models()
            .read_by_id::<Option<shadcn::ToastId>, _>(pending_model, |value| *value)
            .expect("actual callback-updated pending model")
            .expect("first activation stores its returned toast ID");
        assert_eq!(rendered.node(&format!("toast-entry-{}", toast_id.0)), alert);

        rendered.effects.clear();
        rendered.activate("ui-gallery-sonner-types-promise", activation);
        let resolved = rendered.local_alert();
        assert_eq!(
            rendered.ui.debug_node_element(resolved),
            Some(identity),
            "upsert preserves toast identity"
        );
        assert_eq!(
            rendered.node(&format!("toast-entry-{}", toast_id.0)),
            resolved
        );
        assert!(rendered.has_text(resolved, "Event has been created"));
        assert!(!rendered.has_text(resolved, "Loading..."));
        assert!(!rendered.contains_kind(resolved, "Spinner"));
        assert!(rendered.contains_kind(resolved, "SvgIcon"));
        rendered.assert_status_icon("lucide.circle-check");
        rendered.assert_last_action("sonner.types.promise.resolve");
        assert_eq!(
            rendered
                .app
                .models()
                .read_by_id::<Option<shadcn::ToastId>, _>(pending_model, |value| *value)
                .expect("pending promise model after resolve"),
            None
        );
        // The existing success update preserves the explicitly pinned promise duration.
        assert!(
            !rendered
                .effects
                .iter()
                .any(|effect| matches!(effect, Effect::SetTimer { .. })),
            "resolving a pinned promise must preserve its existing duration"
        );

        rendered.activate("ui-gallery-sonner-types-promise", activation);
        let next_id = rendered
            .app
            .models()
            .read_by_id::<Option<shadcn::ToastId>, _>(pending_model, |value| *value)
            .expect("same pending model after restarting")
            .expect("third activation starts a new promise");
        assert_ne!(next_id, toast_id);
        let next = rendered.node(&format!("toast-entry-{}", next_id.0));
        let owner = rendered.owner_root("Notifications");
        assert!(rendered.ui.is_descendant(owner, next));
        assert_eq!(rendered.alerts(owner).len(), 3);
        assert!(rendered.has_text(next, "Loading..."));
        assert!(rendered.contains_kind(next, "Spinner"));
        assert_eq!(rendered.ui.debug_node_element(resolved), Some(identity));
        rendered.assert_sentinel(DEFAULT_OWNER, "default owner sentinel");
        rendered.assert_sentinel(OTHER_OWNER, "other owner sentinel");
        rendered.assert_counts(5, 0);
        rendered.assert_last_action("sonner.types.promise.start");
    }
}

#[test]
fn six_position_controls_update_the_shared_model_and_local_toast_placement() {
    use shadcn::ToastPosition::*;
    let cases = [
        ("top-left", TopLeft),
        ("top-center", TopCenter),
        ("top-right", TopRight),
        ("bottom-left", BottomLeft),
        ("bottom-center", BottomCenter),
        ("bottom-right", BottomRight),
    ];
    for activation in ACTIVATIONS {
        for (key, position) in cases {
            let mut rendered = RenderedSnippet::new(Snippet::Position);
            rendered.activate(&format!("ui-gallery-sonner-position-{key}"), activation);
            let alert = rendered.local_alert();
            assert!(rendered.has_text(alert, "Event has been created"));
            assert!(rendered.has_text(alert, &format!("position: {key}")));
            rendered.assert_last_action(&format!("sonner.position.{key}"));
            assert_eq!(
                rendered
                    .app
                    .models()
                    .get_copied(rendered.position.as_ref().expect("position model")),
                Some(position)
            );
            assert!(
                rendered.nodes().iter().any(|node| {
                    node.label.as_deref()
                        == Some(format!("Current toaster position: {key}").as_str())
                }),
                "position preview must rerender from the updated model"
            );
            // Let the entry motion settle before checking actual viewport-relative geometry.
            for _ in 0..24 {
                rendered.render_frame();
            }
            let alert = rendered.local_alert();
            let bounds = rendered
                .ui
                .debug_node_visual_bounds(alert)
                .expect("local toast bounds");
            let owner = rendered.owner_root("Notifications");
            let owner_bounds = rendered.ui.debug_node_bounds(owner);
            let layout_bounds = rendered.ui.debug_node_bounds(alert);
            let center_x = bounds.origin.x.0 + bounds.size.width.0 * 0.5;
            let center_y = bounds.origin.y.0 + bounds.size.height.0 * 0.5;
            match position {
                TopLeft | BottomLeft => assert!(center_x < rendered.bounds.size.width.0 * 0.4),
                TopCenter | BottomCenter => {
                    assert!((center_x - rendered.bounds.size.width.0 * 0.5).abs() < 2.0)
                }
                TopRight | BottomRight => assert!(center_x > rendered.bounds.size.width.0 * 0.6),
            }
            match position {
                TopLeft | TopCenter | TopRight => {
                    assert!(
                        center_y < rendered.bounds.size.height.0 * 0.3,
                        "{key} {activation:?}: bounds={bounds:?}, layout={layout_bounds:?}, owner={owner_bounds:?}, window={:?}",
                        rendered.bounds
                    )
                }
                BottomLeft | BottomCenter | BottomRight => {
                    assert!(
                        center_y > rendered.bounds.size.height.0 * 0.7,
                        "{key} {activation:?}: bounds={bounds:?}, layout={layout_bounds:?}, owner={owner_bounds:?}, window={:?}",
                        rendered.bounds
                    )
                }
            }
        }
    }
}
