use std::sync::Arc;

use fret_ui::action::ActivateReason;

use crate::imui::InputTextOptions;

mod resolve;

use resolve::{InputTextPolicyCommands, resolve_input_text_policy_command};

pub(in crate::imui::text_controls) fn install_input_text_policy_commands(
    cx: &mut fret_ui::ElementContext<'_>,
    id: fret_ui::GlobalElementId,
    options: &InputTextOptions,
) {
    let commands = InputTextPolicyCommands::from_options(options);
    if commands.is_empty() {
        return;
    }

    cx.key_add_on_key_down_for(
        id,
        Arc::new(move |host, down| {
            let Some(command) = resolve_input_text_policy_command(&commands, down) else {
                return false;
            };

            host.dispatch_command(command, ActivateReason::Keyboard);
            true
        }),
    );
}
