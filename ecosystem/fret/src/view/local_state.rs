//! Local view-owned state for the app-facing `View` authoring lane.

use std::any::Any;

use fret_runtime::ModelId;
use fret_runtime::{Application, Model, ModelStore, ModelUpdateError};
use fret_ui::action::{ActionCx, ActionModelCx, ActionModelReadCx};
use fret_ui::{ElementContext, Invalidation};

use super::RenderContextAccess;

mod adapters;
mod bridges;
pub use bridges::{LocalStateElementContextExt, LocalStateModelStoreExt, LocalStateRawModelExt};

/// Default app-facing handle for view-owned local state.
///
/// `LocalState<T>` is the normal local-state story for app code on the `fret::app` lane.
/// The explicit raw-model and bridge helpers that still live on this type are intentionally
/// non-default:
///
/// - use `cx.state().local*` plus `layout_value(...)` / `paint_value(...)` for the default
///   app-authoring path,
/// - use [`crate::advanced::raw::AppUiRawModelExt::raw_model`] when code intentionally wants a raw
///   `Model<T>` handle,
/// - use `fret::advanced::raw` bridge helpers only when ownership or helper-context boundaries
///   still require direct `ModelStore`, `ElementContext`, or `Model<T>` access.
pub struct LocalState<T> {
    pub(super) model: Model<T>,
}

impl<T> Clone for LocalState<T> {
    fn clone(&self) -> Self {
        Self {
            model: self.model.clone(),
        }
    }
}

impl<T> LocalState<T> {
    /// Insert a new view-owned local slot into an existing `ModelStore`.
    ///
    /// This is the crate-internal constructor behind the public app and advanced raw seams.
    /// Default app code should use `AppLocalStateExt::local_state(...)` during `View::init` or
    /// `cx.state().local::<T>()` / `local_init(...)` during render. Manual surfaces that already
    /// own `&mut ModelStore` should use `fret::advanced::raw::local_state_in(...)`.
    #[track_caller]
    pub(crate) fn new_in(models: &mut ModelStore, value: T) -> Self
    where
        T: Any,
    {
        Self {
            model: models.insert(value),
        }
    }

    /// Read this local slot from a capability-scoped action handler.
    ///
    /// This keeps grouped handlers on an explicit typed handle instead of reopening raw
    /// `ModelStore` access.
    pub fn read_from_action<R>(
        &self,
        action_cx: &ActionCx<'_>,
        read: impl FnOnce(&T) -> R,
    ) -> Option<R>
    where
        T: Any,
    {
        action_cx.read_model(&self.model, read)
    }

    /// Update this local slot from a capability-scoped action handler.
    ///
    /// The surrounding grouped handler owns the handled/redraw/notify decision. The return value
    /// is `None` only when the captured local is no longer live.
    pub fn update_from_action<R>(
        &self,
        action_cx: &mut ActionCx<'_>,
        update: impl FnOnce(&mut T) -> R,
    ) -> Option<R>
    where
        T: Any,
    {
        action_cx.update_model(&self.model, update)
    }

    /// Update this local slot from an action dispatch and participate in the tracked-write
    /// rerender rule (`request_redraw(window)` + `notify(action_cx)`) when the write succeeds.
    pub(super) fn update_action(&self, action_cx: &mut ActionCx<'_>, f: impl FnOnce(&mut T)) -> bool
    where
        T: Any,
    {
        let handled = action_cx.update_model(&self.model, f).is_some();
        if handled {
            action_cx.request_redraw();
            action_cx.notify();
        }
        handled
    }

    /// Like `update_action(...)`, but the closure decides whether the mutation should count as
    /// `handled` before triggering redraw + `notify()`.
    pub(super) fn update_action_if(
        &self,
        action_cx: &mut ActionCx<'_>,
        f: impl FnOnce(&mut T) -> bool,
    ) -> bool
    where
        T: Any,
    {
        let handled = action_cx.update_model(&self.model, f).unwrap_or(false);
        if handled {
            action_cx.request_redraw();
            action_cx.notify();
        }
        handled
    }

    /// Set this local slot from an action dispatch and participate in the tracked-write rerender
    /// rule (`request_redraw(window)` + `notify(action_cx)`) when the write succeeds.
    pub(super) fn set_action(&self, action_cx: &mut ActionCx<'_>, value: T) -> bool
    where
        T: Any,
    {
        self.update_action(action_cx, move |slot| *slot = value)
    }

    /// Read the current local value through a layout invalidation tracked read on the default app
    /// surface.
    ///
    /// `LocalState<T>` on the app lane always owns an inserted slot, so this keeps the invalidation
    /// phase explicit without repeating fallback noise at the call site.
    pub fn layout_value<'a, Cx>(&self, cx: &mut Cx) -> T
    where
        T: Any + Clone,
        Cx: RenderContextAccess<'a>,
    {
        self.layout(cx)
            .value()
            .expect("LocalState-first app code should always read initialized locals")
    }

    /// Read a derived value from this local through a layout invalidation tracked borrow on the
    /// default app surface.
    ///
    /// Use this when app code only needs a projection (for example: `len()`, membership checks, or
    /// lightweight formatting) and should not clone the entire `T` just to compute that result.
    /// Keep raw `layout(cx).read_ref(...)` when you intentionally want the explicit tracked-read
    /// builder.
    pub fn layout_read_ref<'a, Cx, R>(&self, cx: &mut Cx, f: impl FnOnce(&T) -> R) -> R
    where
        T: Any,
        Cx: RenderContextAccess<'a>,
    {
        self.layout(cx)
            .read_ref(f)
            .expect("LocalState-first app code should always read initialized locals")
    }

    /// Read the current local value through a paint invalidation tracked read on the default app
    /// surface.
    ///
    /// Keep raw `watch(...).paint().value_*` when you intentionally want the explicit builder; use
    /// this for ordinary initialized app locals that only need the paint-phase value.
    pub fn paint_value<'a, Cx>(&self, cx: &mut Cx) -> T
    where
        T: Any + Clone,
        Cx: RenderContextAccess<'a>,
    {
        self.paint(cx)
            .value()
            .expect("LocalState-first app code should always read initialized locals")
    }

    /// Read a derived value from this local through a paint invalidation tracked borrow on the
    /// default app surface.
    ///
    /// Use this when paint-time app code only needs a projection and should not clone the whole
    /// slot. Keep raw `paint(cx).read_ref(...)` when you intentionally want the explicit
    /// tracked-read builder.
    pub fn paint_read_ref<'a, Cx, R>(&self, cx: &mut Cx, f: impl FnOnce(&T) -> R) -> R
    where
        T: Any,
        Cx: RenderContextAccess<'a>,
    {
        self.paint(cx)
            .read_ref(f)
            .expect("LocalState-first app code should always read initialized locals")
    }

    /// Returns the stable ID for binding this local state into ID-backed component properties.
    ///
    /// The local state retains ownership of the underlying model; this ID does not create another
    /// strong model handle.
    pub fn model_id(&self) -> ModelId {
        self.model.id()
    }

    pub fn watch<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        T: Any,
        Cx: RenderContextAccess<'a>,
    {
        WatchedState::new(cx.elements(), &self.model)
    }
}

/// App-facing constructor for local state created during `View::init`.
///
/// This keeps default examples on the app facade when they need a `LocalState<T>` handle before
/// the first `AppUi` render. Use `cx.state().local*` inside render; use
/// `fret::advanced::raw::local_state_in(...)` for advanced/manual surfaces that already own a raw
/// `ModelStore`.
pub trait AppLocalStateExt {
    #[track_caller]
    fn local_state<T>(&mut self, value: T) -> LocalState<T>
    where
        T: Any;
}

impl AppLocalStateExt for Application {
    #[track_caller]
    fn local_state<T>(&mut self, value: T) -> LocalState<T>
    where
        T: Any,
    {
        LocalState::new_in(self.models_mut(), value)
    }
}

/// App-facing transaction entry for local state writes outside render.
///
/// Use this when app-owned callbacks or function-driver hooks have `&mut Application` but should
/// still stay on the LocalState-first surface instead of reopening raw `ModelStore` access.
/// Render-time action handlers should usually prefer `cx.actions().local(...)`.
pub trait AppLocalStateTxnExt {
    fn local_state_txn<R>(&mut self, f: impl FnOnce(&mut LocalStateTxn<'_>) -> R) -> R;
}

impl AppLocalStateTxnExt for Application {
    fn local_state_txn<R>(&mut self, f: impl FnOnce(&mut LocalStateTxn<'_>) -> R) -> R {
        let mut tx = LocalStateTxn::from_model_store(self.models_mut());
        f(&mut tx)
    }
}

/// A narrow, LocalState-focused transaction wrapper used to keep the default authoring surface
/// free of direct `ModelStore` plumbing.
///
/// This is intentionally *not* a general-purpose model transaction API.
#[doc(hidden)]
pub struct LocalStateTxn<'a> {
    backend: LocalStateTxnBackend<'a>,
}

enum LocalStateTxnBackend<'a> {
    ModelStore(&'a mut ModelStore),
    Action(ActionModelCx<'a>),
}

impl<'a> LocalStateTxn<'a> {
    pub(super) fn from_model_store(models: &'a mut ModelStore) -> Self {
        Self {
            backend: LocalStateTxnBackend::ModelStore(models),
        }
    }

    pub(super) fn from_action(models: ActionModelCx<'a>) -> Self {
        Self {
            backend: LocalStateTxnBackend::Action(models),
        }
    }

    /// Run a local-state transaction inside one capability-scoped action callback.
    ///
    /// The registered handler remains responsible for redraw and notification. This helper only
    /// narrows typed model access to the captured [`LocalState`] handles used by the transaction.
    #[doc(hidden)]
    pub fn with_action<R>(
        action_cx: &mut ActionCx<'_>,
        f: impl FnOnce(&mut LocalStateTxn<'_>) -> R,
    ) -> R {
        let mut tx = LocalStateTxn::from_action(action_cx.model_context());
        f(&mut tx)
    }

    /// Borrow an existing action `ModelStore` as a local-state transaction.
    ///
    /// This is for mixed handlers that already receive `ModelStore` for shared model or mutation
    /// coordination but still want app-local reads/writes to stay on the LocalState surface.
    pub fn with_model_store<R>(
        models: &mut ModelStore,
        f: impl FnOnce(&mut LocalStateTxn<'_>) -> R,
    ) -> R {
        let mut tx = LocalStateTxn::from_model_store(models);
        f(&mut tx)
    }

    /// Read the current value from an initialized local slot.
    ///
    /// `LocalState<T>` on the app lane always owns an inserted model slot.
    pub fn value<T: Any + Clone>(&self, local: &LocalState<T>) -> T {
        self.read_ref(local, Clone::clone)
            .expect("LocalState-first action transactions should always read initialized locals")
    }

    pub fn value_or<T: Any + Clone>(&self, local: &LocalState<T>, default: T) -> T {
        self.read_ref(local, Clone::clone).unwrap_or(default)
    }

    pub fn value_or_else<T: Any + Clone>(&self, local: &LocalState<T>, f: impl FnOnce() -> T) -> T {
        self.read_ref(local, Clone::clone).unwrap_or_else(|_| f())
    }

    pub fn value_or_default<T: Any + Clone + Default>(&self, local: &LocalState<T>) -> T {
        self.read_ref(local, Clone::clone).unwrap_or_default()
    }

    pub fn read_ref<T: Any, R>(
        &self,
        local: &LocalState<T>,
        f: impl FnOnce(&T) -> R,
    ) -> Result<R, ModelUpdateError> {
        match &self.backend {
            LocalStateTxnBackend::ModelStore(models) => models.read(&local.model, f),
            LocalStateTxnBackend::Action(models) => models.read(&local.model, f),
        }
    }

    pub fn set<T: Any>(&mut self, local: &LocalState<T>, value: T) -> bool {
        self.update(local, move |slot| *slot = value)
    }

    pub fn update<T: Any>(&mut self, local: &LocalState<T>, f: impl FnOnce(&mut T)) -> bool {
        match &mut self.backend {
            LocalStateTxnBackend::ModelStore(models) => models.update(&local.model, f).is_ok(),
            LocalStateTxnBackend::Action(models) => models.update(&local.model, f).is_ok(),
        }
    }

    pub fn update_if<T: Any>(
        &mut self,
        local: &LocalState<T>,
        f: impl FnOnce(&mut T) -> bool,
    ) -> bool {
        match &mut self.backend {
            LocalStateTxnBackend::ModelStore(models) => {
                models.update(&local.model, f).unwrap_or(false)
            }
            LocalStateTxnBackend::Action(models) => models.update(&local.model, f).unwrap_or(false),
        }
    }

    /// Update an existing shared `Model<T>` while staying inside a LocalState-first action
    /// transaction.
    ///
    /// Prefer [`Self::update`] for ordinary view-owned state. Use this only when a default app
    /// surface already receives a shared model handle from a parent component and should not reopen
    /// the broader `ModelStore` action API just to coordinate one shared readout.
    pub fn update_shared_model<T: Any>(
        &mut self,
        model: &Model<T>,
        f: impl FnOnce(&mut T),
    ) -> bool {
        match &mut self.backend {
            LocalStateTxnBackend::ModelStore(models) => models.update(model, f).is_ok(),
            LocalStateTxnBackend::Action(models) => models.update(model, f).is_ok(),
        }
    }
}

/// Read-only LocalState transaction used while computing command availability.
///
/// The separate type keeps availability queries incapable of mutating model-backed state.
#[doc(hidden)]
pub struct LocalStateReadTxn<'a> {
    models: ActionModelReadCx<'a>,
}

impl<'a> LocalStateReadTxn<'a> {
    pub(super) fn from_action(models: ActionModelReadCx<'a>) -> Self {
        Self { models }
    }

    pub fn value<T: Any + Clone>(&self, local: &LocalState<T>) -> T {
        self.read_ref(local, Clone::clone)
            .expect("LocalState-first availability queries should always read initialized locals")
    }

    pub fn value_or<T: Any + Clone>(&self, local: &LocalState<T>, default: T) -> T {
        self.read_ref(local, Clone::clone).unwrap_or(default)
    }

    pub fn value_or_else<T: Any + Clone>(&self, local: &LocalState<T>, f: impl FnOnce() -> T) -> T {
        self.read_ref(local, Clone::clone).unwrap_or_else(|_| f())
    }

    pub fn value_or_default<T: Any + Clone + Default>(&self, local: &LocalState<T>) -> T {
        self.read_ref(local, Clone::clone).unwrap_or_default()
    }

    pub fn read_ref<T: Any, R>(
        &self,
        local: &LocalState<T>,
        f: impl FnOnce(&T) -> R,
    ) -> Result<R, ModelUpdateError> {
        self.models.read(&local.model, f)
    }
}

/// Hidden capture helper for `locals_with(...)`.
///
/// This lets app code pass `&LocalState<T>` handles directly into a registered action closure
/// without repeating a `LocalState::clone(...)` prelude at every call site.
#[doc(hidden)]
pub trait LocalActionCapture {
    type Owned: Clone + 'static;

    fn capture_owned(&self) -> Self::Owned;
}

impl<T: Any> LocalActionCapture for LocalState<T> {
    type Owned = LocalState<T>;

    fn capture_owned(&self) -> Self::Owned {
        self.clone()
    }
}

impl<T: Any> LocalActionCapture for &LocalState<T> {
    type Owned = LocalState<T>;

    fn capture_owned(&self) -> Self::Owned {
        (*self).clone()
    }
}

macro_rules! impl_local_action_capture_tuple {
    ($(($($name:ident $idx:tt),+)),+ $(,)?) => {
        $(
            impl<$($name),+> LocalActionCapture for ($($name,)+)
            where
                $($name: LocalActionCapture,)+
            {
                type Owned = ($($name::Owned,)+);

                fn capture_owned(&self) -> Self::Owned {
                    ($(self.$idx.capture_owned(),)+)
                }
            }
        )+
    };
}

impl_local_action_capture_tuple!(
    (A 0),
    (A 0, B 1),
    (A 0, B 1, C 2),
    (A 0, B 1, C 2, D 3),
    (A 0, B 1, C 2, D 3, E 4),
    (A 0, B 1, C 2, D 3, E 4, F 5),
    (A 0, B 1, C 2, D 3, E 4, F 5, G 6),
    (A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7),
);

/// Explicit tracked-read builder returned by `watch(...)` / `layout(...)` / `paint(...)`.
///
/// Unlike the grouped namespace carrier types, this stays visible on purpose: it owns the
/// user-facing tracked-read chain (`paint/layout/hit_test`, `value_*`, `observe`, `revision`,
/// `read_ref`, `read`) rather than acting as a purely structural callback or namespace wrapper.
#[must_use]
pub struct WatchedState<'cx, 'm, 'a, T: Any> {
    cx: &'cx mut ElementContext<'a>,
    model: &'m Model<T>,
    invalidation: Invalidation,
}

impl<'cx, 'm, 'a, T: Any> WatchedState<'cx, 'm, 'a, T> {
    pub(super) fn new(cx: &'cx mut ElementContext<'a>, model: &'m Model<T>) -> Self {
        Self {
            cx,
            model,
            invalidation: Invalidation::Paint,
        }
    }

    pub fn invalidation(mut self, invalidation: Invalidation) -> Self {
        self.invalidation = invalidation;
        self
    }

    pub fn paint(self) -> Self {
        self.invalidation(Invalidation::Paint)
    }

    pub fn layout(self) -> Self {
        self.invalidation(Invalidation::Layout)
    }

    pub fn hit_test(self) -> Self {
        self.invalidation(Invalidation::HitTest)
    }

    pub fn observe(self) {
        self.cx.observe_model(self.model, self.invalidation);
    }

    pub fn revision(self) -> Option<u64> {
        self.cx.observe_model(self.model, self.invalidation);
        self.cx.app.models().revision(self.model)
    }

    pub fn copied(self) -> Option<T>
    where
        T: Copy,
    {
        self.cx.get_model_copied(self.model, self.invalidation)
    }

    pub fn copied_or(self, default: T) -> T
    where
        T: Copy,
    {
        self.copied().unwrap_or(default)
    }

    pub fn copied_or_default(self) -> T
    where
        T: Copy + Default,
    {
        self.copied().unwrap_or_default()
    }

    pub fn cloned(self) -> Option<T>
    where
        T: Clone,
    {
        self.cx.get_model_cloned(self.model, self.invalidation)
    }

    pub fn cloned_or(self, default: T) -> T
    where
        T: Clone,
    {
        self.cloned().unwrap_or(default)
    }

    pub fn cloned_or_else(self, f: impl FnOnce() -> T) -> T
    where
        T: Clone,
    {
        self.cloned().unwrap_or_else(f)
    }

    pub fn cloned_or_default(self) -> T
    where
        T: Clone + Default,
    {
        self.cloned().unwrap_or_default()
    }

    /// Default post-v1 read path: clone/copy the tracked value without choosing between
    /// `copied_*` and `cloned_*` at every call site.
    pub fn value(self) -> Option<T>
    where
        T: Clone,
    {
        self.cloned()
    }

    pub fn value_or(self, default: T) -> T
    where
        T: Clone,
    {
        self.value().unwrap_or(default)
    }

    pub fn value_or_else(self, f: impl FnOnce() -> T) -> T
    where
        T: Clone,
    {
        self.value().unwrap_or_else(f)
    }

    pub fn value_or_default(self) -> T
    where
        T: Clone + Default,
    {
        self.value().unwrap_or_default()
    }

    pub fn read_ref<R>(self, f: impl FnOnce(&T) -> R) -> Result<R, ModelUpdateError> {
        self.cx.read_model_ref(self.model, self.invalidation, f)
    }

    pub fn read<R>(self, f: impl FnOnce(&mut Application, &T) -> R) -> Result<R, ModelUpdateError> {
        self.cx.read_model(self.model, self.invalidation, f)
    }
}

/// Shared read-side ergonomics for both `LocalState<T>` and explicit `Model<T>` handles.
///
/// Prefer `LocalState::layout_value(...)` / `paint_value(...)` for ordinary initialized app-lane
/// locals, or the shorter tracked-read chains such as `state.layout(cx).value_*` /
/// `state.paint(cx).value_*` when you intentionally want the explicit builder. Keep raw
/// `watch(cx)` when you need custom invalidation, `observe()`, `revision()`, or direct `read*()`
/// access on the tracked-read builder.
pub trait TrackedStateExt<T: Any> {
    fn watch<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        Cx: RenderContextAccess<'a>;

    fn paint<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        Cx: RenderContextAccess<'a>,
    {
        self.watch(cx).paint()
    }

    fn layout<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        Cx: RenderContextAccess<'a>,
    {
        self.watch(cx).layout()
    }

    fn hit_test<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        Cx: RenderContextAccess<'a>,
    {
        self.watch(cx).hit_test()
    }
}

impl<T: Any> TrackedStateExt<T> for LocalState<T> {
    fn watch<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        Cx: RenderContextAccess<'a>,
    {
        WatchedState::new(cx.elements(), &self.model)
    }
}

impl<T: Any> TrackedStateExt<T> for Model<T> {
    fn watch<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, T>
    where
        Cx: RenderContextAccess<'a>,
    {
        WatchedState::new(cx.elements(), self)
    }
}

#[cfg(feature = "state-query")]
impl<T: 'static> TrackedStateExt<fret_query::QueryState<T>> for fret_query::QueryHandle<T> {
    fn watch<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, fret_query::QueryState<T>>
    where
        Cx: RenderContextAccess<'a>,
    {
        WatchedState::new(cx.elements(), self.model())
    }
}

#[cfg(feature = "state-mutation")]
impl<TIn: 'static, TOut: 'static> TrackedStateExt<fret_mutation::MutationState<TIn, TOut>>
    for fret_mutation::MutationHandle<TIn, TOut>
{
    fn watch<'watch, 'a, Cx>(
        &'watch self,
        cx: &'watch mut Cx,
    ) -> WatchedState<'watch, 'watch, 'a, fret_mutation::MutationState<TIn, TOut>>
    where
        Cx: RenderContextAccess<'a>,
    {
        WatchedState::new(cx.elements(), self.model())
    }
}
