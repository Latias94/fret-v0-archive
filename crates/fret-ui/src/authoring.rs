use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::panic::Location;
use std::sync::Arc;

use fret_core::AppWindowId;
use fret_runtime::entity::{Entity, EntityError, EntityId};
use fret_runtime::resource::ResourceError;
use fret_runtime::subscription::SubscriptionError;
use fret_runtime::task::TaskError;
use fret_runtime::window_publication::{
    InitialWindowRootPlacement, PendingWindowHandler, PendingWindowSubscription,
    SealedViewRenderAttempt, ViewPlacementId, ViewRenderAttempt, WindowPlacementAuthoringRoute,
    WindowPublicationDraft, WindowPublicationError, WindowPublicationId,
};

use crate::element::{
    AnyElement, ElementKind, ImageProps, ManagedSurfaceProps, ScrollContentTransformProps,
    ScrollProps, SelectableTextProps, StyledTextProps, SvgIconProps, SvgImageProps, TextProps,
    ViewportSurfaceProps,
};
use crate::element_key::CanonicalElementKeyIdentity;
use crate::elements::{ElementContext, ElementContextAccess, GlobalElementId};
use crate::interaction_snapshot::{InteractionTargetCatalog, ViewPlacementElementIndex};
use crate::view::{View, ViewCx, ViewRenderCore};

mod activation;
mod handler;
#[doc(hidden)]
pub mod overlay;
mod pressable;

pub use crate::element_key::{ElementKey, IntoElementKey};
pub use activation::{ActionFailure, ActivateOutcome};
pub(crate) use handler::{
    ACTIVATE_HANDLER_KIND, OVERLAY_DISMISS_HANDLER_KIND, StatelessActionInvocation,
    UiHandlerAdvertisement, UiHandlerBinding, UiHandlerKind,
};
pub use handler::{Listener, OverlayDismissReason};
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
    #[doc(hidden)]
    #[error("initial Window root Entity {entity:?} was not lowered at its designated occurrence")]
    InitialWindowRootNotConsumed { entity: EntityId },
    #[doc(hidden)]
    #[error(
        "initial Window root occurrence {element:?} expected Entity {expected:?}, but received Entity {actual:?}"
    )]
    InitialWindowRootEntityMismatch {
        element: GlobalElementId,
        expected: EntityId,
        actual: EntityId,
    },
    #[doc(hidden)]
    #[error(
        "initial Window root Entity {entity:?} was lowered more than once at occurrence {element:?}"
    )]
    InitialWindowRootAlreadyConsumed {
        element: GlobalElementId,
        entity: EntityId,
    },
    #[error("element identity {element:?} occurs more than once in one Window publication")]
    DuplicateElementId { element: GlobalElementId },
    #[error(
        "duplicate dynamic child key at {file}:{line}:{column}: fingerprint {fingerprint:#018x}, first index {first_index}, duplicate index {duplicate_index}"
    )]
    DuplicateElementKey {
        file: Arc<str>,
        line: u32,
        column: u32,
        fingerprint: u64,
        first_index: usize,
        duplicate_index: usize,
    },
    #[error(
        "canonical dynamic child identity collision at {file}:{line}:{column}: requested fingerprint {fingerprint:#018x} conflicts with fingerprint {conflicting_fingerprint:#018x}"
    )]
    ElementKeyCollision {
        file: Arc<str>,
        line: u32,
        column: u32,
        fingerprint: u64,
        conflicting_fingerprint: u64,
    },
    #[error("a virtual list can only be lowered inside an enclosing View placement")]
    VirtualListOutsideView,
    #[error("element occurrence {element:?} binds more than one virtual list product")]
    DuplicateVirtualListBinding { element: GlobalElementId },
    #[error("invalid virtual-list specification: {reason}")]
    InvalidVirtualListSpec { reason: &'static str },
    #[doc(hidden)]
    #[error("virtual-list placement {placement:?} has no exact publication receiver state")]
    VirtualListReceiverStateMismatch { placement: ViewPlacementId },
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
    pub(crate) overlays: Vec<WindowOverlayLowering>,
    pub(crate) placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    pub(crate) virtual_windows: HashMap<GlobalElementId, crate::virtual_list::VirtualWindowProduct>,
    pub(crate) view_placement_elements: ViewPlacementElementIndex,
    pub(crate) interaction_targets: InteractionTargetCatalog,
    pub(crate) attempts: Vec<SealedViewRenderAttempt>,
    pub(crate) pending_handlers: Vec<PendingWindowHandler>,
    pub(crate) pending_subscriptions: Vec<PendingWindowSubscription>,
    pub(crate) handler_advertisements: Vec<UiHandlerAdvertisement>,
    pub(crate) placement_authoring_routes:
        HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
}

pub(crate) type CountedViewPlacementAuthoringRoute =
    WindowPlacementAuthoringRoute<Box<dyn ViewPlacementAuthoring>>;

pub(crate) trait ViewPlacementAuthoring {
    fn render(
        &mut self,
        attempt: ViewRenderAttempt,
        elements: &mut ElementContext<'_>,
        build: &mut ViewBuildState<'_>,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError>;
}

struct TypedViewPlacementAuthoring<V: View> {
    _view: PhantomData<fn() -> V>,
}

impl<V: View> ViewPlacementAuthoring for TypedViewPlacementAuthoring<V> {
    fn render(
        &mut self,
        attempt: ViewRenderAttempt,
        elements: &mut ElementContext<'_>,
        build: &mut ViewBuildState<'_>,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError> {
        let placement = attempt.id().placement_id();
        let mut view_cx = ViewCx::new(attempt);
        let owner_reader = view_cx.owner_reader();
        let view_output = owner_reader.read::<V, _>(|view| view.render(&mut view_cx))?;
        build.active_cores.push(view_cx.into_core());
        elements.with_interaction_view_placement(placement, |elements| {
            elements.framework_scope("fret-ui.view-output.v1", |elements| {
                ElementLoweringCx::new(elements, build).lower_forward(view_output, output);
            });
        });
        let core = build
            .active_cores
            .pop()
            .expect("a View output must retain its render core until lowering completes");
        if build.error.is_none() {
            let (attempt, pending_subscriptions) = core.seal();
            build.attempts.push(attempt);
            build.pending_subscriptions.extend(pending_subscriptions);
        }
        Ok(())
    }
}

pub(crate) struct WindowOverlayLowering {
    pub(crate) backdrop_root: GlobalElementId,
    pub(crate) backdrop_elements: Vec<AnyElement>,
    pub(crate) content_root: GlobalElementId,
    pub(crate) content_elements: Vec<AnyElement>,
    pub(crate) restore_focus_scope: GlobalElementId,
    pub(crate) dismiss_on_escape: bool,
    pub(crate) dismiss_on_outside_press: bool,
}

pub(crate) struct ViewBuildState<'draft> {
    draft: &'draft WindowPublicationDraft,
    current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &'draft HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    candidate_placements: HashMap<GlobalElementId, ViewPlacementBinding>,
    virtual_windows: HashMap<GlobalElementId, crate::virtual_list::VirtualWindowProduct>,
    candidate_key_identities: HashMap<GlobalElementId, (CanonicalElementKeyIdentity, usize)>,
    attempts: Vec<SealedViewRenderAttempt>,
    active_cores: Vec<ViewRenderCore>,
    pending_handlers: Vec<PendingWindowHandler>,
    pending_subscriptions: Vec<PendingWindowSubscription>,
    handler_advertisements: Vec<UiHandlerAdvertisement>,
    placement_authoring_routes: HashMap<ViewPlacementId, CountedViewPlacementAuthoringRoute>,
    handler_keys: HashSet<(GlobalElementId, UiHandlerKind)>,
    overlays: Vec<WindowOverlayLowering>,
    initial_root: Option<InitialWindowRootLowering>,
    error: Option<AuthoringError>,
}

struct InitialWindowRootLowering {
    entity: EntityId,
    element: Option<GlobalElementId>,
    placement: ViewPlacementId,
    attempt: Option<ViewRenderAttempt>,
}

impl InitialWindowRootLowering {
    fn new(entity: EntityId, attempt: ViewRenderAttempt) -> Self {
        Self {
            entity,
            element: None,
            placement: attempt.id().placement_id(),
            attempt: Some(attempt),
        }
    }

    fn designate(&mut self, element: GlobalElementId) {
        debug_assert!(
            self.element.replace(element).is_none(),
            "an initial Window root lowering has exactly one designated occurrence"
        );
    }

    fn take_attempt(
        &mut self,
        element: GlobalElementId,
        entity: EntityId,
    ) -> Result<Option<(ViewPlacementId, ViewRenderAttempt)>, AuthoringError> {
        if self.element != Some(element) {
            return Ok(None);
        }
        if entity != self.entity {
            return Err(AuthoringError::InitialWindowRootEntityMismatch {
                element,
                expected: self.entity,
                actual: entity,
            });
        }
        self.attempt
            .take()
            .map(|attempt| Some((self.placement, attempt)))
            .ok_or(AuthoringError::InitialWindowRootAlreadyConsumed {
                element,
                entity: self.entity,
            })
    }

    fn finish(&self) -> Result<(), AuthoringError> {
        if self.attempt.is_some() {
            Err(AuthoringError::InitialWindowRootNotConsumed {
                entity: self.entity,
            })
        } else {
            Ok(())
        }
    }
}

impl<'draft> ViewBuildState<'draft> {
    fn new(
        draft: &'draft WindowPublicationDraft,
        current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
        current_key_identities: &'draft HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
    ) -> Self {
        Self {
            draft,
            current_placements,
            current_key_identities,
            candidate_placements: HashMap::new(),
            virtual_windows: HashMap::new(),
            candidate_key_identities: HashMap::new(),
            attempts: Vec::new(),
            active_cores: Vec::new(),
            pending_handlers: Vec::new(),
            pending_subscriptions: Vec::new(),
            handler_advertisements: Vec::new(),
            placement_authoring_routes: HashMap::new(),
            handler_keys: HashSet::new(),
            overlays: Vec::new(),
            initial_root: None,
            error: None,
        }
    }

    fn new_with_initial_root(
        draft: &'draft WindowPublicationDraft,
        current_placements: &'draft HashMap<GlobalElementId, ViewPlacementBinding>,
        current_key_identities: &'draft HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
        entity: EntityId,
        attempt: ViewRenderAttempt,
    ) -> Self {
        let mut state = Self::new(draft, current_placements, current_key_identities);
        state.initial_root = Some(InitialWindowRootLowering::new(entity, attempt));
        state
    }

    fn designate_initial_root(&mut self, element: GlobalElementId) {
        self.initial_root
            .as_mut()
            .expect("an initial Window root build retains its lowering admission")
            .designate(element);
    }

    fn finish_initial_root(&mut self) {
        if self.error.is_none()
            && let Some(initial_root) = self.initial_root.as_ref()
            && let Err(error) = initial_root.finish()
        {
            self.fail(error);
        }
    }

    fn fail(&mut self, error: AuthoringError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    fn admit_key_identity(
        &mut self,
        callsite: &'static Location<'static>,
        element: GlobalElementId,
        identity: CanonicalElementKeyIdentity,
        index: usize,
    ) -> Result<(), AuthoringError> {
        if let Some(current) = self.current_key_identities.get(&element)
            && current != &identity
        {
            return Err(AuthoringError::ElementKeyCollision {
                file: Arc::from(callsite.file()),
                line: callsite.line(),
                column: callsite.column(),
                fingerprint: identity.key().fingerprint(),
                conflicting_fingerprint: current.key().fingerprint(),
            });
        }
        if let Some((existing, first_index)) = self.candidate_key_identities.get(&element) {
            if existing == &identity {
                return Err(AuthoringError::DuplicateElementKey {
                    file: Arc::from(callsite.file()),
                    line: callsite.line(),
                    column: callsite.column(),
                    fingerprint: identity.key().fingerprint(),
                    first_index: *first_index,
                    duplicate_index: index,
                });
            }
            return Err(AuthoringError::ElementKeyCollision {
                file: Arc::from(callsite.file()),
                line: callsite.line(),
                column: callsite.column(),
                fingerprint: identity.key().fingerprint(),
                conflicting_fingerprint: existing.key().fingerprint(),
            });
        }
        self.candidate_key_identities
            .insert(element, (identity, index));
        Ok(())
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

    pub(crate) fn bind_overlay_dismiss_listener(
        &mut self,
        listener: Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>>,
    ) -> bool {
        self.bind_listener(listener, UiHandlerKind::OverlayDismiss, |listener| {
            listener.bind_overlay_dismiss()
        })
    }

    pub(crate) fn reserve_overlay(&mut self, overlay: WindowOverlayLowering) -> usize {
        let index = self.build.overlays.len();
        self.build.overlays.push(overlay);
        index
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

    pub(crate) fn lower_forward<T>(&mut self, value: T, output: &mut ElementOutput<'_>)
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

    fn lower_optional_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        value: Option<T>,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        match value {
            Some(value) => {
                let build = &mut *self.build;
                self.elements.scope_at(callsite, |elements| {
                    ElementLoweringCx::new(elements, build).lower_current(value, output);
                });
            }
            None => self.elements.reserve_structural_callsite_at(callsite),
        }
    }

    fn lower_keyed_at<K, T>(
        &mut self,
        callsite: &'static Location<'static>,
        key: K,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        K: IntoElementKey,
        T: IntoElement,
    {
        let key = key.into_element_key();
        let Some(prepared) = self.prepare_keyed_at(callsite, key, 0) else {
            return;
        };
        self.lower_prepared_keyed_at(callsite, prepared, value, output);
    }

    fn lower_keyed_batch_at<I, K, T>(
        &mut self,
        callsite: &'static Location<'static>,
        values: I,
        output: &mut Vec<AnyElement>,
    ) where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
        let mut prepared = Vec::new();
        for (index, (key, value)) in values.into_iter().enumerate() {
            let key = key.into_element_key();
            let Some(key) = self.prepare_keyed_at(callsite, key, index) else {
                return;
            };
            prepared.push((key, value));
        }
        for (key, value) in prepared {
            self.lower_prepared_keyed_at(callsite, key, value, output);
            if self.has_failed() {
                break;
            }
        }
    }

    fn prepare_keyed_at(
        &mut self,
        callsite: &'static Location<'static>,
        key: ElementKey,
        index: usize,
    ) -> Option<PreparedElementKey> {
        let parent = self.elements.root_id();
        let element = self
            .elements
            .canonical_keyed_child_id_at(callsite, key.fingerprint());
        let identity = CanonicalElementKeyIdentity::new(parent, callsite, key.clone());
        if let Err(error) =
            self.build
                .admit_key_identity(callsite, element, identity.clone(), index)
        {
            self.fail(error);
            return None;
        }
        self.elements
            .record_canonical_key_identity(element, identity);
        Some(PreparedElementKey { element, key })
    }

    fn lower_prepared_keyed_at<T>(
        &mut self,
        callsite: &'static Location<'static>,
        prepared: PreparedElementKey,
        value: T,
        output: &mut Vec<AnyElement>,
    ) where
        T: IntoElement,
    {
        let build = &mut *self.build;
        self.elements
            .canonical_keyed_at(callsite, prepared.element, &prepared.key, |elements| {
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

    pub(crate) fn lower_virtual_list<E, F>(
        &mut self,
        callsite: &'static Location<'static>,
        keys: Arc<[crate::ItemKey]>,
        mut options: crate::element::VirtualListOptions,
        scroll_handle: crate::scroll::VirtualListScrollHandle,
        mut row: F,
        output: &mut ElementOutput<'_>,
    ) where
        E: IntoElement,
        F: FnMut(usize, crate::ItemKey) -> E,
    {
        if self.build.error.is_some() {
            return;
        }
        let Some(placement) = self
            .build
            .active_cores
            .last()
            .map(|core| core.attempt_id().placement_id())
        else {
            self.fail(AuthoringError::VirtualListOutsideView);
            return;
        };

        let mut pinned_indices = options.pinned_indices.to_vec();
        pinned_indices.sort_unstable();
        pinned_indices.dedup();
        if pinned_indices
            .last()
            .is_some_and(|index| *index >= keys.len())
        {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "pinned row indices must be inside the item range",
            });
            return;
        }
        options.pinned_indices = Arc::from(pinned_indices);

        let estimate = options.estimate_row_height.0;
        if !estimate.is_finite() || estimate <= 0.0 {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "the estimated row extent must be finite and positive",
            });
            return;
        }
        if !options.gap.0.is_finite() || options.gap.0 < 0.0 {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "the row gap must be finite and non-negative",
            });
            return;
        }
        if !options.scroll_margin.0.is_finite() || options.scroll_margin.0 < 0.0 {
            self.fail(AuthoringError::InvalidVirtualListSpec {
                reason: "the scroll margin must be finite and non-negative",
            });
            return;
        }
        if options.measure_mode == crate::element::VirtualListMeasureMode::Known {
            let Some(height_at) = options.known_row_height_at.as_ref() else {
                self.fail(AuthoringError::InvalidVirtualListSpec {
                    reason: "known extents require one extent per item",
                });
                return;
            };
            let mut known_extents = Vec::with_capacity(keys.len());
            for index in 0..keys.len() {
                let extent = height_at(index);
                if !extent.0.is_finite() || extent.0 < 0.0 {
                    self.fail(AuthoringError::InvalidVirtualListSpec {
                        reason: "known row extents must be finite and non-negative",
                    });
                    return;
                }
                known_extents.push(extent);
            }
            let known_extents: Arc<[fret_core::Px]> = Arc::from(known_extents);
            options.known_row_height_at = Some(Arc::new(move |index| known_extents[index]));
        }

        let mut first_by_key = HashMap::with_capacity(keys.len());
        for (index, key) in keys.iter().copied().enumerate() {
            if let Some(first_index) = first_by_key.insert(key, index) {
                self.fail(AuthoringError::DuplicateElementKey {
                    file: Arc::from(callsite.file()),
                    line: callsite.line(),
                    column: callsite.column(),
                    fingerprint: key.into_element_key().fingerprint(),
                    first_index,
                    duplicate_index: index,
                });
                return;
            }
        }

        let publication = self.build.draft.id();
        let items_revision = options.items_revision;
        let item_count = keys.len();
        let keep_alive_budget = options.keep_alive;
        let pinned_indices = Arc::clone(&options.pinned_indices);
        let initial_window_item_count = options.overscan.saturating_mul(2).saturating_add(1);
        let keys_for_lookup = Arc::clone(&keys);
        let mut active = Vec::new();
        let elements = &mut *self.elements;
        let build = &mut *self.build;
        let rendered = elements.virtual_list_with_layout_and_keys_and_window(
            crate::element::LayoutStyle::default(),
            item_count,
            options,
            &scroll_handle,
            Some(placement),
            Some(initial_window_item_count),
            Some(&keys),
            move |index| keys_for_lookup[index],
            crate::virtual_list::default_range_extractor,
            |elements, items| {
                let mut lowering = ElementLoweringCx::new(elements, build);
                let mut prepared = Vec::with_capacity(items.len());
                for (visible_index, item) in items.iter().copied().enumerate() {
                    let key = item.key.into_element_key();
                    let Some(prepared_key) =
                        lowering.prepare_keyed_at(callsite, key, visible_index)
                    else {
                        return Vec::new();
                    };
                    prepared.push((prepared_key, item));
                }

                let mut rows = Vec::with_capacity(prepared.len());
                active.reserve(prepared.len());
                for (prepared_key, item) in prepared {
                    active.push(crate::virtual_list::VirtualRowMembership {
                        key: item.key,
                        index: item.index,
                        element: prepared_key.element,
                    });
                    let value = row(item.index, item.key);
                    lowering.lower_prepared_keyed_at(callsite, prepared_key, value, &mut rows);
                    if lowering.has_failed() {
                        break;
                    }
                }
                rows
            },
        );
        let (list, rendered_range, extent_revision) = match rendered {
            Ok(rendered) => rendered,
            Err(crate::virtual_list::VirtualWindowSeedError::ItemsRevisionKeyMismatch) => {
                build.fail(AuthoringError::InvalidVirtualListSpec {
                    reason: "items_revision must change when the keyed item sequence changes",
                });
                return;
            }
            Err(crate::virtual_list::VirtualWindowSeedError::ReceiverStateMismatch) => {
                build.fail(AuthoringError::VirtualListReceiverStateMismatch { placement });
                return;
            }
        };
        if build.error.is_some() {
            return;
        }

        let element = list.id;
        let crate::element::ElementKind::VirtualList(props) = &list.kind else {
            unreachable!("virtual-list lowering must return a VirtualList element")
        };
        let product = crate::virtual_list::VirtualWindowProduct {
            binding: crate::virtual_list::VirtualListBinding {
                element,
                placement,
                publication,
            },
            items_revision,
            item_count,
            keys,
            keep_alive_budget,
            pinned_indices,
            geometry: crate::virtual_list::VirtualWindowGeometry {
                axis: props.axis,
                measure_mode: props.measure_mode,
                key_cache: props.key_cache,
                extent_revision,
                requested_overscan: props.overscan,
                rendered_range,
                estimate_row_height: props.estimate_row_height,
                gap: props.gap,
                scroll_margin: props.scroll_margin,
            },
            active: Arc::from(active),
            detached: Default::default(),
        };
        debug_assert!(product.has_exact_rendered_membership());
        if build.virtual_windows.insert(element, product).is_some() {
            build.fail(AuthoringError::DuplicateVirtualListBinding { element });
            return;
        }
        output.emit(list);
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

    /// Lowers one already-authenticated lifecycle root by its code-free Entity identity.
    ///
    /// Ordinary authoring must pass an [`Entity<V>`]. The lifecycle root route may use this seam
    /// because its runtime-issued carrier already proves the exact Entity origin and the lifecycle
    /// Window record keeps the erased root lease alive until UI retirement finishes.
    pub(crate) fn lower_lifecycle_root_view<V>(
        &mut self,
        entity: fret_runtime::entity::EntityId,
        output: &mut ElementOutput<'_>,
    ) where
        V: View,
    {
        if self.build.error.is_some() {
            return;
        }
        if let Err(error) = self.try_lower_view_id::<V>(entity, output) {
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
        let entity_id = entity.id();
        self.try_lower_view_id::<V>(entity_id, output)
    }

    fn try_lower_view_id<V>(
        &mut self,
        entity_id: fret_runtime::entity::EntityId,
        output: &mut ElementOutput<'_>,
    ) -> Result<(), AuthoringError>
    where
        V: View,
    {
        let element = self.current_id();
        let initial = match self.build.initial_root.as_mut() {
            Some(initial_root) => initial_root.take_attempt(element, entity_id)?,
            None => None,
        };
        if self.build.candidate_placements.contains_key(&element) {
            return Err(AuthoringError::DuplicateViewOccurrence { element });
        }
        let (placement, attempt) = match initial {
            Some(initial) => initial,
            None => {
                let placement = match self.build.current_placements.get(&element).copied() {
                    Some(binding) if binding.entity == entity_id => binding.placement,
                    _ => self
                        .elements
                        .application_mut()
                        .create_view_placement(self.build.draft, entity_id)?,
                };
                let attempt = self
                    .elements
                    .application_mut()
                    .begin_view_render(self.build.draft, placement)?;
                (placement, attempt)
            }
        };
        self.build.candidate_placements.insert(
            element,
            ViewPlacementBinding {
                entity: entity_id,
                placement,
            },
        );
        let mut route: CountedViewPlacementAuthoringRoute = attempt
            .bind_authoring_route(
                Box::new(TypedViewPlacementAuthoring::<V> { _view: PhantomData })
                    as Box<dyn ViewPlacementAuthoring>,
            )
            .map_err(|rejected| {
                let (error, _route) = rejected.into_parts();
                AuthoringError::from(error)
            })?;
        {
            let elements = &mut self.elements;
            let build = &mut self.build;
            let render_result = route.with_render_attempt(attempt, |authoring, attempt| {
                authoring.render(attempt, elements, build, output)
            })?;
            render_result?;
        }
        if self.build.error.is_none() {
            let replaced = self
                .build
                .placement_authoring_routes
                .insert(placement, route);
            debug_assert!(
                replaced.is_none(),
                "one placement retains exactly one counted authoring route"
            );
        }
        Ok(())
    }
}

struct PreparedElementKey {
    element: GlobalElementId,
    key: ElementKey,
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

/// One statically typed choice between two exclusive element branches.
///
/// The branch carrier is frame-local and preserves the concrete type of both branches. Switching
/// branches changes the authored identity below the surrounding structural coordinate, so the old
/// branch retires before the replacement becomes current.
#[must_use]
pub struct EitherElement<A, B> {
    branch: EitherBranch<A, B>,
}

enum EitherBranch<A, B> {
    Left(A),
    Right(B),
}

impl<A, B> EitherElement<A, B> {
    /// Construct the left branch.
    pub fn left(value: A) -> Self {
        Self {
            branch: EitherBranch::Left(value),
        }
    }

    /// Construct the right branch.
    pub fn right(value: B) -> Self {
        Self {
            branch: EitherBranch::Right(value),
        }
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
    /// Append one fixed structural sequence.
    ///
    /// Arrays and heterogeneous tuples are accepted because their arity and order are part of the
    /// parent structure. Runtime-sized or reorderable collections must use
    /// [`Self::keyed_children`] instead.
    fn children<I>(
        self,
        children: I,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Static<I>>>
    where
        I: children::StaticChildren,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Static {
                callsite,
                values: children,
            },
        })
    }

    #[track_caller]
    /// Append one explicit zero-or-one structural child.
    ///
    /// `None` reserves the structural coordinate for later siblings without publishing a live
    /// element, placement, handler, observation, or interaction target.
    fn optional_child<T>(
        self,
        child: Option<T>,
    ) -> Self::WithChildren<children::Append<Self::Children, children::Optional<T>>>
    where
        T: IntoElement,
    {
        let callsite = Location::caller();
        self.map_children(|previous| children::Append {
            previous,
            entry: children::Optional {
                callsite,
                value: child,
            },
        })
    }

    #[track_caller]
    /// Append one child under a canonical author-owned identity.
    fn keyed_child<K, T>(
        self,
        key: K,
        child: T,
    ) -> Self::WithChildren<children::Append<Self::Children, children::KeyedSingle<K, T>>>
    where
        K: IntoElementKey,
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
    /// Append one runtime-sized collection whose members have canonical stable identities.
    ///
    /// Every key is preflighted before any child is lowered. Duplicate exact keys and distinct keys
    /// with colliding fingerprints reject the detached candidate without replacing the current
    /// Window publication.
    fn keyed_children<I, K, T>(
        self,
        children: I,
    ) -> Self::WithChildren<children::Append<Self::Children, children::KeyedBatch<I>>>
    where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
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

impl<A, B> IntoElement for EitherElement<A, B>
where
    A: IntoElement,
    B: IntoElement,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<A, B> Element for EitherElement<A, B>
where
    A: IntoElement,
    B: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let (namespace, branch): (&'static str, EitherBranch<A, B>) = match self.branch {
            EitherBranch::Left(value) => {
                ("fret-ui.either-element.left.v1", EitherBranch::Left(value))
            }
            EitherBranch::Right(value) => (
                "fret-ui.either-element.right.v1",
                EitherBranch::Right(value),
            ),
        };
        let build = &mut *cx.build;
        cx.elements.framework_scope(namespace, |elements| {
            let mut cx = ElementLoweringCx::new(elements, build);
            match branch {
                EitherBranch::Left(value) => cx.lower_forward(value, output),
                EitherBranch::Right(value) => cx.lower_forward(value, output),
            }
        });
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
    current_key_identities: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
) -> Result<WindowLoweringProduct, AuthoringError>
where
    T: IntoElement,
{
    let mut build = ViewBuildState::new(draft, current_placements, current_key_identities);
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
    let view_placement_elements = elements.take_view_placement_element_index();
    Ok(WindowLoweringProduct {
        elements: lowered,
        overlays: build.overlays,
        placements: build.candidate_placements,
        virtual_windows: build.virtual_windows,
        view_placement_elements,
        interaction_targets,
        attempts: build.attempts,
        pending_handlers: build.pending_handlers,
        pending_subscriptions: build.pending_subscriptions,
        handler_advertisements: build.handler_advertisements,
        placement_authoring_routes: build.placement_authoring_routes,
    })
}

/// Lowers the lifecycle-owned Entity designated as one Window's first root occurrence.
///
/// The preissued runtime attempt is available only at the exact top-level element coordinate.
/// Nested Entity-backed Views, including another occurrence of the same Entity, use ordinary
/// placement admission.
pub(crate) fn lower_initial_window_root_at<'app, V>(
    root: &Entity<V>,
    elements: &mut impl ElementContextAccess<'app>,
    draft: &WindowPublicationDraft,
    current_placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
) -> Result<(WindowLoweringProduct, InitialWindowRootPlacement), AuthoringError>
where
    V: View,
{
    let elements = elements.elements();
    let (root_placement, attempt) = elements
        .application_mut()
        .begin_initial_window_root_render(draft, root)?;
    let lowered = lower_window_root_with_initial_attempt_at(
        root.clone(),
        root.id(),
        attempt,
        elements,
        draft,
        current_placements,
        current_key_identities,
    )?;
    Ok((lowered, root_placement))
}

fn lower_window_root_with_initial_attempt_at<'app, T>(
    value: T,
    root: EntityId,
    attempt: ViewRenderAttempt,
    elements: &mut impl ElementContextAccess<'app>,
    draft: &WindowPublicationDraft,
    current_placements: &HashMap<GlobalElementId, ViewPlacementBinding>,
    current_key_identities: &HashMap<GlobalElementId, CanonicalElementKeyIdentity>,
) -> Result<WindowLoweringProduct, AuthoringError>
where
    T: IntoElement,
{
    let elements = elements.elements();
    let mut build = ViewBuildState::new_with_initial_root(
        draft,
        current_placements,
        current_key_identities,
        root,
        attempt,
    );
    let mut lowered = Vec::new();
    elements.framework_scope("fret-ui.window-root-content.v1", |elements| {
        build.designate_initial_root(elements.root_id());
        ElementLoweringCx::new(elements, &mut build).lower_current(value, &mut lowered);
    });
    debug_assert!(
        build.active_cores.is_empty(),
        "all View render cores must be consumed before lowering returns"
    );
    build.finish_initial_root();
    if let Some(error) = build.error.take() {
        return Err(error);
    }
    let interaction_targets = elements.take_interaction_target_catalog();
    let view_placement_elements = elements.take_view_placement_element_index();
    Ok(WindowLoweringProduct {
        elements: lowered,
        overlays: build.overlays,
        placements: build.candidate_placements,
        virtual_windows: build.virtual_windows,
        view_placement_elements,
        interaction_targets,
        attempts: build.attempts,
        pending_handlers: build.pending_handlers,
        pending_subscriptions: build.pending_subscriptions,
        handler_advertisements: build.handler_advertisements,
        placement_authoring_routes: build.placement_authoring_routes,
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

    pub struct Static<S> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) values: S,
    }

    pub struct Optional<T> {
        pub(super) callsite: &'static Location<'static>,
        pub(super) value: Option<T>,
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

    mod children_sealed {
        pub trait Children {}
        pub trait Entry {}
    }

    /// A frame-local child sequence that can lower into one parent or [`super::Fragment`].
    pub trait Children: children_sealed::Children {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>);
    }

    mod static_sealed {
        pub trait Sealed {}
    }

    /// A sealed fixed-arity child family accepted by [`super::ParentElement::children`].
    ///
    /// Arrays and tuples are supported. Runtime-sized collections and arbitrary iterators must use
    /// [`super::ParentElement::keyed_children`] instead.
    pub trait StaticChildren: static_sealed::Sealed {
        #[doc(hidden)]
        fn lower_static(
            self,
            callsite: &'static Location<'static>,
            cx: &mut ElementLoweringCx<'_, '_, '_>,
            out: &mut Vec<AnyElement>,
        );
    }

    #[doc(hidden)]
    pub trait Entry: children_sealed::Entry {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>);
    }

    impl children_sealed::Children for Empty {}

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

    impl<C, E> children_sealed::Children for Append<C, E>
    where
        C: Children,
        E: Entry,
    {
    }

    impl<T> children_sealed::Entry for Single<T> where T: IntoElement {}

    impl<T> Entry for Single<T>
    where
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_at(self.callsite, self.value, out);
        }
    }

    impl<S> children_sealed::Entry for Static<S> where S: StaticChildren {}

    impl<S> Entry for Static<S>
    where
        S: StaticChildren,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            self.values.lower_static(self.callsite, cx, out);
        }
    }

    impl<T> children_sealed::Entry for Optional<T> where T: IntoElement {}

    impl<T> Entry for Optional<T>
    where
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_optional_at(self.callsite, self.value, out);
        }
    }

    impl<K, T> children_sealed::Entry for KeyedSingle<K, T>
    where
        K: IntoElementKey,
        T: IntoElement,
    {
    }

    impl<K, T> Entry for KeyedSingle<K, T>
    where
        K: IntoElementKey,
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_keyed_at(self.callsite, self.key, self.value, out);
        }
    }

    impl<I, K, T> children_sealed::Entry for KeyedBatch<I>
    where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
    }

    impl<I, K, T> Entry for KeyedBatch<I>
    where
        I: IntoIterator<Item = (K, T)>,
        K: IntoElementKey,
        T: IntoElement,
    {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, out: &mut Vec<AnyElement>) {
            cx.lower_keyed_batch_at(self.callsite, self.values, out);
        }
    }

    impl<T, const N: usize> static_sealed::Sealed for [T; N] where T: IntoElement {}

    impl<T, const N: usize> StaticChildren for [T; N]
    where
        T: IntoElement,
    {
        fn lower_static(
            self,
            callsite: &'static Location<'static>,
            cx: &mut ElementLoweringCx<'_, '_, '_>,
            out: &mut Vec<AnyElement>,
        ) {
            for value in self {
                cx.lower_at(callsite, value, out);
                if cx.has_failed() {
                    break;
                }
            }
        }
    }

    macro_rules! impl_static_tuple {
        ($($name:ident),+ $(,)?) => {
            impl<$($name),+> static_sealed::Sealed for ($($name,)+)
            where
                $($name: IntoElement,)+
            {}

            impl<$($name),+> StaticChildren for ($($name,)+)
            where
                $($name: IntoElement,)+
            {
                #[allow(non_snake_case)]
                fn lower_static(
                    self,
                    callsite: &'static Location<'static>,
                    cx: &mut ElementLoweringCx<'_, '_, '_>,
                    out: &mut Vec<AnyElement>,
                ) {
                    let ($($name,)+) = self;
                    $(
                        if !cx.has_failed() {
                            cx.lower_at(callsite, $name, out);
                        }
                    )+
                }
            }
        };
    }

    impl_static_tuple!(A);
    impl_static_tuple!(A, B);
    impl_static_tuple!(A, B, C);
    impl_static_tuple!(A, B, C, D);
    impl_static_tuple!(A, B, C, D, E);
    impl_static_tuple!(A, B, C, D, E, F);
    impl_static_tuple!(A, B, C, D, E, F, G);
    impl_static_tuple!(A, B, C, D, E, F, G, H);
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::{Point, Px, Rect, Size};
    use fret_runtime::Application;
    use fret_runtime::resource::ScopeKey;

    use crate::element::TextProps;
    use crate::elements::{WindowElementState, global_root};

    struct LabelView(&'static str);

    impl View for LabelView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            TextProps::new(self.0)
        }
    }

    struct ParentView {
        child: Entity<LabelView>,
    }

    impl View for ParentView {
        fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            self.child.clone()
        }
    }

    struct PlainValue;

    impl IntoElement for PlainValue {
        type Element = TextProps;

        fn into_element(self) -> Self::Element {
            TextProps::new("plain")
        }
    }

    struct DuplicateRootOccurrence<V: View> {
        root: Entity<V>,
    }

    impl<V: View> IntoElement for DuplicateRootOccurrence<V> {
        type Element = Self;

        fn into_element(self) -> Self::Element {
            self
        }
    }

    impl<V: View> Element for DuplicateRootOccurrence<V> {
        fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
            cx.lower_view(self.root.clone(), output);
            cx.lower_view(self.root, output);
        }
    }

    fn bounds() -> Rect {
        Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        )
    }

    fn initial_root_harness(
        key: u128,
    ) -> (
        Application,
        fret_runtime::window_publication::WindowUiAuthority,
        AppWindowId,
        fret_runtime::resource::ScopeId,
    ) {
        let mut app = Application::new();
        let authority = crate::publication::acquire_window_ui_authority_for_test(&mut app);
        let window = app
            .create_window_scope(ScopeKey::from_u128(key), "initial root lowering", None)
            .unwrap();
        let platform = AppWindowId::default();
        app.bind_platform_window(platform, window).unwrap();
        (app, authority, platform, window)
    }

    #[test]
    fn initial_window_root_uses_the_exact_preissued_placement() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8001);
        let root = app.new_entity(LabelView("root")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let publication = draft.id();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "initial-root"),
            "initial-root",
            &mut state,
        );

        let (lowered, proof) = lower_initial_window_root_at(
            &root,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();

        assert_eq!(lowered.attempts.len(), 1);
        assert_eq!(lowered.placements.len(), 1);
        let root_binding = lowered.placements.values().next().unwrap();
        assert_eq!(root_binding.entity, root.id());
        drop(elements);
        assert!(matches!(
            app.begin_initial_window_root_render(&draft, &root),
            Err(WindowPublicationError::InitialRootAlreadyDesignated {
                publication: duplicate,
            }) if duplicate == publication
        ));

        let prepared = app
            .prepare_window_publication(&authority, draft, lowered.attempts)
            .unwrap();
        let activation = unsafe { prepared.publish_code_free() };
        drop(proof);
        let outcome = activation.complete();
        assert_eq!(
            outcome,
            fret_runtime::window_publication::WindowSubscriptionActivationOutcome::Activated
        );
    }

    #[test]
    fn nested_view_uses_an_ordinary_placement_below_the_initial_root() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8002);
        let child = app.new_entity(LabelView("child")).unwrap();
        let root = app
            .new_entity(ParentView {
                child: child.clone(),
            })
            .unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "nested-initial-root"),
            "nested-initial-root",
            &mut state,
        );

        let (lowered, _proof) = lower_initial_window_root_at(
            &root,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();

        assert_eq!(lowered.attempts.len(), 2);
        let root_placement = lowered
            .placements
            .values()
            .find(|binding| binding.entity == root.id())
            .unwrap()
            .placement;
        let child_placement = lowered
            .placements
            .values()
            .find(|binding| binding.entity == child.id())
            .unwrap()
            .placement;
        assert_ne!(root_placement, child_placement);
    }

    #[test]
    fn initial_root_lowering_rejects_a_mismatched_top_level_entity() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8003);
        let expected = app.new_entity(LabelView("expected")).unwrap();
        let actual = app.new_entity(LabelView("actual")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let (_proof, attempt) = app
            .begin_initial_window_root_render(&draft, &expected)
            .unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "mismatched-initial-root"),
            "mismatched-initial-root",
            &mut state,
        );

        let error = match lower_window_root_with_initial_attempt_at(
            actual.clone(),
            expected.id(),
            attempt,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        ) {
            Ok(_) => panic!("a mismatched initial root must be rejected"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::InitialWindowRootEntityMismatch {
                expected: expected_id,
                actual: actual_id,
                ..
            } if expected_id == expected.id() && actual_id == actual.id()
        ));
    }

    #[test]
    fn initial_root_lowering_rejects_a_missing_entity_occurrence() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8004);
        let expected = app.new_entity(LabelView("expected")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let (_proof, attempt) = app
            .begin_initial_window_root_render(&draft, &expected)
            .unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "missing-initial-root"),
            "missing-initial-root",
            &mut state,
        );

        let error = match lower_window_root_with_initial_attempt_at(
            PlainValue,
            expected.id(),
            attempt,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        ) {
            Ok(_) => panic!("a missing initial root occurrence must be rejected"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::InitialWindowRootNotConsumed { entity }
                if entity == expected.id()
        ));
    }

    #[test]
    fn initial_root_lowering_rejects_a_second_consumption_at_the_designated_occurrence() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8005);
        let root = app.new_entity(LabelView("duplicate")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let (_proof, attempt) = app.begin_initial_window_root_render(&draft, &root).unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "duplicate-initial-root"),
            "duplicate-initial-root",
            &mut state,
        );

        let error = match lower_window_root_with_initial_attempt_at(
            DuplicateRootOccurrence { root: root.clone() },
            root.id(),
            attempt,
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        ) {
            Ok(_) => panic!("an initial root attempt cannot be consumed twice"),
            Err(error) => error,
        };

        assert!(matches!(
            error,
            AuthoringError::InitialWindowRootAlreadyConsumed { entity, .. }
                if entity == root.id()
        ));
    }

    #[test]
    fn ordinary_window_root_lowering_does_not_designate_an_initial_root() {
        let (mut app, authority, platform, window) = initial_root_harness(0x3444_8006);
        let root = app.new_entity(LabelView("ordinary")).unwrap();
        let draft = app.begin_window_publication(&authority, window).unwrap();
        let mut state = WindowElementState::default();
        let mut elements = ElementContext::new_for_window_publication(
            &mut app,
            platform,
            bounds(),
            global_root(platform, "ordinary-root"),
            "ordinary-root",
            &mut state,
        );

        let lowered = lower_window_root_at(
            root.clone(),
            &mut elements,
            &draft,
            &HashMap::new(),
            &HashMap::new(),
        )
        .unwrap();

        assert_eq!(lowered.attempts.len(), 1);
        assert_eq!(lowered.placements.len(), 1);
        drop(elements);
        assert!(app.begin_initial_window_root_render(&draft, &root).is_ok());
    }
}
