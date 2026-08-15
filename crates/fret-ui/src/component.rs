use std::marker::PhantomData;
use std::rc::Rc;

use serde::de::DeserializeOwned;

use fret_runtime::CommandId;
use fret_runtime::entity::Entity;
use fret_runtime::extension::ExtensionPoint;
use fret_runtime::resource::Resource;
use fret_runtime::ui_integration::HandlerInvocationContext;
use fret_runtime::window_publication::WindowPublicationDraft;

use crate::GlobalElementId;
use crate::authoring::{
    ActionFailure, ActivateOutcome, AuthoringError, Element, ElementLoweringCx, ElementOutput,
    IntoElement, Listener, StatelessActionInvocation,
};
use crate::view::{ExtensionPointElement, ExtensionPointValue, ViewRenderCore};

/// Narrow event-scoped authority for a stateless component activation.
///
/// This context can read scoped data, update an explicitly captured Entity, and build semantic
/// activation requests. It exposes no Application, raw scope, Model, timer, clipboard, URL,
/// payload, renderer, host, or arbitrary effect authority.
pub struct StatelessActionCx<'a> {
    invocation: HandlerInvocationContext<'a>,
    target: GlobalElementId,
    requests: ActivateOutcome,
    _main_thread: PhantomData<Rc<()>>,
}

impl<'a> StatelessActionCx<'a> {
    fn new(invocation: HandlerInvocationContext<'a>, target: GlobalElementId) -> Self {
        Self {
            invocation,
            target,
            requests: ActivateOutcome::none(),
            _main_thread: PhantomData,
        }
    }

    /// Return the exact element that received this activation.
    pub const fn target(&self) -> GlobalElementId {
        self.target
    }

    /// Read one explicitly captured Entity.
    pub fn read_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ActionFailure> {
        self.invocation
            .read_entity(entity, read)
            .map_err(ActionFailure::from_entity_error)
    }

    /// Update one explicitly captured Entity through this invocation's checked Window scope.
    pub fn update_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut fret_runtime::UpdateCx<'_, T>) -> R,
    ) -> Result<R, ActionFailure> {
        let result = self.invocation.update_entity(entity, update);
        result.map_err(ActionFailure::from_entity_error)
    }

    /// Read one required Resource through the admitted Window -> Workspace -> App scope chain.
    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ActionFailure> {
        let result = self.invocation.read_resource(resource, read);
        result.map_err(ActionFailure::from_resource_error)
    }

    /// Read one optional Resource through the admitted Window -> Workspace -> App scope chain.
    pub fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ActionFailure> {
        let result = self.invocation.read_optional_resource(resource, read);
        result.map_err(ActionFailure::from_resource_error)
    }

    /// Add one command request to this invocation's pending semantic batch.
    pub fn dispatch(&mut self, command: impl Into<CommandId>) {
        self.requests = std::mem::take(&mut self.requests).and_dispatch(command);
    }

    /// Add one focus request for an exact element in the admitted publication.
    pub fn focus(&mut self, target: GlobalElementId) {
        self.requests = std::mem::take(&mut self.requests).focus(target);
    }

    /// Add one focus request for the receiving element.
    pub fn focus_self(&mut self) {
        self.requests = std::mem::take(&mut self.requests).focus_self();
    }

    fn finish(
        self,
        returned: Result<ActivateOutcome, ActionFailure>,
    ) -> Result<ActivateOutcome, ActionFailure> {
        let returned = returned?;
        let requests = self.requests.merge_for_target(self.target, returned)?;
        Ok(ActivateOutcome::from_requests(requests))
    }
}

/// Capability-scoped context for identity-free stateless components.
///
/// Resource reads aggregate into the enclosing View placement attempt. A component outside a View
/// may still compose elements and Window-root listeners, but it cannot manufacture an observation
/// identity or persistent component state.
pub struct ComponentCx<'a> {
    core: Option<&'a mut ViewRenderCore>,
    draft: &'a WindowPublicationDraft,
    _main_thread: PhantomData<Rc<()>>,
}

impl<'a> ComponentCx<'a> {
    pub(crate) fn new(
        core: Option<&'a mut ViewRenderCore>,
        draft: &'a WindowPublicationDraft,
    ) -> Self {
        Self {
            core,
            draft,
            _main_thread: PhantomData,
        }
    }

    fn core(&mut self) -> Result<&mut ViewRenderCore, AuthoringError> {
        self.core
            .as_deref_mut()
            .ok_or(AuthoringError::ComponentOutsideView)
    }

    /// Read one required scoped Resource against the enclosing View transaction.
    ///
    /// Propagate failures with `?` and return `Ok(element)` from [`RenderOnce::render_once`].
    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.core()?.read_resource(resource, read)
    }

    /// Read one optional scoped Resource against the enclosing View transaction.
    ///
    /// A missing Resource is `Ok(None)`; a component without an enclosing View and other framework
    /// failures remain `Err` for propagation through the fallible render output.
    pub fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, AuthoringError> {
        self.core()?.read_optional_resource(resource, read)
    }

    /// Observe one typed ExtensionPoint against the enclosing View placement.
    ///
    /// A stateless component outside a View has no persistent observation identity and therefore
    /// fails instead of falling back to an Application-global read.
    pub fn observe_extension_point<T, E, F>(
        &mut self,
        point: ExtensionPoint<T>,
        render: F,
    ) -> Result<ExtensionPointElement<E, T>, AuthoringError>
    where
        T: DeserializeOwned + 'static,
        E: IntoElement,
        F: for<'value> FnOnce(&'value [ExtensionPointValue<'value, T>]) -> E,
    {
        self.core()?.observe_extension_point(point, render)
    }

    /// Create a typed stateless activation listener owned by the current Window publication.
    ///
    /// The callback receives narrow event-scoped [`StatelessActionCx`] authority and no persistent
    /// component state. Capture an [`fret_runtime::Entity`] when independently owned mutable state
    /// is needed.
    pub fn listener<P: 'static>(
        &mut self,
        mut listener: impl for<'cx> FnMut(
            P,
            &mut StatelessActionCx<'cx>,
        ) -> Result<ActivateOutcome, ActionFailure>
        + 'static,
    ) -> Listener<P, Result<ActivateOutcome, ActionFailure>> {
        let handler = move |handler_cx: &mut fret_runtime::handler::HandlerCx<'_>,
                            invocation: StatelessActionInvocation<P>| {
            let (payload, _window, target) = invocation.into_parts();
            fret_runtime::ui_integration::with_handler_invocation_context(
                handler_cx,
                |invocation| {
                    let mut action_cx = StatelessActionCx::new(invocation, target);
                    let returned = listener(payload, &mut action_cx);
                    action_cx.finish(returned)
                },
            )
        };
        let pending = match self.core.as_deref() {
            Some(core) => core.stateless_handler(self.draft, handler),
            None => self.draft.stateless_handler(handler),
        };
        Listener::window_root(pending)
    }
}

/// Stateless component authoring contract.
///
/// Infallible components return an element directly. A component that uses fallible context
/// operations may propagate with `?` and return `Ok(element)` through the same [`IntoElement`]
/// lowering path.
pub trait RenderOnce: Sized + 'static {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<Self>;
}

/// Typed carrier consumed during the current lowering attempt.
#[doc(hidden)]
pub struct RenderOnceElement<T>(T);

impl<T> IntoElement for T
where
    T: RenderOnce,
{
    type Element = RenderOnceElement<T>;

    fn into_element(self) -> Self::Element {
        RenderOnceElement(self)
    }
}

impl<T> Element for RenderOnceElement<T>
where
    T: RenderOnce,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        cx.lower_render_once(self.0, output);
    }
}
