use std::sync::Arc;

use fret_core::{AppWindowId, Rect};
use fret_runtime::Application;
use fret_runtime::extension::ExtensionId;
use fret_runtime::resource::{ScopeId, ScopeKey};
use fret_runtime::window_publication::{
    ExtensionWindowUiParticipantPreparation, ExtensionWindowUiRetirementRequest,
    WindowPublicationError, WindowPublicationId,
};

use crate::authoring::AuthoringError;
use crate::interaction_snapshot::InteractionSnapshot;

use super::WindowUiRuntime;

/// Preparation-only, all-Window input for a future Extension UI epoch reconstruction barrier.
///
/// The batch deliberately exposes no retirement target or proof capability. Dropping it fails
/// closed because this slice cannot yet rebuild and atomically publish the next Window generation.
#[must_use = "an Extension Window UI preparation must continue through a sealed reconstruction barrier"]
pub(crate) struct PreparedWindowUiEpochBatch {
    request: Option<ExtensionWindowUiRetirementRequest>,
    runtime: ExtensionWindowUiParticipantPreparation,
    windows: Vec<PreparedWindowUiEpochWindow>,
}

pub(crate) struct PreparedWindowUiEpochWindow {
    platform_window: AppWindowId,
    scope_key: ScopeKey,
    window_scope: ScopeId,
    source_publication: Option<WindowPublicationId>,
    retirement_target: bool,
    bounds: Option<Rect>,
    root_name: Option<Arc<str>>,
    interaction: Option<InteractionSnapshot>,
}

impl PreparedWindowUiEpochBatch {
    pub(crate) fn revision(&self) -> u64 {
        self.runtime.revision()
    }

    pub(crate) fn departing_extensions(&self) -> &[ExtensionId] {
        self.runtime.departing_extensions()
    }

    pub(crate) fn retained_extensions(&self) -> &[ExtensionId] {
        self.runtime.retained_extensions()
    }

    pub(crate) fn windows(&self) -> &[PreparedWindowUiEpochWindow] {
        &self.windows
    }
}

impl Drop for PreparedWindowUiEpochBatch {
    fn drop(&mut self) {
        if let Some(request) = self.request.take() {
            request.fail_participant_preparation();
        }
    }
}

impl PreparedWindowUiEpochWindow {
    pub(crate) const fn platform_window(&self) -> AppWindowId {
        self.platform_window
    }

    pub(crate) const fn scope_key(&self) -> ScopeKey {
        self.scope_key
    }

    pub(crate) const fn window_scope(&self) -> ScopeId {
        self.window_scope
    }

    pub(crate) const fn source_publication(&self) -> Option<WindowPublicationId> {
        self.source_publication
    }

    pub(crate) const fn is_retirement_target(&self) -> bool {
        self.retirement_target
    }

    pub(crate) const fn bounds(&self) -> Option<Rect> {
        self.bounds
    }

    pub(crate) fn root_name(&self) -> Option<&str> {
        self.root_name.as_deref()
    }

    pub(crate) const fn interaction(&self) -> Option<&InteractionSnapshot> {
        self.interaction.as_ref()
    }
}

impl WindowUiRuntime {
    pub(crate) fn prepare_extension_window_ui_batch(
        &self,
        app: &Application,
        request: ExtensionWindowUiRetirementRequest,
    ) -> Result<PreparedWindowUiEpochBatch, AuthoringError> {
        let result = self.prepare_extension_window_ui_batch_inner(app, &request);

        match result {
            Ok((runtime, windows)) => Ok(PreparedWindowUiEpochBatch {
                request: Some(request),
                runtime,
                windows,
            }),
            Err(error) => {
                request.fail_participant_preparation();
                Err(error)
            }
        }
    }

    fn prepare_extension_window_ui_batch_inner(
        &self,
        app: &Application,
        request: &ExtensionWindowUiRetirementRequest,
    ) -> Result<
        (
            ExtensionWindowUiParticipantPreparation,
            Vec<PreparedWindowUiEpochWindow>,
        ),
        AuthoringError,
    > {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        let runtime = authority.prepare_extension_window_ui_participant(app, request)?;
        let mut windows = Vec::new();
        windows
            .try_reserve_exact(runtime.windows().len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;

        for participant in runtime.windows() {
            let source_publication = participant.publication();
            let (bounds, root_name, interaction) = match source_publication {
                Some(publication) => {
                    let product = self
                        .publications
                        .get(&publication)
                        .ok_or(AuthoringError::MissingWindowPublication { publication })?;
                    if product.id != publication
                        || product.platform_window != participant.platform_window()
                        || product.window_scope != participant.window_scope()
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    (
                        Some(product.bounds),
                        Some(Arc::clone(&product.root_name)),
                        Some(product.capture_interaction_snapshot(
                            participant.platform_window(),
                            participant.window_scope(),
                            publication,
                        )),
                    )
                }
                None => {
                    if self
                        .publications
                        .values()
                        .any(|product| product.window_scope == participant.window_scope())
                    {
                        return Err(
                            WindowPublicationError::ExtensionWindowUiParticipantMismatch.into()
                        );
                    }
                    (None, None, None)
                }
            };
            windows.push(PreparedWindowUiEpochWindow {
                platform_window: participant.platform_window(),
                scope_key: participant.scope_key(),
                window_scope: participant.window_scope(),
                source_publication,
                retirement_target: participant.is_retirement_target(),
                bounds,
                root_name,
                interaction,
            });
        }

        if self.publications.iter().any(|(publication, product)| {
            !runtime.windows().iter().any(|participant| {
                participant.publication() == Some(*publication)
                    && participant.platform_window() == product.platform_window
                    && participant.window_scope() == product.window_scope
            })
        }) {
            return Err(WindowPublicationError::ExtensionWindowUiParticipantMismatch.into());
        }

        Ok((runtime, windows))
    }
}

#[cfg(test)]
mod tests {
    use std::task::Poll;

    use fret_core::{Point, Px, Size};
    use fret_runtime::ExtensionRestartReason;
    use fret_runtime::extension::{
        ContributionId, ExtensionManifest, ExtensionRegistrar, ExtensionReplacementPolicy,
        ExtensionScopeTarget, ExtensionVersion,
    };
    use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeKey};
    use slotmap::KeyData;

    use crate::element::TextProps;
    use crate::{IntoElement, View, ViewCx};

    use super::*;

    const EXTENSION: ExtensionId = ExtensionId::from_u128(0x3444_8a01);
    const CONTRIBUTION: ContributionId = ContributionId::from_u128(0x3444_8a02);
    const RESOURCE: Resource<u32> = Resource::transient(
        ResourceId::from_u128(0x3444_8a03),
        "tests.extension-window-ui-participant",
        ResourceScopes::APP,
    );

    struct ResourceView;

    impl View for ResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(RESOURCE, |value| *value)?;
            Ok(TextProps::new(format!("extension value {value}")))
        }
    }

    fn extension(version: u16) -> fret_runtime::Extension {
        let mut registrar = ExtensionRegistrar::new(
            ExtensionManifest::new(
                EXTENSION,
                "extension-window-ui-participant",
                ExtensionVersion::new(1, version, 0),
            )
            .replacement_policy(ExtensionReplacementPolicy::Reset),
        )
        .unwrap();
        registrar
            .provide_resource(
                CONTRIBUTION,
                ExtensionScopeTarget::App,
                RESOURCE,
                u32::from(version) + 1,
            )
            .unwrap();
        registrar.finish()
    }

    fn platform_window(raw: u64) -> AppWindowId {
        AppWindowId::from(KeyData::from_ffi(raw))
    }

    fn bounds(width: f32) -> Rect {
        Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(width), Px(180.0)),
        )
    }

    fn bind_window(
        app: &mut Application,
        raw: u64,
        name: &str,
    ) -> (AppWindowId, ScopeId, ScopeKey) {
        let platform = platform_window(raw);
        let key = ScopeKey::from_u128(raw as u128);
        let scope = app.create_window_scope(key, name, None).unwrap();
        app.bind_platform_window(platform, scope).unwrap();
        (platform, scope, key)
    }

    #[test]
    fn prepare_collects_every_managed_window_without_retiring_any_product() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, affected_key) =
            bind_window(&mut app, 0x3444_8a11, "affected window");
        let (disjoint_window, disjoint_scope, disjoint_key) =
            bind_window(&mut app, 0x3444_8a12, "disjoint window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected_bounds = bounds(320.0);
        let disjoint_bounds = bounds(640.0);
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                affected_window,
                affected_bounds,
                "affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                disjoint_window,
                disjoint_bounds,
                "disjoint-root",
                TextProps::new("disjoint"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let revision = app.extension_graph_revision();
        let mut transaction = app.begin_replace_extension(extension(1)).unwrap();
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");

        let batch = windows
            .prepare_extension_window_ui_batch(&app, request)
            .unwrap();

        assert_eq!(batch.revision(), revision + 1);
        assert_eq!(batch.departing_extensions(), &[EXTENSION]);
        assert_eq!(batch.retained_extensions(), &[EXTENSION]);
        assert_eq!(batch.windows().len(), 2);
        assert!(batch.windows()[0].scope_key() < batch.windows()[1].scope_key());
        let affected = batch
            .windows()
            .iter()
            .find(|window| window.scope_key() == affected_key)
            .unwrap();
        assert_eq!(affected.platform_window(), affected_window);
        assert_eq!(affected.window_scope(), affected_scope);
        assert_eq!(affected.source_publication(), Some(affected_publication));
        assert!(affected.is_retirement_target());
        assert_eq!(affected.bounds(), Some(affected_bounds));
        assert_eq!(affected.root_name(), Some("affected-root"));
        assert_eq!(
            affected
                .interaction()
                .expect("a current product produces a code-free snapshot")
                .source_publication(),
            affected_publication
        );
        let disjoint = batch
            .windows()
            .iter()
            .find(|window| window.scope_key() == disjoint_key)
            .unwrap();
        assert_eq!(disjoint.platform_window(), disjoint_window);
        assert_eq!(disjoint.window_scope(), disjoint_scope);
        assert_eq!(disjoint.source_publication(), Some(disjoint_publication));
        assert!(!disjoint.is_retirement_target());
        assert_eq!(disjoint.bounds(), Some(disjoint_bounds));
        assert_eq!(disjoint.root_name(), Some("disjoint-root"));
        assert_eq!(windows.publications.len(), 2);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );

        drop(batch);

        let reason = ExtensionRestartReason::WindowUiRetirementIncomplete {
            departing: vec![EXTENSION],
            product_count: 1,
        };
        assert_eq!(app.extension_restart_reason(), Some(reason));
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert_eq!(windows.publications.len(), 2);
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn missing_ui_product_fails_preparation_without_retiring_runtime_heads() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (affected_window, affected_scope, _) =
            bind_window(&mut app, 0x3444_8a21, "missing product window");
        let (disjoint_window, disjoint_scope, _) =
            bind_window(&mut app, 0x3444_8a22, "preserved product window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let affected = app.new_entity(ResourceView).unwrap();
        let affected_publication = windows
            .publish_window(
                &mut app,
                affected_window,
                bounds(320.0),
                "affected-root",
                affected.clone(),
            )
            .unwrap();
        let disjoint_publication = windows
            .publish_window(
                &mut app,
                disjoint_window,
                bounds(640.0),
                "disjoint-root",
                TextProps::new("disjoint"),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = app.begin_replace_extension(extension(1)).unwrap();
        let request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let held = windows
            .publications
            .remove(&affected_publication)
            .expect("the affected UI product exists before the injected mismatch");

        let error = match windows.prepare_extension_window_ui_batch(&app, request) {
            Ok(_) => panic!("a missing exact UI product must fail preparation"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::MissingWindowPublication { publication }
                if publication == affected_publication
        ));
        assert_eq!(windows.publications.len(), 1);
        assert!(windows.publications.contains_key(&disjoint_publication));
        assert_eq!(
            app.window_publication_head(affected_scope).unwrap(),
            Some(affected_publication)
        );
        assert_eq!(
            app.window_publication_head(disjoint_scope).unwrap(),
            Some(disjoint_publication)
        );
        windows.publications.insert(affected_publication, held);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        assert_eq!(windows.publications.len(), 2);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn partially_consumed_retirement_request_cannot_prepare_the_window_batch() {
        let mut app = Application::new();
        let _ = app.install_extension(extension(0)).unwrap();
        let (window, scope, _) = bind_window(&mut app, 0x3444_8a31, "consumed request window");
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let view = app.new_entity(ResourceView).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds(320.0),
                "affected-root",
                view.clone(),
            )
            .unwrap();
        let before_graph = app.extension_graph_fingerprint();
        let mut transaction = app.begin_replace_extension(extension(1)).unwrap();
        let mut request = app
            .take_extension_window_ui_retirement_request(&mut transaction)
            .unwrap()
            .expect("the Resource-backed product must require exact retirement");
        let coordinate = request.targets()[0];
        let held_target = request.take_target(coordinate).unwrap();

        let error = match windows.prepare_extension_window_ui_batch(&app, request) {
            Ok(_) => panic!("preparation must precede every retirement-target take"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::WindowPublication(
                WindowPublicationError::ExtensionWindowUiParticipantMismatch
            )
        ));
        assert_eq!(windows.publications.len(), 1);
        assert!(windows.publications.contains_key(&publication));
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(publication)
        );
        drop(held_target);
        assert!(matches!(
            app.poll_extension_transaction(&mut transaction),
            Poll::Ready(Err(_))
        ));
        assert_eq!(app.extension_graph_fingerprint(), before_graph);
        windows.shutdown(&mut app).unwrap();
    }
}
