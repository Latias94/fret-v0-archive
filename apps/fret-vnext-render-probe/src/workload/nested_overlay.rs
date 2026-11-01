use std::cell::{Cell, RefCell};
use std::rc::Rc;

use fret_core::{Color, Px};
use fret_ui::element::{LayoutStyle, Length, SizeStyle};
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, View, ViewCx};
use fret_ui_primitives::{DialogDismissReason, column, container, dialog, pressable, text};

use super::fixed_height;
use crate::report::{OverlayDismissal, OverlaySnapshot};

pub(crate) struct Panel {
    value: OverlaySnapshot,
    observed: Rc<RefCell<OverlaySnapshot>>,
    renders: Rc<Cell<u64>>,
    pub(super) scene_revision: u64,
    scene_observed: Rc<Cell<u64>>,
}

impl Panel {
    pub(super) fn new(
        observed: Rc<RefCell<OverlaySnapshot>>,
        renders: Rc<Cell<u64>>,
        scene_revision: u64,
        scene_observed: Rc<Cell<u64>>,
    ) -> Self {
        Self {
            value: OverlaySnapshot::default(),
            observed,
            renders,
            scene_revision,
            scene_observed,
        }
    }
}

fn state(panel: &mut Panel) -> &mut OverlaySnapshot {
    &mut panel.value
}

fn dismissal(reason: DialogDismissReason) -> OverlayDismissal {
    match reason {
        DialogDismissReason::Escape => OverlayDismissal::Escape,
        DialogDismissReason::OutsidePress => OverlayDismissal::OutsidePress,
    }
}

fn content_size(width: f32, height: f32) -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Px(Px(width)),
            height: Length::Px(Px(height)),
            ..Default::default()
        },
        ..Default::default()
    }
}

impl View for Panel {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        self.scene_observed.set(self.scene_revision);
        let value = self.value;
        self.observed.replace(value);
        let child = dialog(
            value.child_open,
            pressable()
                .layout(fixed_height(40.0))
                .test_id("probe.overlay.child-trigger")
                .on_activate(cx.listener(|panel, _, _| {
                    state(panel).child_open = true;
                    Ok(ActivateOutcome::none())
                }))
                .child(text("Open child")),
            container()
                .fill()
                .background(Color::from_srgb_hex_rgb(0x302018)),
            container()
                .layout(content_size(120.0, 80.0))
                .background(Color::from_srgb_hex_rgb(0x246345))
                .child(
                    column().fill().children((
                        pressable()
                            .layout(fixed_height(40.0))
                            .test_id("probe.overlay.child-action")
                            .on_activate(cx.listener(|panel, _, _| {
                                state(panel).child_actions += 1;
                                Ok(ActivateOutcome::none())
                            }))
                            .child(text(format!("Child action {}", value.child_actions))),
                        pressable()
                            .layout(fixed_height(40.0))
                            .test_id("probe.overlay.child-close")
                            .on_activate(cx.listener(|panel, _, _| {
                                let value = state(panel);
                                value.child_open = false;
                                value.child_closes += 1;
                                Ok(ActivateOutcome::none())
                            }))
                            .child(text("Close child")),
                    )),
                ),
        )
        .on_dismiss(cx.listener(|panel, reason, _| {
            let value = state(panel);
            value.child_open = false;
            value.child_dismissals += 1;
            value.child_last_dismissal = Some(dismissal(reason));
            Ok(ActivateOutcome::none())
        }));
        dialog(
            value.parent_open,
            pressable()
                .layout(fixed_height(40.0))
                .test_id("probe.overlay.parent-trigger")
                .on_activate(cx.listener(|panel, _, _| {
                    state(panel).parent_open = true;
                    Ok(ActivateOutcome::none())
                }))
                .child(text("Open parent")),
            container()
                .fill()
                .background(Color::from_srgb_hex_rgb(0x101820)),
            container()
                .layout(content_size(240.0, 160.0))
                .background(Color::from_srgb_hex_rgb(0x234369))
                .child(
                    column().fill().children((
                        pressable()
                            .layout(fixed_height(40.0))
                            .test_id("probe.overlay.parent-action")
                            .on_activate(cx.listener(|panel, _, _| {
                                state(panel).parent_actions += 1;
                                Ok(ActivateOutcome::none())
                            }))
                            .child(text(format!("Parent action {}", value.parent_actions))),
                        child,
                        pressable()
                            .layout(fixed_height(40.0))
                            .test_id("probe.overlay.parent-close")
                            .on_activate(cx.listener(|panel, _, _| {
                                let value = state(panel);
                                value.parent_open = false;
                                value.child_open = false;
                                value.parent_closes += 1;
                                Ok(ActivateOutcome::none())
                            }))
                            .child(text("Close parent")),
                    )),
                ),
        )
        .on_dismiss(cx.listener(|panel, reason, _| {
            let value = state(panel);
            value.parent_open = false;
            value.child_open = false;
            value.parent_dismissals += 1;
            value.parent_last_dismissal = Some(dismissal(reason));
            Ok(ActivateOutcome::none())
        }))
    }
}
