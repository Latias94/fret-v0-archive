use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::panic::Location;
use std::sync::Arc;

use fret_core::AppWindowId;
use fret_runtime::entity::{Entity, EntityError, EntityId};
use fret_runtime::resource::ResourceError;
use fret_runtime::subscription::SubscriptionError;
use fret_runtime::task::TaskError;
use fret_runtime::window_publication::{
    PendingWindowHandler, PendingWindowSubscription, SealedViewRenderAttempt, ViewPlacementId,
    WindowPublicationDraft, WindowPublicationError, WindowPublicationId,
};

use crate::element::{
    AnyElement, ElementKind, ImageProps, ManagedSurfaceProps, ScrollContentTransformProps,
    ScrollProps, SelectableTextProps, StyledTextProps, SvgIconProps, SvgImageProps, TextProps,
    ViewportSurfaceProps,
};
use crate::elements::{ElementContext, GlobalElementId};
use crate::interaction_snapshot::InteractionTargetCatalog;
use crate::view::{View, ViewCx, ViewRenderCore};

mod activation;
mod handler;
mod pressable;

pub use activation::{ActionFailure, ActivateOutcome};
pub use handler::Listener;
pub(crate) use handler::{
    ACTIVATE_HANDLER_KIND, StatelessActionInvocation, UiHandlerAdvertisement, UiHandlerBinding,
    UiHandlerKind,
};
pub use pressable::{Pressable, pressable};

/// Failure while building or resolving one detached Window UI publication.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuthoringError {
    #[error(transparent)]
    WindowPublication(#[from] WindowPublicationError),
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error("Resource reads from a stateless component require an enclosing View")]
    ComponentOutsideView,
    #[error("element occurrence {element:?} emitted no root; use Fragment for an empty result")]
    MissingElementOutput { element: GlobalElementId },
    #[error("element occurrence {element:?} emitted multiple roots without an explicit Fragment")]
    MultipleElementOutput { element: GlobalElementId },
    #[error("element occurrence {element:?} contains more than one Entity-backed View")]
    DuplicateViewOccurrence { element: GlobalElementId },
    #[error("element identity {element:?} occurs more than once in one Window publication")]
    DuplicateElementId { element: GlobalElementId },
    #[error("runtime publication {publication:?} has no matching UI product")]
    MissingWindowPublication { publication: WindowPublicationId },
    #[error("unable to reserve storage for another Window UI publication")]
    PublicationCapacity,
    #[error("this Window UI runtime has already shut down")]
    UiRuntimeShutdown,
    #[error("a View listener can only bind while lowering its enclosing View output")]
    ListenerOutsideView,
    #[error("a View listener was bound outside the render attempt that created it")]
    ListenerAttemptMismatch,
    #[error("element occurrence {element:?} binds the same handler kind more than once")]
    DuplicateHandlerBinding { element: GlobalElementId },
    #[error("unable to address another handler in this Window UI publication")]
    HandlerBindingCapacity,
    #[error("runtime handler bindings do not match the lowered UI advertisements")]
    HandlerBindingMismatch,
    #[error(
        "activation failed in Window {window:?}, publication {publication:?}, target {target:?}: {failure}"
    )]
    ActionFailed {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        failure: ActionFailure,
    },
    #[error(
        "activation encountered a recovery-grade Entity failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionEntityRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: EntityError,
    },
    #[error(
        "activation encountered a recovery-grade Resource failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionResourceRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: ResourceError,
    },
    #[error(
        "activation encountered a recovery-grade Task failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionTaskRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: TaskError,
    },
    #[error(
        "activation encountered a recovery-grade Subscription failure in Window {window:?}, publication {publication:?}, target {target:?}: {error}"
    )]
    ActionSubscriptionRuntimeRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
        error: SubscriptionError,
    },
    #[error(
        "activation request draining failed in Window {window:?}, publication {publication:?}, target {target:?}; supervised restart is required"
    )]
    ActionRequestDrainRestartRequired {
        window: AppWindowId,
        publication: WindowPublicationId,
        target: GlobalElementId,
    },
    #[error(
        "Window UI publication {publication:?} committed, but Window Subscription activation requires a supervised restart"
    )]
    WindowSubscriptionActivationRestartRequired { publication: WindowPublicationId },
    #[error(
        "Window UI publication {publication:?} committed, but retired publication {retired:?} failed cleanup and requires a supervised restart"
    )]
    WindowPublicationRetirementRestartRequired {
        publication: WindowPublicationId,
        retired: WindowPublicationId,
    },
}

impl AuthoringError {
    pub(crate) const fn preserves_committed_restart_outcome(&self) -> bool {
        matches!(
            self,
            Self::WindowSubscriptionActivationRestartRequired { .. }
                | Self::WindowPublicationRetirementRestartRequired { .. }
                | Self::ActionRequestDrainRestartRequired { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ViewPlacementBinding {
    pub(crate) entity: EntityId,
    pub(crate) placement: ViewPlacementId,
}

impl ViewPlacementBinding {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            entity: _,
            placement: _,
        } = self;
        true
    }
}

pub(crate) struct WindowLoweringProduct {
    pub(crate) elements: Vec<AnyElement>,
    pub(crate) placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    pub(crate) interaction_targets: InteractionTargetCatalog,
    pub(crate) attempts: Vec<SealedViewRenderAttempt>,
    pub(crate) pending_handlers: Vec<PendingWindowHandler>,
    pub(crate) pending_subscriptions: Vec<PendingWindowSubscription>,
    pub(crate) handler_advertisements: Vec<UiHandlerAdvertisement>,
}

struct ViewBuildState<'draft> {
    draft: &'draft WindowPublicationDraft,
    current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
    candidate_placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    attempts: Vec<SealedViewRenderAttempt>,
    active_cores: Vec<ViewRenderCore>,
    pending_handlers: Vec<PendingWindowHandler>,
    pending_subscriptions: Vec<PendingWindowSubscription>,
    handler_advertisements: Vec<UiHandlerAdvertisement>,
    handler_keys: HashSet<(GlobalElementId, UiHandlerKind)>,
    error: Option<AuthoringError>,
}

impl<'draft> ViewBuildState<'draft> {
    fn new(
        draft: &'draft WindowPublicationDraft,
        current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
    ) -> Self {
        Self {
            draft,
            current_placements,
            candidate_placements: HashMap::new(),
            attempts: Vec::new(),
            active_cores: Vec::new(),
            pending_handlers: Vec::new(),
            pending_subscriptions: Vec::new(),
            handler_advertisements: Vec::new(),
            handler_keys: HashSet::new(),
            error: None,
        }
    }

    fn fail(&mut self, error: AuthoringError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }
}

/// Converts an author-owned value into one typed, frame-local element carrier.
pub trait IntoElement: Sized {
    type Element: Element;

    fn into_element(self) -> Self::Element;
}

/// Advanced frame-local lowering contract.
///
/// Ordinary components implement [`crate::RenderOnce`] instead. Implement this trait only for
/// low-level elements that must participate directly in Fret's lowering phase.
pub trait Element: Sized {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>);
}

/// Hidden frame-local carrier for a fallible render output.
#[doc(hidden)]
pub struct FallibleElement<T>(Result<T, AuthoringError>);

impl<T> IntoElement for Result<T, AuthoringError>
where
    T: IntoElement,
{
    type Element = FallibleElement<T>;

    fn into_element(self) -> Self::Element {
        FallibleElement(self)
    }
}

impl<T> Element for FallibleElement<T>
where
    T: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        match self.0 {
            Ok(value) => cx.lower_forward(value, output),
            Err(error) => cx.fail(error),
        }
    }
}

/// A one-element output sink for advanced frame-local [`Element`] implementations.
///
/// Call [`Self::emit`] exactly once. Multi-root output is reserved for [`Fragment`], which keeps
/// accidental sibling roots from entering a publication through a low-level element.
pub struct ElementOutput<'a> {
    elements: &'a mut Vec<AnyElement>,
    start: usize,
    state: ElementOutputState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ElementOutputState {
    Pending,
    One,
    Fragment,
    Invalid,
}

enum ElementOutputFailure {
    Missing,
    Multiple,
}

impl<'a> ElementOutput<'a> {
    fn new(elements: &'a mut Vec<AnyElement>) -> Self {
        Self {
            start: elements.len(),
            elements,
            state: ElementOutputState::Pending,
        }
    }

    /// Emit the single root produced by this element.
    pub fn emit(&mut self, element: AnyElement) {
        if self.state == ElementOutputState::Pending {
            self.elements.push(element);
            self.state = ElementOutputState::One;
        } else {
            self.state = ElementOutputState::Invalid;
        }
    }

    fn begin_fragment(&mut self) -> Option<&mut Vec<AnyElement>> {
        if self.state == ElementOutputState::Pending {
            self.state = ElementOutputState::Fragment;
            Some(self.elements)
        } else {
            self.state = ElementOutputState::Invalid;
            None
        }
    }

    fn finish(self) -> Result<(), ElementOutputFailure> {
        match self.state {
            ElementOutputState::Pending => Err(ElementOutputFailure::Missing),
            ElementOutputState::Invalid => {
                self.elements.truncate(self.start);
                Err(ElementOutputFailure::Multiple)
            }
            ElementOutputState::One | ElementOutputState::Fragment => Ok(()),
        }
    }
}

/// Advanced access to the current lowering scope.
///
/// This type is deliberately not available through [`crate::ComponentCx`].
pub struct ElementLoweringCx<'cx, 'app, 'draft> {
    elements: &'cx mut ElementContext<'app>,
    build: &'cx mut ViewBuildState<'draft>,
}

impl<'cx, 'app, 'draft> ElementLoweringCx<'cx, 'app, 'draft> {
    fn new(
        elements: &'cx mut ElementContext<'app>,
        build: &'cx mut ViewBuildState<'draft>,
    ) -> Self {
        Self { elements, build }
    }

    pub fn current_id(&self) -> GlobalElementId {
        self.elements.root_id()
    }

    #[cfg(test)]
    pub(crate) fn application_mut_for_test(&mut self) -> &mut fret_runtime::Application {
        self.elements.application_mut()
    }

    pub fn element(&mut self, kind: ElementKind, children: Vec<AnyElement>) -> AnyElement {
        let id = self.current_id();
        self.elements.new_any_element(id, kind, children)
    }

    fn fail(&mut self, error: AuthoringError) {
        self.build.fail(error);
    }

    fn has_failed(&self) -> bool {
        self.build.error.is_some()
    }

    pub(crate) fn bind_activate_listener(
        &mut self,
        listener: Listener<crate::action::ActivateReason, Result<ActivateOutcome, ActionFailure>>,
    ) -> bool {
        self.bind_listener(listener, UiHandlerKind::Activate, |listener| {
            listener.bind_activate()
        })
    }

    fn bind_listener<P: 'static, R: 'static>(
        &mut self,
        listener: Listener<P, R>,
        kind: UiHandlerKind,
        bind: impl FnOnce(Listener<P, R>) -> PendingWindowHandler,
    ) -> bool {
        if let Some(listener_attempt) = listener.attempt_id() {
            let Some(attempt) = self
                .build
                .active_cores
                .last()
                .map(ViewRenderCore::attempt_id)
            else {
                self.build.fail(AuthoringError::ListenerOutsideView);
                return false;
            };
            if listener_attempt != attempt {
                self.build.fail(AuthoringError::ListenerAttemptMismatch);
                return false;
            }
        }
        let element = self.current_id();
        if !self.build.handler_keys.insert((element, kind)) {
            self.build
                .fail(AuthoringError::DuplicateHandlerBinding { element });
            return false;
        }
        if u32::try_from(self.build.pending_handlers.len()).is_err() {
            self.build.fail(AuthoringError::HandlerBindingCapacity);
            return false;
        }
        let site = listener.site_id();
        let pending = bind(listener);
        self.build.pending_handlers.push(pending);
        self.build
            .handler_advertisements
            .push(UiHandlerAdvertisement {
                element,
                kind,
                site,
            });
        true
    }

    pub(crate) fn lower_current<T>(&mut self, value: T, elements: &mut Vec<AnyElement>)
    where
        T: IntoElement,
    {
        if self.build.error.is_some() {
            return;
        }
        let element = self.current_id();
        let mut output = ElementOutput::new(elements);
        value.into_element().lower(self, &mut output);
        let failure = output.finish().err();
        if self.build.error.is_none() {
            match failure {
                Some(ElementOutputFailure::Missing) => {
                    self.build
                        .fail(AuthoringError::MissingElementOutput { element });
                }
                Some(ElementOutputFailure::Multiple) => {
                    self.build
                        .fail(AuthoringError::MultipleElementOutput { element });
                }
                None => {}
            }
        }
    }

    fn lower_forward<T>(&mut self, value: T, output: &mut ElementOutput<'_>)
    where
        T: IntoElement,
    {
        if self.build.error.is_none() {
            value.into_element().lower(self, output);
        }
    }

    fn lower_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        let build = &mut *self.build;
        self.elements.scope_at(callsite, |elements| {
            ElementLoweringCx::new(elements, build).lower_current(value, output);
        });
    }

    fn lower_unkeyed_batch_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        let build = &mut *self.build;
        self.elements.unkeyed_collection_at(callsite, |elements| {
            ElementLoweringCx::new(elements, build).lower_current(value, output);
        });
    }

    fn lower_keyed_at<K, T>(
        &mut self,
        callsite: &'static Location<'static>,
        key: K,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        K: Hash,
        T: IntoElement,
    {
        let build = &mut *self.build;
        self.elements.keyed_at(callsite, key, |elements| {
            ElementLoweringCx::new(elements, build).lower_current(value, output);
        });
    }

    pub(crate) fn lower_render_once<T>(&mut self, component: T, output: &mut ElementOutput<'_>)
    where
        T: crate::RenderOnce,
    {
        if self.build.error.is_some() {
            return;
        }
        let rendered = {
            let draft = self.build.draft;
            let core = self.build.active_cores.last_mut();
            let mut cx = crate::ComponentCx::new(core, draft);
            component.render_once(&mut cx)
        };
        self.lower_forward(rendered, output);
    }

    pub(crate) fn lower_view<V>(&mut self, entity: Entity<V>, output: &mut ElementOutput<'_>)
    where
        V: View,
    {
        if self.build.error.is_some() {
            return;
        }
        if let Err(error) = self.try_lower_view(entity, output) {
            self.build.fail(error);
        }
    }

    fn try_lower_view<V>(
        &mut self,
        entity: Entity<V>,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError>
    where
        V: View,
    {
        let element = self.current_id();
        if self.build.candidate_placements.contains_key(&element) {
            return Err(AuthoringError::DuplicateViewOccurrence { element });
        }

        let entity_id = entity.id();
        let placement = match self.build.current_placements.get(&element).copied() {
            Some(binding) if binding.entity == entity_id => binding.placement,
            _ => self
                .elements
                .application_mut()
                .create_view_placement(self.build.draft, entity_id)?,
        };
        self.build.candidate_placements.insert(
            element,
            ViewPlacementBinding {
                entity: entity_id,
                placement,
            },
        );
        let attempt = self
            .elements
            .application_mut()
            .begin_view_render(self.build.draft, placement)?;
        let mut view_cx = ViewCx::new(attempt);
        let owner_reader = view_cx.owner_reader();
        let view_output = owner_reader.read::<V, _>(|view| view.render(&mut view_cx))?;
        self.build.active_cores.push(view_cx.into_core());

        let build = &mut *self.build;
        self.elements
            .with_interaction_view_placement(placement, |elements| {
                elements.framework_scope("fret-ui.view-output.v1", |elements| {
                    ElementLoweringCx::new(elements, build).lower_forward(view_output, output);
                });
            });
        let core = self
            .build
            .active_cores
            .pop()
            .expect("a View output must retain its render core until lowering completes");
        if self.build.error.is_none() {
            let (attempt, pending_subscriptions) = core.seal();
            self.build.attempts.push(attempt);
            self.build
                .pending_subscriptions
                .extend(pending_subscriptions);
        }
        Ok(())
    }
}

/// A layout- and semantics-transparent explicit multi-root element.
///
/// `View::render` and `RenderOnce::render_once` still return one value. A `Fragment` is that one
/// value when the result intentionally contains sibling roots.
pub struct Fragment<C = children::Empty> {
    children: C,
}

impl Fragment {
    pub fn new() -> Self {
        Self {
            children: children::Empty,
        }
    }
}

impl Default for Fragment {
    fn default() -> Self {
        Self::new()
    }
}

/// A typed low-level parent node for component and primitive libraries.
///
/// The node lowers immediately into the existing concrete [`AnyElement`] representation. It does
/// not store component payloads in the retained tree.
pub struct ElementNode<C = children::Empty> {
    kind: ElementKind,
    children: C,
}

impl ElementNode {
    pub fn new(kind: ElementKind) -> Self {
        Self {
            kind,
            children: children::Empty,
        }
    }
}

/// Common child composition contract for typed parent elements.
pub trait ParentElement: IntoElement {
    /// The current frame-local child accumulator.
    type Children: children::Children;

    /// The same concrete parent family with a replacement child accumulator.
    type WithChildren<C>: ParentElement<Children = C>
    where
        C: children::Children;

    /// Replace the child accumulator while preserving every parent-specific field.
    fn map_children<C>(self, map: impl FnOnce(Self::Children) -> C) -> Self::WithChildren<C>
    where
        C: children::Children;

    #[track_caller]
    fn child<T>(
        self,
        child: T,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Single<T>>>
    where
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Single {
                callsite,
                value: child,
            },
        })
    }

    #[track_caller]
    fn children<I>(
        self,
        children: I,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Batch<I>>>
    where
        I: IntoIterator,
        I::Item: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Batch {
                callsite,
                values: children,
            },
        })
    }

    #[track_caller]
    fn keyed_child<K, T>(
        self,
        key: K,
        child: T,
    ) -> Self::WithChildren<children::Append<Self::Children, children::KeyedSingle<K, T>>>
    where
        K: Hash,
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::KeyedSingle {
                callsite,
                key,
                value: child,
            },
        })
    }

    #[track_caller]
    fn keyed_children<I, K, T>(
        self,
        children: I,
    ) -> Self::WithChildren<children::Append<Self::Children, children::KeyedBatch<I>>>
    where
        I: IntoIterator<Item = (K, T)>,
        K: Hash,
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::KeyedBatch {
                callsite,
                values: children,
            },
        })
    }
}

macro_rules! impl_parent_element {
    ($parent:ident { $($field:ident),* $(,)? }) => {
        impl<C> ParentElement for $parent<C>
        where
            C: children::Children,
        {
            type Children = C;

            type WithChildren<N>
                = $parent<N>
            where
                N: children::Children;

            fn map_children<N>(
                self,
                map: impl FnOnce(Self::Children) -> N,
            ) -> Self::WithChildren<N>
            where
                N: children::Children,
            {
                $parent {
                    $($field: self.$field,)*
                    children: map(self.children),
                }
            }
        }
    };
}

impl_parent_element!(Fragment {});
impl_parent_element!(ElementNode { kind });

impl<C> IntoElement for Fragment<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for Fragment<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        if let Some(elements) = output.begin_fragment() {
            self.children.lower(cx, elements);
        }
    }
}

impl<C> IntoElement for ElementNode<C>
where
    C: children::Children,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<C> Element for ElementNode<C>
where
    C: children::Children,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let mut children = Vec::new();
        self.children.lower(cx, &mut children);
        output.emit(cx.element(self.kind, children));
    }
}

impl IntoElement for AnyElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for AnyElement {
    fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        output.emit(self);
    }
}

macro_rules! impl_leaf_element {
    ($ty:ty, $variant:ident) => {
        impl IntoElement for $ty {
            type Element = Self;

            fn into_element(self) -> Self::Element {
                self
            }
        }

        impl Element for $ty {
            fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
                output.emit(cx.element(ElementKind::$variant(self), Vec::new()));
            }
        }
    };
}

impl_leaf_element!(TextProps, Text);
impl_leaf_element!(StyledTextProps, StyledText);
impl_leaf_element!(SelectableTextProps, SelectableText);
impl_leaf_element!(ImageProps, Image);
impl_leaf_element!(ManagedSurfaceProps, ManagedSurface);
impl_leaf_element!(ViewportSurfaceProps, ViewportSurface);
impl_leaf_element!(SvgIconProps, SvgIcon);
impl_leaf_element!(SvgImageProps, SvgImage);
impl_leaf_element!(ScrollProps, Scroll);
impl_leaf_element!(ScrollContentTransformProps, ScrollContentTransform);

impl IntoElement for Arc<str> {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new(self)
    }
}

impl IntoElement for String {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new(self)
    }
}

impl IntoElement for &str {
    type Element = TextProps;

    fn into_element(self) -> Self::Element {
        TextProps::new(self)
    }
}

pub(crate) fn lower_window_root_at<T>(
    value: T,
    elements: &mut ElementContext<'_>,
    draft: &WindowPublicationDraft,
    current_placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
) -> Result<WindowLoweringProduct, AuthoringError>
where
    T: IntoElement,
{
    let mut build = ViewBuildState::new(draft, current_placements);
    let mut lowered = Vec::new();
    elements.framework_scope("fret-ui.window-root-content.v1", |elements| {
        ElementLoweringCx::new(elements, &mut build).lower_current(value, &mut lowered);
    });
    debug_assert!(
        build.active_cores.is_empty(),
        "all View render cores must be consumed before lowering returns"
    );
    if let Some(error) = build.error.take() {
        return Err(error);
    }
    let interaction_targets = elements.take_interaction_target_catalog();
    Ok(WindowLoweringProduct {
        elements: lowered,
        placements: build.candidate_placements,
        interaction_targets,
        attempts: build.attempts,
        pending_handlers: build.pending_handlers,
        pending_subscriptions: build.pending_subscriptions,
        handler_advertisements: build.handler_advertisements,
    })
}

/// Typed child accumulators for advanced [`super::ParentElement`] implementations.
///
/// Component and primitive libraries normally name only [`children::Empty`] and
/// [`children::Children`]; the remaining
/// accumulator types appear as the return types of `ParentElement` composition methods.
pub mod children {
    use super::*;

    pub struct Empty;

    pub struct Append<C, E> {
        pub(super) previous: C,
        pub(super) entry: E,
    }

    pub struct Single<T> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) value: T,
    }

    pub struct Batch<I> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) values: I,
    }

    pub struct KeyedSingle<K, T> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) key: K,
        pub(super) value: T,
    }

    pub struct KeyedBatch<I> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) values: I,
    }

    /// A frame-local child sequence that can lower into one parent or [`super::Fragment`].
    pub trait Children {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>);
    }

    #[doc(hidden)]
    pub trait Entry {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>);
    }

    impl Children for Empty {
        fn lower(self, _cx: &mut ElementLoweringCx<'_, '_, '_>, _out: &mut Vec<AnyElement>) {}
    }

    impl<C, E> Children for Append<C, E>
    where
        C: Children,
        E: Entry,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            self.previous.lower(cx, out);
            if !cx.has_failed() {
                self.entry.lower(cx, out);
            }
        }
    }

    impl<T> Entry for Single<T>
    where
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_at(self.callsite, self.value, out);
        }
    }

    impl<I> Entry for Batch<I>
    where
        I: IntoIterator,
        I::Item: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            for value in self.values {
                cx.lower_unkeyed_batch_at(self.callsite, value, out);
                if cx.has_failed() {
                    break;
                }
            }
        }
    }

    impl<K, T> Entry for KeyedSingle<K, T>
    where
        K: Hash,
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_keyed_at(self.callsite, self.key, self.value, out);
        }
    }

    impl<I, K, T> Entry for KeyedBatch<I>
    where
        I: IntoIterator<Item = (K, T)>,
        K: Hash,
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            for (key, value) in self.values {
                cx.lower_keyed_at(self.callsite, key, value, out);
                if cx.has_failed() {
                    break;
                }
            }
        }
    }
}
