use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(crate) mod window_transfer;

use fret_core::{Color, Px};
use fret_runtime::Entity;
use fret_runtime::extension::ExtensionId;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes};
use fret_ui::authoring::{EitherElement, TextEdit};
use fret_ui::element::{
    FlexItemStyle, LayoutStyle, Length, MainAlign, Overflow, ScrollAxis, SizeStyle,
};
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, ScrollHandle, View, ViewCx};
use fret_ui_primitives::{column, container, pressable, row, scroll, text, text_input};

pub(crate) mod global_change;
mod nested_overlay;
pub(crate) mod virtual_results;

const CONNECTED_PANEL_EXTENSION: ExtensionId = ExtensionId::from_u128(0x26_7e17_0001);
const CONNECTED_PANEL_REVISION: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x26_7e17_0002),
    "probe.connected-panel-revision",
    ResourceScopes::APP,
)
.provided_by_extension(CONNECTED_PANEL_EXTENSION);

#[cfg(test)]
pub(crate) fn connected_panel_publication() -> fret_runtime::extension::Extension {
    use fret_runtime::extension::{Extension, ExtensionVersion, LocalContributionKey};

    // Installing this previously absent Resource invalidates only the observing LocalPanel.
    // No departing Extension generation or pointer focus transfer participates in this update.
    let mut builder = Extension::builder(
        CONNECTED_PANEL_EXTENSION,
        "connected-panel-publication",
        ExtensionVersion::new(1, 0, 0),
    )
    .expect("valid connected panel Extension");
    builder
        .provide_app_resource(
            LocalContributionKey::from_u128(0x26_7e17_0003),
            CONNECTED_PANEL_REVISION,
            1,
        )
        .expect("provide the independent panel revision");
    builder
        .finish()
        .expect("complete connected panel Extension")
}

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
    pub overlay_panel: Option<Entity<nested_overlay::Panel>>,
    pub global_panel: Option<Entity<global_change::Panel>>,
    pub virtual_panel: Option<Entity<virtual_results::Panel>>,
    pub scene_revision: u64,
    pub draft: String,
}

pub(crate) struct LocalPanel {
    updates: u64,
    observed: Rc<Cell<u64>>,
    renders: Rc<Cell<u64>>,
    scene_revision: u64,
    scene_observed: Rc<Cell<u64>>,
    connected_text: bool,
    independent_observed: Rc<Cell<u64>>,
}

#[derive(Default)]
pub(crate) struct WorkloadSignals {
    pub exact_mounted: Option<crate::exact_mounted::Scale>,
    pub virtual_results: Option<Rc<virtual_results::Signals>>,
    pub unrelated_image: Option<Rc<RefCell<crate::unrelated_image::Control>>>,
    pub global_change: Option<Rc<global_change::Signals>>,
    pub nested_overlay: Option<Rc<RefCell<crate::report::OverlaySnapshot>>>,
    pub connected_text: bool,
    pub text_edits: Cell<u64>,
    // Observations never feed values back into authoring; Workbench::draft is authoritative.
    pub draft_observed: RefCell<String>,
    pub mirror_observed: RefCell<String>,
    pub independent_panel_revision: Rc<Cell<u64>>,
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
        let independent_revision = if self.connected_text {
            cx.read_optional_resource(CONNECTED_PANEL_REVISION, |revision| *revision)?
                .unwrap_or(0)
        } else {
            0
        };
        self.renders.set(self.renders.get() + 1);
        self.scene_observed.set(self.scene_revision);
        self.independent_observed.set(independent_revision);
        let panel = pressable()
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
                    self.updates + independent_revision,
                    self.scene_revision
                ))
                .color(accent_color(self.scene_revision)),
            );
        Ok::<_, fret_ui::AuthoringError>(panel)
    }
}

impl View for Workbench {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.signals
            .root_renders
            .set(self.signals.root_renders.get() + 1);
        let global = self
            .signals
            .global_change
            .as_ref()
            .map(|observed| {
                cx.read_resource(fret_ui::environment::THEME, |theme| {
                    global_change::observe(theme, observed)
                })
            })
            .transpose()?;
        let accent = global.map_or_else(
            || accent_color(self.scene_revision),
            |(_, foreground, _)| foreground,
        );
        let surface = global.map_or_else(
            || surface_color(self.scene_revision),
            |(background, _, _)| background,
        );
        let row_height = global.map_or(22.0, |(_, _, height)| height);
        let row_layout = global.map_or_else(LayoutStyle::default, |_| fixed_height(row_height));
        let row_justify = if global.is_some() {
            MainAlign::SpaceBetween
        } else {
            MainAlign::Start
        };
        let setup = pressable()
            .layout(fixed_height(40.0))
            .test_id(
                if self.panel.is_some()
                    || self.overlay_panel.is_some()
                    || self.global_panel.is_some()
                {
                    "probe.all-dirty"
                } else {
                    "probe.create-panel"
                },
            )
            .on_activate(cx.listener(|view, _, cx| {
                if let Some(panel) = &view.panel {
                    let revision = view.scene_revision + 1;
                    cx.update(panel, |panel, _| {
                        panel.scene_revision = revision;
                    })
                    .map_err(fret_ui::ActionFailure::from_entity_error)?;
                    view.scene_revision = revision;
                } else if let Some(panel) = &view.overlay_panel {
                    let revision = view.scene_revision + 1;
                    cx.update(panel, |panel, _| panel.scene_revision = revision)
                        .map_err(fret_ui::ActionFailure::from_entity_error)?;
                    view.scene_revision = revision;
                } else if let Some(panel) = &view.global_panel {
                    let revision = view.scene_revision + 1;
                    cx.update(panel, |panel, _| panel.scene_revision = revision)
                        .map_err(fret_ui::ActionFailure::from_entity_error)?;
                    view.scene_revision = revision;
                } else {
                    if let Some(observed) = &view.signals.nested_overlay {
                        let panel = nested_overlay::Panel::new(
                            Rc::clone(observed),
                            Rc::clone(&view.signals.local_renders),
                            view.scene_revision,
                            Rc::clone(&view.signals.scene_updates),
                        );
                        view.overlay_panel = Some(cx.try_new_entity(panel).map_err(|failure| {
                            fret_ui::ActionFailure::from_entity_error(failure.into_parts().0)
                        })?);
                    } else if let Some(observed) = &view.signals.global_change {
                        let panel = global_change::Panel::new(
                            Rc::clone(observed),
                            Rc::clone(&view.signals.local_renders),
                            view.scene_revision,
                            Rc::clone(&view.signals.scene_updates),
                        );
                        view.global_panel = Some(cx.try_new_entity(panel).map_err(|failure| {
                            fret_ui::ActionFailure::from_entity_error(failure.into_parts().0)
                        })?);
                    } else {
                        let panel = LocalPanel {
                            updates: 0,
                            observed: Rc::clone(&view.signals.local_updates),
                            renders: Rc::clone(&view.signals.local_renders),
                            scene_revision: view.scene_revision,
                            scene_observed: Rc::clone(&view.signals.scene_updates),
                            connected_text: view.signals.connected_text,
                            independent_observed: Rc::clone(
                                &view.signals.independent_panel_revision,
                            ),
                        };
                        view.panel = Some(cx.try_new_entity(panel).map_err(|failure| {
                            fret_ui::ActionFailure::from_entity_error(failure.into_parts().0)
                        })?);
                    }
                    if let Some(observed) = &view.signals.virtual_results {
                        view.virtual_panel = Some(
                            cx.try_new_entity(virtual_results::Panel::new(Rc::clone(observed)))
                                .map_err(|failure| {
                                    fret_ui::ActionFailure::from_entity_error(
                                        failure.into_parts().0,
                                    )
                                })?,
                        );
                    }
                    view.signals.panel_created.set(true);
                }
                Ok(ActivateOutcome::none())
            }))
            .child(
                text(format!(
                    "Fret vNext — scene revision {}",
                    self.scene_revision
                ))
                .color(accent),
            );
        let scene_revision = self.scene_revision;
        let static_rows = if self.signals.virtual_results.is_some() {
            0
        } else {
            self.signals
                .exact_mounted
                .map_or(self.rows, |scale| scale.rows())
        };
        let mut collection = column();
        if self.signals.exact_mounted.is_some() {
            collection = collection.test_id("probe.exact-results");
        }
        let rows = collection
            .optional_child(self.signals.exact_mounted.map(|_| {
                text("Retained results")
                    .layout(fixed_height(22.0))
                    .color(accent)
            }))
            .optional_child(self.signals.exact_mounted.map(|scale| {
                text(format!("{} result rows", scale.rows()))
                    .layout(fixed_height(22.0))
                    .color(accent)
            }))
            .keyed_children((0..static_rows).map(move |index| {
                (
                    index as u64,
                    container()
                        .layout(fixed_height(row_height))
                        .background(if (index as u64 + scene_revision).is_multiple_of(2) {
                            Color::from_srgb_hex_rgb(0x222936)
                        } else {
                            Color::from_srgb_hex_rgb(0x293140)
                        })
                        .child(
                            row().layout(row_layout).justify(row_justify).children((
                                text("●").color(accent),
                                text(format!(
                                    "Retained row {index:05} — scene {}",
                                    scene_revision
                                ))
                                .color(accent),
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
        let connected =
            self.signals.connected_text.then(|| {
                self.signals.draft_observed.replace(self.draft.clone());
                self.signals.mirror_observed.replace(self.draft.clone());
                container()
                .layout(fixed_height(80.0))
                .test_id("probe.connected-text")
                .child(column().children((
                    text_input(self.draft.clone())
                        .layout(fixed_height(40.0))
                        .test_id("probe.draft")
                        .label("Workbench draft")
                        .on_edit(cx.listener(|view, edit: TextEdit, _| {
                            if edit.previous.as_ref() != view.draft.as_str() {
                                return Err(fret_ui::ActionFailure::new(
                                    "probe.draft-stale",
                                    "The committed Workbench draft changed before this edit",
                                ));
                            }
                            view.draft = edit.value;
                            view.signals.draft_observed.replace(view.draft.clone());
                            view.signals.text_edits.set(view.signals.text_edits.get() + 1);
                            Ok(())
                        })),
                    text(self.draft.clone())
                        .layout(fixed_height(40.0))
                        .color(accent_color(self.scene_revision))
                        .test_id("probe.draft-mirror"),
                )))
            });
        let external_viewport = self.signals.unrelated_image.as_ref().map(|control| {
            let target = control.borrow().target().expect(
                "GPU bootstrap registers the fixed external target before initial publication",
            );
            fret_ui::element::ViewportSurfaceProps {
                layout: fixed_height(40.0),
                target_px_size: (64, 32),
                ..fret_ui::element::ViewportSurfaceProps::new(target)
            }
        });
        Ok::<_, fret_ui::AuthoringError>(
            container().fill().background(surface).child(
                column()
                    .fill()
                    .child(setup)
                    .optional_child(self.panel.clone())
                    .optional_child(self.overlay_panel.clone())
                    .optional_child(self.global_panel.clone())
                    .optional_child(connected)
                    .optional_child(external_viewport)
                    .optional_child(self.virtual_panel.clone())
                    .child(rows),
            ),
        )
    }
}

#[cfg(test)]
pub(crate) mod cpu_tests;

#[cfg(any(test, feature = "managed-validation-native"))]
pub(crate) mod managed_validation;
