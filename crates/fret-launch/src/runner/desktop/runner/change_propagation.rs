use std::any::TypeId;

use super::{WinitAppDriver, WinitRunner, WinitWindowContext};

impl<D: WinitAppDriver> WinitRunner<D> {
    pub(super) fn propagate_model_changes(&mut self) -> bool {
        let changed = self.app.take_changed_models();
        if changed.is_empty() {
            return false;
        }

        for (window, runtime) in self.windows.iter_mut() {
            self.driver.handle_model_changes(
                WinitWindowContext {
                    app: &mut self.app,
                    window,
                    state: &mut runtime.user,
                },
                &changed,
            );
        }
        true
    }

    pub(super) fn propagate_global_changes(&mut self) -> bool {
        let changed = self.app.take_changed_globals();
        let changed_resources = self.app.take_resource_changes();
        if changed.is_empty() && changed_resources.is_empty() {
            return false;
        }
        let keymap_changed = changed_resources
            .iter()
            .any(|change| change.resource_id() == fret_runtime::ui_resources::KEYMAP.id());
        let i18n_changed = changed_resources
            .iter()
            .any(|change| change.resource_id() == fret_runtime::ui_resources::I18N.id());

        #[cfg(windows)]
        {
            if keymap_changed {
                super::windows_menu::sync_keymap_from_app(&self.app);
            }
            if changed.contains(&TypeId::of::<fret_runtime::WindowInputContextService>())
                || changed.contains(&TypeId::of::<fret_runtime::WindowCommandEnabledService>())
                || changed.contains(&TypeId::of::<
                    fret_runtime::WindowCommandActionAvailabilityService,
                >())
                || changed.contains(&TypeId::of::<fret_runtime::WindowCommandGatingService>())
            {
                super::windows_menu::sync_command_gating_from_app(&self.app);
            }
        }

        #[cfg(target_os = "macos")]
        {
            if keymap_changed {
                super::macos_menu::sync_keymap_from_app(&self.app);
            }
            if changed.contains(&TypeId::of::<fret_runtime::WindowInputContextService>())
                || changed.contains(&TypeId::of::<fret_runtime::WindowCommandEnabledService>())
                || changed.contains(&TypeId::of::<
                    fret_runtime::WindowCommandActionAvailabilityService,
                >())
                || changed.contains(&TypeId::of::<fret_runtime::WindowCommandGatingService>())
            {
                super::macos_menu::sync_command_gating_from_app(&self.app);
            }
            if keymap_changed && let Some(menu_bar) = self.menu_bar.clone() {
                super::macos_menu::set_app_menu_bar(&self.app, &menu_bar);
            }
        }

        if changed.contains(&TypeId::of::<fret_core::TextFontFamilyConfig>())
            && let Some(renderer) = self.renderer.as_mut()
            && crate::runner::font_catalog::sync_renderer_font_families_from_globals(
                &mut self.app,
                renderer,
            )
        {
            for (_id, state) in self.windows.iter() {
                state.window.request_redraw();
            }
        }

        if i18n_changed
            && let Some(renderer) = self.renderer.as_mut()
            && crate::runner::font_catalog::sync_renderer_locale_from_resource(
                &mut self.app,
                renderer,
            )
        {
            for (_id, state) in self.windows.iter() {
                state.window.request_redraw();
            }
        }

        if !changed_resources.is_empty() {
            for (window, runtime) in self.windows.iter_mut() {
                self.driver.handle_resource_changes(
                    WinitWindowContext {
                        app: &mut self.app,
                        window,
                        state: &mut runtime.user,
                    },
                    &changed_resources,
                );
            }
        }

        if !changed.is_empty() {
            for (window, runtime) in self.windows.iter_mut() {
                self.driver.handle_global_changes(
                    WinitWindowContext {
                        app: &mut self.app,
                        window,
                        state: &mut runtime.user,
                    },
                    &changed,
                );
            }
        }
        true
    }
}
