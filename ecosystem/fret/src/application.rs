//! Public application and initial-Window specification.
//!
//! Test, native, and web adapters consume the same specification through the runtime-owned
//! lifecycle. The specification itself exposes no mutable runtime, host, renderer, scope, Window
//! target, or publication authority.

use std::marker::PhantomData;
use std::sync::Arc;

use fret_core::{AppWindowId, Rect};
use fret_runtime::Resource;
use fret_runtime::lifecycle::{
    LifecycleInitialApplicationResources, LifecycleInitialWindowBatchPublishAuthorization,
    LifecycleInitialWindowRequest, LifecycleInitialWindowResourceRootAdapter,
    LifecycleInitialWindowResources, LifecycleInitialWindowStaticBatch,
    LifecycleInitialWindowStaticPublishOutcome, LifecycleInitialWindowValue, LifecyclePortError,
    LifecycleWindowRequest,
};
use fret_runtime::resource::{ScopeId, ScopeKey};
use fret_ui::View;
use fret_ui::publication::{
    InitialWindowUiBatchMember, InitialWindowUiStaticBatch, LifecycleWindowUiStore,
};

use crate::{Extension, extension::StartupWindowOwner};

pub(crate) mod startup;

#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
mod native;
#[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
pub use native::{RunError, RunFailure, RunOutcome, RunRecovery, RunShutdown, RunShutdownOutcome};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod native_startup_tests;

/// Build the sole public application specification.
///
/// The root factory runs exactly once after the complete startup Extension batch is accepted and
/// the selected adapter acquires the shared UI lifecycle. It returns one initial Window or a flat
/// heterogeneous tuple containing two through eight initial Windows.
pub fn new<F, W>(factory: F) -> Spec<F>
where
    F: FnOnce(&mut StartupCx<'_>) -> W,
    W: InitialWindows,
{
    Spec {
        factory,
        extensions: Vec::new(),
        resources: LifecycleInitialApplicationResources::default(),
    }
}

/// Author-owned application startup specification.
///
/// This is a move-only input value, not a mutable application context. Runtime-managed Extensions
/// are installed as one ordered startup batch before the root factory runs.
#[must_use = "an application specification must be consumed by a Fret adapter"]
#[allow(dead_code)]
pub struct Spec<F> {
    factory: F,
    extensions: Vec<Extension>,
    resources: LifecycleInitialApplicationResources,
}

impl<F> Spec<F> {
    /// Add one builder-complete Extension to the atomic startup batch.
    pub fn extension(mut self, extension: Extension) -> Self {
        self.extensions.push(extension);
        self
    }

    /// Add an ordered set of builder-complete Extensions to the atomic startup batch.
    pub fn extensions(mut self, extensions: impl IntoIterator<Item = Extension>) -> Self {
        self.extensions.extend(extensions);
        self
    }

    /// Provide one Runtime-owned Resource at the exact Application scope.
    ///
    /// The value remains part of the move-only specification until the shared lifecycle accepts
    /// the startup batch. A reversible startup rejection returns it with the specification intact.
    pub fn resource<T: 'static>(mut self, resource: Resource<T>, value: T) -> Self {
        self.resources.push(resource, value);
        self
    }

    #[allow(dead_code)]
    pub(crate) fn into_parts(self) -> (LifecycleInitialApplicationResources, Vec<Extension>, F) {
        (self.resources, self.extensions, self.factory)
    }

    #[allow(dead_code)]
    pub(crate) fn from_parts(
        resources: LifecycleInitialApplicationResources,
        extensions: Vec<Extension>,
        factory: F,
    ) -> Self {
        Self {
            factory,
            extensions,
            resources,
        }
    }
}

/// Stable author identity for one logical initial Window.
///
/// This key is distinct from the runtime's logical Window identity, Resource scope, platform
/// target, and publication identity. Adapters use it only to preserve author intent and report
/// structured startup failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowKey(&'static str);

impl WindowKey {
    pub const fn new(key: &'static str) -> Self {
        Self(key)
    }

    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// Bounded startup context used only while the application root factory runs.
///
/// It cannot allocate Entities, install Extensions, acquire a Controller, or expose host/runtime
/// identities. Every accepted root remains an unowned concrete `V: View` until lifecycle intake.
pub struct StartupCx<'a> {
    _exclusive: PhantomData<&'a mut ()>,
}

impl StartupCx<'_> {
    /// Describe one stateful initial Window without allocating its root Entity.
    pub fn window<V>(&mut self, key: WindowKey, root: V) -> Window<V>
    where
        V: View,
    {
        Window {
            key,
            title: key.as_str().to_owned(),
            root,
            startup_owner: None,
            resources: LifecycleInitialWindowResources::default(),
        }
    }

    /// Describe one stateful initial Window owned by an Extension's exact active session.
    ///
    /// The code-free owner token does not expose runtime or Extension-controller authority. The
    /// lifecycle validates it before creating a target, scope, Resource, or root Entity.
    pub fn extension_window<V>(
        &mut self,
        owner: StartupWindowOwner,
        key: WindowKey,
        root: V,
    ) -> Window<V>
    where
        V: View,
    {
        Window {
            key,
            title: key.as_str().to_owned(),
            root,
            startup_owner: Some(owner),
            resources: LifecycleInitialWindowResources::default(),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn new() -> Self {
        Self {
            _exclusive: PhantomData,
        }
    }
}

/// One unowned stateful initial Window.
///
/// The root remains its concrete `V` until the shared lifecycle allocates `Entity<V>` and the UI
/// owner lowers that exact typed Entity into the first publication.
#[must_use = "a Window specification must be returned from the application root factory"]
#[allow(dead_code)]
pub struct Window<V: View> {
    key: WindowKey,
    title: String,
    root: V,
    startup_owner: Option<StartupWindowOwner>,
    resources: LifecycleInitialWindowResources,
}

impl<V: View> Window<V> {
    /// Set the initial human-readable title without changing the stable Window key.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Provide one Runtime-owned Resource at this exact initial Window scope.
    ///
    /// The value remains part of the move-only Window specification until the shared lifecycle
    /// accepts the Window. A reversible startup rejection returns it with the Window unchanged.
    pub fn resource<T: 'static>(mut self, resource: Resource<T>, value: T) -> Self {
        self.resources.push(resource, value);
        self
    }

    pub fn key(&self) -> WindowKey {
        self.key
    }

    pub fn title_text(&self) -> &str {
        &self.title
    }

    #[allow(dead_code)]
    pub(crate) fn into_parts(
        self,
    ) -> (
        WindowKey,
        String,
        V,
        Option<StartupWindowOwner>,
        LifecycleInitialWindowResources,
    ) {
        (
            self.key,
            self.title,
            self.root,
            self.startup_owner,
            self.resources,
        )
    }
}

mod initial_windows_sealed {
    pub trait Sealed {}
}

/// Sealed non-empty family returned by an application root factory.
///
/// Ordinary authors use one [`Window`] or a flat tuple containing two through eight heterogeneous
/// Windows. Empty tuples, dynamic vectors, erased Views, and prebuilt root Entities are rejected
/// by the type system.
#[doc(hidden)]
pub trait InitialWindows: initial_windows_sealed::Sealed {
    /// Exact author values that remain available after a committed startup failure.
    ///
    /// This associated type is adapter plumbing, not an additional authoring concept. Each
    /// position is `Some(Window<V>)` only when the lifecycle authenticated complete reclamation of
    /// that uncommitted member.
    #[doc(hidden)]
    type Recovery;
}

impl<V: View> initial_windows_sealed::Sealed for Window<V> {}

impl<V: View> InitialWindows for Window<V> {
    type Recovery = Option<Window<V>>;
}

macro_rules! impl_initial_windows_tuple {
    ($($view:ident),+ $(,)?) => {
        impl<$($view: View),+> initial_windows_sealed::Sealed for ($(Window<$view>,)+) {}

        impl<$($view: View),+> InitialWindows for ($(Window<$view>,)+) {
            type Recovery = ($(Option<Window<$view>>,)+);
        }
    };
}

impl_initial_windows_tuple!(A, B);
impl_initial_windows_tuple!(A, B, C);
impl_initial_windows_tuple!(A, B, C, D);
impl_initial_windows_tuple!(A, B, C, D, E);
impl_initial_windows_tuple!(A, B, C, D, E, F);
impl_initial_windows_tuple!(A, B, C, D, E, F, G);
impl_initial_windows_tuple!(A, B, C, D, E, F, G, H);

/// Adapter-owned coordinates paired with one public Window before lifecycle intake.
#[allow(dead_code)]
#[derive(Clone)]
pub(crate) struct InitialWindowBinding {
    platform_window: AppWindowId,
    scope_key: ScopeKey,
    workspace: Option<ScopeId>,
    bounds: Rect,
}

#[allow(dead_code)]
impl InitialWindowBinding {
    pub(crate) const fn new(
        platform_window: AppWindowId,
        scope_key: ScopeKey,
        workspace: Option<ScopeId>,
        bounds: Rect,
    ) -> Self {
        Self {
            platform_window,
            scope_key,
            workspace,
            bounds,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone)]
pub(crate) struct InitialWindowMetadata {
    key: WindowKey,
    title: String,
    startup_owner: Option<StartupWindowOwner>,
    binding: InitialWindowBinding,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InitialWindowSpecError {
    EmptyKey {
        member: usize,
    },
    DuplicateKey {
        key: WindowKey,
        first_member: usize,
        duplicate_member: usize,
    },
}

#[allow(dead_code)]
pub(crate) trait InitialWindowListAdapter {
    type RuntimeBatch: LifecycleInitialWindowStaticBatch;
    type UiBatch: InitialWindowUiStaticBatch<
            RuntimeBatch = Self::RuntimeBatch,
            Roots = <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
        >;
    type Metadata: Clone;
    type Windows;
    type Recovery;

    const LEN: usize;

    fn collect_keys(&self, keys: &mut Vec<WindowKey>);

    fn into_runtime_batch(
        self,
        next_index: &mut usize,
        bind: &mut dyn FnMut(usize, WindowKey, &str) -> InitialWindowBinding,
    ) -> (Self::RuntimeBatch, Self::Metadata);

    fn into_ui_batch(
        metadata: Self::Metadata,
        roots: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
    ) -> Self::UiBatch;

    fn rebuild(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Values,
    ) -> Self::Windows;

    fn rebuild_recovery(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::RecoveryValues,
    ) -> Self::Recovery;

    fn empty_recovery() -> Self::Recovery;
}

type InitialWindowUiResourceBatchMember<V> = InitialWindowUiBatchMember<
    V,
    LifecycleInitialWindowValue<V>,
    LifecycleInitialWindowResourceRootAdapter<V>,
>;

impl<V: View> InitialWindowListAdapter for Window<V> {
    type RuntimeBatch = LifecycleInitialWindowRequest<
        LifecycleInitialWindowValue<V>,
        LifecycleInitialWindowResourceRootAdapter<V>,
    >;
    type UiBatch = InitialWindowUiResourceBatchMember<V>;
    type Metadata = InitialWindowMetadata;
    type Windows = Window<V>;
    type Recovery = Option<Window<V>>;

    const LEN: usize = 1;

    fn collect_keys(&self, keys: &mut Vec<WindowKey>) {
        keys.push(self.key);
    }

    fn into_runtime_batch(
        self,
        next_index: &mut usize,
        bind: &mut dyn FnMut(usize, WindowKey, &str) -> InitialWindowBinding,
    ) -> (Self::RuntimeBatch, Self::Metadata) {
        let (key, title, root, startup_owner, resources) = self.into_parts();
        let index = *next_index;
        *next_index += 1;
        let binding = bind(index, key, &title);
        let request = LifecycleWindowRequest::new(
            binding.platform_window,
            binding.scope_key,
            title.clone(),
            binding.workspace,
        );
        let value = LifecycleInitialWindowValue::new(root, resources);
        let request = match startup_owner {
            Some(owner) => LifecycleInitialWindowRequest::new_for_extension(request, value, owner),
            None => LifecycleInitialWindowRequest::new(request, value),
        };
        (
            request,
            InitialWindowMetadata {
                key,
                title,
                startup_owner,
                binding,
            },
        )
    }

    fn into_ui_batch(
        metadata: Self::Metadata,
        roots: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
    ) -> Self::UiBatch {
        InitialWindowUiBatchMember::new(
            metadata.binding.platform_window,
            metadata.binding.bounds,
            metadata.key.as_str(),
            roots,
        )
    }

    fn rebuild(metadata: Self::Metadata, value: LifecycleInitialWindowValue<V>) -> Self::Windows {
        let (root, resources) = value.into_parts();
        Window {
            key: metadata.key,
            title: metadata.title,
            root,
            startup_owner: metadata.startup_owner,
            resources,
        }
    }

    fn rebuild_recovery(
        metadata: Self::Metadata,
        value: Option<LifecycleInitialWindowValue<V>>,
    ) -> Self::Recovery {
        value.map(|value| {
            let (root, resources) = value.into_parts();
            Window {
                key: metadata.key,
                title: metadata.title,
                root,
                startup_owner: metadata.startup_owner,
                resources,
            }
        })
    }

    fn empty_recovery() -> Self::Recovery {
        None
    }
}

impl<H, T> InitialWindowListAdapter for (Window<H>, T)
where
    H: View,
    T: InitialWindowListAdapter,
{
    type RuntimeBatch = (
        LifecycleInitialWindowRequest<
            LifecycleInitialWindowValue<H>,
            LifecycleInitialWindowResourceRootAdapter<H>,
        >,
        T::RuntimeBatch,
    );
    type UiBatch = (InitialWindowUiResourceBatchMember<H>, T::UiBatch);
    type Metadata = (InitialWindowMetadata, T::Metadata);
    type Windows = (Window<H>, T::Windows);
    type Recovery = (Option<Window<H>>, T::Recovery);

    const LEN: usize = 1 + T::LEN;

    fn collect_keys(&self, keys: &mut Vec<WindowKey>) {
        self.0.collect_keys(keys);
        self.1.collect_keys(keys);
    }

    fn into_runtime_batch(
        self,
        next_index: &mut usize,
        bind: &mut dyn FnMut(usize, WindowKey, &str) -> InitialWindowBinding,
    ) -> (Self::RuntimeBatch, Self::Metadata) {
        let (head, tail) = self;
        let (head, head_metadata) =
            InitialWindowListAdapter::into_runtime_batch(head, next_index, bind);
        let (tail, tail_metadata) = tail.into_runtime_batch(next_index, bind);
        ((head, tail), (head_metadata, tail_metadata))
    }

    fn into_ui_batch(
        metadata: Self::Metadata,
        roots: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
    ) -> Self::UiBatch {
        let (head_metadata, tail_metadata) = metadata;
        let (head_root, tail_roots) = roots;
        (
            <Window<H> as InitialWindowListAdapter>::into_ui_batch(head_metadata, head_root),
            T::into_ui_batch(tail_metadata, tail_roots),
        )
    }

    fn rebuild(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Values,
    ) -> Self::Windows {
        let (head_metadata, tail_metadata) = metadata;
        let (head_value, tail_values) = values;
        (
            <Window<H> as InitialWindowListAdapter>::rebuild(head_metadata, head_value),
            T::rebuild(tail_metadata, tail_values),
        )
    }

    fn rebuild_recovery(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::RecoveryValues,
    ) -> Self::Recovery {
        let (head_metadata, tail_metadata) = metadata;
        let (head_value, tail_values) = values;
        (
            <Window<H> as InitialWindowListAdapter>::rebuild_recovery(head_metadata, head_value),
            T::rebuild_recovery(tail_metadata, tail_values),
        )
    }

    fn empty_recovery() -> Self::Recovery {
        (None, T::empty_recovery())
    }
}

/// Private adapter from conventional facade tuples to the runtime/UI recursive static family.
///
/// Test, native, and web owners use this same conversion. It is intentionally not part of the
/// ordinary author interface.
#[allow(dead_code)]
pub(crate) trait InitialWindowsAdapter {
    type RuntimeBatch: LifecycleInitialWindowStaticBatch;
    type UiBatch: InitialWindowUiStaticBatch<
            RuntimeBatch = Self::RuntimeBatch,
            Roots = <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
        >;
    type Metadata: Clone;
    type Windows;
    type Recovery;

    const LEN: usize;

    fn validate(&self) -> Result<Vec<WindowKey>, InitialWindowSpecError>;

    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    fn titles(&self) -> Vec<&str>;

    fn into_runtime_batch(
        self,
        bind: &mut dyn FnMut(usize, WindowKey, &str) -> InitialWindowBinding,
    ) -> (Self::RuntimeBatch, Self::Metadata);

    fn into_ui_batch(
        metadata: Self::Metadata,
        roots: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
    ) -> Self::UiBatch;

    fn publish_ui_batch(
        store: &mut LifecycleWindowUiStore,
        authorization: LifecycleInitialWindowBatchPublishAuthorization<'_>,
        members: Self::UiBatch,
        error: LifecyclePortError,
        capture_test_ids: bool,
    ) -> (
        LifecycleInitialWindowStaticPublishOutcome<Self::RuntimeBatch>,
        Option<Vec<(AppWindowId, Vec<Arc<str>>)>>,
    );

    fn rebuild(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Values,
    ) -> Self::Windows;

    fn rebuild_recovery(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::RecoveryValues,
    ) -> Self::Recovery;

    fn empty_recovery() -> Self::Recovery;
}

impl<V: View> InitialWindowsAdapter for Window<V> {
    type RuntimeBatch = <Self as InitialWindowListAdapter>::RuntimeBatch;
    type UiBatch = <Self as InitialWindowListAdapter>::UiBatch;
    type Metadata = <Self as InitialWindowListAdapter>::Metadata;
    type Windows = <Self as InitialWindowListAdapter>::Windows;
    type Recovery = <Self as InitialWindowListAdapter>::Recovery;

    const LEN: usize = <Self as InitialWindowListAdapter>::LEN;

    fn validate(&self) -> Result<Vec<WindowKey>, InitialWindowSpecError> {
        let mut keys = Vec::with_capacity(<Self as InitialWindowsAdapter>::LEN);
        self.collect_keys(&mut keys);
        validate_initial_window_keys(keys)
    }

    #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
    fn titles(&self) -> Vec<&str> {
        vec![self.title_text()]
    }

    fn into_runtime_batch(
        self,
        bind: &mut dyn FnMut(usize, WindowKey, &str) -> InitialWindowBinding,
    ) -> (Self::RuntimeBatch, Self::Metadata) {
        InitialWindowListAdapter::into_runtime_batch(self, &mut 0, bind)
    }

    fn into_ui_batch(
        metadata: Self::Metadata,
        roots: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
    ) -> Self::UiBatch {
        <Self as InitialWindowListAdapter>::into_ui_batch(metadata, roots)
    }

    fn publish_ui_batch(
        store: &mut LifecycleWindowUiStore,
        authorization: LifecycleInitialWindowBatchPublishAuthorization<'_>,
        members: Self::UiBatch,
        error: LifecyclePortError,
        capture_test_ids: bool,
    ) -> (
        LifecycleInitialWindowStaticPublishOutcome<Self::RuntimeBatch>,
        Option<Vec<(AppWindowId, Vec<Arc<str>>)>>,
    ) {
        let mut published =
            store.publish_initial_window_static_batch(authorization, members, capture_test_ids);
        let test_ids = published.take_published_test_ids();
        (published.into_lifecycle_outcome(|_| error), test_ids)
    }

    fn rebuild(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Values,
    ) -> Self::Windows {
        <Self as InitialWindowListAdapter>::rebuild(metadata, values)
    }

    fn rebuild_recovery(
        metadata: Self::Metadata,
        values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::RecoveryValues,
    ) -> Self::Recovery {
        <Self as InitialWindowListAdapter>::rebuild_recovery(metadata, values)
    }

    fn empty_recovery() -> Self::Recovery {
        <Self as InitialWindowListAdapter>::empty_recovery()
    }
}

macro_rules! right_nested_type {
    ($single:ty) => {
        $single
    };
    ($head:ty, $($tail:ty),+ $(,)?) => {
        ($head, right_nested_type!($($tail),+))
    };
}

macro_rules! right_nested_value {
    ($single:expr) => {
        $single
    };
    ($head:expr, $($tail:expr),+ $(,)?) => {
        ($head, right_nested_value!($($tail),+))
    };
}

macro_rules! impl_initial_windows_adapter {
    ($($view:ident : $value:ident),+ $(,)?) => {
        impl<$($view: View),+> InitialWindowsAdapter for ($(Window<$view>,)+) {
            type RuntimeBatch = <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::RuntimeBatch;
            type UiBatch = <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::UiBatch;
            type Metadata = <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::Metadata;
            type Windows = ($(Window<$view>,)+);
            type Recovery = ($(Option<Window<$view>>,)+);

            const LEN: usize = <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::LEN;

            fn validate(&self) -> Result<Vec<WindowKey>, InitialWindowSpecError> {
                let ($($value,)+) = self;
                let mut keys = Vec::with_capacity(<Self as InitialWindowsAdapter>::LEN);
                $(keys.push($value.key());)+
                validate_initial_window_keys(keys)
            }

            #[cfg(all(feature = "desktop", not(target_arch = "wasm32")))]
            fn titles(&self) -> Vec<&str> {
                let ($($value,)+) = self;
                vec![$($value.title_text(),)+]
            }

            fn into_runtime_batch(
                self,
                bind: &mut dyn FnMut(usize, WindowKey, &str) -> InitialWindowBinding,
            ) -> (Self::RuntimeBatch, Self::Metadata) {
                let ($($value,)+) = self;
                InitialWindowListAdapter::into_runtime_batch(
                    right_nested_value!($($value),+),
                    &mut 0,
                    bind,
                )
            }

            fn into_ui_batch(
                metadata: Self::Metadata,
                roots: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Roots,
            ) -> Self::UiBatch {
                <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::into_ui_batch(
                    metadata,
                    roots,
                )
            }

            fn publish_ui_batch(
                store: &mut LifecycleWindowUiStore,
                authorization: LifecycleInitialWindowBatchPublishAuthorization<'_>,
                members: Self::UiBatch,
                error: LifecyclePortError,
                capture_test_ids: bool,
            ) -> (
                LifecycleInitialWindowStaticPublishOutcome<Self::RuntimeBatch>,
                Option<Vec<(AppWindowId, Vec<Arc<str>>)>>,
            ) {
                let mut published = store.publish_initial_window_static_batch(authorization, members, capture_test_ids);
                let test_ids = published.take_published_test_ids();
                (published.into_lifecycle_outcome(|_| error), test_ids)
            }

            fn rebuild(
                metadata: Self::Metadata,
                values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::Values,
            ) -> Self::Windows {
                let nested = <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::rebuild(
                    metadata,
                    values,
                );
                let right_nested_pattern!($($value),+) = nested;
                ($($value,)+)
            }

            fn rebuild_recovery(
                metadata: Self::Metadata,
                values: <Self::RuntimeBatch as LifecycleInitialWindowStaticBatch>::RecoveryValues,
            ) -> Self::Recovery {
                let nested = <right_nested_type!($(Window<$view>),+) as InitialWindowListAdapter>::rebuild_recovery(
                    metadata,
                    values,
                );
                let right_nested_pattern!($($value),+) = nested;
                ($($value,)+)
            }

            fn empty_recovery() -> Self::Recovery {
                ($(None::<Window<$view>>,)+)
            }
        }
    };
}

macro_rules! right_nested_pattern {
    ($single:pat) => {
        $single
    };
    ($head:pat, $($tail:pat),+ $(,)?) => {
        ($head, right_nested_pattern!($($tail),+))
    };
}

fn validate_initial_window_keys(
    keys: Vec<WindowKey>,
) -> Result<Vec<WindowKey>, InitialWindowSpecError> {
    for (member, key) in keys.iter().copied().enumerate() {
        if key.as_str().is_empty() {
            return Err(InitialWindowSpecError::EmptyKey { member });
        }
        if let Some(first_member) = keys[..member]
            .iter()
            .position(|candidate| *candidate == key)
        {
            return Err(InitialWindowSpecError::DuplicateKey {
                key,
                first_member,
                duplicate_member: member,
            });
        }
    }
    Ok(keys)
}

impl_initial_windows_adapter!(A: a, B: b);
impl_initial_windows_adapter!(A: a, B: b, C: c);
impl_initial_windows_adapter!(A: a, B: b, C: c, D: d);
impl_initial_windows_adapter!(A: a, B: b, C: c, D: d, E: e);
impl_initial_windows_adapter!(A: a, B: b, C: c, D: d, E: e, F: f);
impl_initial_windows_adapter!(A: a, B: b, C: c, D: d, E: e, F: f, G: g);
impl_initial_windows_adapter!(A: a, B: b, C: c, D: d, E: e, F: f, G: g, H: h);

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use fret_core::{AppWindowId, Point, Px, Rect, Size};
    use fret_runtime::Application;
    use fret_runtime::extension::UninstallOutcome;
    use fret_runtime::lifecycle::{
        ApplicationLifecycleBootstrap, ApplicationLifecyclePort, LifecycleFinalExitOutcome,
        LifecycleInitialWindowStaticOpenOutcome, LifecyclePortError, LifecycleWindowId,
        LifecycleWindowPublication, LifecycleWindowRetirement, LifecycleWindowRetirementToken,
    };
    use fret_runtime::resource::{ResourceId, ResourceScopes, ScopeKey};
    use fret_runtime::window_publication::WindowUiAuthority;
    use fret_runtime::{ExtensionId, ExtensionVersion};
    use fret_ui::publication::{LifecycleWindowUiStore, PreparedLifecycleWindowUiRetirement};
    use slotmap::KeyData;

    use super::{
        InitialWindowBinding, InitialWindows, InitialWindowsAdapter, Spec, StartupCx, Window,
        WindowKey, new,
    };
    use crate::authoring::AuthoringError;
    use crate::testing::{TestApp, TestExit, TestExitOutcome, TestStartError, TestStartFailure};
    use crate::{Extension, IntoElement, Resource, View, ViewCx};

    const INITIAL_WINDOW_RESOURCE: Resource<InitialWindowResourceValue> = Resource::transient(
        ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_2001),
        "initial-window-resource",
        ResourceScopes::WINDOW,
    );

    struct InitialWindowResourceValue {
        value: u64,
        drops: Rc<Cell<usize>>,
    }

    impl Drop for InitialWindowResourceValue {
        fn drop(&mut self) {
            self.drops.set(self.drops.get().saturating_add(1));
        }
    }

    struct InitialWindowResourceView {
        reads: Rc<RefCell<Vec<u64>>>,
        reject_once: Rc<Cell<bool>>,
    }

    impl View for InitialWindowResourceView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let value = cx.read_resource(INITIAL_WINDOW_RESOURCE, |value| value.value)?;
            self.reads.borrow_mut().push(value);
            if self.reject_once.replace(false) {
                Err(AuthoringError::MissingElementOutput {
                    element: fret_ui::GlobalElementId(0x8a11_2001),
                })
            } else {
                Ok("initial Window Resource")
            }
        }
    }

    fn assert_test_exit(mut exit: TestExit) {
        for _ in 0..32 {
            match exit.poll() {
                TestExitOutcome::Pending { .. } => {}
                TestExitOutcome::Exited => return,
                outcome => panic!("the test lifecycle must exit cleanly: {outcome:?}"),
            }
        }
        panic!("the test lifecycle did not reach final exit");
    }

    struct FirstView;

    impl View for FirstView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            "first"
        }
    }

    struct SecondView;

    impl View for SecondView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            "second"
        }
    }

    fn assert_initial_windows<T: InitialWindows>() {}

    struct TestTarget {
        platform_window: AppWindowId,
    }

    struct TestRetirement {
        token: u64,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
        prepared: PreparedLifecycleWindowUiRetirement,
    }

    struct TestPort {
        ui: LifecycleWindowUiStore,
        prepared_targets: Rc<Cell<usize>>,
        retirement: Option<TestRetirement>,
    }

    impl TestPort {
        fn new(prepared_targets: &Rc<Cell<usize>>) -> Self {
            Self {
                ui: LifecycleWindowUiStore::new(),
                prepared_targets: Rc::clone(prepared_targets),
                retirement: None,
            }
        }
    }

    impl ApplicationLifecyclePort for TestPort {
        type WindowTarget = TestTarget;

        fn check_initial_window_target(
            &mut self,
            _target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            Ok(())
        }

        fn prepare_window_target(
            &mut self,
            platform_window: AppWindowId,
        ) -> Result<Self::WindowTarget, LifecyclePortError> {
            self.prepared_targets
                .set(self.prepared_targets.get().saturating_add(1));
            Ok(TestTarget { platform_window })
        }

        fn release_window_target(
            &mut self,
            _target: &mut Self::WindowTarget,
        ) -> Result<(), LifecyclePortError> {
            Ok(())
        }

        fn begin_window_retirement(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> Result<(), LifecyclePortError> {
            if target.platform_window != window.platform_window() || self.retirement.is_some() {
                return Err(LifecyclePortError::new(0x8a01));
            }
            let LifecycleWindowPublication::Known(publication_id) = publication else {
                return Err(LifecyclePortError::new(0x8a02));
            };
            let prepared = self
                .ui
                .prepare_window_retirement(
                    app,
                    authority,
                    window.platform_window(),
                    window.scope(),
                    publication_id,
                )
                .map_err(|_| LifecyclePortError::new(0x8a03))?;
            self.retirement = Some(TestRetirement {
                token: retirement.raw(),
                window,
                publication,
                prepared,
            });
            Ok(())
        }

        fn poll_window_retirement(
            &mut self,
            app: &mut Application,
            authority: &WindowUiAuthority,
            target: &mut Self::WindowTarget,
            retirement: &LifecycleWindowRetirementToken,
            window: LifecycleWindowId,
            publication: LifecycleWindowPublication,
        ) -> LifecycleWindowRetirement<LifecyclePortError> {
            if target.platform_window != window.platform_window() {
                return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                    0x8a04,
                ));
            }
            let Some(mut active) = self.retirement.take() else {
                return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                    0x8a05,
                ));
            };
            if active.token != retirement.raw()
                || active.window != window
                || active.publication != publication
            {
                return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(
                    0x8a06,
                ));
            }
            match self.ui.poll_window_retirement(
                app,
                &mut crate::testing::TestUiServices,
                authority,
                &mut active.prepared,
            ) {
                Ok(None) => {
                    self.retirement = Some(active);
                    LifecycleWindowRetirement::Pending
                }
                Ok(Some(status)) => LifecycleWindowRetirement::Retired {
                    recovery_required: status.recovery_required(),
                },
                Err(_) => {
                    LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(0x8a07))
                }
            }
        }
    }

    impl Drop for TestPort {
        fn drop(&mut self) {
            assert!(self.ui.is_empty());
            assert!(self.retirement.is_none());
        }
    }

    #[test]
    fn root_factory_builds_a_conventional_heterogeneous_tuple_once() {
        let spec: Spec<_> = new(|cx| {
            (
                cx.window(WindowKey::new("main"), FirstView).title("Fret"),
                cx.window(WindowKey::new("logs"), SecondView),
            )
        });
        let (_resources, extensions, factory) = spec.into_parts();
        assert!(extensions.is_empty());

        let mut cx = StartupCx::new();
        let (first, second): (Window<FirstView>, Window<SecondView>) = factory(&mut cx);
        assert_eq!(first.key(), WindowKey::new("main"));
        assert_eq!(first.title_text(), "Fret");
        assert_eq!(second.key(), WindowKey::new("logs"));
        assert_eq!(second.title_text(), "logs");
        assert_initial_windows::<(Window<FirstView>, Window<SecondView>)>();
    }

    #[test]
    fn initial_window_resources_survive_clean_batch_rejection_and_commit_at_exact_scopes() {
        let first_reads = Rc::new(RefCell::new(Vec::new()));
        let second_reads = Rc::new(RefCell::new(Vec::new()));
        let first_reject = Rc::new(Cell::new(false));
        let second_reject = Rc::new(Cell::new(true));
        let drops = Rc::new(Cell::new(0));

        let spec = new({
            let first_reads = Rc::clone(&first_reads);
            let second_reads = Rc::clone(&second_reads);
            let first_reject = Rc::clone(&first_reject);
            let second_reject = Rc::clone(&second_reject);
            let drops = Rc::clone(&drops);
            move |cx| {
                (
                    cx.window(
                        WindowKey::new("first"),
                        InitialWindowResourceView {
                            reads: first_reads,
                            reject_once: first_reject,
                        },
                    )
                    .resource(
                        INITIAL_WINDOW_RESOURCE,
                        InitialWindowResourceValue {
                            value: 11,
                            drops: Rc::clone(&drops),
                        },
                    ),
                    cx.window(
                        WindowKey::new("second"),
                        InitialWindowResourceView {
                            reads: second_reads,
                            reject_once: second_reject,
                        },
                    )
                    .resource(
                        INITIAL_WINDOW_RESOURCE,
                        InitialWindowResourceValue { value: 22, drops },
                    ),
                )
            }
        });

        let windows = match TestApp::start(spec) {
            Err(TestStartFailure::RejectedWindows {
                windows,
                error: TestStartError::WindowRejected { .. },
                exit,
            }) => {
                assert_test_exit(*exit);
                windows
            }
            Ok(app) => {
                assert_test_exit(app.begin_final_exit());
                panic!("the second Window must reject the first publication attempt")
            }
            Err(failure) => panic!("the startup rejection must be clean: {failure:?}"),
        };

        assert_eq!(&*first_reads.borrow(), &[11]);
        assert_eq!(&*second_reads.borrow(), &[22]);
        assert_eq!(drops.get(), 0);

        let app = match TestApp::start(new(move |_| windows)) {
            Ok(app) => app,
            Err(failure) => panic!("the returned Window values must retry unchanged: {failure:?}"),
        };
        assert_eq!(&*first_reads.borrow(), &[11, 11]);
        assert_eq!(&*second_reads.borrow(), &[22, 22]);
        assert_eq!(drops.get(), 0);

        assert_test_exit(app.begin_final_exit());
        assert_eq!(drops.get(), 2);
    }

    #[test]
    fn application_spec_drives_one_lifecycle_and_its_extension_controller() {
        const EXTENSION: ExtensionId =
            ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_1001);

        let factory_calls = Rc::new(Cell::new(0_usize));
        let first_renders = Rc::new(Cell::new(0_usize));
        let second_renders = Rc::new(Cell::new(0_usize));
        let prepared_targets = Rc::new(Cell::new(0_usize));
        let mut builder = Extension::builder(
            EXTENSION,
            "application-spec-extension",
            ExtensionVersion::new(1, 0, 0),
        )
        .expect("the application-spec test uses a valid Extension identity");
        let extension = builder
            .finish()
            .expect("an empty managed Extension has no unbound activation slots");

        struct FirstCountingView(Rc<Cell<usize>>);

        impl View for FirstCountingView {
            fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
                self.0.set(self.0.get().saturating_add(1));
                "main"
            }
        }

        struct SecondCountingView(Rc<Cell<usize>>);

        impl View for SecondCountingView {
            fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
                self.0.set(self.0.get().saturating_add(1));
                "logs"
            }
        }

        let spec = new({
            let factory_calls = Rc::clone(&factory_calls);
            let first_renders = Rc::clone(&first_renders);
            let second_renders = Rc::clone(&second_renders);
            move |cx| {
                factory_calls.set(factory_calls.get().saturating_add(1));
                (
                    cx.window(WindowKey::new("main"), FirstCountingView(first_renders))
                        .title("Fret"),
                    cx.window(WindowKey::new("logs"), SecondCountingView(second_renders)),
                )
            }
        })
        .extension(extension);

        let (_resources, extensions, factory) = spec.into_parts();
        let mut bootstrap = ApplicationLifecycleBootstrap::new(TestPort::new(&prepared_targets));
        assert!(matches!(
            bootstrap.install_extensions(extensions),
            fret_runtime::lifecycle::LifecycleExtensionBatchInstallOutcome::Installed { .. }
        ));
        assert_eq!(factory_calls.get(), 0);

        let mut lifecycle = bootstrap.attach_ui().unwrap_or_else(|failure| {
            panic!("UI authority acquisition failed: {}", failure.error())
        });
        let mut startup = StartupCx::new();
        let windows = factory(&mut startup);
        assert_eq!(factory_calls.get(), 1);

        type Windows = (Window<FirstCountingView>, Window<SecondCountingView>);
        type RuntimeBatch = <Windows as InitialWindowsAdapter>::RuntimeBatch;
        let bounds = Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(960.0), Px(640.0)),
        );
        let (requests, metadata) = <Windows as InitialWindowsAdapter>::into_runtime_batch(
            windows,
            &mut |index, key, _| {
                let raw = u64::try_from(index)
                    .expect("a test Window index fits u64")
                    .saturating_add(1);
                assert_eq!(key.as_str(), if index == 0 { "main" } else { "logs" });
                InitialWindowBinding::new(
                    AppWindowId::from(KeyData::from_ffi(raw)),
                    ScopeKey::from_u128(u128::from(raw)),
                    None,
                    bounds,
                )
            },
        );
        let opened = lifecycle.open_initial_window_static_batch(requests, |cx| {
            let roots = cx
                .take_static_roots::<RuntimeBatch>()
                .expect("the exact static root family transfers once");
            let members = <Windows as InitialWindowsAdapter>::into_ui_batch(metadata, roots);
            let (port, authorization) = cx
                .take_port_and_ui_authorization()
                .expect("one lifecycle authorization covers the complete tuple");
            port.ui
                .publish_initial_window_static_batch(authorization, members, false)
                .into_lifecycle_outcome(|_| LifecyclePortError::new(0x8a08))
        });
        assert!(matches!(
            opened,
            LifecycleInitialWindowStaticOpenOutcome::Committed { ref windows }
                if windows.len() == 2
        ));
        assert_eq!(prepared_targets.get(), 2);
        assert_eq!(first_renders.get(), 1);
        assert_eq!(second_renders.get(), 1);

        match lifecycle.extension_controller().uninstall(EXTENSION) {
            UninstallOutcome::Committed(change) => assert_eq!(change.extension(), EXTENSION),
            outcome => panic!("the installed Extension must uninstall cleanly: {outcome:?}"),
        }

        let mut exit = lifecycle.begin_final_exit();
        for _ in 0..16 {
            match exit.poll() {
                LifecycleFinalExitOutcome::Pending { .. } => {}
                LifecycleFinalExitOutcome::Exited => return,
                LifecycleFinalExitOutcome::ExitedWithFailure { first_failure, .. }
                | LifecycleFinalExitOutcome::RetainedAtProcessBoundary { first_failure, .. } => {
                    panic!("the application-spec lifecycle failed to exit: {first_failure:?}")
                }
            }
        }
        panic!("the application-spec lifecycle did not reach final exit");
    }

    #[test]
    fn extension_owned_startup_window_blocks_in_process_uninstall_until_recovery() {
        const EXTENSION: ExtensionId =
            ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_1002);

        struct ExtensionRootView(Rc<Cell<usize>>);

        impl View for ExtensionRootView {
            fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
                self.0.set(self.0.get().saturating_add(1));
                "extension root"
            }
        }

        let mut builder = Extension::builder(
            EXTENSION,
            "extension-startup-window",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let extension = builder.finish().unwrap();
        let startup_owner = extension.startup_window_owner();
        let renders = Rc::new(Cell::new(0));
        let spec = new({
            let renders = Rc::clone(&renders);
            move |cx| {
                cx.extension_window(
                    startup_owner,
                    WindowKey::new("extension"),
                    ExtensionRootView(renders),
                )
            }
        })
        .extension(extension);
        let mut app = TestApp::start(spec).unwrap_or_else(|failure| {
            panic!("the Extension startup Window must open: {failure:?}")
        });

        assert_eq!(renders.get(), 1);
        match app.extensions().uninstall(EXTENSION) {
            UninstallOutcome::RecoveryRequired(recovery) => {
                assert_eq!(recovery.extension(), EXTENSION);
            }
            outcome => {
                panic!("the retained Extension Window must require recovery: {outcome:?}")
            }
        }

        let mut exit = app.begin_final_exit();
        for _ in 0..32 {
            match exit.poll() {
                TestExitOutcome::Pending { .. } => {}
                TestExitOutcome::ExitedWithFailure { .. } => return,
                outcome => panic!("the recovery lifecycle must exit with failure: {outcome:?}"),
            }
        }
        panic!("the recovery lifecycle did not reach final exit");
    }

    #[test]
    fn missing_extension_startup_window_returns_the_exact_public_window_value() {
        const EXTENSION: ExtensionId =
            ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_1003);

        struct UninstalledExtensionRoot(Rc<Cell<usize>>);

        impl Drop for UninstalledExtensionRoot {
            fn drop(&mut self) {
                self.0.set(self.0.get().saturating_add(1));
            }
        }

        impl View for UninstalledExtensionRoot {
            fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
                "uninstalled extension root"
            }
        }

        let mut builder = Extension::builder(
            EXTENSION,
            "uninstalled-extension-startup-window",
            ExtensionVersion::new(1, 0, 0),
        )
        .unwrap();
        let extension = builder.finish().unwrap();
        let startup_owner = extension.startup_window_owner();
        let drops = Rc::new(Cell::new(0));
        let spec = new({
            let drops = Rc::clone(&drops);
            move |cx| {
                cx.extension_window(
                    startup_owner,
                    WindowKey::new("missing-extension"),
                    UninstalledExtensionRoot(drops),
                )
                .title("Missing Extension")
            }
        });

        let window = match TestApp::start(spec) {
            Err(TestStartFailure::RejectedWindows {
                windows,
                error: TestStartError::WindowRejected { member: Some(0) },
                exit,
            }) => {
                assert_test_exit(*exit);
                windows
            }
            Ok(app) => {
                assert_test_exit(app.begin_final_exit());
                panic!("an uninstalled Extension owner must reject before publication")
            }
            Err(failure) => panic!("the missing Extension rejection must be clean: {failure:?}"),
        };

        assert_eq!(window.key(), WindowKey::new("missing-extension"));
        assert_eq!(window.title_text(), "Missing Extension");
        assert_eq!(drops.get(), 0);
        drop(window);
        assert_eq!(drops.get(), 1);
    }
}
