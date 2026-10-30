//! Scoped kernel-owned environment data, provided through the ordinary Resource mechanism.
//!
//! Applications configure these Runtime-provided resources at App, Workspace, or Window scope.
//! Lookup uses the nearest scoped provider, so a Window shadows its Workspace and the App.
//! Extension code remains subject to Resource provider authority; these declarations introduce
//! no alternate provider path. Captures own immutable values and preserve dependencies even
//! when a resource is absent, independently of legacy Theme/font globals.
//!
//! Detached publication installs one capture before mounting. Published authoring and execution
//! consume that snapshot, while ordinary View attempts register the dependencies through the
//! Resource graph. Legacy retained callers keep their separate migration-only global path.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use fret_runtime::resource::{
    Resource, ResourceDependency, ResourceError, ResourceId, ResourceScopes, ScopeId,
};
use fret_runtime::window_publication::{WindowPublicationDraft, WindowPublicationError};
use fret_runtime::{Application, TextFontStackKey};

use crate::theme::Theme;

/// Application-configured kernel Theme, with nearest scoped provider shadowing.
///
/// Only the Runtime provider may install this resource. An absent provider uses the framework
/// baseline while still recording an absence dependency for subsequent invalidation.
pub const THEME: Resource<Theme> = Resource::transient(
    ResourceId::from_u128(0x345e_0000_0000_0000_0000_0000_0000_0001),
    "fret.ui.environment.theme",
    ResourceScopes::ALL,
);

/// Application-configured kernel font stack identity, with nearest scoped provider shadowing.
///
/// Only the Runtime provider may install this resource. An absent provider resolves to key zero
/// and retains an absence dependency, rather than consulting the legacy font global.
pub const TEXT_FONT_STACK: Resource<TextFontStackKey> = Resource::transient(
    ResourceId::from_u128(0x345e_0000_0000_0000_0000_0000_0000_0002),
    "fret.ui.environment.text-font-stack",
    ResourceScopes::ALL,
);

/// Immutable kernel data and exact resolution dependencies, without typed observation handles.
#[derive(Clone)]
pub(crate) struct PublishedEnvironment {
    theme: Arc<Theme>,
    font_stack_key: u64,
    dependencies: [ResourceDependency; 2],
    scope: ScopeId,
}

/// Exact environment identity for kernel product reuse, separate from content fingerprints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum EnvironmentCacheKey {
    Legacy {
        theme_revision: u64,
        font_stack_key: u64,
    },
    Scoped {
        dependencies: [ResourceDependency; 2],
    },
}

impl EnvironmentCacheKey {
    pub(crate) const fn legacy(theme_revision: u64, font_stack_key: u64) -> Self {
        Self::Legacy {
            theme_revision,
            font_stack_key,
        }
    }

    /// Content-cache fingerprint only; exact kernel product keys compare this enum directly.
    pub(crate) fn fingerprint(self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Legacy {
                theme_revision: _,
                font_stack_key: _,
            }
            | Self::Scoped { dependencies: _ } => true,
        }
    }
}

impl PublishedEnvironment {
    pub(crate) fn capture_for_publication(
        app: &Application,
        draft: &WindowPublicationDraft,
    ) -> Result<Self, WindowPublicationError> {
        let (theme_dependency, theme) =
            app.read_optional_kernel_resource_for_publication(draft, THEME, Theme::clone)?;
        let (font_dependency, font) =
            app.read_optional_kernel_resource_for_publication(draft, TEXT_FONT_STACK, |key| key.0)?;
        let environment = Self {
            theme: Arc::new(theme.unwrap_or_else(Theme::framework_default)),
            font_stack_key: font.unwrap_or(0),
            dependencies: [theme_dependency, font_dependency],
            scope: draft.window_scope(),
        };
        if environment.is_stale_for_publication(app, draft)? {
            return Err(WindowPublicationError::StalePublication {
                publication: draft.id(),
            });
        }
        Ok(environment)
    }

    pub(crate) fn is_stale_for_publication(
        &self,
        app: &Application,
        draft: &WindowPublicationDraft,
    ) -> Result<bool, WindowPublicationError> {
        let (theme, _) = app.read_optional_kernel_resource_for_publication(draft, THEME, |_| ())?;
        let (font, _) =
            app.read_optional_kernel_resource_for_publication(draft, TEXT_FONT_STACK, |_| ())?;
        Ok(self.scope != draft.window_scope() || self.dependencies != [theme, font])
    }

    #[cfg(test)]
    pub(crate) fn capture(app: &Application, scope: ScopeId) -> Result<Self, ResourceError> {
        let theme_observation = app.observe_optional_resource(scope, THEME)?;
        let font_observation = app.observe_optional_resource(scope, TEXT_FONT_STACK)?;
        let theme = app
            .read_optional_resource(scope, THEME, Theme::clone)?
            .unwrap_or_else(Theme::framework_default);
        let font_stack_key = app
            .read_optional_resource(scope, TEXT_FONT_STACK, |key| key.0)?
            .unwrap_or(0);

        // Validate both resolutions after both reads; no observation or Weak<Runtime> escapes.
        for (stale, dependency) in [
            (
                theme_observation.is_stale(app)?,
                theme_observation.dependency(),
            ),
            (
                font_observation.is_stale(app)?,
                font_observation.dependency(),
            ),
        ] {
            if stale {
                // ResourceError has no generic stale-observation variant. A formerly resolved
                // value reports its stale slot; a formerly absent value reports missing data
                // for that captured resolution. Both reject the capture without a panic.
                return Err(match dependency.resolved_slot() {
                    Some(slot) => ResourceError::StaleSlot { slot },
                    None => ResourceError::Missing {
                        resource: dependency.resource_id(),
                        scope,
                    },
                });
            }
        }

        Ok(Self {
            theme: Arc::new(theme),
            font_stack_key,
            dependencies: [
                theme_observation.dependency(),
                font_observation.dependency(),
            ],
            scope,
        })
    }

    pub(crate) fn theme(&self) -> &Theme {
        &self.theme
    }

    pub(crate) fn font_stack_key(&self) -> u64 {
        self.font_stack_key
    }

    /// Theme and font dependencies, in that order, including observed absence.
    pub(crate) fn dependencies(&self) -> [ResourceDependency; 2] {
        self.dependencies
    }

    pub(crate) fn scope(&self) -> ScopeId {
        self.scope
    }

    pub(crate) fn cache_key(&self) -> EnvironmentCacheKey {
        EnvironmentCacheKey::Scoped {
            dependencies: self.dependencies(),
        }
    }

    /// Existing text fingerprints include this effective scoped environment identity.
    pub(crate) fn text_cache_key(&self) -> u64 {
        crate::cache_key::mix(self.cache_key().fingerprint(), self.font_stack_key())
    }

    /// Re-resolve through the same scope and compare exact slot generations and revisions.
    ///
    /// Invalid, closed, and foreign scopes propagate the ordinary Resource error. Like
    /// ResourceObservation, an absent resource that is provided and removed again before this
    /// check resolves to absence again; this is a resolution comparison, not an event log.
    pub(crate) fn is_stale(&self, app: &Application) -> Result<bool, ResourceError> {
        let theme = app
            .observe_optional_resource(self.scope, THEME)?
            .dependency();
        let font = app
            .observe_optional_resource(self.scope, TEXT_FONT_STACK)?
            .dependency();
        Ok(self.dependencies != [theme, font])
    }

    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            theme,
            font_stack_key: _,
            dependencies: _,
            scope: _,
        } = self;
        // ResourceDependency and ScopeId are closed Runtime-scoped generational identities.
        theme.retained_product_is_code_free()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use fret_core::{Px, TextFontAxisSetting, TextFontFeatureSetting, TextStyle};
    use fret_runtime::resource::{ResourceProviderAuthority, ScopeError, ScopeKey, ScopeKind};

    use super::*;
    use crate::theme::ThemeConfig;

    fn configured_theme(name: &str, size: f32) -> Theme {
        let mut theme = Theme::framework_default();
        theme.apply_config(&ThemeConfig {
            name: name.to_owned(),
            author: Some("environment test".to_owned()),
            url: Some("https://example.invalid/theme".to_owned()),
            metrics: HashMap::from([("font.size".to_owned(), size)]),
            text_styles: HashMap::from([(
                "environment.text".to_owned(),
                TextStyle {
                    size: Px(size),
                    features: vec![TextFontFeatureSetting {
                        tag: "liga".into(),
                        value: 0,
                    }],
                    axes: vec![TextFontAxisSetting {
                        tag: "wght".into(),
                        value: 600.0,
                    }],
                    ..TextStyle::default()
                },
            )]),
            ..ThemeConfig::default()
        });
        theme
    }

    #[test]
    fn declarations_have_stable_distinct_ids_and_runtime_authority() {
        assert_eq!(
            THEME.id(),
            ResourceId::from_u128(0x345e_0000_0000_0000_0000_0000_0000_0001)
        );
        assert_eq!(
            TEXT_FONT_STACK.id(),
            ResourceId::from_u128(0x345e_0000_0000_0000_0000_0000_0000_0002)
        );
        assert_ne!(THEME.id(), TEXT_FONT_STACK.id());
        assert_eq!(
            THEME.provider_authority(),
            ResourceProviderAuthority::Runtime
        );
        assert_eq!(
            TEXT_FONT_STACK.provider_authority(),
            ResourceProviderAuthority::Runtime
        );
        for kind in [ScopeKind::App, ScopeKind::Workspace, ScopeKind::Window] {
            assert!(THEME.scopes().allows(kind));
            assert!(TEXT_FONT_STACK.scopes().allows(kind));
        }
    }

    #[test]
    fn absent_resources_capture_framework_defaults_and_both_dependencies() {
        let app = Application::new();
        let scope = app.app_scope();
        let environment = PublishedEnvironment::capture(&app, scope).unwrap();
        assert_eq!(environment.theme().name, Theme::framework_default().name);
        assert_eq!(environment.font_stack_key(), 0);
        assert!(!environment.is_stale(&app).unwrap());
        assert!(environment.retained_product_is_code_free());
        let dependencies = environment.dependencies();
        assert_eq!(dependencies[0].resource_id(), THEME.id());
        assert_eq!(dependencies[1].resource_id(), TEXT_FONT_STACK.id());
        for dependency in dependencies {
            assert_eq!(dependency.request_scope(), scope);
            assert_eq!(dependency.resolved_slot(), None);
            assert_eq!(dependency.revision(), None);
        }
        // Capturing the default environment does not populate legacy globals.
        assert!(app.global::<Theme>().is_none());
        assert!(app.global::<TextFontStackKey>().is_none());
    }

    #[test]
    fn public_font_tags_and_captured_theme_own_their_data() {
        use smol_str::SmolStr;

        const FEATURE: &str = "liga";
        const AXIS: &str = "wght";
        const LONG: &str = "application-owned-long-feature-tag";
        const SPACES: &str = "                                                ";
        let inputs = [FEATURE, LONG, SPACES];
        let style = TextStyle {
            features: inputs
                .iter()
                .enumerate()
                .map(|(index, tag)| TextFontFeatureSetting {
                    tag: fret_core::TextFontTag::new(SmolStr::new_static(tag)),
                    value: index as u32,
                })
                .collect(),
            axes: vec![TextFontAxisSetting {
                tag: fret_core::TextFontTag::new(SmolStr::new_static(AXIS)),
                value: 650.0,
            }],
            ..TextStyle::default()
        };
        let mut theme = Theme::framework_default();
        theme.apply_config(&ThemeConfig {
            text_styles: HashMap::from([("environment.static".to_owned(), style.clone())]),
            ..ThemeConfig::default()
        });
        // The core value boundary already copies static inputs before Theme receives a style.
        let incoming = theme.text_style_by_key("environment.static").unwrap();
        for (feature, input) in incoming.features.iter().zip(inputs) {
            assert_ne!(feature.tag.as_ptr(), input.as_ptr());
        }
        assert_ne!(incoming.axes[0].tag.as_ptr(), AXIS.as_ptr());

        let mut app = Application::new();
        let scope = app.app_scope();
        app.provide_resource(scope, THEME, theme).unwrap();
        let environment = PublishedEnvironment::capture(&app, scope).unwrap();
        app.remove_resource(scope, THEME).unwrap();
        drop(app);

        let owned = environment
            .theme()
            .text_style_by_key("environment.static")
            .unwrap();
        assert_eq!(owned, style);
        for (feature, input) in owned.features.iter().zip(inputs) {
            assert_ne!(feature.tag.as_ptr(), input.as_ptr());
        }
        assert_ne!(owned.axes[0].tag.as_ptr(), AXIS.as_ptr());
        assert!(environment.retained_product_is_code_free());
    }

    #[test]
    fn two_windows_resolve_nearest_providers_in_different_workspaces() {
        let mut app = Application::new();
        let root = app.app_scope();
        let workspace_a = app
            .create_workspace_scope(ScopeKey::from_u128(0x345e_0101), "workspace a")
            .unwrap();
        let workspace_b = app
            .create_workspace_scope(ScopeKey::from_u128(0x345e_0102), "workspace b")
            .unwrap();
        let window_a = app
            .create_window_scope(
                ScopeKey::from_u128(0x345e_0103),
                "window a",
                Some(workspace_a),
            )
            .unwrap();
        let window_b = app
            .create_window_scope(
                ScopeKey::from_u128(0x345e_0104),
                "window b",
                Some(workspace_b),
            )
            .unwrap();
        app.provide_resource(root, THEME, configured_theme("app", 13.0))
            .unwrap();
        app.provide_resource(root, TEXT_FONT_STACK, TextFontStackKey(1))
            .unwrap();
        app.provide_resource(workspace_a, THEME, configured_theme("workspace a", 14.0))
            .unwrap();
        app.provide_resource(workspace_a, TEXT_FONT_STACK, TextFontStackKey(2))
            .unwrap();
        app.provide_resource(workspace_b, THEME, configured_theme("workspace b", 15.0))
            .unwrap();
        let inherited_a = PublishedEnvironment::capture(&app, window_a).unwrap();
        let inherited_b = PublishedEnvironment::capture(&app, window_b).unwrap();
        assert_eq!(inherited_a.theme().name, "workspace a");
        assert_eq!(inherited_a.font_stack_key(), 2);
        assert_eq!(inherited_b.theme().name, "workspace b");
        assert_eq!(inherited_b.font_stack_key(), 1);

        app.provide_resource(window_a, THEME, configured_theme("window a", 16.0))
            .unwrap();
        app.provide_resource(window_a, TEXT_FONT_STACK, TextFontStackKey(3))
            .unwrap();
        assert!(inherited_a.is_stale(&app).unwrap());
        assert!(!inherited_b.is_stale(&app).unwrap());
        let shadow = PublishedEnvironment::capture(&app, window_a).unwrap();
        assert_eq!(shadow.theme().name, "window a");
        assert_eq!(shadow.font_stack_key(), 3);
        app.update_resource(workspace_a, THEME, |theme, _| {
            theme.name = "hidden workspace update".to_owned();
        })
        .unwrap();
        assert!(!shadow.is_stale(&app).unwrap());

        app.remove_resource(window_a, THEME).unwrap();
        app.remove_resource(window_a, TEXT_FONT_STACK).unwrap();
        assert!(shadow.is_stale(&app).unwrap());
        let fallback = PublishedEnvironment::capture(&app, window_a).unwrap();
        assert_eq!(fallback.theme().name, "hidden workspace update");
        assert_eq!(fallback.font_stack_key(), 2);
        app.reattach_window_scope(window_a, Some(workspace_b))
            .unwrap();
        assert!(fallback.is_stale(&app).unwrap());
        let reattached = PublishedEnvironment::capture(&app, window_a).unwrap();
        assert_eq!(reattached.theme().name, "workspace b");
        assert_eq!(reattached.font_stack_key(), 1);
    }

    #[test]
    fn theme_absence_provide_update_remove_preserves_old_capture_values() {
        let mut app = Application::new();
        let scope = app.app_scope();
        let absent = PublishedEnvironment::capture(&app, scope).unwrap();
        let default_name = absent.theme().name.clone();
        app.provide_resource(scope, THEME, configured_theme("first", 17.0))
            .unwrap();
        assert!(absent.is_stale(&app).unwrap());
        let first = PublishedEnvironment::capture(&app, scope).unwrap();
        let first_clone = first.clone();
        let first_revision = first.dependencies()[0].revision();
        app.update_resource(scope, THEME, |theme, _| {
            theme.apply_config(&ThemeConfig {
                name: "second".to_owned(),
                metrics: HashMap::from([("font.size".to_owned(), 21.0)]),
                ..ThemeConfig::default()
            });
        })
        .unwrap();
        assert!(first.is_stale(&app).unwrap());
        let second = PublishedEnvironment::capture(&app, scope).unwrap();
        assert_eq!(second.theme().name, "second");
        assert_eq!(second.theme().metric_by_key("font.size"), Some(Px(21.0)));
        assert_ne!(second.dependencies()[0].revision(), first_revision);
        assert_eq!(first_clone.theme().name, "first");
        assert_eq!(first.theme().metric_by_key("font.size"), Some(Px(17.0)));
        let text = first.theme().text_style_by_key("environment.text").unwrap();
        assert_eq!(text.features[0].tag.as_str(), "liga");
        assert_eq!(text.axes[0].value, 600.0);
        assert!(first.retained_product_is_code_free());
        assert!(Arc::ptr_eq(&first.theme, &first_clone.theme));
        assert_eq!(absent.theme().name, default_name);

        app.remove_resource(scope, THEME).unwrap();
        assert!(second.is_stale(&app).unwrap());
        let removed = PublishedEnvironment::capture(&app, scope).unwrap();
        assert_eq!(removed.theme().name, default_name);
        assert_eq!(removed.dependencies()[0].resolved_slot(), None);
        assert_eq!(second.theme().name, "second");
        assert!(!removed.is_stale(&app).unwrap());
    }

    #[test]
    fn font_absence_provide_update_remove_preserves_old_capture_values() {
        let mut app = Application::new();
        let scope = app.app_scope();
        let absent = PublishedEnvironment::capture(&app, scope).unwrap();
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(41))
            .unwrap();
        assert!(absent.is_stale(&app).unwrap());
        let first = PublishedEnvironment::capture(&app, scope).unwrap();
        app.update_resource(scope, TEXT_FONT_STACK, |key, _| key.0 = 42)
            .unwrap();
        assert!(first.is_stale(&app).unwrap());
        let second = PublishedEnvironment::capture(&app, scope).unwrap();
        assert_eq!(absent.font_stack_key(), 0);
        assert_eq!(first.font_stack_key(), 41);
        assert_eq!(second.font_stack_key(), 42);
        assert_eq!(
            first.dependencies()[1].resolved_slot(),
            second.dependencies()[1].resolved_slot()
        );
        assert_ne!(
            first.dependencies()[1].revision(),
            second.dependencies()[1].revision()
        );
        app.remove_resource(scope, TEXT_FONT_STACK).unwrap();
        assert!(second.is_stale(&app).unwrap());
        let removed = PublishedEnvironment::capture(&app, scope).unwrap();
        assert_eq!(removed.font_stack_key(), 0);
        assert_eq!(removed.dependencies()[1].resolved_slot(), None);
        assert_eq!(second.font_stack_key(), 42);
        assert!(!removed.is_stale(&app).unwrap());
    }

    #[test]
    fn same_value_replacement_changes_slot_generation_for_both_resources() {
        let mut app = Application::new();
        let scope = app.app_scope();
        app.provide_resource(scope, THEME, configured_theme("same", 13.0))
            .unwrap();
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(7))
            .unwrap();
        let first = PublishedEnvironment::capture(&app, scope).unwrap();
        app.remove_resource(scope, THEME).unwrap();
        app.remove_resource(scope, TEXT_FONT_STACK).unwrap();
        app.provide_resource(scope, THEME, configured_theme("same", 13.0))
            .unwrap();
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(7))
            .unwrap();
        let replacement = PublishedEnvironment::capture(&app, scope).unwrap();
        assert!(first.is_stale(&app).unwrap());
        assert!(!replacement.is_stale(&app).unwrap());
        for (old, new) in first
            .dependencies()
            .into_iter()
            .zip(replacement.dependencies())
        {
            assert_ne!(old.resolved_slot(), new.resolved_slot());
            assert_eq!(old.revision(), new.revision());
        }
        assert_eq!(first.theme().name, replacement.theme().name);
        assert_eq!(first.font_stack_key(), replacement.font_stack_key());
    }

    #[test]
    fn foreign_application_scope_is_rejected_for_capture_and_staleness() {
        let app = Application::new();
        let other_app = Application::new();
        let scope = app.app_scope();
        let environment = PublishedEnvironment::capture(&app, scope).unwrap();
        assert!(matches!(
            PublishedEnvironment::capture(&other_app, scope),
            Err(ResourceError::Scope(ScopeError::Foreign { scope: rejected })) if rejected == scope
        ));
        assert!(matches!(
            environment.is_stale(&other_app),
            Err(ResourceError::Scope(ScopeError::Foreign { scope: rejected })) if rejected == scope
        ));
    }

    #[test]
    fn closed_scope_generation_is_rejected_even_after_key_reuse() {
        let mut app = Application::new();
        let key = ScopeKey::from_u128(0x345e_0201);
        let window = app.create_window_scope(key, "first", None).unwrap();
        let environment = PublishedEnvironment::capture(&app, window).unwrap();
        app.close_window_scope(window).unwrap();
        let replacement = app.create_window_scope(key, "replacement", None).unwrap();
        assert_ne!(window, replacement);
        assert!(matches!(
            environment.is_stale(&app),
            Err(ResourceError::Scope(ScopeError::Stale { scope })) if scope == window
        ));
        assert!(matches!(
            PublishedEnvironment::capture(&app, window),
            Err(ResourceError::Scope(ScopeError::Stale { scope })) if scope == window
        ));
        assert!(
            !PublishedEnvironment::capture(&app, replacement)
                .unwrap()
                .is_stale(&app)
                .unwrap()
        );
    }
}
