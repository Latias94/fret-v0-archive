use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use fret_core::{AppWindowId, Event, NodeId, Rect, UiServices};
use fret_runtime::Application;
use fret_runtime::restart::UiWindowExecutionPhase;
use fret_runtime::window_publication::{
    ExtensionWindowUiRetiredProduct, ExtensionWindowUiRetirementFinish, WindowPublicationError,
    WindowPublicationId, WindowPublicationPostCommit, WindowPublicationRetirementRequest,
    WindowSubscriptionActivationOutcome, WindowUiAuthority, WindowUiRetention,
    WindowUiRetentionFinish, WindowUiRetirementFinish,
};

use crate::authoring::{
    AuthoringError, IntoElement, ViewPlacementBinding, WindowLoweringProduct, lower_window_root_at,
};
#[cfg(feature = "diagnostics")]
use crate::declarative::frame::{ElementInstance, layout_style_for_instance};
use crate::declarative::frame::{ScrollHandleBinding, WindowFrame};
use crate::elements::{ElementContext, WindowElementState, global_root};
use crate::interaction_snapshot::{
    InteractionSnapshot, InteractionTargetCatalog, StableInteractionTarget,
};
use crate::{Theme, UiTree};

#[cfg_attr(not(test), allow(dead_code))]
mod epoch_participant;

/// One complete detached Window UI product addressed by the runtime publication head.
struct WindowUiPublication {
    id: WindowPublicationId,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    candidate: DetachedWindowUiCandidate,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    interaction_targets: InteractionTargetCatalog,
    _element_state: WindowElementState,
    _scroll_bindings: Vec<ScrollHandleBinding>,
    retention: WindowUiRetention,
}

struct DetachedWindowUiPublication {
    id: WindowPublicationId,
    platform_window: AppWindowId,
    window_scope: fret_runtime::resource::ScopeId,
    bounds: Rect,
    root_name: Arc<str>,
    candidate: DetachedWindowUiCandidate,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    interaction_targets: InteractionTargetCatalog,
    element_state: WindowElementState,
    scroll_bindings: Vec<ScrollHandleBinding>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowUiProductInventory {
    Complete,
    Incomplete(WindowUiProductInventoryGap),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowUiProductInventoryGap {
    TreeField,
    FrameField,
    LegacyModelBinding,
    StaticPointer,
    LegacyTypedState,
}

impl DetachedWindowUiPublication {
    fn retained_field_inventory(&self) -> WindowUiProductInventory {
        let Self {
            id: _,
            platform_window: _,
            window_scope: _,
            bounds: _,
            root_name: _,
            candidate,
            root: _,
            placements: _,
            interaction_targets: _,
            element_state,
            scroll_bindings: _,
        } = self;
        let DetachedWindowUiCandidate { tree, frame } = candidate;
        if !tree.retained_product_is_code_free() {
            return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField);
        }
        if frame.contains_legacy_model_binding() {
            return WindowUiProductInventory::Incomplete(
                WindowUiProductInventoryGap::LegacyModelBinding,
            );
        }
        if frame.contains_unattributed_static_pointer() {
            return WindowUiProductInventory::Incomplete(
                WindowUiProductInventoryGap::StaticPointer,
            );
        }
        if !frame.retained_product_is_code_free() {
            return WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::FrameField);
        }
        if !element_state.retained_product_is_code_free() {
            return WindowUiProductInventory::Incomplete(
                WindowUiProductInventoryGap::LegacyTypedState,
            );
        }
        WindowUiProductInventory::Complete
    }

    fn with_retention(self, retention: WindowUiRetention) -> WindowUiPublication {
        let Self {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            element_state,
            scroll_bindings,
        } = self;
        WindowUiPublication {
            id,
            platform_window,
            window_scope,
            bounds,
            root_name,
            candidate,
            root,
            placements,
            interaction_targets,
            _element_state: element_state,
            _scroll_bindings: scroll_bindings,
            retention,
        }
    }
}

#[derive(Default)]
struct DetachedWindowUiCandidate {
    tree: UiTree,
    frame: WindowFrame,
}

impl WindowUiPublication {
    fn capture_interaction_snapshot(
        &self,
        source_window: AppWindowId,
        source_scope: fret_runtime::resource::ScopeId,
        source_publication: WindowPublicationId,
    ) -> InteractionSnapshot {
        let focus = self.candidate.tree.focus().and_then(|node| {
            let retained = self.candidate.tree.node_element_record(node)?;
            let frame_record = self.candidate.frame.instances.get(node)?;
            if frame_record.element != retained.element()
                || frame_record.instance.kernel_kind() != retained.kind()
                || self
                    .candidate
                    .frame
                    .instances
                    .node_for_element(retained.element())
                    != Some(node)
                || !frame_record
                    .instance
                    .allows_focus_only_interaction_patch_target()
            {
                return None;
            }
            Some((retained.element(), retained.kind()))
        });
        InteractionSnapshot::capture(
            source_window,
            source_scope,
            source_publication,
            focus,
            &self.interaction_targets,
        )
    }
}

impl DetachedWindowUiCandidate {
    fn prepare_exact_focus_target(
        &mut self,
        targets: &InteractionTargetCatalog,
        target: StableInteractionTarget,
    ) -> Option<NodeId> {
        if targets.transferable_provenance(target.element) != Some(target.provenance.clone()) {
            return None;
        }

        let node = self
            .tree
            .resolve_live_attached_node_for_element_seeded(target.element, None)?;
        if self.frame.instances.node_for_element(target.element) != Some(node) {
            return None;
        }
        let retained = self.tree.node_element_record(node)?;
        let record = self.frame.instances.get(node)?;
        if retained.element() != target.element
            || retained.kind() != target.kind
            || record.element != target.element
            || record.instance.kernel_kind() != target.kind
            || !record.instance.allows_focus_only_interaction_patch_target()
        {
            return None;
        }

        let mut ancestor = self.tree.node_parent_in_layer_tree(node);
        while let Some(ancestor_node) = ancestor {
            if self
                .frame
                .instances
                .get(ancestor_node)
                .is_some_and(|record| !record.instance.allows_interaction_patch_descendant())
            {
                return None;
            }
            ancestor = self.tree.node_parent_in_layer_tree(ancestor_node);
        }
        self.tree
            .interaction_patch_target_is_in_active_focus_layer(node)
            .then_some(node)
    }
}

/// Move-only patch prepared against one sealed candidate publication.
#[must_use = "a prepared interaction patch must be consumed before publishing its candidate"]
struct PreparedInteractionPatch<'candidate> {
    _source_publication: WindowPublicationId,
    _target_window: AppWindowId,
    _target_scope: fret_runtime::resource::ScopeId,
    _target_publication: WindowPublicationId,
    candidate: &'candidate mut DetachedWindowUiCandidate,
    focus: Option<NodeId>,
}

impl<'candidate> PreparedInteractionPatch<'candidate> {
    fn prepare(
        snapshot: &InteractionSnapshot,
        target_window: AppWindowId,
        target_scope: fret_runtime::resource::ScopeId,
        target_publication: WindowPublicationId,
        candidate: &'candidate mut DetachedWindowUiCandidate,
        targets: &InteractionTargetCatalog,
    ) -> Self {
        let focus = snapshot
            .focus_for_candidate(target_window, target_scope, target_publication)
            .and_then(|target| candidate.prepare_exact_focus_target(targets, target));
        Self {
            _source_publication: snapshot.source_publication(),
            _target_window: target_window,
            _target_scope: target_scope,
            _target_publication: target_publication,
            candidate,
            focus,
        }
    }

    /// Apply this already-validated patch exactly once while the candidate is still detached.
    fn apply(self) {
        self.candidate
            .tree
            .set_focus_unchecked(self.focus, "prepared interaction patch");
    }
}

/// Owned, code-free inspection data for one current Window publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowUiSnapshot {
    publication: WindowPublicationId,
    root: NodeId,
    children: Vec<NodeId>,
    child_elements: Vec<Option<crate::GlobalElementId>>,
}

impl WindowUiSnapshot {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub const fn root(&self) -> NodeId {
        self.root
    }

    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    pub fn child_elements(&self) -> &[Option<crate::GlobalElementId>] {
        &self.child_elements
    }
}

/// Owned, code-free element inspection for one current Window publication.
#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct WindowUiElementInspection {
    publication: WindowPublicationId,
    roots: Vec<NodeId>,
    nodes: HashMap<NodeId, WindowUiElementInspectionNode>,
}

#[cfg(feature = "diagnostics")]
impl WindowUiElementInspection {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    pub fn node(&self, node: NodeId) -> Option<&WindowUiElementInspectionNode> {
        self.nodes.get(&node)
    }
}

/// One code-free node in [`WindowUiElementInspection`].
#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone)]
pub struct WindowUiElementInspectionNode {
    node: NodeId,
    element: crate::GlobalElementId,
    kind: &'static str,
    layout: crate::element::LayoutStyle,
    opacity: Option<f32>,
    children: Vec<NodeId>,
}

#[cfg(feature = "diagnostics")]
impl WindowUiElementInspectionNode {
    pub const fn node(&self) -> NodeId {
        self.node
    }

    pub const fn element(&self) -> crate::GlobalElementId {
        self.element
    }

    pub const fn kind(&self) -> &'static str {
        self.kind
    }

    pub const fn layout(&self) -> crate::element::LayoutStyle {
        self.layout
    }

    pub const fn opacity(&self) -> Option<f32> {
        self.opacity
    }

    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
}

/// Detached Window UI product store coordinated by `Application` publication heads.
pub struct WindowUiRuntime {
    authority: Option<WindowUiAuthority>,
    publications: HashMap<WindowPublicationId, WindowUiPublication>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowCloseStatus {
    retired_publications: usize,
}

impl WindowCloseStatus {
    pub const fn retired_publications(self) -> usize {
        self.retired_publications
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowShutdownStatus {
    closed_windows: usize,
    retired_publications: usize,
}

impl WindowShutdownStatus {
    pub const fn closed_windows(self) -> usize {
        self.closed_windows
    }

    pub const fn retired_publications(self) -> usize {
        self.retired_publications
    }
}

impl WindowUiRuntime {
    pub fn attach(app: &mut Application) -> Result<Self, AuthoringError> {
        Ok(Self {
            authority: Some(app.acquire_window_ui_authority()?),
            publications: HashMap::new(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish_window<R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        bounds: Rect,
        root_name: &str,
        root: R,
    ) -> Result<WindowPublicationId, AuthoringError>
    where
        R: IntoElement,
    {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        let empty_placements = HashMap::new();
        let current_publication = app.window_publication_head(window_scope)?;
        let (current_placements, interaction_snapshot) = match current_publication {
            Some(current) => {
                let product = self.publications.get(&current).ok_or(
                    AuthoringError::MissingWindowPublication {
                        publication: current,
                    },
                )?;
                (
                    &product.placements,
                    Some(product.capture_interaction_snapshot(window, window_scope, current)),
                )
            }
            None => (&empty_placements, None),
        };

        let draft = app.begin_window_publication(authority, window_scope)?;
        let publication = draft.id();
        let frame_id = app.frame_id();
        let theme = Theme::global(app).snapshot();
        let root_id = global_root(window, root_name);
        let mut element_state = WindowElementState::default();
        element_state.prepare_detached_for_frame(frame_id);
        let lowered = {
            let mut elements = ElementContext::new_for_window_publication(
                app,
                window,
                bounds,
                root_id,
                root_name,
                &mut element_state,
            );
            lower_window_root_at(root, &mut elements, &draft, current_placements)?
        };

        let WindowLoweringProduct {
            elements: lowered_elements,
            placements,
            interaction_targets,
            attempts,
            pending_handlers,
            pending_subscriptions,
            handler_advertisements,
        } = lowered;
        let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
        let mut candidate = DetachedWindowUiCandidate::default();
        let (mounted_root, scroll_bindings) = crate::declarative::mount_detached_root(
            &mut candidate.tree,
            window,
            bounds,
            root_name,
            frame_id,
            &mut element_state,
            accessibility_hook_kinds,
            &mut candidate.frame,
            lowered_elements,
            &theme,
        )
        .map_err(|error| AuthoringError::DuplicateElementId {
            element: error.element,
        })?;
        self.publications
            .try_reserve(1)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let runtime = app.prepare_window_publication_with_handlers_and_subscriptions(
            authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
        )?;
        candidate
            .tree
            .seal_handler_bindings(handler_advertisements, runtime.handler_bindings())?;
        if let Some(snapshot) = interaction_snapshot.as_ref() {
            let patch = PreparedInteractionPatch::prepare(
                snapshot,
                window,
                window_scope,
                publication,
                &mut candidate,
                &interaction_targets,
            );
            patch.apply();
        }
        let detached_product = DetachedWindowUiPublication {
            id: publication,
            platform_window: window,
            window_scope,
            bounds,
            root_name: Arc::from(root_name),
            candidate,
            root: mounted_root,
            placements,
            interaction_targets,
            element_state,
            scroll_bindings,
        };
        let mut runtime = runtime;
        let mut attribution = runtime.take_external_ui_product_attribution()?;
        if detached_product.retained_field_inventory() == WindowUiProductInventory::Complete {
            // SAFETY: `retained_field_inventory` exhaustively classifies every field in the exact
            // detached product. Runtime-owned Entity, Resource, Handler, and Subscription origins
            // were already recorded in this publication-bound attribution.
            unsafe { attribution.mark_complete() };
        }
        // SAFETY: the attribution was issued by this exact prepared publication and the returned
        // receipt is moved into the audited detached product before either becomes reachable.
        let (runtime, retention) =
            unsafe { runtime.register_external_ui_retention_with_attribution(attribution) }?;
        let product = detached_product.with_retention(retention);
        let replaced = self.publications.insert(publication, product);
        debug_assert!(
            replaced.is_none(),
            "a runtime publication ID must address exactly one UI product"
        );
        let post_commit = runtime.publish()?;
        let activation = match post_commit {
            WindowPublicationPostCommit::Ready(activation) => activation,
            WindowPublicationPostCommit::RetirementRequired(mut runtime) => {
                let retired_id = runtime.retired_publication_id();
                let request = runtime.take_retirement_request();
                let Some(retired) = self.publications.remove(&retired_id) else {
                    runtime.fail_missing_external_ui_retirement();
                    return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                        publication,
                        retired: retired_id,
                    });
                };
                match retire_ui_publication(retired, request) {
                    WindowUiRetirementFinish::Retired(proof) => runtime.accept_retirement(proof)?,
                    WindowUiRetirementFinish::RestartRequired => {
                        drop(runtime);
                        return Err(AuthoringError::WindowPublicationRetirementRestartRequired {
                            publication,
                            retired: retired_id,
                        });
                    }
                }
            }
        };
        let activation = activation.complete();
        if matches!(
            activation,
            WindowSubscriptionActivationOutcome::RestartRequired
        ) {
            return Err(
                AuthoringError::WindowSubscriptionActivationRestartRequired { publication },
            );
        }
        Ok(publication)
    }

    /// Drain every active placement-local source for the current Window publication.
    #[doc(hidden)]
    pub fn drain_subscriptions(
        &self,
        app: &mut Application,
        window: AppWindowId,
    ) -> Result<usize, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        app.drain_window_subscriptions(window_scope)
            .map_err(Into::into)
    }

    /// Layout the product addressed by the current Window publication head.
    #[doc(hidden)]
    pub fn layout_window(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scale_factor: f32,
    ) -> Result<(), AuthoringError> {
        let laid_out = self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Layout,
            |tree, app, phase| {
                tree.layout_all_in_phase(app, services, phase, bounds, scale_factor);
            },
        )?;
        if laid_out.is_some()
            && let Some(product) = self.current_product_mut(app, window)?
        {
            product.bounds = bounds;
        }
        Ok(())
    }

    /// Paint the product addressed by the current Window publication head.
    #[doc(hidden)]
    pub fn paint_window(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        bounds: Rect,
        scene: &mut fret_core::Scene,
        scale_factor: f32,
    ) -> Result<(), AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Paint,
            |tree, app, phase| {
                tree.paint_all_in_phase(app, services, phase, bounds, scene, scale_factor);
            },
        )?;
        Ok(())
    }

    /// Dispatch one event only through the product at the current Window publication head.
    #[doc(hidden)]
    pub fn dispatch_window_event(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        event: &Event,
    ) -> Result<(), AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Dispatch,
            |tree, app, phase| {
                tree.dispatch_event_in_phase(app, services, event, phase);
            },
        )?;
        Ok(())
    }

    /// Query platform text state only through the current Window publication head.
    #[doc(hidden)]
    pub fn query_window_platform_text_input(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        scale_factor: f32,
        query: &fret_runtime::PlatformTextInputQuery,
    ) -> Result<Option<fret_runtime::PlatformTextInputQueryResult>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            |tree, app, phase| {
                tree.platform_text_input_query_in_phase(app, services, phase, scale_factor, query)
            },
        )
    }

    /// Replace platform text only through the current Window publication head.
    #[doc(hidden)]
    pub fn replace_window_platform_text_input(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> Result<Option<bool>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            |tree, app, phase| {
                tree.platform_text_input_replace_text_in_range_utf16_in_phase(
                    app,
                    services,
                    phase,
                    scale_factor,
                    range,
                    text,
                )
            },
        )
    }

    /// Replace and mark platform text only through the current Window publication head.
    #[allow(clippy::too_many_arguments)]
    #[doc(hidden)]
    pub fn replace_and_mark_window_platform_text_input(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        services: &mut dyn UiServices,
        scale_factor: f32,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> Result<Option<bool>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::PlatformTextInput,
            |tree, app, phase| {
                tree.platform_text_input_replace_and_mark_text_in_range_utf16_in_phase(
                    app,
                    services,
                    phase,
                    scale_factor,
                    range,
                    text,
                    marked,
                    selected,
                )
            },
        )
    }

    /// Dispatch one accessibility action only through the current Window publication head.
    #[doc(hidden)]
    pub fn dispatch_window_accessibility_action(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        request: fret_core::SemanticsActionRequest,
    ) -> Result<Option<fret_core::SemanticsActionOutcome>, AuthoringError> {
        self.with_current_product_phase(
            app,
            window,
            UiWindowExecutionPhase::Dispatch,
            |tree, app, phase| tree.dispatch_accessibility_action_in_phase(app, phase, request),
        )
    }

    /// Ask the current Window product to publish semantics during its next layout pass.
    #[doc(hidden)]
    pub fn request_window_semantics_snapshot(
        &mut self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<bool, AuthoringError> {
        let Some(product) = self.current_product_mut(app, window)? else {
            return Ok(false);
        };
        product.candidate.tree.request_semantics_snapshot();
        Ok(true)
    }

    /// Return the semantics snapshot owned by the current Window publication head.
    #[doc(hidden)]
    pub fn current_window_semantics_snapshot(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<fret_core::PublishedSemanticsSnapshot>, AuthoringError> {
        Ok(self.current_product(app, window)?.and_then(|product| {
            product
                .candidate
                .tree
                .published_semantics_snapshot()
                .cloned()
        }))
    }

    pub fn current_snapshot(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowUiSnapshot>, AuthoringError> {
        let Some(product) = self.current_product(app, window)? else {
            return Ok(None);
        };
        let children = product.candidate.tree.children(product.root);
        let child_elements = children
            .iter()
            .map(|node| product.candidate.tree.debug_node_element(*node))
            .collect();
        Ok(Some(WindowUiSnapshot {
            publication: product.id,
            root: product.root,
            children,
            child_elements,
        }))
    }

    /// Inspect the current typed element tree without exposing retained callbacks or runtime state.
    #[cfg(feature = "diagnostics")]
    pub fn current_element_inspection(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowUiElementInspection>, AuthoringError> {
        let Some(product) = self.current_product(app, window)? else {
            return Ok(None);
        };
        let roots = product.candidate.tree.children(product.root);
        let mut nodes = HashMap::with_capacity(product.candidate.frame.instances.len());
        for (node, record) in product.candidate.frame.instances.iter() {
            let children = product
                .candidate
                .frame
                .children
                .get(node)
                .map(|children| children.to_vec())
                .unwrap_or_default();
            let opacity = match &record.instance {
                ElementInstance::Opacity(props) => Some(props.opacity),
                _ => None,
            };
            nodes.insert(
                node,
                WindowUiElementInspectionNode {
                    node,
                    element: record.element,
                    kind: record.instance.kind_name(),
                    layout: layout_style_for_instance(&record.instance),
                    opacity,
                    children,
                },
            );
        }
        Ok(Some(WindowUiElementInspection {
            publication: product.id,
            roots,
            nodes,
        }))
    }

    fn current_product<'a>(
        &'a self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<&'a WindowUiPublication>, AuthoringError> {
        let Some(publication) = self.current_publication_id(app, window)? else {
            return Ok(None);
        };
        let product = self
            .publications
            .get(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        Ok(Some(product))
    }

    fn current_product_mut<'a>(
        &'a mut self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<&'a mut WindowUiPublication>, AuthoringError> {
        let Some(publication) = self.current_publication_id(app, window)? else {
            return Ok(None);
        };
        let product = self
            .publications
            .get_mut(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        Ok(Some(product))
    }

    fn current_publication_id(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowPublicationId>, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        app.window_publication_head(window_scope)
            .map_err(Into::into)
    }

    fn with_current_product_phase<R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        execution_phase: UiWindowExecutionPhase,
        run: impl FnOnce(
            &mut UiTree,
            &mut Application,
            &mut crate::window_phase::WindowUiPhase<'_>,
        ) -> R,
    ) -> Result<Option<R>, AuthoringError> {
        let (window_scope, publication, result, dispatch_error) = {
            let Some(product) = self.current_product_mut(app, window)? else {
                return Ok(None);
            };
            let WindowUiPublication {
                id,
                window_scope,
                candidate,
                _element_state: elements,
                ..
            } = product;
            let DetachedWindowUiCandidate { tree, frame } = candidate;
            let publication = *id;
            let window_scope = *window_scope;
            let mut dispatch_error = None;
            let result = {
                let mut phase = crate::window_phase::WindowUiPhase::published(
                    window,
                    publication,
                    frame,
                    elements,
                    &mut dispatch_error,
                );
                catch_unwind(AssertUnwindSafe(|| {
                    phase.prepare_for_execution(app.frame_id());
                    run(tree, app, &mut phase)
                }))
            };
            (window_scope, publication, result, dispatch_error)
        };
        match result {
            Ok(value) => match dispatch_error {
                Some(error) => Err(error.into()),
                None => Ok(Some(value)),
            },
            Err(primary) => {
                let restart = catch_unwind(AssertUnwindSafe(|| {
                    self.authority
                        .as_ref()
                        .ok_or(AuthoringError::UiRuntimeShutdown)?
                        .request_execution_restart(app, window_scope, publication, execution_phase)
                        .map_err(AuthoringError::from)
                }));
                match restart {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        tracing::error!(
                            ?error,
                            ?window_scope,
                            ?publication,
                            ?execution_phase,
                            "failed to fence the runtime after Window UI execution panicked"
                        );
                    }
                    Err(secondary) => crate::elements::drop_panic_payload_isolated(secondary),
                }
                resume_unwind(primary)
            }
        }
    }

    pub fn close_window(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
    ) -> Result<WindowCloseStatus, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.close_ui_managed_platform_window(authority, window)?;
        let publications = self
            .publications
            .iter()
            .filter_map(|(publication, product)| {
                (product.window_scope == window_scope).then_some(*publication)
            })
            .collect::<Vec<_>>();

        for publication in &publications {
            let product = self
                .publications
                .remove(publication)
                .expect("a collected Window UI publication must remain installed until close");
            let _ = drop_ui_publication(product);
        }
        Ok(WindowCloseStatus {
            retired_publications: publications.len(),
        })
    }

    pub fn shutdown(
        &mut self,
        app: &mut Application,
    ) -> Result<WindowShutdownStatus, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        let scopes = authority.managed_window_scopes(app)?;
        let mut targets = scopes
            .iter()
            .copied()
            .map(|scope| Ok((app.scope_key(scope)?, scope)))
            .collect::<Result<Vec<_>, WindowPublicationError>>()?;
        targets.sort_by_key(|(key, _)| *key);
        let scopes = targets.iter().map(|(_, scope)| *scope).collect::<Vec<_>>();
        let retirements = targets
            .iter()
            .map(|(_, scope)| {
                let publications = self
                    .publications
                    .iter()
                    .filter_map(|(publication, product)| {
                        (product.window_scope == *scope).then_some(*publication)
                    })
                    .collect::<Vec<_>>();
                (*scope, publications)
            })
            .collect::<Vec<_>>();
        app.shutdown_ui_managed_window_scopes(authority, &scopes)?;

        let mut retired_publications = 0;
        for (_scope, publications) in retirements {
            for publication in &publications {
                let product = self
                    .publications
                    .remove(publication)
                    .expect("a planned Window UI publication must remain installed until shutdown");
                let _ = drop_ui_publication(product);
            }
            retired_publications += publications.len();
        }
        drop(self.authority.take());
        Ok(WindowShutdownStatus {
            closed_windows: scopes.len(),
            retired_publications,
        })
    }
}

impl Drop for WindowUiRuntime {
    fn drop(&mut self) {
        let publications = std::mem::take(&mut self.publications);
        if publications.is_empty() {
            drop(self.authority.take());
            return;
        }
        if let Some(authority) = self.authority.as_mut() {
            authority.abandon();
        }
        for publication in publications.into_values() {
            let _ = drop_ui_publication(publication);
        }
        drop(self.authority.take());
    }
}

fn drop_ui_publication(publication: WindowUiPublication) -> WindowUiRetentionFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return WindowUiRetentionFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup() }
}

fn retire_ui_publication(
    publication: WindowUiPublication,
    request: WindowPublicationRetirementRequest,
) -> WindowUiRetirementFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return WindowUiRetirementFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup_for_retirement(request) }
}

fn retire_ui_publication_for_extension(
    publication: WindowUiPublication,
    retired: ExtensionWindowUiRetiredProduct,
) -> ExtensionWindowUiRetirementFinish {
    let Ok(retention) = destroy_ui_publication(publication) else {
        return ExtensionWindowUiRetirementFinish::RestartRequired;
    };
    // SAFETY: every code-bearing field in the publication was consumed by `destroy_ui_publication`.
    unsafe { retention.release_after_cleanup_for_extension_retirement(retired) }
}

fn destroy_ui_publication(
    publication: WindowUiPublication,
) -> Result<WindowUiRetention, WindowUiRetentionFinish> {
    let WindowUiPublication {
        id: _,
        platform_window: _,
        window_scope: _,
        bounds: _,
        root_name: _,
        candidate,
        root: _,
        placements,
        interaction_targets,
        mut _element_state,
        _scroll_bindings,
        retention,
    } = publication;
    let DetachedWindowUiCandidate { tree, frame } = candidate;
    let mut panicked = false;
    drop_ui_publication_field(tree, &mut panicked);
    drop_ui_publication_field(placements, &mut panicked);
    drop_ui_publication_field(interaction_targets, &mut panicked);
    drop_ui_publication_field(frame, &mut panicked);
    panicked |= _element_state.drop_legacy_typed_values_isolated();
    drop_ui_publication_field(_element_state, &mut panicked);
    drop_ui_publication_field(_scroll_bindings, &mut panicked);
    if panicked {
        drop(retention);
        Err(WindowUiRetentionFinish::RestartRequired)
    } else {
        Ok(retention)
    }
}

fn drop_ui_publication_field<T>(value: T, panicked: &mut bool) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
        *panicked = true;
        crate::elements::drop_panic_payload_isolated(payload);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use fret_core::{
        AppWindowId, MaterialDescriptor, MaterialId, MaterialRegistrationError, MouseButton,
        NodeId, PathCommand, PathConstraints, PathId, PathMetrics, PathStyle, Point, PointerEvent,
        PointerId, PointerType, Px, Rect, Scene, Size, SvgId, TextBlobId, TextConstraints,
        TextInput, TextMetrics, TimerToken,
    };
    use fret_runtime::census::CodeCarrierKind;
    use fret_runtime::execution::{
        DispatchPriority, Dispatcher, FutureDrain, FutureDrainClaimed, FutureSpawnRejectReason,
        FutureSpawnRejected, FutureSpawner, Runnable, SendDriver, SendDriverPermit,
    };
    use fret_runtime::handler::{HandlerCategory, HandlerProtocolId};
    use fret_runtime::owner::OwnerState;
    use fret_runtime::resource::ScopeKey;
    use fret_runtime::restart::{RuntimeEntryError, RuntimeRestartReason, UiWindowExecutionPhase};
    use fret_runtime::subscription::SubscriptionUnregisterError;
    use fret_runtime::subscription::source::{SourceActivationReceipt, SourceDecodeError};
    use fret_runtime::window_publication::{WindowHandlerKindId, WindowPublicationError};
    use fret_runtime::{
        Application, PlatformTextInputQuery, PlatformTextInputQueryResult, Utf16Range,
    };

    use crate::action::{ActivateReason, TextInputRegionActionHooks};
    use crate::authoring::{
        AuthoringError, Element, ElementLoweringCx, ElementNode, ElementOutput, Listener,
        UiHandlerAdvertisement, UiHandlerKind, pressable,
    };
    use crate::canvas::CanvasPaintHooks;
    use crate::declarative::frame::ElementInstance;
    use crate::declarative::{ElementRecord, KernelElementKind};
    use crate::element::{
        CanvasProps, ElementKind, InteractivityGateProps, LayoutStyle, Length, ManagedSurfaceProps,
        PressableProps, SizeStyle, SpacerProps, StackProps, TextInputProps, TextInputRegionProps,
        TextProps, VirtualListKeyCacheMode, VirtualListMeasureMode, VirtualListProps,
    };
    use crate::elements::{ElementRuntime, WindowElementState};
    use crate::interaction_snapshot::{
        InteractionIdentityLineage, InteractionIdentitySegment, InteractionPlacement,
        InteractionTargetCatalog,
    };
    use crate::managed_surface::ManagedSurfaceHooks;
    use crate::scroll::VirtualListScrollHandle;
    use crate::window_subscription::{
        SourceActivationError, SourceCodec, SourceDriverKind, SourceKindId,
        WindowSubscriptionActivation, WindowSubscriptionSource,
    };
    use crate::{
        ComponentCx, Fragment, GlobalElementId, IntoElement, ParentElement, RenderOnce, UiTree,
        View, ViewCx,
    };

    use super::{
        DetachedWindowUiCandidate, DetachedWindowUiPublication, WindowUiProductInventory,
        WindowUiProductInventoryGap, WindowUiPublication, WindowUiRetentionFinish, WindowUiRuntime,
        drop_ui_publication, drop_ui_publication_field,
    };

    fn handler_tree(
        elements: &[(GlobalElementId, KernelElementKind)],
    ) -> (UiTree, HashMap<GlobalElementId, NodeId>) {
        let mut tree = UiTree::new();
        let root = tree.create_element_node(ElementRecord::new(
            GlobalElementId(u64::MAX),
            KernelElementKind::Stack,
        ));
        tree.set_root(root);
        let mut nodes = HashMap::new();
        for &(element, kind) in elements {
            let node = tree.create_element_node(ElementRecord::new(element, kind));
            tree.add_child(root, node);
            nodes.insert(element, node);
        }
        (tree, nodes)
    }

    struct FieldDropProbe {
        label: &'static str,
        drops: Rc<RefCell<Vec<&'static str>>>,
        panics: bool,
    }

    impl Drop for FieldDropProbe {
        fn drop(&mut self) {
            self.drops.borrow_mut().push(self.label);
            if self.panics {
                panic!("isolated publication field destructor panic");
            }
        }
    }

    fn detached_inventory_product(
        app: &mut Application,
        window_scope: fret_runtime::resource::ScopeId,
        element_state: WindowElementState,
    ) -> DetachedWindowUiPublication {
        let authority = app.acquire_window_ui_authority().unwrap();
        let draft = app
            .begin_window_publication(&authority, window_scope)
            .unwrap();
        let id = draft.id();
        drop(draft);
        drop(authority);
        DetachedWindowUiPublication {
            id,
            platform_window: AppWindowId::default(),
            window_scope,
            bounds: Rect::default(),
            root_name: Arc::from("inventory-root"),
            candidate: DetachedWindowUiCandidate {
                tree: Default::default(),
                frame: Default::default(),
            },
            root: NodeId::default(),
            placements: HashMap::new(),
            interaction_targets: InteractionTargetCatalog::default(),
            element_state,
            scroll_bindings: Vec::new(),
        }
    }

    #[test]
    fn retained_field_inventory_completes_only_for_sealed_product_fields() {
        let mut app = Application::new();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_4f01),
                "complete product inventory",
                None,
            )
            .unwrap();
        let product =
            detached_inventory_product(&mut app, window_scope, WindowElementState::default());

        let expected = if cfg!(feature = "diagnostics") {
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::TreeField)
        } else {
            WindowUiProductInventory::Complete
        };
        assert_eq!(product.retained_field_inventory(), expected);
    }

    #[test]
    fn legacy_typed_state_keeps_the_retained_field_inventory_incomplete() {
        let mut app = Application::new();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_4f02),
                "incomplete product inventory",
                None,
            )
            .unwrap();
        let kind = app.legacy_element_state_kind_id::<u32>();
        let mut element_state = WindowElementState::default();
        element_state.with_state_mut(GlobalElementId(1), kind, || 7_u32, |_| {});
        let product = detached_inventory_product(&mut app, window_scope, element_state);

        assert_eq!(
            product.retained_field_inventory(),
            WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::LegacyTypedState)
        );
    }

    #[derive(Default)]
    struct InlineDispatcher;

    unsafe impl Dispatcher for InlineDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: std::time::Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {}

        fn exec_capabilities(&self) -> fret_runtime::ExecCapabilities {
            fret_runtime::ExecCapabilities::default()
        }
    }

    struct DropDriverSpawner;

    unsafe impl FutureSpawner for DropDriverSpawner {
        fn spawn_send(&self, _driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            Ok(unsafe { SendDriverPermit::new(|_driver| {}, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    #[derive(Default)]
    struct RetainedDriverSpawner {
        drivers: Arc<Mutex<Vec<SendDriver>>>,
    }

    unsafe impl FutureSpawner for RetainedDriverSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            self.drivers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(driver);
            Ok(())
        }

        fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason> {
            let drivers = self.drivers.clone();
            Ok(unsafe {
                SendDriverPermit::new(
                    move |driver| {
                        drivers
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(driver);
                    },
                    || {},
                )
            })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            Ok(Box::pin(std::future::ready(Ok(()))))
        }
    }

    const ACTIVATION_PROBE_SOURCE: SourceKindId = SourceKindId::from_u128(0x3444_5008);

    #[derive(Clone)]
    struct ActivationProbeSource {
        activations: Rc<Cell<u32>>,
        order: Option<Rc<RefCell<Vec<&'static str>>>>,
    }

    impl SourceCodec for ActivationProbeSource {
        type Event = u8;
        const KIND: SourceKindId = ACTIVATION_PROBE_SOURCE;
        const SCHEMA: u32 = 1;

        fn decode(payload: Arc<[u8]>) -> Result<Self::Event, SourceDecodeError> {
            payload
                .first()
                .copied()
                .ok_or_else(|| SourceDecodeError::new("expected one activation-probe byte"))
        }
    }

    unsafe impl WindowSubscriptionSource for ActivationProbeSource {
        fn driver_kind(&self) -> SourceDriverKind {
            SourceDriverKind::Send
        }

        fn canonical_config(&self) -> Arc<[u8]> {
            Arc::from([])
        }

        fn activate(
            self,
            activation: WindowSubscriptionActivation,
        ) -> Result<SourceActivationReceipt, SourceActivationError> {
            if let Some(order) = self.order {
                order.borrow_mut().push("new-source");
            }
            self.activations.set(self.activations.get() + 1);
            let activated = activation
                .into_send()?
                .submit_unregister(|| async { Ok::<_, SubscriptionUnregisterError>(()) })?;
            Ok(activated.finish())
        }
    }

    struct ActivationProbeView {
        activations: Rc<Cell<u32>>,
        order: Option<Rc<RefCell<Vec<&'static str>>>>,
    }

    struct PublishedActionStateButton {
        calls: Rc<Cell<u32>>,
        timer: Rc<Cell<Option<TimerToken>>>,
    }

    impl RenderOnce for PublishedActionStateButton {
        fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
            let calls = self.calls;
            let timer = self.timer;
            pressable(PressableProps {
                layout: LayoutStyle {
                    size: SizeStyle {
                        width: Length::Px(Px(120.0)),
                        height: Length::Px(Px(48.0)),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .on_activate(cx.listener(move |_reason, action_cx| {
                calls.set(calls.get() + 1);
                timer.set(Some(action_cx.set_timer(Duration::from_millis(10), None)));
                action_cx.record_transient_event(0x3444_501a);
            }))
        }
    }

    impl View for ActivationProbeView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            cx.subscribe(
                "retirement-order-probe",
                ActivationProbeSource {
                    activations: self.activations.clone(),
                    order: self.order.clone(),
                },
                |_view, _event, _cx| {},
            );
            TextProps::new("activation probe")
        }
    }

    #[derive(Debug)]
    struct LayoutPanicMarker;

    #[derive(Debug)]
    struct PaintPanicMarker;

    #[derive(Debug)]
    struct PlatformTextInputPanicMarker;

    #[derive(Debug)]
    struct TypedStateDropPanicMarker;

    struct TypedStateDropProbe {
        drops: Rc<Cell<u32>>,
    }

    impl Drop for TypedStateDropProbe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            panic_any(TypedStateDropPanicMarker);
        }
    }

    struct LayoutPanicServices;

    impl fret_core::TextService for LayoutPanicServices {
        fn prepare(
            &mut self,
            _input: &TextInput,
            _constraints: TextConstraints,
        ) -> (TextBlobId, TextMetrics) {
            panic_any(LayoutPanicMarker)
        }

        fn release(&mut self, _blob: TextBlobId) {}
    }

    impl fret_core::PathService for LayoutPanicServices {
        fn prepare(
            &mut self,
            _commands: &[PathCommand],
            _style: PathStyle,
            _constraints: PathConstraints,
        ) -> (PathId, PathMetrics) {
            (PathId::default(), PathMetrics::default())
        }

        fn release(&mut self, _path: PathId) {}
    }

    impl fret_core::SvgService for LayoutPanicServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> SvgId {
            SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: SvgId) -> bool {
            false
        }
    }

    impl fret_core::MaterialService for LayoutPanicServices {
        fn register_material(
            &mut self,
            _desc: MaterialDescriptor,
        ) -> Result<MaterialId, MaterialRegistrationError> {
            Err(MaterialRegistrationError::Unsupported)
        }

        fn unregister_material(&mut self, _id: MaterialId) -> bool {
            false
        }
    }

    fn is_layout_restart_pending(error: AuthoringError) -> bool {
        matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiWindowExecutionPanicked {
                        phase: UiWindowExecutionPhase::Layout,
                        ..
                    },
                },
            ))
        )
    }

    fn is_platform_text_input_restart_pending(error: AuthoringError) -> bool {
        matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiWindowExecutionPanicked {
                        phase: UiWindowExecutionPhase::PlatformTextInput,
                        ..
                    },
                },
            ))
        )
    }

    fn is_paint_restart_pending(error: AuthoringError) -> bool {
        matches!(
            error,
            AuthoringError::WindowPublication(WindowPublicationError::Runtime(
                RuntimeEntryError::RestartPending {
                    reason: RuntimeRestartReason::UiWindowExecutionPanicked {
                        phase: UiWindowExecutionPhase::Paint,
                        ..
                    },
                },
            ))
        )
    }

    fn interaction_publication_setup() -> (Application, AppWindowId, WindowUiRuntime, Rect) {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5010),
                "interaction publication",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let windows = WindowUiRuntime::attach(&mut app).unwrap();
        (app, window, windows, bounds)
    }

    fn structural_element_root(kind: ElementKind) -> impl IntoElement {
        Fragment::new().child(ElementNode::new(kind))
    }

    fn structural_pressable_root(enabled: bool, focusable: bool) -> impl IntoElement {
        let mut props = PressableProps::default();
        props.enabled = enabled;
        props.focusable = focusable;
        props.layout.size.width = Length::Px(Px(120.0));
        props.layout.size.height = Length::Px(Px(48.0));
        structural_element_root(ElementKind::Pressable(props))
    }

    fn structural_spacer_root() -> impl IntoElement {
        structural_element_root(ElementKind::Spacer(SpacerProps::default()))
    }

    fn unkeyed_pressable_batch(labels: [&'static str; 2]) -> impl IntoElement {
        Fragment::new().children(
            labels.map(|label| pressable(PressableProps::default()).child(TextProps::new(label))),
        )
    }

    fn structural_gated_pressable_root(interactive: bool, traverse: bool) -> impl IntoElement {
        let mut gate = InteractivityGateProps::default();
        gate.present = true;
        gate.interactive = interactive;
        let traversal = crate::element::FocusTraversalGateProps {
            traverse,
            ..Default::default()
        };
        Fragment::new().child(
            ElementNode::new(ElementKind::InteractivityGate(gate)).child(
                ElementNode::new(ElementKind::FocusTraversalGate(traversal)).child(
                    ElementNode::new(ElementKind::Pressable(PressableProps::default())),
                ),
            ),
        )
    }

    fn focus_current_pressable(
        windows: &mut WindowUiRuntime,
        app: &Application,
        window: AppWindowId,
    ) -> GlobalElementId {
        let product = windows.current_product_mut(app, window).unwrap().unwrap();
        let (node, element) = product
            .candidate
            .frame
            .instances
            .iter()
            .find_map(|(node, record)| {
                matches!(&record.instance, ElementInstance::Pressable(_))
                    .then_some((node, record.element))
            })
            .expect("the current publication contains a Pressable");
        product.candidate.tree.set_focus(Some(node));
        assert_eq!(product.candidate.tree.focus(), Some(node));
        element
    }

    fn current_focus_record(
        windows: &WindowUiRuntime,
        app: &Application,
        window: AppWindowId,
    ) -> Option<ElementRecord> {
        let product = windows.current_product(app, window).unwrap().unwrap();
        product
            .candidate
            .tree
            .focus()
            .and_then(|node| product.candidate.tree.node_element_record(node))
    }

    #[test]
    fn ordinary_republication_restores_exact_structural_focus_before_head_swap() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("the exact fixed-structure target should retain focus");
        assert_eq!(restored.element(), focused_element);
        assert_eq!(restored.kind(), KernelElementKind::Pressable);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn same_structural_identity_with_a_different_kind_does_not_inherit_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_spacer_root(),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn disabled_candidate_target_clears_focus_instead_of_forcing_it() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(false, true),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn inert_candidate_ancestor_blocks_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(false, true),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn traversal_only_gate_does_not_block_programmatic_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, true),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_gated_pressable_root(true, false),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("a traversal-only gate must not block programmatic focus");
        assert_eq!(restored.element(), focused_element);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn roving_pressable_remains_eligible_for_programmatic_focus_restore() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, false),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, false),
            )
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("focusable=false removes a traversal stop, not programmatic focus");
        assert_eq!(restored.element(), focused_element);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn focus_patch_does_not_transfer_pointer_capture() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);
        let pointer_id = PointerId(1);
        let mut services = LayoutPanicServices;
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
            windows
                .dispatch_window_event(
                    app,
                    window,
                    &mut services,
                    &fret_core::Event::Pointer(PointerEvent::Down {
                        position: Point::new(Px(24.0), Px(24.0)),
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        click_count: 1,
                        pointer_id,
                        pointer_type: PointerType::Mouse,
                    }),
                )
                .unwrap();
        });
        assert!(
            windows
                .current_product(&app, window)
                .unwrap()
                .unwrap()
                .candidate
                .tree
                .captured_for(pointer_id)
                .is_some()
        );

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();

        let product = windows.current_product(&app, window).unwrap().unwrap();
        assert_eq!(product.candidate.tree.captured_for(pointer_id), None);
        let restored = product
            .candidate
            .tree
            .focus()
            .and_then(|node| product.candidate.tree.node_element_record(node))
            .expect("eligible focus should transfer independently of transient pointer state");
        assert_eq!(restored.element(), focused_element);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn unkeyed_dynamic_batch_never_transfers_positional_focus() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                unkeyed_pressable_batch(["first", "second"]),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                unkeyed_pressable_batch(["second", "first"]),
            )
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    struct UnkeyedBatchView {
        labels: [&'static str; 2],
    }

    impl View for UnkeyedBatchView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let labels = self.labels;
            Fragment::new().children(
                labels
                    .map(|label| pressable(PressableProps::default()).child(TextProps::new(label))),
            )
        }
    }

    #[test]
    fn view_placement_cannot_override_unkeyed_dynamic_descendant_poison() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app
            .new_entity(UnkeyedBatchView {
                labels: ["first", "second"],
            })
            .unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        view.update(&mut app, |view, _cx| {
            view.labels = ["second", "first"];
        })
        .unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    struct ArbitraryHashKeyView;

    impl View for ArbitraryHashKeyView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            Fragment::new().keyed_child(
                "temporary-hash-key",
                pressable(PressableProps::default()).child(TextProps::new("hash-key target")),
            )
        }
    }

    #[test]
    fn arbitrary_hash_key_is_fail_closed_until_canonical_element_keys_land() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(ArbitraryHashKeyView).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();

        assert_eq!(current_focus_record(&windows, &app, window), None);
        windows.shutdown(&mut app).unwrap();
    }

    struct PlacementFocusView;

    impl View for PlacementFocusView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            pressable(PressableProps::default()).child(TextProps::new("placement target"))
        }
    }

    #[test]
    fn stable_view_placement_restores_focus_without_an_author_key() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(PlacementFocusView).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        let focused_element = focus_current_pressable(&mut windows, &app, window);

        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();

        let restored = current_focus_record(&windows, &app, window)
            .expect("the same View placement should retain focus");
        assert_eq!(restored.element(), focused_element);
        assert_eq!(restored.kind(), KernelElementKind::Pressable);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn view_placement_preserves_outer_provenance_under_element_id_collision() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        let view = app.new_entity(PlacementFocusView).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "interaction-root", view.clone())
            .unwrap();
        let placement = windows
            .current_product(&app, window)
            .unwrap()
            .unwrap()
            .placements
            .values()
            .next()
            .expect("the View publication records one placement")
            .placement;
        let target_lineage = |outer_name: &str| {
            InteractionIdentityLineage::window_root("interaction-root")
                .stable_name(InteractionIdentitySegment::NamedCallsite {
                    file: Arc::from("collision.rs"),
                    line: 10,
                    column: 20,
                    name: Arc::from(outer_name),
                })
                .view_placement(placement)
                .inherit(InteractionIdentitySegment::Framework(Arc::from(
                    "fret-ui.view-output.v1",
                )))
                .stable_name(InteractionIdentitySegment::NamedCallsite {
                    file: Arc::from("view.rs"),
                    line: 30,
                    column: 40,
                    name: Arc::from("focus-target"),
                })
        };
        let element_collision = GlobalElementId(0x3444_501b);
        let placement_coordinate = InteractionPlacement::View(placement);
        let mut source = InteractionTargetCatalog::default();
        source.record(
            element_collision,
            placement_coordinate,
            &target_lineage("left-occurrence"),
        );
        let mut candidate = InteractionTargetCatalog::default();
        candidate.record(
            element_collision,
            placement_coordinate,
            &target_lineage("right-occurrence"),
        );

        assert_ne!(
            source.transferable_provenance(element_collision),
            candidate.transferable_provenance(element_collision),
            "a reused placement must not erase exact outer occurrence provenance"
        );
        windows.shutdown(&mut app).unwrap();
    }

    struct PanickingInteractionRoot;

    impl IntoElement for PanickingInteractionRoot {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl Element for PanickingInteractionRoot {
        fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, _output: &mut ElementOutput<'_>) {
            panic!("interaction candidate lowering panic");
        }
    }

    #[test]
    fn candidate_panic_leaves_current_focus_and_head_unchanged() {
        let (mut app, window, mut windows, bounds) = interaction_publication_setup();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                structural_pressable_root(true, true),
            )
            .unwrap();
        focus_current_pressable(&mut windows, &app, window);
        let before_snapshot = windows.current_snapshot(&app, window).unwrap().unwrap();
        let before_focus = current_focus_record(&windows, &app, window);

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.publish_window(
                &mut app,
                window,
                bounds,
                "interaction-root",
                PanickingInteractionRoot,
            );
        }));

        assert!(panic.is_err());
        assert_eq!(
            windows.current_snapshot(&app, window).unwrap(),
            Some(before_snapshot)
        );
        assert_eq!(current_focus_record(&windows, &app, window), before_focus);
        windows.shutdown(&mut app).unwrap();
    }

    #[test]
    fn current_head_layout_panic_fences_runtime_and_resumes_primary_payload() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5004),
                "current-head layout panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "layout-panic-root",
                TextProps::new("current product"),
            )
            .unwrap();
        let mut services = LayoutPanicServices;

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.layout_window(&mut app, window, &mut services, bounds, 1.0);
        }))
        .expect_err("the current-head boundary must resume the primary panic");
        assert!(panic.downcast_ref::<LayoutPanicMarker>().is_some());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Layout,
            })
        );

        let error = windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap_err();
        assert!(is_layout_restart_pending(error));
        assert!(is_layout_restart_pending(
            windows.current_snapshot(&app, window).unwrap_err()
        ));
        assert!(is_layout_restart_pending(
            windows
                .publish_window(
                    &mut app,
                    window,
                    bounds,
                    "rejected-after-layout-panic",
                    TextProps::new("rejected"),
                )
                .unwrap_err()
        ));
        assert!(is_layout_restart_pending(
            windows.close_window(&mut app, window).unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_paint_uses_only_the_published_product_after_replacement() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5018),
                "current-head paint replacement",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let root = || ElementNode::new(ElementKind::Canvas(CanvasProps::default()));
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(&mut app, window, bounds, "paint-replacement-root", root())
            .unwrap();
        let old_calls = Rc::new(Cell::new(0));
        let new_calls = Rc::new(Cell::new(0));
        let hooks_kind = app.legacy_element_state_kind_id::<CanvasPaintHooks>();
        let old_element;
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published canvas");
            old_element = element;
            let old_calls = old_calls.clone();
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                CanvasPaintHooks::default,
                |hooks| {
                    hooks.on_paint = Some(Arc::new(move |_| {
                        old_calls.set(old_calls.get() + 1);
                    }));
                },
            );
        }
        let mut services = LayoutPanicServices;
        let layout_bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(480.0), Px(240.0)),
        );
        windows
            .layout_window(&mut app, window, &mut services, layout_bounds, 1.0)
            .unwrap();
        assert_eq!(
            windows
                .current_product(&app, window)
                .unwrap()
                .unwrap()
                .bounds,
            layout_bounds
        );
        let mut scene = Scene::default();
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .paint_window(app, window, &mut services, layout_bounds, &mut scene, 1.0)
                .unwrap();
        });
        assert_eq!(old_calls.get(), 1);

        windows
            .publish_window(&mut app, window, bounds, "paint-replacement-root", root())
            .unwrap();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("replacement canvas");
            assert_eq!(element, old_element);
            let new_calls = new_calls.clone();
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                CanvasPaintHooks::default,
                |hooks| {
                    hooks.on_paint = Some(Arc::new(move |_| {
                        new_calls.set(new_calls.get() + 1);
                    }));
                },
            );
        }
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        let mut scene = Scene::default();
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .paint_window(app, window, &mut services, bounds, &mut scene, 1.0)
                .unwrap();
        });
        assert_eq!(old_calls.get(), 1);
        assert_eq!(new_calls.get(), 1);

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_stateless_action_writes_only_published_product_state() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_501a),
                "current-head stateless action state",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let calls = Rc::new(Cell::new(0));
        let timer = Rc::new(Cell::new(None));
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "stateless-action-state-root",
                PublishedActionStateButton {
                    calls: calls.clone(),
                    timer: timer.clone(),
                },
            )
            .unwrap();
        let element = windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .child_elements()[0]
            .expect("published Pressable element");
        let mut services = LayoutPanicServices;
        let position = Point::new(Px(24.0), Px(24.0));

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
            windows
                .dispatch_window_event(
                    app,
                    window,
                    &mut services,
                    &fret_core::Event::Pointer(PointerEvent::Down {
                        position,
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        click_count: 1,
                        pointer_id: PointerId(1),
                        pointer_type: PointerType::Mouse,
                    }),
                )
                .unwrap();
            windows
                .dispatch_window_event(
                    app,
                    window,
                    &mut services,
                    &fret_core::Event::Pointer(PointerEvent::Up {
                        position,
                        button: MouseButton::Left,
                        modifiers: Default::default(),
                        is_click: true,
                        click_count: 1,
                        pointer_id: PointerId(1),
                        pointer_type: PointerType::Mouse,
                    }),
                )
                .unwrap();
        });

        assert_eq!(calls.get(), 1);
        let timer = timer.get().expect("listener timer");
        let product = windows.current_product_mut(&app, window).unwrap().unwrap();
        assert!(
            product
                ._element_state
                .take_transient_event(element, 0x3444_501a)
        );
        let mut dispatch_error = None;
        let mut phase = crate::window_phase::WindowUiPhase::published(
            window,
            product.id,
            &product.candidate.frame,
            &mut product._element_state,
            &mut dispatch_error,
        );
        assert_eq!(
            crate::elements::timer_target_in_phase(&mut phase, &mut app, window, timer),
            Some(crate::elements::TimerTarget::Element(element))
        );
        assert!(dispatch_error.is_none());

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "stateless-action-state-root",
                PublishedActionStateButton {
                    calls: Rc::new(Cell::new(0)),
                    timer: Rc::new(Cell::new(None)),
                },
            )
            .unwrap();
        let replacement_element = windows
            .current_snapshot(&app, window)
            .unwrap()
            .unwrap()
            .child_elements()[0]
            .expect("replacement Pressable element");
        assert_eq!(replacement_element, element);
        let product = windows.current_product_mut(&app, window).unwrap().unwrap();
        let mut dispatch_error = None;
        let mut phase = crate::window_phase::WindowUiPhase::published(
            window,
            product.id,
            &product.candidate.frame,
            &mut product._element_state,
            &mut dispatch_error,
        );
        assert_eq!(
            crate::elements::timer_target_in_phase(&mut phase, &mut app, window, timer),
            None
        );
        assert!(dispatch_error.is_none());

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_paint_panic_fences_runtime_and_resumes_primary_payload() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5019),
                "current-head paint panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "paint-panic-root",
                ElementNode::new(ElementKind::Canvas(CanvasProps::default())),
            )
            .unwrap();
        let hooks_kind = app.legacy_element_state_kind_id::<CanvasPaintHooks>();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published canvas");
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                CanvasPaintHooks::default,
                |hooks| {
                    hooks.on_paint = Some(Arc::new(|_| panic_any(PaintPanicMarker)));
                },
            );
        }
        let mut services = LayoutPanicServices;
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        let mut scene = Scene::default();

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0);
        }))
        .expect_err("the current-head boundary must resume the primary panic");
        assert!(panic.downcast_ref::<PaintPanicMarker>().is_some());
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Paint,
            })
        );

        assert!(is_paint_restart_pending(
            windows
                .paint_window(&mut app, window, &mut services, bounds, &mut scene, 1.0)
                .unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows.current_snapshot(&app, window).unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows
                .publish_window(
                    &mut app,
                    window,
                    bounds,
                    "rejected-after-paint-panic",
                    TextProps::new("rejected"),
                )
                .unwrap_err()
        ));
        assert!(is_paint_restart_pending(
            windows.close_window(&mut app, window).unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn current_head_post_layout_snapshot_refinement_keeps_the_published_phase() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5005),
                "current-head snapshot refinement",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "snapshot-refinement-root",
                ElementNode::new(ElementKind::Stack(StackProps::default())),
            )
            .unwrap();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            .candidate
            .tree
            .request_post_layout_window_runtime_snapshot_refine();
        let mut services = LayoutPanicServices;

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
        });

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn stale_published_typed_state_drop_panic_fences_window_execution() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5006),
                "published typed-state drop panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "typed-state-drop-root",
                ElementNode::new(ElementKind::Stack(StackProps::default())),
            )
            .unwrap();
        let drops = Rc::new(Cell::new(0));
        let kind = app.legacy_element_state_kind_id::<TypedStateDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || TypedStateDropProbe {
                    drops: drops.clone(),
                },
                |_| {},
            );
        let mut services = LayoutPanicServices;

        app.advance_frame();
        windows
            .layout_window(&mut app, window, &mut services, bounds, 1.0)
            .unwrap();
        app.advance_frame();
        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.layout_window(&mut app, window, &mut services, bounds, 1.0);
        }))
        .expect_err("stale typed-state destructor panic must fence published execution");

        assert!(panic.downcast_ref::<TypedStateDropPanicMarker>().is_some());
        assert_eq!(drops.get(), 1);
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::Layout,
            })
        );
        assert!(is_layout_restart_pending(
            windows
                .layout_window(&mut app, window, &mut services, bounds, 1.0)
                .unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn published_managed_surface_and_debug_virtual_list_do_not_reenter_legacy_state() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5007),
                "published layout state authority",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "managed-surface-root",
                ManagedSurfaceProps::default(),
            )
            .unwrap();
        let layout_calls = Rc::new(Cell::new(0));
        let hooks_kind = app.legacy_element_state_kind_id::<ManagedSurfaceHooks>();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let managed_surface = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(managed_surface)
                .expect("managed surface root element");
            let layout_calls = layout_calls.clone();
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                ManagedSurfaceHooks::default,
                |hooks| {
                    hooks.on_layout = Some(Arc::new(move |_| {
                        layout_calls.set(layout_calls.get() + 1);
                    }));
                },
            );
        }
        let mut services = LayoutPanicServices;

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
        });
        assert_eq!(layout_calls.get(), 1);

        let list_layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(160.0)),
                height: Length::Px(Px(80.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "debug-virtual-list-root",
                ElementNode::new(ElementKind::VirtualList(VirtualListProps {
                    layout: list_layout,
                    axis: fret_core::Axis::Vertical,
                    len: 0,
                    items_revision: 0,
                    estimate_row_height: Px(20.0),
                    measure_mode: VirtualListMeasureMode::Fixed,
                    key_cache: VirtualListKeyCacheMode::VisibleOnly,
                    overscan: 0,
                    effective_overscan: 0,
                    keep_alive: 0,
                    scroll_margin: Px(0.0),
                    gap: Px(0.0),
                    scroll_handle: VirtualListScrollHandle::new(),
                    visible_items: Vec::new(),
                })),
            )
            .unwrap();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            .candidate
            .tree
            .set_debug_enabled(true);

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            windows
                .layout_window(app, window, &mut services, bounds, 1.0)
                .unwrap();
        });

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_platform_text_input_uses_only_the_published_product_state() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5012),
                "published platform text input state authority",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let root = || {
            ElementNode::new(ElementKind::TextInputRegion(TextInputRegionProps {
                a11y_value: Some(Arc::from("published")),
                a11y_text_selection: Some((0, 0)),
                ..TextInputRegionProps::default()
            }))
        };
        windows
            .publish_window(&mut app, window, bounds, "platform-text-input-root", root())
            .unwrap();

        let query_calls = Rc::new(Cell::new(0));
        let replace_calls = Rc::new(Cell::new(0));
        let replace_and_mark_calls = Rc::new(Cell::new(0));
        let hooks_kind = app.legacy_element_state_kind_id::<TextInputRegionActionHooks>();
        let first_element;
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published text input element");
            first_element = element;
            product.candidate.tree.set_focus(Some(node));
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                TextInputRegionActionHooks::default,
                |hooks| {
                    let query_calls = query_calls.clone();
                    hooks.on_platform_text_input_query = Some(Arc::new(move |_cx, _query| {
                        query_calls.set(query_calls.get() + 1);
                        Some(PlatformTextInputQueryResult::Index(Some(7)))
                    }));
                    let replace_calls = replace_calls.clone();
                    hooks.on_platform_text_input_replace_text_in_range_utf16 =
                        Some(Arc::new(move |_cx, _range, _text| {
                            replace_calls.set(replace_calls.get() + 1);
                            true
                        }));
                    let replace_and_mark_calls = replace_and_mark_calls.clone();
                    hooks.on_platform_text_input_replace_and_mark_text_in_range_utf16 =
                        Some(Arc::new(move |_cx, _range, _text, _marked, _selected| {
                            replace_and_mark_calls.set(replace_and_mark_calls.get() + 1);
                            true
                        }));
                },
            );
        }
        let mut services = LayoutPanicServices;
        let query = PlatformTextInputQuery::CharacterIndexForPoint {
            point: Point::new(Px(4.0), Px(8.0)),
        };
        let range = Utf16Range::new(0, 0);

        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Index(Some(7)))
            );
            assert_eq!(
                windows
                    .replace_window_platform_text_input(
                        app,
                        window,
                        &mut services,
                        1.0,
                        range,
                        "x",
                    )
                    .unwrap(),
                Some(true)
            );
            assert_eq!(
                windows
                    .replace_and_mark_window_platform_text_input(
                        app,
                        window,
                        &mut services,
                        1.0,
                        range,
                        "y",
                        Some(range),
                        Some(range),
                    )
                    .unwrap(),
                Some(true)
            );
        });
        assert_eq!(query_calls.get(), 1);
        assert_eq!(replace_calls.get(), 1);
        assert_eq!(replace_and_mark_calls.get(), 1);

        windows
            .publish_window(&mut app, window, bounds, "platform-text-input-root", root())
            .unwrap();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("replacement text input element");
            assert_eq!(element, first_element);
            product.candidate.tree.set_focus(Some(node));
        }
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Index(None))
            );
        });
        assert_eq!(query_calls.get(), 1);

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_bound_platform_text_input_syncs_and_rejects_stale_model() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5015),
                "published bound platform text input model",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let model = app.models_mut().insert(String::from("initial"));
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "bound-platform-text-input-root",
                ElementNode::new(ElementKind::TextInput(TextInputProps::new(model.id()))),
            )
            .unwrap();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            product.candidate.tree.set_focus(Some(node));
        }

        let mut services = LayoutPanicServices;
        let query = PlatformTextInputQuery::TextForRange {
            range: Utf16Range::new(0, u32::MAX),
        };
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Text(Some(String::from(
                    "initial"
                ))))
            );
        });

        model
            .update(&mut app, |value, _cx| *value = String::from("updated"))
            .unwrap();
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Text(Some(String::from(
                    "updated"
                ))))
            );
        });

        drop(model);
        app.with_global_mut_untracked(ElementRuntime::new, |_legacy, app| {
            assert_eq!(
                windows
                    .query_window_platform_text_input(app, window, &mut services, 1.0, &query)
                    .unwrap(),
                Some(PlatformTextInputQueryResult::Text(None))
            );
            assert_eq!(
                windows
                    .replace_window_platform_text_input(
                        app,
                        window,
                        &mut services,
                        1.0,
                        Utf16Range::new(0, 0),
                        "ignored",
                    )
                    .unwrap(),
                Some(false)
            );
        });

        windows.close_window(&mut app, window).unwrap();
    }

    #[test]
    fn current_head_platform_text_input_panic_fences_runtime_and_resumes_primary_payload() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5013),
                "current-head platform text input panic",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "platform-text-input-panic-root",
                ElementNode::new(ElementKind::TextInputRegion(TextInputRegionProps {
                    a11y_value: Some(Arc::from("published")),
                    a11y_text_selection: Some((0, 0)),
                    ..TextInputRegionProps::default()
                })),
            )
            .unwrap();
        let hooks_kind = app.legacy_element_state_kind_id::<TextInputRegionActionHooks>();
        {
            let product = windows.current_product_mut(&app, window).unwrap().unwrap();
            let node = product.candidate.tree.children_ref(product.root)[0];
            let element = product
                .candidate
                .tree
                .node_element(node)
                .expect("published text input element");
            product.candidate.tree.set_focus(Some(node));
            product._element_state.with_state_mut(
                element,
                hooks_kind,
                TextInputRegionActionHooks::default,
                |hooks| {
                    hooks.on_platform_text_input_query = Some(Arc::new(move |_cx, _query| {
                        panic_any(PlatformTextInputPanicMarker)
                    }));
                },
            );
        }
        let mut services = LayoutPanicServices;
        let query = PlatformTextInputQuery::CharacterIndexForPoint {
            point: Point::new(Px(4.0), Px(8.0)),
        };

        let panic = catch_unwind(AssertUnwindSafe(|| {
            let _ = windows.query_window_platform_text_input(
                &mut app,
                window,
                &mut services,
                1.0,
                &query,
            );
        }))
        .expect_err("the current-head boundary must resume the primary panic");
        assert!(
            panic
                .downcast_ref::<PlatformTextInputPanicMarker>()
                .is_some()
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiWindowExecutionPanicked {
                window: scope,
                publication,
                phase: UiWindowExecutionPhase::PlatformTextInput,
            })
        );
        assert!(is_platform_text_input_restart_pending(
            windows
                .query_window_platform_text_input(&mut app, window, &mut services, 1.0, &query,)
                .unwrap_err()
        ));

        let status = windows.shutdown(&mut app).unwrap();
        assert_eq!(status.closed_windows(), 1);
        assert_eq!(status.retired_publications(), 1);
    }

    #[test]
    fn sequential_field_drop_isolation_continues_after_a_panic() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut panicked = false;

        for (label, field_panics) in [("tree", true), ("frame", false), ("state", false)] {
            drop_ui_publication_field(
                FieldDropProbe {
                    label,
                    drops: drops.clone(),
                    panics: field_panics,
                },
                &mut panicked,
            );
        }

        assert!(panicked);
        assert_eq!(*drops.borrow(), ["tree", "frame", "state"]);
    }

    #[test]
    fn full_publication_drop_isolates_multiple_panicking_typed_values() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window_scope = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5000), "drop isolation", None)
            .unwrap();
        let draft = app
            .begin_window_publication(&authority, window_scope)
            .unwrap();
        let publication = draft.id();
        let prepared = app
            .prepare_window_publication(&authority, draft, Vec::new())
            .unwrap();
        let (prepared, retention) = prepared.register_external_ui_retention().unwrap();
        drop(prepared.publish().unwrap());
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        let mut element_state = WindowElementState::default();
        for (index, (label, panics)) in [("first", true), ("second", true), ("third", false)]
            .into_iter()
            .enumerate()
        {
            element_state.with_state_mut(
                GlobalElementId(index as u64 + 1),
                kind,
                || FieldDropProbe {
                    label,
                    drops: drops.clone(),
                    panics,
                },
                |_| {},
            );
        }
        let product = WindowUiPublication {
            id: publication,
            platform_window: AppWindowId::default(),
            window_scope,
            bounds: Rect::default(),
            root_name: Arc::from("drop-isolation-root"),
            candidate: Default::default(),
            root: NodeId::default(),
            placements: HashMap::new(),
            interaction_targets: Default::default(),
            _element_state: element_state,
            _scroll_bindings: Vec::new(),
            retention,
        };

        assert_eq!(
            drop_ui_publication(product),
            WindowUiRetentionFinish::RestartRequired
        );
        let mut observed = drops.borrow().clone();
        observed.sort_unstable();
        assert_eq!(observed, ["first", "second", "third"]);
    }

    #[test]
    fn typed_state_retirement_panic_keeps_publication_blocker_and_continues_cleanup() {
        let drops = Rc::new(RefCell::new(Vec::new()));
        let mut app = Application::new();
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5007), "retirement blocker", None)
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let publication = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "retirement-blocker-root",
                ElementNode::new(ElementKind::Stack(StackProps::default())),
            )
            .unwrap();
        let epoch = app.code_epoch();
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        let product = windows.current_product_mut(&app, window).unwrap().unwrap();
        for (index, (label, panics)) in [("panicking", true), ("ordinary", false)]
            .into_iter()
            .enumerate()
        {
            product._element_state.with_state_mut(
                GlobalElementId(index as u64 + 1),
                kind,
                || FieldDropProbe {
                    label,
                    drops: drops.clone(),
                    panics,
                },
                |_| {},
            );
        }

        let close = catch_unwind(AssertUnwindSafe(|| windows.close_window(&mut app, window)));
        let status = close
            .expect("publication cleanup must isolate typed-state destructor panic")
            .expect("publication cleanup must complete after isolating the panic");

        assert_eq!(status.retired_publications(), 1);
        let mut observed = drops.borrow().clone();
        observed.sort_unstable();
        assert_eq!(observed, ["ordinary", "panicking"]);
        assert_eq!(app.owner_state(app.owner()), Ok(OwnerState::Poisoned));
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: window_scope,
                publication,
            })
        );
        let error = app.check_epoch_empty(epoch).unwrap_err();
        let blockers = error.blockers();
        assert_eq!(blockers.len(), 1);
        assert_eq!(blockers[0].owner(), app.owner());
        assert_eq!(blockers[0].kind(), CodeCarrierKind::ExternalRegistration);
        assert!(blockers[0].label().contains(&format!("{window_scope:?}")));
        assert!(blockers[0].label().contains(&format!("{publication:?}")));
    }

    #[test]
    fn successful_retirement_proof_precedes_new_source_activation() {
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            Arc::new(RetainedDriverSpawner::default()),
        );
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5010),
                "successful retirement activation ordering",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "retired-root",
                TextProps::new("retired"),
            )
            .unwrap();
        let order = Rc::new(RefCell::new(Vec::new()));
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || FieldDropProbe {
                    label: "retired-ui",
                    drops: order.clone(),
                    panics: false,
                },
                |_| {},
            );
        let activations = Rc::new(Cell::new(0));
        let replacement = app
            .new_entity(ActivationProbeView {
                activations: activations.clone(),
                order: Some(order.clone()),
            })
            .unwrap();

        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "replacement-root",
                replacement.clone(),
            )
            .unwrap();

        assert_eq!(activations.get(), 1);
        assert_eq!(order.borrow().as_slice(), ["retired-ui", "new-source"]);
        assert_eq!(app.restart_reason(), None);
    }

    #[test]
    fn application_and_window_ui_runtime_share_retirement_lifetime_anchor() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5011),
                "shared Window UI lifetime anchor",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "anchored-root",
                TextProps::new("anchored"),
            )
            .unwrap();
        let drops = Rc::new(RefCell::new(Vec::new()));
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || FieldDropProbe {
                    label: "anchored-ui",
                    drops: drops.clone(),
                    panics: false,
                },
                |_| {},
            );

        drop(app);
        drop(windows);

        assert_eq!(drops.borrow().as_slice(), ["anchored-ui"]);
    }

    #[test]
    fn retirement_failure_skips_new_source_activation_and_preserves_first_restart_reason() {
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            Arc::new(InlineDispatcher),
            Arc::new(DropDriverSpawner),
        );
        let window = AppWindowId::default();
        let window_scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x3444_5009),
                "retirement activation ordering",
                None,
            )
            .unwrap();
        app.bind_platform_window(window, window_scope).unwrap();
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        );
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let retired = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "retired-root",
                TextProps::new("retired"),
            )
            .unwrap();
        let epoch = app.code_epoch();
        let kind = app.legacy_element_state_kind_id::<FieldDropProbe>();
        windows
            .current_product_mut(&app, window)
            .unwrap()
            .unwrap()
            ._element_state
            .with_state_mut(
                GlobalElementId(1),
                kind,
                || FieldDropProbe {
                    label: "retired panic",
                    drops: Rc::new(RefCell::new(Vec::new())),
                    panics: true,
                },
                |_| {},
            );
        let activations = Rc::new(Cell::new(0));
        let replacement = app
            .new_entity(ActivationProbeView {
                activations: activations.clone(),
                order: None,
            })
            .unwrap();

        let error = windows
            .publish_window(
                &mut app,
                window,
                bounds,
                "replacement-root",
                replacement.clone(),
            )
            .unwrap_err();
        let AuthoringError::WindowPublicationRetirementRestartRequired {
            publication,
            retired: failed_retirement,
        } = error
        else {
            panic!("retirement failure returned the wrong authoring error: {error:?}");
        };

        assert_eq!(failed_retirement, retired);
        assert_eq!(activations.get(), 0);
        assert_eq!(
            app.window_publication_head(window_scope).unwrap(),
            Some(publication)
        );
        assert_eq!(
            app.restart_reason(),
            Some(RuntimeRestartReason::UiPublicationRetirementFailed {
                window: window_scope,
                publication: retired,
            })
        );
        let blockers = app.check_epoch_empty(epoch).unwrap_err();
        assert!(blockers.blockers().iter().any(|blocker| {
            blocker.kind() == CodeCarrierKind::ExternalRegistration
                && blocker.label().contains(&format!("{window_scope:?}"))
                && blocker.label().contains(&format!("{retired:?}"))
        }));
    }

    #[derive(Default)]
    struct ListenerTarget {
        last_handler: u8,
    }

    #[test]
    fn handler_sealing_uses_listener_identity_instead_of_vector_position() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5001), "handler order", None)
            .unwrap();
        let entity = app.new_entity(ListenerTarget::default()).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let first = Listener::new(attempt.listener(
            |target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                target.last_handler = 1;
            },
        ));
        let second = Listener::new(attempt.listener(
            |target: &mut ListenerTarget, _reason: ActivateReason, _cx| {
                target.last_handler = 2;
            },
        ));
        let first_site = first.site_id();
        let second_site = second.site_id();
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![first.bind_activate(), second.bind_activate()],
            )
            .unwrap();
        let mut bindings = prepared.handler_bindings().to_vec();
        bindings.reverse();
        let first_element = GlobalElementId(1);
        let second_element = GlobalElementId(2);
        let (mut tree, nodes) = handler_tree(&[
            (first_element, KernelElementKind::Pressable),
            (second_element, KernelElementKind::Pressable),
        ]);

        tree.seal_handler_bindings(
            vec![
                UiHandlerAdvertisement {
                    element: first_element,
                    kind: UiHandlerKind::Activate,
                    site: first_site,
                },
                UiHandlerAdvertisement {
                    element: second_element,
                    kind: UiHandlerKind::Activate,
                    site: second_site,
                },
            ],
            &bindings,
        )
        .unwrap();
        // SAFETY: this local tree contains closed node records and opaque runtime binding IDs;
        // listener closures remain counted in the runtime, and no sibling code-bearing UI product
        // exists for this publication.
        drop(unsafe { prepared.publish_code_free() });

        tree.activation_handler_for_node(nodes[&first_element])
            .expect("the first Pressable must retain its sealed binding")
            .invoke_activate(
                &mut app,
                fret_core::AppWindowId::default(),
                first_element,
                ActivateReason::Pointer,
            )
            .unwrap();
        assert_eq!(
            entity.read(&app, |target| target.last_handler).unwrap(),
            1,
            "the first UI site must remain bound to the first listener even when runtime bindings are reordered",
        );

        let first_node = nodes[&first_element];
        tree.set_node_element_record(
            first_node,
            ElementRecord::new(GlobalElementId(3), KernelElementKind::Pressable),
        );
        assert!(
            tree.activation_handler_for_node(first_node).is_none(),
            "rebinding a retained node must not route the old element's typed handler"
        );
    }

    #[test]
    fn handler_sealing_rejects_incomplete_duplicate_and_wrong_kind_associations() {
        const OTHER_KIND: WindowHandlerKindId =
            WindowHandlerKindId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_00f1);
        const OTHER_PROTOCOL: HandlerProtocolId =
            HandlerProtocolId::from_u128(0xf4e7_0000_0000_0000_0000_0000_0000_00f2);

        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = app
            .create_window_scope(ScopeKey::from_u128(0x3444_5002), "invalid handlers", None)
            .unwrap();
        let entity = app.new_entity(ListenerTarget::default()).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let first = Listener::new(
            attempt.listener(|_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {}),
        );
        let second = Listener::new(
            attempt.listener(|_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {}),
        );
        let wrong_kind =
            attempt.listener(|_target: &mut ListenerTarget, _reason: ActivateReason, _cx| {});
        let first_site = first.site_id();
        let second_site = second.site_id();
        let wrong_kind_site = wrong_kind.site_id();
        let prepared = app
            .prepare_window_publication_with_handlers(
                &authority,
                draft,
                vec![attempt.seal()],
                vec![
                    first.bind_activate(),
                    second.bind_activate(),
                    wrong_kind.bind(OTHER_KIND, HandlerCategory::Event, OTHER_PROTOCOL),
                ],
            )
            .unwrap();
        let binding_for = |site| {
            prepared
                .handler_bindings()
                .iter()
                .copied()
                .find(|binding| binding.site_id() == site)
                .unwrap()
        };
        let first_binding = binding_for(first_site);
        let second_binding = binding_for(second_site);
        let wrong_kind_binding = binding_for(wrong_kind_site);
        let advertisement = |element, site| UiHandlerAdvertisement {
            element: GlobalElementId(element),
            kind: UiHandlerKind::Activate,
            site,
        };

        let cases = [
            (
                "count mismatch",
                vec![advertisement(1, first_site)],
                vec![first_binding, second_binding],
                vec![(GlobalElementId(1), KernelElementKind::Pressable)],
            ),
            (
                "duplicate binding site",
                vec![advertisement(1, first_site), advertisement(2, second_site)],
                vec![first_binding, first_binding],
                vec![
                    (GlobalElementId(1), KernelElementKind::Pressable),
                    (GlobalElementId(2), KernelElementKind::Pressable),
                ],
            ),
            (
                "missing advertisement site",
                vec![
                    advertisement(1, first_site),
                    advertisement(2, wrong_kind_site),
                ],
                vec![first_binding, second_binding],
                vec![
                    (GlobalElementId(1), KernelElementKind::Pressable),
                    (GlobalElementId(2), KernelElementKind::Pressable),
                ],
            ),
            (
                "wrong binding kind",
                vec![advertisement(1, wrong_kind_site)],
                vec![wrong_kind_binding],
                vec![(GlobalElementId(1), KernelElementKind::Pressable)],
            ),
            (
                "duplicate element binding",
                vec![advertisement(1, first_site), advertisement(1, second_site)],
                vec![first_binding, second_binding],
                vec![(GlobalElementId(1), KernelElementKind::Pressable)],
            ),
            (
                "wrong target kind",
                vec![advertisement(1, first_site)],
                vec![first_binding],
                vec![(GlobalElementId(1), KernelElementKind::Spacer)],
            ),
        ];

        for (label, advertisements, bindings, elements) in cases {
            let (mut tree, _) = handler_tree(&elements);
            assert!(
                matches!(
                    tree.seal_handler_bindings(advertisements, &bindings),
                    Err(crate::authoring::AuthoringError::HandlerBindingMismatch)
                ),
                "{label}",
            );
        }
    }
}
