use std::sync::{Arc, Mutex};

use fret_core::KeyCode;
use fret_runtime::Model;
use fret_ui::action::{ActionCx, FocusActionCx, KeyDownCx, OnKeyDown};

use crate::primitives::numeric_text_entry::{
    NumericTextEntryFocusState, handle_numeric_text_entry_replace_key,
};

use super::{
    NumericFormatFn, NumericInputOutcome, NumericParseFn, NumericValidateFn, OnNumericInputOutcome,
};

pub(super) struct NumericInputKeyHandlerArgs<T> {
    pub(super) model: Model<T>,
    pub(super) draft: Model<String>,
    pub(super) error: Model<Option<Arc<str>>>,
    pub(super) focus_state: Arc<Mutex<NumericTextEntryFocusState>>,
    pub(super) last_draft_text: Arc<Mutex<String>>,
    pub(super) parse: NumericParseFn<T>,
    pub(super) format: NumericFormatFn<T>,
    pub(super) validate: Option<NumericValidateFn<T>>,
    pub(super) on_outcome: Option<OnNumericInputOutcome>,
}

pub(super) fn numeric_input_key_down_handler<T>(args: NumericInputKeyHandlerArgs<T>) -> OnKeyDown
where
    T: Copy + Default + 'static,
{
    Arc::new(move |host, down: KeyDownCx| {
        if let Some(consumed) = handle_numeric_text_entry_replace_key(
            host,
            down,
            &args.focus_state,
            &args.draft,
            &args.error,
        ) && consumed
        {
            return true;
        }

        match down.key {
            KeyCode::Enter | KeyCode::NumpadEnter => commit_numeric_input(host, &args),
            KeyCode::Escape => cancel_numeric_input(host, &args),
            _ => false,
        }
    })
}

fn commit_numeric_input<T>(
    host: &mut FocusActionCx<'_>,
    args: &NumericInputKeyHandlerArgs<T>,
) -> bool
where
    T: Copy + Default + 'static,
{
    let text = host
        .read_model(&args.draft, |s| s.clone())
        .unwrap_or_default();
    if let Some(value) = (args.parse)(&text) {
        if let Some(validate) = args.validate.as_ref()
            && let Some(message) = validate(value)
        {
            set_numeric_input_error_if_changed(host.as_action(), &args.error, message);
            write_last_draft_if_changed(&args.last_draft_text, &text);
            host.request_redraw();
            return true;
        }

        let _ = host.update_model(&args.model, |model| *model = value);
        let formatted = (args.format)(value);
        set_string_model_if_changed(host.as_action(), &args.draft, formatted.as_ref());
        clear_numeric_input_error_if_present(host.as_action(), &args.error);
        write_last_draft_if_changed(&args.last_draft_text, formatted.as_ref());
        if let Some(callback) = args.on_outcome.as_ref() {
            callback(host, NumericInputOutcome::Committed);
        }
    } else {
        set_numeric_input_error_if_changed(
            host.as_action(),
            &args.error,
            Arc::from("Invalid number"),
        );
        write_last_draft_if_changed(&args.last_draft_text, &text);
    }
    host.request_redraw();
    true
}

fn cancel_numeric_input<T>(
    host: &mut FocusActionCx<'_>,
    args: &NumericInputKeyHandlerArgs<T>,
) -> bool
where
    T: Copy + Default + 'static,
{
    let current = host
        .read_model(&args.model, |value| *value)
        .unwrap_or_default();
    let formatted = (args.format)(current);
    set_string_model_if_changed(host.as_action(), &args.draft, formatted.as_ref());
    clear_numeric_input_error_if_present(host.as_action(), &args.error);
    write_last_draft_if_changed(&args.last_draft_text, formatted.as_ref());
    if let Some(callback) = args.on_outcome.as_ref() {
        callback(host, NumericInputOutcome::Canceled);
    }
    host.request_redraw();
    true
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

fn write_last_draft_if_changed(last_draft_text: &Arc<Mutex<String>>, text: &str) {
    let mut last = last_draft_text.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_str() != text {
        last.clear();
        last.push_str(text);
    }
}

fn clear_numeric_input_error_if_present(
    host: &mut ActionCx<'_>,
    error: &Model<Option<Arc<str>>>,
) -> bool {
    let has_error = host
        .read_model(error, |value| value.is_some())
        .unwrap_or(false);
    if !has_error {
        return false;
    }

    host.update_model(error, |value| *value = None).is_some()
}

fn set_numeric_input_error_if_changed(
    host: &mut ActionCx<'_>,
    error: &Model<Option<Arc<str>>>,
    message: Arc<str>,
) -> bool {
    let unchanged = host
        .read_model(error, |value| {
            value
                .as_ref()
                .is_some_and(|current| current.as_ref() == message.as_ref())
        })
        .unwrap_or(false);
    if unchanged {
        return false;
    }

    host.update_model(error, |value| *value = Some(message))
        .is_some()
}

#[cfg(test)]
mod tests {
    use fret_core::AppWindowId;
    use fret_runtime::Application;
    use fret_ui::{GlobalElementId, UiTree};

    use super::*;

    #[test]
    fn clear_numeric_input_error_skips_empty_error_model() {
        let mut app = Application::new();
        let error = app.models_mut().insert(None::<Arc<str>>);
        let revision = error.revision(&app);
        let changed = UiTree::new().invoke_action(
            &mut app,
            AppWindowId::default(),
            GlobalElementId(1),
            |cx| clear_numeric_input_error_if_present(cx, &error),
        );

        assert!(!changed);
        assert_eq!(error.revision(&app), revision);
    }

    #[test]
    fn clear_numeric_input_error_clears_present_error_model() {
        let mut app = Application::new();
        let error = app
            .models_mut()
            .insert(Some(Arc::<str>::from("Invalid number")));
        let revision = error.revision(&app);
        let changed = UiTree::new().invoke_action(
            &mut app,
            AppWindowId::default(),
            GlobalElementId(1),
            |cx| clear_numeric_input_error_if_present(cx, &error),
        );

        assert!(changed);
        assert_ne!(error.revision(&app), revision);
        assert_eq!(app.models_mut().read(&error, Clone::clone).unwrap(), None);
    }

    #[test]
    fn set_numeric_input_error_skips_unchanged_message() {
        let mut app = Application::new();
        let error = app
            .models_mut()
            .insert(Some(Arc::<str>::from("Invalid number")));
        let revision = error.revision(&app);
        let changed = UiTree::new().invoke_action(
            &mut app,
            AppWindowId::default(),
            GlobalElementId(1),
            |cx| set_numeric_input_error_if_changed(cx, &error, Arc::from("Invalid number")),
        );

        assert!(!changed);
        assert_eq!(error.revision(&app), revision);
    }

    #[test]
    fn set_string_model_if_changed_skips_unchanged_text() {
        let mut app = Application::new();
        let draft = app.models_mut().insert(String::from("123"));
        let revision = draft.revision(&app);
        let changed = UiTree::new().invoke_action(
            &mut app,
            AppWindowId::default(),
            GlobalElementId(1),
            |cx| set_string_model_if_changed(cx, &draft, "123"),
        );

        assert!(!changed);
        assert_eq!(draft.revision(&app), revision);
    }
}
