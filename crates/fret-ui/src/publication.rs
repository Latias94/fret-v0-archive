use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use fret_core::{AppWindowId, NodeId, Rect};
use fret_runtime::Application;
use fret_runtime::execution::{
    FutureDrain, FutureDrainClaimed, FutureSpawnRejected, FutureSpawner, FutureSpawnerHandle,
    SendDriver,
};
use fret_runtime::window_publication::{
    WindowHandlerBinding, WindowPublicationError, WindowPublicationId,
    WindowSubscriptionActivationOutcome, WindowUiAuthority,
};

use crate::action::ActivateReason;
use crate::authoring::{
    ACTIVATE_HANDLER_KIND, AuthoringError, IntoElement, UiHandlerAdvertisement, UiHandlerKind,
    ViewPlacementBinding, WindowLoweringProduct, lower_window_root_at,
};
use crate::declarative::frame::{ScrollHandleBinding, WindowFrame};
use crate::elements::{ElementContext, WindowElementState, global_root};
use crate::{Theme, UiTree};

/// One complete detached Window UI product addressed by the runtime publication head.
struct WindowUiPublication {
    id: WindowPublicationId,
    window_scope: fret_runtime::resource::ScopeId,
    tree: UiTree,
    root: NodeId,
    placements: HashMap<crate::GlobalElementId, ViewPlacementBinding>,
    handlers: HashMap<(crate::GlobalElementId, UiHandlerKind), WindowHandlerBinding>,
    _frame: WindowFrame,
    _element_state: WindowElementState,
    _scroll_bindings: Vec<ScrollHandleBinding>,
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

/// Detached Window UI product store coordinated by `Application` publication heads.
pub struct WindowUiRuntime {
    authority: Option<WindowUiAuthority>,
    publications: HashMap<WindowPublicationId, WindowUiPublication>,
    spawner: Option<FutureSpawnerHandle>,
}

struct NoSubscriptionSpawner;

// SAFETY: this process-lifetime sentinel never accepts a driver. It is used only after lowering has
// proved that a publication contains no source declarations.
unsafe impl FutureSpawner for NoSubscriptionSpawner {
    fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
        Err(FutureSpawnRejected::new(
            fret_runtime::execution::FutureSpawnRejectReason::Unsupported,
            driver,
        ))
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
        Ok(Box::pin(std::future::ready(Ok(()))))
    }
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
            spawner: None,
        })
    }

    /// Attach the Window UI owner with the executor used for post-commit source activation.
    pub fn attach_with_spawner(
        app: &mut Application,
        spawner: FutureSpawnerHandle,
    ) -> Result<Self, AuthoringError> {
        let mut runtime = Self::attach(app)?;
        runtime.spawner = Some(spawner);
        Ok(runtime)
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
        let current_placements = match app.window_publication_head(window_scope)? {
            Some(current) => self
                .publications
                .get(&current)
                .ok_or(AuthoringError::MissingWindowPublication {
                    publication: current,
                })?
                .placements
                .clone(),
            None => HashMap::new(),
        };

        let draft = app.begin_window_publication(authority, window_scope)?;
        let publication = draft.id();
        let frame_id = app.frame_id();
        let theme = Theme::global(app).snapshot();
        let root_id = global_root(window, root_name);
        let mut element_state = WindowElementState::default();
        element_state.prepare_detached_for_frame(frame_id);
        let lowered = {
            let mut elements = ElementContext::new_for_existing_window_state(
                app,
                window,
                bounds,
                root_id,
                &mut element_state,
            );
            lower_window_root_at(root, &mut elements, &draft, current_placements)?
        };

        let WindowLoweringProduct {
            elements: lowered_elements,
            placements,
            attempts,
            pending_handlers,
            pending_subscriptions,
            handler_advertisements,
        } = lowered;
        if !pending_subscriptions.is_empty() && self.spawner.is_none() {
            return Err(AuthoringError::SubscriptionExecutorUnavailable);
        }
        let mut tree = UiTree::new();
        let mut frame = WindowFrame::default();
        let (mounted_root, scroll_bindings) = crate::declarative::mount_detached_root(
            &mut tree,
            window,
            bounds,
            root_name,
            frame_id,
            &mut element_state,
            &mut frame,
            lowered_elements,
            &theme,
        )
        .map_err(|error| AuthoringError::DuplicateElementId {
            element: error.element,
        })?;
        self.publications
            .try_reserve(1)
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let mut handlers = HashMap::new();
        handlers
            .try_reserve(handler_advertisements.len())
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        let runtime = app.prepare_window_publication_with_handlers_and_subscriptions(
            authority,
            draft,
            attempts,
            pending_handlers,
            pending_subscriptions,
        )?;
        seal_handler_bindings(
            &mut handlers,
            handler_advertisements,
            runtime.handler_bindings(),
        )?;
        let product = WindowUiPublication {
            id: publication,
            window_scope,
            tree,
            root: mounted_root,
            placements,
            handlers,
            _frame: frame,
            _element_state: element_state,
            _scroll_bindings: scroll_bindings,
        };
        let replaced = self.publications.insert(publication, product);
        debug_assert!(
            replaced.is_none(),
            "a runtime publication ID must address exactly one UI product"
        );
        let runtime = runtime.publish();
        let retired = runtime.retired_publication_id();
        let mut retirement_panicked = None;
        if let Some(retired_id) = retired {
            let retired = self.publications.remove(&retired_id);
            debug_assert!(
                retired.is_some(),
                "a retired runtime publication must address one UI product"
            );
            if let Some(retired) = retired
                && drop_ui_publication(retired)
            {
                retirement_panicked = Some(retired_id);
            }
        }
        let spawner: &dyn FutureSpawner = self.spawner.as_deref().unwrap_or(&NoSubscriptionSpawner);
        let activation = runtime.complete(spawner);
        if let Some(retired) = retirement_panicked {
            authority.request_retirement_restart(app, window_scope, retired)?;
        }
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

    /// Invoke the activation advertised by one element in the current Window publication.
    #[doc(hidden)]
    pub fn invoke_activate(
        &self,
        app: &mut Application,
        window: AppWindowId,
        element: crate::GlobalElementId,
        reason: ActivateReason,
    ) -> Result<(), AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        let publication = app
            .window_publication_head(window_scope)?
            .ok_or(AuthoringError::MissingActivationHandler { element })?;
        let product = self
            .publications
            .get(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        let binding = product
            .handlers
            .get(&(element, UiHandlerKind::Activate))
            .copied()
            .ok_or(AuthoringError::MissingActivationHandler { element })?;
        app.invoke_window_typed_handler::<ActivateReason, ()>(
            binding,
            ACTIVATE_HANDLER_KIND,
            reason,
        )?;
        Ok(())
    }

    pub fn current_snapshot(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowUiSnapshot>, AuthoringError> {
        let authority = self
            .authority
            .as_ref()
            .ok_or(AuthoringError::UiRuntimeShutdown)?;
        authority.validate(app)?;
        let window_scope = app.window_scope_for_platform_window(window)?;
        let Some(publication) = app.window_publication_head(window_scope)? else {
            return Ok(None);
        };
        let product = self
            .publications
            .get(&publication)
            .ok_or(AuthoringError::MissingWindowPublication { publication })?;
        let children = product.tree.children(product.root);
        let child_elements = children
            .iter()
            .map(|node| product.tree.debug_node_element(*node))
            .collect();
        Ok(Some(WindowUiSnapshot {
            publication: product.id,
            root: product.root,
            children,
            child_elements,
        }))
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
            if drop_ui_publication(product) {
                authority.request_retirement_restart(app, window_scope, *publication)?;
            }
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
        for (scope, publications) in retirements {
            for publication in &publications {
                let product = self
                    .publications
                    .remove(publication)
                    .expect("a planned Window UI publication must remain installed until shutdown");
                if drop_ui_publication(product) {
                    let _ = authority.request_retirement_restart(app, scope, *publication);
                }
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
        std::mem::forget(publications);
    }
}

fn drop_ui_publication(publication: WindowUiPublication) -> bool {
    let WindowUiPublication {
        id: _,
        window_scope: _,
        tree,
        root: _,
        placements,
        handlers,
        _frame,
        _element_state,
        _scroll_bindings,
    } = publication;
    let mut panicked = false;
    drop_ui_publication_field(tree, &mut panicked);
    drop_ui_publication_field(placements, &mut panicked);
    drop_ui_publication_field(handlers, &mut panicked);
    drop_ui_publication_field(_frame, &mut panicked);
    drop_ui_publication_field(_element_state, &mut panicked);
    drop_ui_publication_field(_scroll_bindings, &mut panicked);
    panicked
}

fn seal_handler_bindings(
    output: &mut HashMap<(crate::GlobalElementId, UiHandlerKind), WindowHandlerBinding>,
    advertisements: Vec<UiHandlerAdvertisement>,
    bindings: &[WindowHandlerBinding],
) -> Result<(), AuthoringError> {
    if advertisements.len() != bindings.len() {
        return Err(AuthoringError::HandlerBindingMismatch);
    }
    for (advertisement, binding) in advertisements.into_iter().zip(bindings.iter().copied()) {
        let expected_kind = match advertisement.kind {
            UiHandlerKind::Activate => ACTIVATE_HANDLER_KIND,
        };
        if binding.kind() != expected_kind {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        let replaced = output.insert((advertisement.element, advertisement.kind), binding);
        if replaced.is_some() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
    }
    Ok(())
}

fn drop_ui_publication_field<T>(value: T, panicked: &mut bool) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| drop(value))) {
        *panicked = true;
        dispose_ui_panic_payload(payload);
    }
}

fn dispose_ui_panic_payload(payload: Box<dyn Any + Send + 'static>) {
    if let Err(secondary) = catch_unwind(AssertUnwindSafe(|| drop(payload))) {
        std::mem::forget(secondary);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::drop_ui_publication_field;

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
}
