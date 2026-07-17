//! UI-kit glue for input-owned text-assist surfaces.
//!
//! This module preserves the existing headless controller/match API from
//! `fret_ui_headless::text_assist` while adding the small amount of UI glue that should live
//! above pure query/filter/navigation math:
//! - input-owned expanded/collapsed policy,
//! - active-descendant / controls-element semantics wiring,
//! - outer keydown arbitration for Arrow/Home/Page/Enter/Escape.

use std::sync::Arc;

use fret_core::{KeyCode, NodeId};
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::action::{FocusActionCx, OnKeyDown};
use fret_ui::elements::GlobalElementId;

use crate::declarative::active_descendant::{
    active_descendant_for_index, active_element_for_index,
};

pub use fret_ui_headless::text_assist::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputOwnedTextAssistSemantics {
    pub active_descendant: Option<NodeId>,
    pub active_descendant_element: Option<u64>,
    pub controls_element: Option<u64>,
    pub expanded: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputOwnedTextAssistKeyOptions {
    pub match_mode: TextAssistMatchMode,
    pub wrap_navigation: bool,
    pub page_step: usize,
}

impl Default for InputOwnedTextAssistKeyOptions {
    fn default() -> Self {
        Self {
            match_mode: TextAssistMatchMode::Prefix,
            wrap_navigation: false,
            page_step: 4,
        }
    }
}

pub type OnTextAssistAccept =
    Arc<dyn for<'a> Fn(&mut FocusActionCx<'a>, TextAssistMatch) + 'static>;

pub fn input_owned_text_assist_expanded(
    query: &str,
    dismissed_query: &str,
    visible_count: usize,
) -> bool {
    !query.trim().is_empty() && query != dismissed_query && visible_count > 0
}

pub fn controller_with_active_item_id(
    items: &[TextAssistItem],
    query: &str,
    active_item_id: Option<&Arc<str>>,
    mode: TextAssistMatchMode,
    wrap_navigation: bool,
) -> TextAssistController {
    let mut controller = TextAssistController::new(mode).with_wrap_navigation(wrap_navigation);
    controller.rebuild(items, query);
    if let Some(active_item_id) = active_item_id {
        controller.set_active_item_id(Some(active_item_id.clone()));
    }
    controller
}

pub fn active_match_index(controller: &TextAssistController) -> Option<usize> {
    let active = controller.active_item_id()?;
    controller
        .visible()
        .iter()
        .position(|entry| &entry.item_id == active)
}

pub fn input_owned_text_assist_semantics(
    cx: &mut ElementContext<'_>,
    option_elements: &[GlobalElementId],
    active_index: Option<usize>,
    controls_element: Option<GlobalElementId>,
    expanded: bool,
) -> InputOwnedTextAssistSemantics {
    InputOwnedTextAssistSemantics {
        active_descendant: expanded
            .then(|| active_descendant_for_index(cx, option_elements, active_index))
            .flatten(),
        active_descendant_element: expanded
            .then(|| active_element_for_index(option_elements, active_index))
            .flatten()
            .map(|element| element.0),
        controls_element: controls_element.map(|element| element.0),
        expanded,
    }
}

pub fn input_owned_text_assist_key_handler(
    items: Arc<[TextAssistItem]>,
    query_model: Model<String>,
    dismissed_query_model: Model<String>,
    active_item_id_model: Model<Option<Arc<str>>>,
    options: InputOwnedTextAssistKeyOptions,
    on_accept: OnTextAssistAccept,
) -> OnKeyDown {
    Arc::new(move |host, down| {
        if down.repeat || down.ime_composing {
            return false;
        }

        let query = host
            .read_model(&query_model, |query| query.clone())
            .unwrap_or_default();
        let dismissed_query = host
            .read_model(&dismissed_query_model, |query| query.clone())
            .unwrap_or_default();
        let active_item_id = host
            .read_model(&active_item_id_model, |active| active.clone())
            .unwrap_or(None);

        let mut controller = controller_with_active_item_id(
            items.as_ref(),
            &query,
            active_item_id.as_ref(),
            options.match_mode,
            options.wrap_navigation,
        );
        let visible_count = if query.trim().is_empty() {
            0
        } else {
            controller.visible().len()
        };
        let expanded = input_owned_text_assist_expanded(&query, &dismissed_query, visible_count);

        let movement = match down.key {
            KeyCode::ArrowDown => Some(TextAssistMove::Next),
            KeyCode::ArrowUp => Some(TextAssistMove::Previous),
            KeyCode::PageDown => Some(TextAssistMove::PageDown {
                amount: options.page_step.max(1),
            }),
            KeyCode::PageUp => Some(TextAssistMove::PageUp {
                amount: options.page_step.max(1),
            }),
            KeyCode::Home => Some(TextAssistMove::First),
            KeyCode::End => Some(TextAssistMove::Last),
            _ => None,
        };

        if let Some(movement) = movement {
            if query.trim().is_empty() || visible_count == 0 {
                return false;
            }

            if query == dismissed_query {
                let _ = host.update_model(&dismissed_query_model, |value| {
                    value.clear();
                });
            }

            controller.move_active(movement);
            let next_active = controller.active_item_id().cloned();
            if set_active_item_if_changed(host, &active_item_id_model, next_active.as_ref()) {
                host.request_redraw();
            }
            return true;
        }

        match down.key {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if !expanded {
                    return false;
                }
                let Some(active) = controller.active_match().cloned() else {
                    return false;
                };
                on_accept(host, active);
                true
            }
            KeyCode::Escape => {
                if !expanded {
                    return false;
                }
                let _ = host.update_model(&dismissed_query_model, |value| {
                    value.clear();
                    value.push_str(&query);
                });
                host.request_redraw();
                true
            }
            _ => false,
        }
    })
}

fn set_active_item_if_changed(
    host: &mut FocusActionCx<'_>,
    model: &Model<Option<Arc<str>>>,
    next: Option<&Arc<str>>,
) -> bool {
    let next = next.cloned();
    let unchanged = host
        .read_model(model, |value| value.as_ref() == next.as_ref())
        .unwrap_or(false);
    if unchanged {
        return false;
    }

    host.update_model(model, |value| *value = next).is_some()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use fret_core::{AppWindowId, KeyCode, Modifiers};
    use fret_runtime::{Application, Effect};
    use fret_ui::action::KeyDownCx;
    use fret_ui::{GlobalElementId, UiTree};

    use super::{
        InputOwnedTextAssistKeyOptions, TextAssistItem, TextAssistMatchMode, active_match_index,
        controller_with_active_item_id, input_owned_text_assist_expanded,
        input_owned_text_assist_key_handler,
    };

    fn sample_items() -> Vec<TextAssistItem> {
        vec![
            TextAssistItem::new("cube", "Cube"),
            TextAssistItem::new("cylinder", "Cylinder"),
            TextAssistItem::new("capsule", "Capsule"),
        ]
    }

    #[test]
    fn expanded_requires_non_empty_visible_and_not_dismissed_query() {
        assert!(!input_owned_text_assist_expanded("", "", 3));
        assert!(!input_owned_text_assist_expanded("c", "c", 3));
        assert!(!input_owned_text_assist_expanded("c", "", 0));
        assert!(input_owned_text_assist_expanded("c", "", 3));
    }

    #[test]
    fn controller_helper_restores_requested_active_item() {
        let items = sample_items();
        let active = Arc::<str>::from("capsule");
        let controller = controller_with_active_item_id(
            &items,
            "c",
            Some(&active),
            TextAssistMatchMode::Prefix,
            false,
        );

        assert_eq!(
            controller.active_item_id().map(|id| id.as_ref()),
            Some("capsule")
        );
    }

    #[test]
    fn active_match_index_tracks_the_resolved_active_row() {
        let items = sample_items();
        let active = Arc::<str>::from("cylinder");
        let controller = controller_with_active_item_id(
            &items,
            "c",
            Some(&active),
            TextAssistMatchMode::Prefix,
            false,
        );

        assert_eq!(active_match_index(&controller), Some(1));
    }

    #[test]
    fn key_handler_skips_boundary_noop_active_item_writes() {
        let mut app = Application::new();
        let query = app.models_mut().insert(String::from("c"));
        let dismissed_query = app.models_mut().insert(String::new());
        let active_item_id = app.models_mut().insert(Some(Arc::from("cube")));
        let active_revision = active_item_id.revision(&app);
        let items = sample_items();
        let on_key = input_owned_text_assist_key_handler(
            Arc::from(items.into_boxed_slice()),
            query.clone(),
            dismissed_query.clone(),
            active_item_id.clone(),
            InputOwnedTextAssistKeyOptions {
                match_mode: TextAssistMatchMode::Prefix,
                wrap_navigation: false,
                page_step: 4,
            },
            Arc::new(|_, _| {}),
        );

        let window = AppWindowId::default();
        let mut ui = UiTree::new();
        ui.set_window(window);
        let handled = ui.invoke_focus_action(&mut app, window, GlobalElementId(7), |action_cx| {
            on_key(
                action_cx,
                KeyDownCx {
                    key: KeyCode::ArrowUp,
                    modifiers: Modifiers::default(),
                    repeat: false,
                    ime_composing: false,
                },
            )
        });
        let redraws = app
            .flush_effects()
            .into_iter()
            .filter(|effect| matches!(effect, Effect::Redraw(effect_window) if *effect_window == window))
            .count();

        assert!(handled);
        assert_eq!(active_item_id.revision(&app), active_revision);
        assert_eq!(
            app.models_mut()
                .read(&active_item_id, Clone::clone)
                .unwrap()
                .as_deref(),
            Some("cube")
        );
        assert_eq!(redraws, 0);
    }

    #[test]
    fn key_handler_updates_active_item_when_navigation_changes() {
        let mut app = Application::new();
        let query = app.models_mut().insert(String::from("c"));
        let dismissed_query = app.models_mut().insert(String::new());
        let active_item_id = app.models_mut().insert(Some(Arc::from("cube")));
        let active_revision = active_item_id.revision(&app);
        let items = sample_items();
        let on_key = input_owned_text_assist_key_handler(
            Arc::from(items.into_boxed_slice()),
            query.clone(),
            dismissed_query.clone(),
            active_item_id.clone(),
            InputOwnedTextAssistKeyOptions {
                match_mode: TextAssistMatchMode::Prefix,
                wrap_navigation: false,
                page_step: 4,
            },
            Arc::new(|_, _| {}),
        );

        let window = AppWindowId::default();
        let mut ui = UiTree::new();
        ui.set_window(window);
        let handled = ui.invoke_focus_action(&mut app, window, GlobalElementId(7), |action_cx| {
            on_key(
                action_cx,
                KeyDownCx {
                    key: KeyCode::ArrowDown,
                    modifiers: Modifiers::default(),
                    repeat: false,
                    ime_composing: false,
                },
            )
        });
        let redraws = app
            .flush_effects()
            .into_iter()
            .filter(|effect| matches!(effect, Effect::Redraw(effect_window) if *effect_window == window))
            .count();

        assert!(handled);
        assert_ne!(active_item_id.revision(&app), active_revision);
        assert_eq!(
            app.models_mut()
                .read(&active_item_id, Clone::clone)
                .unwrap()
                .as_deref(),
            Some("cylinder")
        );
        assert_eq!(redraws, 1);
    }
}
