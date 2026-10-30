use std::marker::PhantomData;
use std::panic::Location;
use std::rc::Rc;
use std::sync::Arc;

use serde::de::DeserializeOwned;

use fret_runtime::entity::{Entity, UpdateCx};
use fret_runtime::extension::{ExtensionId, ExtensionPoint, LocalContributionKey};
use fret_runtime::handler::HandlerCx;
use fret_runtime::resource::Resource;
use fret_runtime::window_publication::{
    PendingWindowRootHandler, PendingWindowSubscription, RenderAttemptId, SealedViewRenderAttempt,
    ViewExtensionPointObservation, ViewRenderAttempt, ViewRenderOwnerReader,
    WindowPublicationDraft,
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

    pub(crate) fn observe_extension_point<T, E>(
        &mut self,
        point: ExtensionPoint<T>,
        render: impl for<'a> FnOnce(&'a [ExtensionPointValue<'a, T>]) -> E,
    ) -> Result<ExtensionPointElement<E, T>, AuthoringError>
    where
        T: DeserializeOwned + 'static,
        E: IntoElement,
    {
        let observations = self.attempt.observe_extension_point(point)?;
        let values: Vec<_> = observations
            .iter()
            .map(ExtensionPointValue::from_observation)
            .collect();
        let element = render(&values);
        Ok(ExtensionPointElement {
            element,
            observations,
        })
    }
}

/// Shared access to one decoded ExtensionPoint value during the current placement render.
///
/// The framework retains the exact provider lease until the element returned by the observation
/// closure finishes synchronous lowering. This view cannot be retained beyond that closure.
pub struct ExtensionPointValue<'a, T> {
    provider: ExtensionId,
    local_key: LocalContributionKey,
    value: &'a T,
}

impl<'a, T> ExtensionPointValue<'a, T> {
    fn from_observation(observation: &'a ViewExtensionPointObservation<T>) -> Self {
        Self {
            provider: observation.provider(),
            local_key: observation.local_key(),
            value: observation.value(),
        }
    }

    pub const fn provider(&self) -> ExtensionId {
        self.provider
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
    }

    pub const fn value(&self) -> &'a T {
        self.value
    }
}

#[doc(hidden)]
pub struct ExtensionPointElement<E, T> {
    element: E,
    observations: Vec<ViewExtensionPointObservation<T>>,
}

impl<E, T> IntoElement for ExtensionPointElement<E, T>
where
    E: IntoElement,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<E, T> Element for ExtensionPointElement<E, T>
where
    E: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let Self {
            element,
            observations,
        } = self;
        cx.lower_forward(element, output);
        drop(observations);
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
    pub(crate) fn new(attempt: ViewRenderAttempt) -> Result<Self, AuthoringError> {
        let mut core = ViewRenderCore::new(attempt);
        // Every placement's kernel layout/paint consumes the Window environment, including
        // absent defaults. The ordinary Resource graph owns invalidation and commit validation.
        core.read_optional_resource(crate::environment::THEME, |_| ())?;
        core.read_optional_resource(crate::environment::TEXT_FONT_STACK, |_| ())?;
        Ok(Self {
            core,
            _view: PhantomData,
            _main_thread: PhantomData,
        })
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

    /// Observe one typed ExtensionPoint through the current Window placement scope.
    ///
    /// Values are decoded under exact provider-generation leases and are available only while the
    /// closure constructs one frame-local element. The returned element is lowered synchronously;
    /// no owning decoded value or provider lease enters the retained publication product.
    pub fn observe_extension_point<T, E, F>(
        &mut self,
        point: ExtensionPoint<T>,
        render: F,
    ) -> Result<ExtensionPointElement<E, T>, AuthoringError>
    where
        T: DeserializeOwned + 'static,
        E: IntoElement,
        F: for<'a> FnOnce(&'a [ExtensionPointValue<'a, T>]) -> E,
    {
        self.core.observe_extension_point(point, render)
    }

    /// Build one placement-owned virtual-list window during this render attempt.
    ///
    /// The complete key set is validated before any row callback runs. The callback is borrowed
    /// by this frame-local element and is never retained by layout, prepaint, cache replay, or the
    /// committed Window publication.
    #[track_caller]
    pub fn virtual_list<E, F, K>(
        &mut self,
        keys: K,
        options: crate::element::VirtualListOptions,
        scroll_handle: &crate::scroll::VirtualListScrollHandle,
        row: F,
    ) -> impl IntoElement + use<V, E, F, K>
    where
        E: IntoElement,
        F: FnMut(usize, crate::ItemKey) -> E,
        K: Into<Arc<[crate::ItemKey]>>,
    {
        crate::virtual_list::view_virtual_list(
            Location::caller(),
            keys.into(),
            options,
            scroll_handle.clone(),
            row,
        )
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
