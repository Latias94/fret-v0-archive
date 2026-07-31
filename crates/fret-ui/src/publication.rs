use std::any::Any;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use fret_core::{AppWindowId, NodeId, Rect};
use fret_runtime::Application;
use fret_runtime::window_publication::{
    PreparedWindowHandlerBinding, PreparedWindowHandlerInvocation, WindowPublicationError,
    WindowPublicationId, WindowSubscriptionActivationOutcome, WindowUiAuthority,
};

use crate::action::ActivateReason;
use crate::authoring::{
    ACTIVATE_HANDLER_KIND, AuthoringError, IntoElement, StatelessActionInvocation,
    UiHandlerAdvertisement, UiHandlerBinding, UiHandlerKind, ViewPlacementBinding,
    WindowLoweringProduct, lower_window_root_at,
};
#[cfg(feature = "diagnostics")]
use crate::declarative::frame::{ElementInstance, layout_style_for_instance};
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
    handlers: HashMap<(crate::GlobalElementId, UiHandlerKind), UiHandlerBinding>,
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
        let current_placements = match app.window_publication_head(window_scope)? {
            Some(current) => {
                &self
                    .publications
                    .get(&current)
                    .ok_or(AuthoringError::MissingWindowPublication {
                        publication: current,
                    })?
                    .placements
            }
            None => &empty_placements,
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
        let accessibility_hook_kinds = crate::declarative::AccessibilityHookKinds::from_app(app);
        let mut tree = UiTree::new();
        let mut frame = WindowFrame::default();
        let (mounted_root, scroll_bindings) = crate::declarative::mount_detached_root(
            &mut tree,
            window,
            bounds,
            root_name,
            frame_id,
            &mut element_state,
            accessibility_hook_kinds,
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
        let activation = runtime.complete();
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
        self.invoke_handler(app, window, element, UiHandlerKind::Activate, reason)
    }

    fn invoke_handler<P: 'static, R: 'static>(
        &self,
        app: &mut Application,
        window: AppWindowId,
        element: crate::GlobalElementId,
        kind: UiHandlerKind,
        payload: P,
    ) -> Result<R, AuthoringError> {
        let product = self
            .current_product(app, window)?
            .ok_or_else(|| missing_handler_error(kind, element))?;
        let binding = product
            .handlers
            .get(&(element, kind))
            .copied()
            .ok_or_else(|| missing_handler_error(kind, element))?;
        let runtime_kind = runtime_handler_kind(kind);
        match binding.invocation {
            PreparedWindowHandlerInvocation::Entity => app
                .invoke_window_typed_handler::<P, R>(binding.runtime, runtime_kind, payload)
                .map_err(Into::into),
            PreparedWindowHandlerInvocation::WindowRoot => app
                .invoke_window_typed_handler::<StatelessActionInvocation<P>, R>(
                    binding.runtime,
                    runtime_kind,
                    StatelessActionInvocation::new(payload, window, element),
                )
                .map_err(Into::into),
        }
    }

    pub fn current_snapshot(
        &self,
        app: &Application,
        window: AppWindowId,
    ) -> Result<Option<WindowUiSnapshot>, AuthoringError> {
        let Some(product) = self.current_product(app, window)? else {
            return Ok(None);
        };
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
        let roots = product.tree.children(product.root);
        let mut nodes = HashMap::with_capacity(product._frame.instances.len());
        for (node, record) in product._frame.instances.iter() {
            let children = product
                ._frame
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
        Ok(Some(product))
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
        mut _element_state,
        _scroll_bindings,
    } = publication;
    let mut panicked = false;
    drop_ui_publication_field(tree, &mut panicked);
    drop_ui_publication_field(placements, &mut panicked);
    drop_ui_publication_field(handlers, &mut panicked);
    drop_ui_publication_field(_frame, &mut panicked);
    panicked |= _element_state.drop_legacy_typed_values_isolated();
    drop_ui_publication_field(_element_state, &mut panicked);
    drop_ui_publication_field(_scroll_bindings, &mut panicked);
    panicked
}

fn seal_handler_bindings(
    output: &mut HashMap<(crate::GlobalElementId, UiHandlerKind), UiHandlerBinding>,
    advertisements: Vec<UiHandlerAdvertisement>,
    bindings: &[PreparedWindowHandlerBinding],
) -> Result<(), AuthoringError> {
    if advertisements.len() != bindings.len() {
        return Err(AuthoringError::HandlerBindingMismatch);
    }
    let mut bindings_by_site = HashMap::with_capacity(bindings.len());
    for prepared in bindings.iter().copied() {
        if bindings_by_site
            .insert(prepared.site_id(), prepared)
            .is_some()
        {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
    }
    for advertisement in advertisements {
        let Some(prepared) = bindings_by_site.remove(&advertisement.site) else {
            return Err(AuthoringError::HandlerBindingMismatch);
        };
        let binding = prepared.binding();
        let expected_kind = runtime_handler_kind(advertisement.kind);
        if binding.kind() != expected_kind {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
        let replaced = output.insert(
            (advertisement.element, advertisement.kind),
            UiHandlerBinding {
                runtime: binding,
                invocation: prepared.invocation(),
            },
        );
        if replaced.is_some() {
            return Err(AuthoringError::HandlerBindingMismatch);
        }
    }
    if !bindings_by_site.is_empty() {
        return Err(AuthoringError::HandlerBindingMismatch);
    }
    Ok(())
}

fn runtime_handler_kind(
    kind: UiHandlerKind,
) -> fret_runtime::window_publication::WindowHandlerKindId {
    match kind {
        UiHandlerKind::Activate => ACTIVATE_HANDLER_KIND,
    }
}

fn missing_handler_error(kind: UiHandlerKind, element: crate::GlobalElementId) -> AuthoringError {
    match kind {
        UiHandlerKind::Activate => AuthoringError::MissingActivationHandler { element },
    }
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
    use std::collections::HashMap;
    use std::rc::Rc;

    use fret_core::NodeId;
    use fret_runtime::Application;
    use fret_runtime::handler::{HandlerCategory, HandlerProtocolId};
    use fret_runtime::resource::ScopeKey;
    use fret_runtime::window_publication::WindowHandlerKindId;

    use crate::action::ActivateReason;
    use crate::authoring::{
        ACTIVATE_HANDLER_KIND, Listener, UiHandlerAdvertisement, UiHandlerKind,
    };
    use crate::declarative::frame::WindowFrame;
    use crate::elements::WindowElementState;
    use crate::{GlobalElementId, UiTree};

    use super::{
        WindowUiPublication, drop_ui_publication, drop_ui_publication_field, seal_handler_bindings,
    };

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
            id: draft.id(),
            window_scope,
            tree: UiTree::new(),
            root: NodeId::default(),
            placements: HashMap::new(),
            handlers: HashMap::new(),
            _frame: WindowFrame::default(),
            _element_state: element_state,
            _scroll_bindings: Vec::new(),
        };

        assert!(drop_ui_publication(product));
        let mut observed = drops.borrow().clone();
        observed.sort_unstable();
        assert_eq!(observed, ["first", "second", "third"]);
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
        let mut handlers = std::collections::HashMap::new();

        seal_handler_bindings(
            &mut handlers,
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
        drop(prepared.publish());

        app.invoke_window_typed_handler::<ActivateReason, ()>(
            handlers[&(first_element, UiHandlerKind::Activate)].runtime,
            ACTIVATE_HANDLER_KIND,
            ActivateReason::Pointer,
        )
        .unwrap();
        assert_eq!(
            entity.read(&app, |target| target.last_handler).unwrap(),
            1,
            "the first UI site must remain bound to the first listener even when runtime bindings are reordered",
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
            ),
            (
                "duplicate binding site",
                vec![advertisement(1, first_site), advertisement(2, second_site)],
                vec![first_binding, first_binding],
            ),
            (
                "missing advertisement site",
                vec![
                    advertisement(1, first_site),
                    advertisement(2, wrong_kind_site),
                ],
                vec![first_binding, second_binding],
            ),
            (
                "wrong binding kind",
                vec![advertisement(1, wrong_kind_site)],
                vec![wrong_kind_binding],
            ),
            (
                "duplicate element binding",
                vec![advertisement(1, first_site), advertisement(1, second_site)],
                vec![first_binding, second_binding],
            ),
        ];

        for (label, advertisements, bindings) in cases {
            let mut handlers = std::collections::HashMap::new();
            assert!(
                matches!(
                    seal_handler_bindings(&mut handlers, advertisements, &bindings),
                    Err(crate::authoring::AuthoringError::HandlerBindingMismatch)
                ),
                "{label}",
            );
        }
    }
}
