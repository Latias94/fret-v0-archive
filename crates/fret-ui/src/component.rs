use std::marker::PhantomData;
use std::rc::Rc;

use fret_runtime::resource::Resource;
use fret_runtime::window_publication::WindowPublicationDraft;

use crate::action::ActionCx;
use crate::authoring::{
    AuthoringError, Element, ElementLoweringCx, ElementOutput, IntoElement, Listener,
    StatelessActionInvocation,
};
use crate::view::ViewRenderCore;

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

    /// Create a stateless listener owned by the current Window publication.
    ///
    /// The callback receives event-scoped [`ActionCx`] authority and no persistent component
    /// state. Capture an [`fret_runtime::Entity`] when independently owned mutable state is needed.
    pub fn listener<P: 'static, R: 'static>(
        &mut self,
        mut listener: impl for<'cx> FnMut(P, &mut ActionCx<'cx>) -> R + 'static,
    ) -> Listener<P, R> {
        Listener::window_root(self.draft.stateless_handler(
            move |handler_cx, invocation: StatelessActionInvocation<P>| {
                let (payload, window, target) = invocation.into_parts();
                fret_runtime::ui_integration::with_handler_application_and_action_port(
                    handler_cx,
                    |app, port, handler_scope| {
                        let mut action_cx = ActionCx::new_with_handler_port(
                            app,
                            port,
                            handler_scope,
                            window,
                            target,
                            None,
                            None,
                            None,
                        );
                        listener(payload, &mut action_cx)
                    },
                )
            },
        ))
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
