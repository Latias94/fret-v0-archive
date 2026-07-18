use std::marker::PhantomData;
use std::rc::Rc;

use fret_runtime::entity::{Entity, UpdateCx};
use fret_runtime::resource::Resource;
use fret_runtime::window_publication::{
    RenderAttemptId, SealedViewRenderAttempt, ViewRenderAttempt,
};

use crate::authoring::{
    AuthoringError, Element, ElementLoweringCx, ElementOutput, IntoElement, Listener,
};

/// Immutable render contract for state owned by an `Entity<V>`.
pub trait View: 'static {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<Self>;
}

pub(crate) struct ViewRenderCore {
    attempt: ViewRenderAttempt,
}

impl ViewRenderCore {
    pub(crate) fn new(attempt: ViewRenderAttempt) -> Self {
        Self { attempt }
    }

    pub(crate) fn seal(self) -> SealedViewRenderAttempt {
        self.attempt.seal()
    }

    pub(crate) fn attempt_id(&self) -> RenderAttemptId {
        self.attempt.id()
    }

    pub(crate) fn listener<V: 'static, P: 'static, R: 'static>(
        &self,
        listener: impl for<'a> FnMut(&mut V, P, &mut UpdateCx<'a, V>) -> R + 'static,
    ) -> Listener<P, R> {
        Listener::new(self.attempt.listener(listener))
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

    pub fn read_entity<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.core.read_entity(entity, read)
    }

    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.core.read_resource(resource, read)
    }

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
