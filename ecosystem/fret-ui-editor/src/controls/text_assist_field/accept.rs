//! Text-assist match acceptance owner.

use std::sync::Arc;

use fret_runtime::Model;
use fret_ui::action::ActionCx;
use fret_ui_kit::headless::text_assist::TextAssistMatch;

use super::OnTextAssistFieldAccept;

pub(super) fn accept_text_assist_match(
    host: &mut ActionCx<'_>,
    query_model: &Model<String>,
    dismissed_query_model: &Model<String>,
    active_item_id_model: &Model<Option<Arc<str>>>,
    active: TextAssistMatch,
    on_accept: Option<&OnTextAssistFieldAccept>,
) {
    let next_query = active.label.as_ref().to_string();
    set_string_model_if_changed(host, query_model, &next_query);
    set_string_model_if_changed(host, dismissed_query_model, &next_query);
    set_active_item_if_changed(host, active_item_id_model, &active.item_id);
    if let Some(on_accept) = on_accept {
        on_accept(host, active);
    }
    host.request_redraw();
}

fn set_string_model_if_changed(host: &mut ActionCx<'_>, model: &Model<String>, next: &str) -> bool {
    let unchanged = host
        .read_model(model, |value| value == next)
        .unwrap_or(false);
    if unchanged {
        return false;
    }

    host.update_model(model, |value| {
        value.clear();
        value.push_str(next);
    })
    .is_some()
}

fn set_active_item_if_changed(
    host: &mut ActionCx<'_>,
    model: &Model<Option<Arc<str>>>,
    next: &Arc<str>,
) -> bool {
    let unchanged = host
        .read_model(model, |value| {
            value
                .as_ref()
                .is_some_and(|current| current.as_ref() == next.as_ref())
        })
        .unwrap_or(false);
    if unchanged {
        return false;
    }

    host.update_model(model, |value| *value = Some(next.clone()))
        .is_some()
}

#[cfg(test)]
mod tests {
    use fret_core::AppWindowId;
    use fret_runtime::Application;
    use fret_ui::{GlobalElementId, UiTree};

    use super::*;

    fn text_match(id: &str, label: &str) -> TextAssistMatch {
        TextAssistMatch {
            item_id: Arc::from(id),
            label: Arc::from(label),
            score: 1.0,
            source_index: 0,
            disabled: false,
        }
    }

    fn invoke_action<R>(app: &mut Application, invoke: impl FnOnce(&mut ActionCx<'_>) -> R) -> R {
        let window = AppWindowId::default();
        let mut ui = UiTree::new();
        ui.set_window(window);
        ui.invoke_action(app, window, GlobalElementId(7), invoke)
    }

    #[test]
    fn accept_match_does_not_bump_already_committed_models() {
        let mut app = Application::new();
        let query = app.models_mut().insert(String::from("Cube"));
        let dismissed_query = app.models_mut().insert(String::from("Cube"));
        let active_item_id = app.models_mut().insert(Some(Arc::from("cube")));
        let query_revision = query.revision(&app);
        let dismissed_revision = dismissed_query.revision(&app);
        let active_revision = active_item_id.revision(&app);

        invoke_action(&mut app, |action_cx| {
            accept_text_assist_match(
                action_cx,
                &query,
                &dismissed_query,
                &active_item_id,
                text_match("cube", "Cube"),
                None,
            );
        });

        assert_eq!(query.revision(&app), query_revision);
        assert_eq!(dismissed_query.revision(&app), dismissed_revision);
        assert_eq!(active_item_id.revision(&app), active_revision);
    }

    #[test]
    fn accept_match_keeps_current_active_item_revision() {
        let mut app = Application::new();
        let query = app.models_mut().insert(String::from("ca"));
        let dismissed_query = app.models_mut().insert(String::new());
        let active_item_id = app.models_mut().insert(Some(Arc::from("capsule")));
        let query_revision = query.revision(&app);
        let dismissed_revision = dismissed_query.revision(&app);
        let active_revision = active_item_id.revision(&app);

        invoke_action(&mut app, |action_cx| {
            accept_text_assist_match(
                action_cx,
                &query,
                &dismissed_query,
                &active_item_id,
                text_match("capsule", "Capsule"),
                None,
            );
        });

        assert_ne!(query.revision(&app), query_revision);
        assert_ne!(dismissed_query.revision(&app), dismissed_revision);
        assert_eq!(active_item_id.revision(&app), active_revision);
        assert_eq!(
            app.models_mut().read(&query, Clone::clone).unwrap(),
            "Capsule"
        );
        assert_eq!(
            app.models_mut()
                .read(&dismissed_query, Clone::clone)
                .unwrap(),
            "Capsule"
        );
    }
}
