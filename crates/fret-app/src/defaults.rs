use fret_runtime::resource::{Resource, ResourceError, ResourceId, ResourceScopes};
use fret_runtime::{
    Application, BindingV1, CommandRegistry, DockingInteractionSettings, KeySpecV1, Keymap,
    KeymapFileV1, KeymapService,
};

const DEFAULT_UI_SERVICES_INSTALLED: Resource<DefaultUiServicesInstalled> = Resource::transient(
    ResourceId::from_u128(0x9c91_41b4_caf3_42cd_9190_9af2_6523_5253),
    "fret.app.default-ui-services-installed",
    ResourceScopes::APP,
);

#[derive(Debug)]
struct DefaultUiServicesInstalled;

/// Installs the current application-facing UI defaults into a concrete runtime application.
///
/// This is a temporary composition-layer owner for the U7-to-U15 migration. The portable
/// `Application` kernel intentionally starts empty, and target hosts must not install app policy.
/// Existing Resource providers, command metadata, and effective keymap overrides are preserved.
pub fn install_default_ui_services(app: &mut Application) -> Result<(), ResourceError> {
    let scope = app.app_scope();
    if app
        .read_optional_resource(scope, DEFAULT_UI_SERVICES_INSTALLED, |_| ())?
        .is_some()
    {
        return Ok(());
    }

    let explicit_keymap =
        app.read_optional_resource(scope, fret_runtime::ui_resources::KEYMAP, |service| {
            service.keymap.clone()
        })?;
    let has_docking_settings = app
        .read_optional_resource(
            scope,
            fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS,
            |_| (),
        )?
        .is_some();
    let has_i18n = app
        .read_optional_resource(scope, fret_runtime::ui_resources::I18N, |_| ())?
        .is_some();

    if explicit_keymap.is_some() {
        app.update_resource(scope, fret_runtime::ui_resources::KEYMAP, |service, _cx| {
            *service = KeymapService::default()
        })?;
    } else {
        app.provide_resource(
            scope,
            fret_runtime::ui_resources::KEYMAP,
            default_keymap_service(),
        )
        .map_err(|rejected| rejected.reason().clone())?;
    }

    if !has_docking_settings {
        app.provide_resource(
            scope,
            fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS,
            DockingInteractionSettings::default(),
        )
        .map_err(|rejected| rejected.reason().clone())?;
    }
    if !has_i18n {
        app.provide_resource(
            scope,
            fret_runtime::ui_resources::I18N,
            fret_runtime::fret_i18n::I18nService::default(),
        )
        .map_err(|rejected| rejected.reason().clone())?;
    }

    register_missing_core_commands(app.commands_mut());
    crate::keymap::install_command_default_keybindings_into_keymap(app)?;

    // Keymaps are last-wins. Re-append a caller-provided map after command metadata defaults so
    // an explicit binding or unbind remains authoritative.
    if let Some(explicit_keymap) = explicit_keymap {
        app.update_resource(scope, fret_runtime::ui_resources::KEYMAP, |service, _cx| {
            service.keymap.extend(explicit_keymap)
        })?;
    }

    app.provide_resource(
        scope,
        DEFAULT_UI_SERVICES_INSTALLED,
        DefaultUiServicesInstalled,
    )
    .map_err(|rejected| rejected.reason().clone())?;
    Ok(())
}

fn register_missing_core_commands(registry: &mut CommandRegistry) {
    let mut defaults = CommandRegistry::default();
    crate::core_commands::register_core_commands(&mut defaults);

    let missing = defaults
        .iter()
        .filter(|(id, _meta)| registry.get((*id).clone()).is_none())
        .map(|(id, meta)| (id.clone(), meta.clone()))
        .collect::<Vec<_>>();

    for (id, meta) in missing {
        registry.register(id, meta);
    }
}

fn default_keymap_service() -> KeymapService {
    fn binding(
        command: &str,
        platform: Option<&str>,
        when: Option<&str>,
        mods: &[&str],
        key: &str,
    ) -> BindingV1 {
        BindingV1 {
            command: Some(command.to_owned()),
            platform: platform.map(str::to_owned),
            when: when.map(str::to_owned),
            keys: KeySpecV1 {
                mods: mods.iter().map(|modifier| (*modifier).to_owned()).collect(),
                key: key.to_owned(),
            },
        }
    }

    let mut bindings = vec![
        binding("focus.next", None, None, &[], "Tab"),
        binding("focus.previous", None, None, &["shift"], "Tab"),
        binding("toast.viewport.focus", None, None, &[], "F8"),
    ];

    for platform in ["windows", "linux", "web"] {
        bindings.extend([
            binding("edit.copy", Some(platform), None, &["ctrl"], "KeyC"),
            binding("edit.cut", Some(platform), None, &["ctrl"], "KeyX"),
            binding("edit.paste", Some(platform), None, &["ctrl"], "KeyV"),
            binding("edit.select_all", Some(platform), None, &["ctrl"], "KeyA"),
        ]);
    }
    bindings.extend([
        binding("edit.copy", Some("macos"), None, &["cmd"], "KeyC"),
        binding("edit.cut", Some("macos"), None, &["cmd"], "KeyX"),
        binding("edit.paste", Some("macos"), None, &["cmd"], "KeyV"),
        binding("edit.select_all", Some("macos"), None, &["cmd"], "KeyA"),
    ]);

    for platform in ["windows", "linux", "web"] {
        bindings.extend([
            binding(
                "edit.undo",
                Some(platform),
                Some("edit.can_undo"),
                &["ctrl"],
                "KeyZ",
            ),
            binding(
                "edit.redo",
                Some(platform),
                Some("edit.can_redo"),
                &["ctrl"],
                "KeyY",
            ),
            binding(
                "edit.redo",
                Some(platform),
                Some("edit.can_redo"),
                &["ctrl", "shift"],
                "KeyZ",
            ),
        ]);
    }
    bindings.extend([
        binding(
            "edit.undo",
            Some("macos"),
            Some("edit.can_undo"),
            &["cmd"],
            "KeyZ",
        ),
        binding(
            "edit.redo",
            Some("macos"),
            Some("edit.can_redo"),
            &["cmd", "shift"],
            "KeyZ",
        ),
    ]);

    KeymapService {
        keymap: Keymap::from_v1(KeymapFileV1 {
            keymap_version: 1,
            bindings,
        })
        .expect("built-in default keymap must be valid"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{KeyCode, Modifiers, Px};
    use fret_runtime::fret_i18n::{I18nService, LocaleId};
    use fret_runtime::{CommandId, CommandMeta, InputContext, KeyChord, Platform, PlatformFilter};

    use crate::core_commands::{
        APP_ABOUT, COMMAND_PALETTE, EDIT_REDO, EDIT_UNDO, FOCUS_NEXT, FOCUS_PREVIOUS,
    };

    fn context(platform: Platform) -> InputContext {
        InputContext {
            platform,
            edit_can_undo: true,
            edit_can_redo: true,
            ..InputContext::default()
        }
    }

    fn chord(key: KeyCode, mods: Modifiers) -> KeyChord {
        KeyChord::new(key, mods)
    }

    fn resolve(app: &Application, context: &InputContext, chord: KeyChord) -> Option<CommandId> {
        app.read_resource(
            app.app_scope(),
            fret_runtime::ui_resources::KEYMAP,
            |service| service.keymap.resolve(context, chord),
        )
        .unwrap()
    }

    #[test]
    fn concrete_installer_provides_current_ui_defaults_after_blank_kernel_construction() {
        let mut app = Application::new();
        install_default_ui_services(&mut app).unwrap();

        assert!(
            app.read_optional_resource(
                app.app_scope(),
                fret_runtime::ui_resources::KEYMAP,
                |_| (),
            )
            .unwrap()
            .is_some()
        );
        assert!(
            app.read_optional_resource(
                app.app_scope(),
                fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS,
                |_| (),
            )
            .unwrap()
            .is_some()
        );
        let locales = app
            .read_resource(
                app.app_scope(),
                fret_runtime::ui_resources::I18N,
                |service| service.preferred_locales().to_vec(),
            )
            .expect("default i18n service must be installed");
        assert_eq!(locales, [LocaleId::default()]);

        for command in [
            COMMAND_PALETTE,
            FOCUS_NEXT,
            FOCUS_PREVIOUS,
            EDIT_UNDO,
            EDIT_REDO,
        ] {
            assert!(
                app.commands().get(CommandId::new(command)).is_some(),
                "core command `{command}` must be registered before keybindings are installed"
            );
        }

        assert_eq!(
            resolve(
                &app,
                &context(Platform::Windows),
                chord(KeyCode::Tab, Modifiers::default()),
            ),
            Some(CommandId::new(FOCUS_NEXT))
        );
        assert_eq!(
            resolve(
                &app,
                &context(Platform::Windows),
                chord(
                    KeyCode::Tab,
                    Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                ),
            ),
            Some(CommandId::new(FOCUS_PREVIOUS))
        );
        assert_eq!(
            resolve(
                &app,
                &context(Platform::Windows),
                chord(
                    KeyCode::KeyP,
                    Modifiers {
                        ctrl: true,
                        ..Modifiers::default()
                    },
                ),
            ),
            Some(CommandId::new(COMMAND_PALETTE)),
            "metadata keybindings prove commands were registered first"
        );
        assert_eq!(
            resolve(
                &app,
                &context(Platform::Windows),
                chord(
                    KeyCode::KeyZ,
                    Modifiers {
                        ctrl: true,
                        ..Modifiers::default()
                    },
                ),
            ),
            Some(CommandId::new(EDIT_UNDO))
        );
        assert_eq!(
            resolve(
                &app,
                &context(Platform::Macos),
                chord(
                    KeyCode::KeyZ,
                    Modifiers {
                        meta: true,
                        shift: true,
                        ..Modifiers::default()
                    },
                ),
            ),
            Some(CommandId::new(EDIT_REDO))
        );
    }

    #[test]
    fn concrete_installer_preserves_explicit_resources_without_duplicate_bindings() {
        let ctrl_p = chord(
            KeyCode::KeyP,
            Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        );
        let explicit_keymap = Keymap::from_v1(KeymapFileV1 {
            keymap_version: 1,
            bindings: vec![BindingV1 {
                command: None,
                platform: Some("windows".to_owned()),
                when: None,
                keys: KeySpecV1 {
                    mods: vec!["ctrl".to_owned()],
                    key: "KeyP".to_owned(),
                },
            }],
        })
        .expect("explicit keymap must be valid");

        let explicit_docking = DockingInteractionSettings {
            tab_drag_threshold: Px(19.0),
            ..DockingInteractionSettings::default()
        };
        let explicit_locale = LocaleId::parse("zh-CN").expect("test locale must be valid");
        let explicit_i18n = I18nService::new(vec![explicit_locale.clone()]);

        let mut app = Application::new();
        let scope = app.app_scope();
        app.provide_resource(
            scope,
            fret_runtime::ui_resources::KEYMAP,
            KeymapService {
                keymap: explicit_keymap,
            },
        )
        .unwrap();
        app.provide_resource(
            scope,
            fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS,
            explicit_docking,
        )
        .unwrap();
        app.provide_resource(scope, fret_runtime::ui_resources::I18N, explicit_i18n)
            .unwrap();
        app.commands_mut()
            .register(CommandId::new(APP_ABOUT), CommandMeta::new("Custom About"));

        install_default_ui_services(&mut app).unwrap();

        assert_eq!(
            app.read_resource(
                scope,
                fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS,
                |settings| *settings,
            )
            .unwrap(),
            explicit_docking
        );
        assert_eq!(
            app.read_resource(scope, fret_runtime::ui_resources::I18N, |service| {
                service.preferred_locales().to_vec()
            })
            .unwrap(),
            [explicit_locale]
        );
        assert_eq!(
            app.commands()
                .get(CommandId::new(APP_ABOUT))
                .unwrap()
                .title
                .as_ref(),
            "Custom About"
        );

        assert_eq!(resolve(&app, &context(Platform::Windows), ctrl_p), None);
        let conflict = app
            .read_resource(scope, fret_runtime::ui_resources::KEYMAP, |service| {
                service.keymap.conflicts().into_iter().find(|conflict| {
                    conflict.signature.platform == PlatformFilter::Windows
                        && conflict.signature.when.is_none()
                        && conflict.signature.sequence == [ctrl_p]
                })
            })
            .unwrap()
            .expect("default binding plus explicit unbind must share one signature");
        assert_eq!(
            conflict.entries.len(),
            2,
            "the explicit keymap must be appended exactly once"
        );
        assert!(
            conflict.entries.last().unwrap().command.is_none(),
            "the explicit unbind must remain last-wins"
        );

        let after_first_install = app
            .read_resource(scope, fret_runtime::ui_resources::KEYMAP, |service| {
                service.keymap.clone()
            })
            .unwrap();
        install_default_ui_services(&mut app).unwrap();
        assert_eq!(
            app.read_resource(scope, fret_runtime::ui_resources::KEYMAP, |service| {
                service.keymap.clone()
            })
            .unwrap(),
            after_first_install,
            "reinstalling defaults must be structurally idempotent"
        );
    }

    #[test]
    fn concrete_installer_preflights_resource_declarations_before_mutating_keymap() {
        const CONFLICTING_DOCKING_RESOURCE: Resource<u64> = Resource::transient(
            ResourceId::from_u128(0x35df_80e8_bac2_41a0_a47a_b0f2_3fe7_87b2),
            "test.conflicting-docking-resource",
            ResourceScopes::APP,
        );

        let explicit_keymap = Keymap::from_v1(KeymapFileV1 {
            keymap_version: 1,
            bindings: vec![BindingV1 {
                command: None,
                platform: Some("windows".to_owned()),
                when: None,
                keys: KeySpecV1 {
                    mods: vec!["ctrl".to_owned()],
                    key: "KeyP".to_owned(),
                },
            }],
        })
        .expect("explicit keymap must be valid");

        let mut app = Application::new();
        let scope = app.app_scope();
        app.provide_resource(
            scope,
            fret_runtime::ui_resources::KEYMAP,
            KeymapService {
                keymap: explicit_keymap.clone(),
            },
        )
        .unwrap();
        app.provide_resource(scope, CONFLICTING_DOCKING_RESOURCE, 7)
            .unwrap();

        assert!(matches!(
            install_default_ui_services(&mut app),
            Err(ResourceError::TypeMismatch { resource })
                if resource == fret_runtime::ui_resources::DOCKING_INTERACTION_SETTINGS.id()
        ));
        assert_eq!(
            app.read_resource(scope, fret_runtime::ui_resources::KEYMAP, |service| {
                service.keymap.clone()
            })
            .unwrap(),
            explicit_keymap,
            "failed preflight must not rewrite a caller-provided keymap"
        );
    }
}
