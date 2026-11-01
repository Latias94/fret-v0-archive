use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use fret_core::Color;
use fret_ui::environment::THEME;
use fret_ui::theme::ThemeConfig;
use fret_ui::{ActivateOutcome, IntoElement, ParentElement, Theme, View, ViewCx};
use fret_ui_primitives::{pressable, text};

use super::fixed_height;
use crate::report::GlobalSnapshot;

#[derive(Default)]
pub(crate) struct Signals {
    pub theme_observed: RefCell<GlobalSnapshot>,
    pub updates: Rc<Cell<u64>>,
}

impl Signals {
    pub fn snapshot(&self) -> GlobalSnapshot {
        GlobalSnapshot {
            control_updates: self.updates.get(),
            ..self.theme_observed.borrow().clone()
        }
    }
}

fn configuration(large: bool) -> ThemeConfig {
    ThemeConfig {
        name: if large { "probe-large" } else { "probe-base" }.into(),
        colors: HashMap::from([
            (
                "foreground".into(),
                if large { "#f4cd82" } else { "#d7dee9" }.into(),
            ),
            (
                "background".into(),
                if large { "#34304b" } else { "#171b24" }.into(),
            ),
        ]),
        metrics: HashMap::from([
            ("font.size".into(), if large { 19.0 } else { 13.0 }),
            ("font.line_height".into(), if large { 26.0 } else { 16.0 }),
        ]),
        ..Default::default()
    }
}

pub(crate) fn initial_theme() -> Theme {
    let mut theme = Theme::default();
    theme.apply_config(&configuration(false));
    theme
}

pub(super) fn observe(theme: &Theme, observed: &Signals) -> (Color, Color, f32) {
    observed.theme_observed.replace(GlobalSnapshot {
        theme_revision: theme.revision(),
        theme_name: theme.name.clone(),
        font_size: theme.metrics.font_size.0,
        line_height: theme.metrics.font_line_height.0,
        foreground_srgb: theme.colors.text_primary.to_srgb_hex_rgb(),
        surface_srgb: theme.colors.surface_background.to_srgb_hex_rgb(),
        control_updates: 0,
    });
    (
        theme.colors.surface_background,
        theme.colors.text_primary,
        theme.metrics.font_line_height.0 + 6.0,
    )
}

pub(crate) struct Panel {
    updates: u64,
    signals: Rc<Signals>,
    renders: Rc<Cell<u64>>,
    pub(super) scene_revision: u64,
    scene_observed: Rc<Cell<u64>>,
}

impl Panel {
    pub(super) fn new(
        signals: Rc<Signals>,
        renders: Rc<Cell<u64>>,
        scene_revision: u64,
        scene_observed: Rc<Cell<u64>>,
    ) -> Self {
        Self {
            updates: 0,
            signals,
            renders,
            scene_revision,
            scene_observed,
        }
    }
}

impl View for Panel {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        self.scene_observed.set(self.scene_revision);
        self.signals.updates.set(self.updates);
        pressable()
            .layout(fixed_height(40.0))
            .test_id("probe.global-theme")
            .on_activate(cx.listener(|view, _, cx| {
                cx.update_resource(THEME, |theme| {
                    let large = theme.metrics.font_size.0 == 13.0;
                    theme.apply_config(&configuration(large));
                })
                .map_err(fret_ui::ActionFailure::from_resource_error)?;
                view.updates += 1;
                Ok(ActivateOutcome::none())
            }))
            .child(text(format!("Theme changes {}", self.updates)))
    }
}
