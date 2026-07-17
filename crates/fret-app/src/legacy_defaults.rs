use std::collections::HashSet;

use fret_runtime::{CommandId, KeymapService};

use crate::App;

#[derive(Debug, Default)]
struct InstalledCommandDefaultKeybindings {
    installed: HashSet<CommandId>,
}

// The unpublished legacy App remains an independent migration island until U23. New concrete
// Application consumers must use `crate::install_default_ui_services` instead.
pub(crate) fn install_command_default_keybindings_into_keymap(app: &mut App) {
    let installed = app
        .global::<InstalledCommandDefaultKeybindings>()
        .map(|service| service.installed.clone())
        .unwrap_or_default();

    let mut bindings = Vec::new();
    let mut newly_installed = Vec::new();
    for (id, meta) in app.commands().iter() {
        if installed.contains(id) {
            continue;
        }
        for keybinding in meta.default_keybindings.iter().cloned() {
            bindings.push(fret_runtime::keymap::Binding {
                platform: keybinding.platform,
                sequence: keybinding.sequence,
                when: keybinding.when.clone().or_else(|| meta.when.clone()),
                command: Some(id.clone()),
            });
        }
        if !meta.default_keybindings.is_empty() {
            newly_installed.push(id.clone());
        }
    }

    if bindings.is_empty() {
        return;
    }

    app.with_global_mut(KeymapService::default, |service, _app| {
        for binding in bindings {
            service.keymap.push_binding(binding);
        }
    });
    app.with_global_mut(
        InstalledCommandDefaultKeybindings::default,
        |service, _app| {
            service.installed.extend(newly_installed);
        },
    );
}
