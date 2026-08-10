use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use fret_runtime::entity::{Entity, UpdateCx};
use fret_runtime::handler::HandlerCx;
use fret_runtime::resource::Resource;
use fret_runtime::window_publication::{
    PendingWindowRootHandler, PendingWindowSubscription, RenderAttemptId, SealedViewRenderAttempt,
    ViewRenderAttempt, ViewRenderOwnerReader, WindowPublicationDraft,
};

use crate::authoring::{
    AuthoringError, Element, ElementLoweringCx, ElementOutput, IntoElement, Listener,
};
use crate::window_subscription::{WindowSubscriptionSource, declare};

/// Immutable render contract for state owned by an `Entity<V>`.
///
/// Infallible renders return an element directly. A render that uses fallible context operations
/// may propagate with `?` and return `Ok(element)`; `Result<T, AuthoringError>` lowers through the
/// same [`IntoElement`] path.
pub trait View: 'static {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<Self>;
}

pub(crate) struct ViewRenderCore {
    attempt: ViewRenderAttempt,
    pending_subscriptions: Vec<PendingWindowSubscription>,
}

impl ViewRenderCore {
    pub(crate) fn new(attempt: ViewRenderAttempt) -> Self {
        Self {
            attempt,
            pending_subscriptions: Vec::new(),
        }
    }

    pub(crate) fn seal(self) -> (SealedViewRenderAttempt, Vec<PendingWindowSubscription>) {
        (self.attempt.seal(), self.pending_subscriptions)
    }

    pub(crate) fn attempt_id(&self) -> RenderAttemptId {
        self.attempt.id()
    }

    pub(crate) fn owner_reader(&self) -> ViewRenderOwnerReader {
        self.attempt.owner_reader()
    }

    pub(crate) fn listener<V: 'static, P: 'static, R: 'static>(
        &self,
        listener: impl for<'a> FnMut(&mut V, P, &mut UpdateCx<'a, V>) -> R + 'static,
    ) -> Listener<P, R> {
        Listener::new(self.attempt.listener(listener))
    }

    pub(crate) fn stateless_handler<P: 'static, R: 'static>(
        &self,
        draft: &WindowPublicationDraft,
        handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
    ) -> PendingWindowRootHandler<P, R> {
        draft.stateless_handler_from_view(&self.attempt, handler)
    }

    pub(crate) fn subscribe<V, S>(
        &mut self,
        key: impl Into<Arc<str>>,
        source: S,
        callback: impl for<'a> FnMut(&mut V, S::Event, &mut UpdateCx<'a, V>) + 'static,
    ) where
        V: 'static,
        S: WindowSubscriptionSource,
    {
        self.pending_subscriptions
            .push(declare(&self.attempt, key, source, callback));
    }

    pub(crate) fn read_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.attempt.read_entity(entity, read).map_err(Into::into)
    }

    pub(crate) fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.attempt
            .read_resource(resource, read)
            .map_err(Into::into)
    }

    pub(crate) fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, AuthoringError> {
        self.attempt
            .read_optional_resource(resource, read)
            .map_err(Into::into)
    }
}

/// Capability-scoped render context for one Entity placement attempt.
///
/// The concrete publication transaction remains private so the public trait does not expose
/// runtime identifiers, mutable application access, or a borrow that can escape rendering.
pub struct ViewCx<V: ?Sized> {
    core: ViewRenderCore,
    _view: PhantomData<fn() -> V>,
    _main_thread: PhantomData<Rc<()>>,
}

impl<V: ?Sized> ViewCx<V> {
    pub(crate) fn new(attempt: ViewRenderAttempt) -> Self {
        Self {
            core: ViewRenderCore::new(attempt),
            _view: PhantomData,
            _main_thread: PhantomData,
        }
    }

    pub(crate) fn into_core(self) -> ViewRenderCore {
        self.core
    }

    pub(crate) fn owner_reader(&self) -> ViewRenderOwnerReader {
        self.core.owner_reader()
    }

    pub fn read_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.core.read_entity(entity, read)
    }

    /// Read one required scoped Resource and record its resolved dependency.
    ///
    /// Propagate failures with `?` and return `Ok(element)` from [`View::render`]. A failed read
    /// rejects the detached candidate without replacing the current Window publication.
    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.core.read_resource(resource, read)
    }

    /// Read one optional scoped Resource and record either its slot or observed absence.
    ///
    /// A missing Resource is `Ok(None)`; runtime and contract failures remain `Err` and may be
    /// propagated through the fallible render output.
    pub fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, AuthoringError> {
        self.core.read_optional_resource(resource, read)
    }
}

impl<V: 'static> ViewCx<V> {
    pub fn listener<P: 'static, R: 'static>(
        &mut self,
        listener: impl for<'a> FnMut(&mut V, P, &mut UpdateCx<'a, V>) -> R + 'static,
    ) -> Listener<P, R> {
        self.core.listener(listener)
    }

    /// Declare the placement-local external source desired by this View generation.
    ///
    /// Rendering records intent only. The source is installed after the complete Window candidate
    /// commits, is reconciled by `(placement, key)`, and is retired when the declaration disappears.
    pub fn subscribe<S>(
        &mut self,
        key: impl Into<Arc<str>>,
        source: S,
        callback: impl for<'a> FnMut(&mut V, S::Event, &mut UpdateCx<'a, V>) + 'static,
    ) where
        S: WindowSubscriptionSource,
    {
        self.core.subscribe(key, source, callback);
    }
}

/// Hidden carrier that makes `Entity<V>` direct child input.
#[doc(hidden)]
pub struct ViewElement<V: View> {
    entity: Entity<V>,
}

impl<V: View> ViewElement<V> {
    pub(crate) fn into_entity(self) -> Entity<V> {
        self.entity
    }
}

impl<V: View> IntoElement for Entity<V> {
    type Element = ViewElement<V>;

    fn into_element(self) -> Self::Element {
        ViewElement { entity: self }
    }
}

impl<V: View> Element for ViewElement<V> {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        cx.lower_view(self.into_entity(), output);
    }
}
