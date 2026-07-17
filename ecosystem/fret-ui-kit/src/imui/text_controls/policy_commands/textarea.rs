use std::sync::Arc;

use fret_ui::action::ActivateReason;

use crate::imui::TextAreaOptions;

mod resolve;

use resolve::{
    TextAreaPolicyCommandAction, TextAreaPolicyCommands, resolve_textarea_policy_command,
};

pub(in crate::imui::text_controls) fn install_textarea_policy_commands(
    cx: &mut fret_ui::ElementContext<'_>,
    id: fret_ui::GlobalElementId,
    options: &TextAreaOptions,
) {
    let commands = TextAreaPolicyCommands::from_options(options);
    if commands.is_empty() {
        return;
    }

    cx.key_add_on_key_down_capture_for(
        id,
        Arc::new(
            move |host, down| match resolve_textarea_policy_command(&commands, down) {
                TextAreaPolicyCommandAction::Dispatch(command) => {
                    host.dispatch_command(command, ActivateReason::Keyboard);
                    true
                }
                TextAreaPolicyCommandAction::Consume => true,
                TextAreaPolicyCommandAction::Ignore => false,
            },
        ),
    );
}
