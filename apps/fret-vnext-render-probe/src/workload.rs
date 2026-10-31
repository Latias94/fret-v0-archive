use std::cell::Cell;
use std::rc::Rc;

use fret_core::{Color, Px};
use fret_runtime::Entity;
use fret_ui::authoring::EitherElement;
use fret_ui::element::{FlexItemStyle, LayoutStyle, Length, Overflow, ScrollAxis, SizeStyle};
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, ScrollHandle, View, ViewCx};
use fret_ui_primitives::{column, container, pressable, row, scroll, text};

pub(crate) fn fixed_height(height: f32) -> LayoutStyle {
    LayoutStyle {
        size: SizeStyle {
            width: Length::Fraction(1.0),
            height: Length::Px(Px(height)),
            ..Default::default()
        },
        flex: FlexItemStyle {
            shrink: 0.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) struct Workbench {
    pub rows: usize,
    pub signals: Rc<WorkloadSignals>,
    pub panel: Option<Entity<LocalPanel>>,
    pub scene_revision: u64,
}

pub(crate) struct LocalPanel {
    updates: u64,
    observed: Rc<Cell<u64>>,
    renders: Rc<Cell<u64>>,
    scene_revision: u64,
    scene_observed: Rc<Cell<u64>>,
}

#[derive(Default)]
pub(crate) struct WorkloadSignals {
    // Exactly one viewport binds this handle; other clones only observe scalar state.
    pub results_scroll: Option<ScrollHandle>,
    pub results_viewport_height: f32,
    pub panel_created: Cell<bool>,
    pub local_updates: Rc<Cell<u64>>,
    pub root_renders: Cell<u64>,
    pub local_renders: Rc<Cell<u64>>,
    pub scene_updates: Rc<Cell<u64>>,
}

fn surface_color(revision: u64) -> Color {
    Color::from_srgb_hex_rgb(if revision.is_multiple_of(2) {
        0x171b24
    } else {
        0x28241a
    })
}

fn accent_color(revision: u64) -> Color {
    Color::from_srgb_hex_rgb(if revision.is_multiple_of(2) {
        0x3dbb99
    } else {
        0xf2c36f
    })
}

impl View for LocalPanel {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        self.scene_observed.set(self.scene_revision);
        pressable()
            .layout(fixed_height(40.0))
            .test_id("probe.local-update")
            .on_activate(cx.listener(|view, _, _cx| {
                view.updates += 1;
                view.observed.set(view.updates);
                Ok(ActivateOutcome::none())
            }))
            .child(
                text(format!(
                    "Local panel revision {} / scene {}",
                    self.updates, self.scene_revision
                ))
                .color(accent_color(self.scene_revision)),
            )
    }
}

impl View for Workbench {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.signals
            .root_renders
            .set(self.signals.root_renders.get() + 1);
        let setup = pressable()
            .layout(fixed_height(40.0))
            .test_id(if self.panel.is_some() {
                "probe.all-dirty"
            } else {
                "probe.create-panel"
            })
            .on_activate(cx.listener(|view, _, cx| {
                if let Some(panel) = &view.panel {
                    let revision = view.scene_revision + 1;
                    cx.update(panel, |panel, _| {
                        panel.scene_revision = revision;
                    })
                    .map_err(fret_ui::ActionFailure::from_entity_error)?;
                    view.scene_revision = revision;
                } else {
                    let panel = LocalPanel {
                        updates: 0,
                        observed: Rc::clone(&view.signals.local_updates),
                        renders: Rc::clone(&view.signals.local_renders),
                        scene_revision: view.scene_revision,
                        scene_observed: Rc::clone(&view.signals.scene_updates),
                    };
                    view.panel = Some(cx.try_new_entity(panel).map_err(|failure| {
                        fret_ui::ActionFailure::from_entity_error(failure.into_parts().0)
                    })?);
                    view.signals.panel_created.set(true);
                }
                Ok(ActivateOutcome::none())
            }))
            .child(
                text(format!(
                    "Fret vNext — scene revision {}",
                    self.scene_revision
                ))
                .color(accent_color(self.scene_revision)),
            );
        let scene_revision = self.scene_revision;
        let rows = column().keyed_children((0..self.rows).map(move |index| {
            (
                index as u64,
                container()
                    .layout(fixed_height(22.0))
                    .background(if (index as u64 + scene_revision).is_multiple_of(2) {
                        Color::from_srgb_hex_rgb(0x222936)
                    } else {
                        Color::from_srgb_hex_rgb(0x293140)
                    })
                    .child(
                        row().children((
                            text("●").color(accent_color(scene_revision)),
                            text(format!(
                                "Retained row {index:05} — scene {}",
                                scene_revision
                            ))
                            .color(accent_color(scene_revision)),
                        )),
                    ),
            )
        }));
        let rows = if let Some(handle) = &self.signals.results_scroll {
            EitherElement::left(
                scroll(ScrollAxis::Y)
                    .layout(LayoutStyle {
                        overflow: Overflow::Clip,
                        ..fixed_height(self.signals.results_viewport_height)
                    })
                    .handle(handle.clone())
                    .test_id("probe.results-scroll")
                    .child(rows),
            )
        } else {
            EitherElement::right(rows)
        };
        container()
            .fill()
            .background(surface_color(self.scene_revision))
            .child(
                column()
                    .fill()
                    .child(setup)
                    .optional_child(self.panel.clone())
                    .child(rows),
            )
    }
}

#[cfg(test)]
mod cpu_tests;
