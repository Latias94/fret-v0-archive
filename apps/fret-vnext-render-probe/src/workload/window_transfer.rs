//! Shared ordinary-View fixture for the two-Window lifecycle script and correctness tests.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fret_core::{
    AppWindowId, Color, Event, MouseButton, Point, PointerEvent, PointerId, PointerType, Px, Rect,
};
use fret_host_winit::NativeLifecyclePort;
use fret_render::RenderBackend;
use fret_runtime::Entity;
use fret_runtime::entity::EntityId;
use fret_runtime::lifecycle::{
    ApplicationLifecycle, LifecycleInitialApplicationResources, LifecycleInitialWindowRequest,
    LifecycleInitialWindowResourceRootAdapter, LifecycleInitialWindowResources,
    LifecycleInitialWindowStaticBatchOpenOutcome, LifecycleInitialWindowValue, LifecyclePortError,
    LifecycleWindowRequest,
};
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
use fret_ui::element::{InsetStyle, LayoutStyle, Length, PositionStyle, SizeStyle};
use fret_ui::publication::InitialWindowUiBatchMember;
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, View, ViewCx};
use fret_ui_primitives::{column, container, pressable, row, text};
use serde::Serialize;

const LOCATION: Resource<Location> = Resource::transient(
    ResourceId::from_u128(0x0026_1101_7101),
    "probe.window-transfer.location",
    ResourceScopes::APP,
);
const STAMP: Resource<ScopeStamp> = Resource::transient(
    ResourceId::from_u128(0x0026_1101_7102),
    "probe.window-transfer.stamp",
    ResourceScopes::WINDOW,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ScopeStamp {
    pub side: usize,
    pub value: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Snapshot {
    pub initialized: bool,
    pub movable_present: bool,
    pub root_renders: u64,
    pub local_renders: u64,
    pub movable_renders: u64,
    pub local_count: u64,
    pub child_count: u64,
    pub local_scope: Option<ScopeStamp>,
    pub last_authored_movable_scope: Option<ScopeStamp>,
    pub last_movable_action_scope: Option<ScopeStamp>,
    pub move_revision: u64,
}

#[derive(Default)]
pub(crate) struct Signals {
    views: [RefCell<Snapshot>; 2],
    pub child_id: Cell<Option<EntityId>>,
    pub child_count: Cell<u64>,
    pub last_child_action_scope: Cell<Option<ScopeStamp>>,
    pub local_counts: [Cell<u64>; 2],
    pub local_drops: [Cell<u64>; 2],
    pub child_drops: Cell<u64>,
}

impl Signals {
    pub fn snapshot(&self, side: usize) -> Snapshot {
        let mut snapshot = self.views[side].borrow().clone();
        snapshot.local_count = self.local_counts[side].get();
        snapshot.child_count = self.child_count.get();
        snapshot.last_movable_action_scope = self.last_child_action_scope.get();
        snapshot
    }
}

#[derive(Default)]
struct Location {
    side: usize,
    child: Option<Entity<Movable>>,
    revision: u64,
}

pub(crate) fn app_resources() -> LifecycleInitialApplicationResources {
    let mut resources = LifecycleInitialApplicationResources::default();
    resources.push(LOCATION, Location::default());
    resources
}

fn fixed(width: f32, height: f32) -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Px(Px(width)),
            height: Length::Px(Px(height)),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn label(value: impl Into<String>, color: u32, width: f32) -> impl IntoElement {
    text(value.into())
        .color(Color::from_srgb_hex_rgb(color))
        .layout(LayoutStyle {
            position: PositionStyle::Absolute,
            inset: InsetStyle {
                left: Px(0.0).into(),
                top: Px(0.0).into(),
                ..Default::default()
            },
            ..fixed(width, 16.0)
        })
}

struct Local {
    side: usize,
    count: u64,
    signals: Rc<Signals>,
}

impl View for Local {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let scope = cx.read_resource(STAMP, |stamp| *stamp)?;
        assert_eq!(scope.side, self.side);
        let mut observed = self.signals.views[self.side].borrow_mut();
        observed.local_renders += 1;
        observed.local_scope = Some(scope);
        drop(observed);
        Ok::<_, fret_ui::AuthoringError>(
            pressable()
                .layout(fixed(320.0, 40.0))
                .on_activate(cx.listener(|view, _, _| {
                    view.count += 1;
                    view.signals.local_counts[view.side].set(view.count);
                    Ok(ActivateOutcome::none())
                }))
                .child(
                    container()
                        .fill()
                        .background(Color::from_srgb_hex_rgb(if self.side == 0 {
                            0x222936
                        } else {
                            0x30291f
                        }))
                        .child(label(
                            format!(
                                "Local {} {} / scope {}",
                                if self.side == 0 { "A" } else { "B" },
                                self.count,
                                scope.value
                            ),
                            0x6fc3f2,
                            320.0,
                        )),
                ),
        )
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.signals.local_drops[self.side].set(self.signals.local_drops[self.side].get() + 1);
    }
}

struct Movable {
    count: u64,
    signals: Rc<Signals>,
}

impl View for Movable {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let scope = cx.read_resource(STAMP, |stamp| *stamp)?;
        let mut observed = self.signals.views[scope.side].borrow_mut();
        observed.movable_renders += 1;
        observed.last_authored_movable_scope = Some(scope);
        drop(observed);
        Ok::<_, fret_ui::AuthoringError>(
            pressable()
                .layout(fixed(320.0, 40.0))
                .on_activate(cx.listener(|view, _, cx| {
                    // Read the current handler occurrence's Window scope, never the creation Window.
                    let scope = cx
                        .read_resource(STAMP, |stamp| *stamp)
                        .map_err(fret_ui::ActionFailure::from_resource_error)?;
                    view.signals.last_child_action_scope.set(Some(scope));
                    view.count += 1;
                    view.signals.child_count.set(view.count);
                    Ok(ActivateOutcome::none())
                }))
                .child(
                    container()
                        .fill()
                        .background(Color::from_srgb_hex_rgb(if scope.side == 0 {
                            0x294333
                        } else {
                            0x433829
                        }))
                        .child(label(
                            format!("Moved {} / scope {}", self.count, scope.value),
                            if scope.side == 0 { 0x3dbb99 } else { 0xf2c36f },
                            320.0,
                        )),
                ),
        )
    }
}

impl Drop for Movable {
    fn drop(&mut self) {
        self.signals
            .child_drops
            .set(self.signals.child_drops.get() + 1);
    }
}

pub(crate) struct Root {
    side: usize,
    local: Option<Entity<Local>>,
    signals: Rc<Signals>,
}

impl View for Root {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let (child, revision) = cx.read_resource(LOCATION, |location| {
            (
                if location.side == self.side {
                    location.child.clone()
                } else {
                    None
                },
                location.revision,
            )
        })?;
        let mut observed = self.signals.views[self.side].borrow_mut();
        observed.initialized = self.local.is_some();
        observed.movable_present = child.is_some();
        observed.move_revision = revision;
        observed.root_renders += 1;
        drop(observed);
        let controls = row().layout(fixed(320.0, 40.0)).children((
            pressable()
                .layout(fixed(160.0, 40.0))
                .on_activate(cx.listener(|view, _, cx| {
                    if view.local.is_none() {
                        view.local = Some(
                            cx.try_new_entity(Local {
                                side: view.side,
                                count: 0,
                                signals: Rc::clone(&view.signals),
                            })
                            .map_err(|failure| {
                                fret_ui::ActionFailure::from_entity_error(failure.into_parts().0)
                            })?,
                        );
                        let missing = cx
                            .read_resource(LOCATION, |location| location.child.is_none())
                            .map_err(fret_ui::ActionFailure::from_resource_error)?;
                        if missing {
                            let child = cx
                                .try_new_entity(Movable {
                                    count: 0,
                                    signals: Rc::clone(&view.signals),
                                })
                                .map_err(|failure| {
                                    fret_ui::ActionFailure::from_entity_error(
                                        failure.into_parts().0,
                                    )
                                })?;
                            assert!(view.signals.child_id.replace(Some(child.id())).is_none());
                            cx.update_resource(LOCATION, |location| {
                                location.side = view.side;
                                location.child = Some(child);
                            })
                            .map_err(fret_ui::ActionFailure::from_resource_error)?;
                        }
                    } else {
                        cx.update_resource(LOCATION, |location| {
                            location.side = 1 - view.side;
                            location.revision += 1;
                        })
                        .map_err(fret_ui::ActionFailure::from_resource_error)?;
                    }
                    Ok(ActivateOutcome::none())
                }))
                .child(label(
                    if self.local.is_some() {
                        "Move child"
                    } else {
                        "Set up"
                    },
                    0xd7dee9,
                    160.0,
                )),
            pressable()
                .layout(fixed(160.0, 40.0))
                .on_activate(cx.listener(|_, _, cx| {
                    cx.update_resource(STAMP, |stamp| stamp.value += 1)
                        .map_err(fret_ui::ActionFailure::from_resource_error)?;
                    Ok(ActivateOutcome::none())
                }))
                .child(label("Scope +1", 0xd7dee9, 160.0)),
        ));
        Ok::<_, fret_ui::AuthoringError>(
            container()
                .fill()
                .background(Color::from_srgb_hex_rgb(if self.side == 0 {
                    0x171b24
                } else {
                    0x241b17
                }))
                .child(
                    column().fill().children((
                        container().layout(fixed(320.0, 40.0)).child(label(
                            if self.side == 0 {
                                "Window A"
                            } else {
                                "Window B"
                            },
                            0xd7dee9,
                            320.0,
                        )),
                        controls,
                        container()
                            .layout(fixed(320.0, 40.0))
                            .optional_child(self.local.clone()),
                        container().layout(fixed(320.0, 40.0)).optional_child(child),
                    )),
                ),
        )
    }
}

pub(crate) type Request = LifecycleInitialWindowRequest<
    LifecycleInitialWindowValue<Root>,
    LifecycleInitialWindowResourceRootAdapter<Root>,
>;

pub(crate) type Startup = LifecycleInitialWindowStaticBatchOpenOutcome<Request, LifecyclePortError>;

pub(crate) fn publish<B: RenderBackend>(
    lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<B>>,
    id: AppWindowId,
    side: usize,
    signals: Rc<Signals>,
    bounds: Rect,
) -> Startup
where
    B::Error: std::fmt::Debug,
{
    assert!(side < 2);
    let mut resources = LifecycleInitialWindowResources::default();
    resources.push(
        STAMP,
        ScopeStamp {
            side,
            value: if side == 0 { 11 } else { 22 },
        },
    );
    let request: Request = LifecycleInitialWindowRequest::new(
        LifecycleWindowRequest::new(
            id,
            ScopeKey::from_u128(0x0026_1101_7200 + side as u128),
            "Window transfer",
            None,
        ),
        LifecycleInitialWindowValue::new(
            Root {
                side,
                local: None,
                signals,
            },
            resources,
        ),
    );
    lifecycle.open_initial_window_static_batch(request, |cx| {
        let window = cx.window(0).expect("one staged transfer Window");
        let root = cx
            .take_static_roots::<Request>()
            .expect("one concrete transfer Root");
        let (port, authorization) = cx.take_port_and_ui_authorization().unwrap();
        let member: InitialWindowUiBatchMember<
            Root,
            LifecycleInitialWindowValue<Root>,
            LifecycleInitialWindowResourceRootAdapter<Root>,
        > = InitialWindowUiBatchMember::new(
            window.platform_window(),
            bounds,
            "transfer-root",
            root,
        );
        port.ui_mut()
            .publish_initial_window_static_batch(authorization, member, false)
            .into_lifecycle_outcome(|_| LifecyclePortError::new(0x26_7103))
    })
}

#[cfg(test)]
pub(crate) fn open<B: RenderBackend>(
    lifecycle: &mut ApplicationLifecycle<NativeLifecyclePort<B>>,
    id: AppWindowId,
    side: usize,
    signals: Rc<Signals>,
) -> fret_runtime::lifecycle::LifecycleWindowId
where
    B::Error: std::fmt::Debug,
{
    let outcome = publish(
        lifecycle,
        id,
        side,
        signals,
        Rect::new(Point::default(), fret_core::Size::new(Px(320.0), Px(240.0))),
    );
    match outcome {
        fret_runtime::lifecycle::LifecycleInitialWindowStaticOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
            windows[0]
        }
        _ => panic!("the transfer Window must commit through the existing static owner"),
    }
}

pub(crate) fn click(x: f32, y: f32) -> Vec<Event> {
    let position = Point::new(Px(x), Px(y));
    vec![
        Event::Pointer(PointerEvent::Down {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
        Event::Pointer(PointerEvent::Up {
            pointer_id: PointerId(1),
            position,
            button: MouseButton::Left,
            modifiers: Default::default(),
            is_click: true,
            click_count: 1,
            pointer_type: PointerType::Mouse,
        }),
    ]
}
