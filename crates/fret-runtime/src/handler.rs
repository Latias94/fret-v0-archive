use std::any::{Any, TypeId};
use std::sync::Arc;

use crate::application::Application;
use crate::code_registry::{CodeEntry, CodeRegistry, CodeSlotId};
use crate::entity::{Entity, EntityError, EntityId, UpdateCx};
use crate::extension::{ExtensionId, LocalContributionKey};
use crate::owner::{CodeOrigin, OwnerError};
use crate::resource::{Resource, ResourceError, ScopeId};
use crate::restart::RuntimeEntryError;
use crate::stable_id::define_stable_id;
use crate::ui_integration::HandlerRuntimeFailureReporter;
use crate::window_publication::{WindowHandlerBinding, WindowPublicationId};
use crate::{ClipboardToken, ShareSheetToken, TimerToken};

pub(crate) type HandlerRegistry = CodeRegistry<HandlerFn, HandlerMetadata>;

define_stable_id!(
    /// Stable, code-free identity for one handler payload/response protocol.
    pub struct HandlerProtocolId,
    "handler protocol ID"
);

impl HandlerProtocolId {
    /// Protocol used by handlers with unit payloads and responses.
    pub const UNIT: Self = Self::from_u128(0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HandlerCategory {
    Event,
    Action,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HandlerTarget {
    Application,
    Entity(EntityId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HandlerRoute {
    category: HandlerCategory,
    target: HandlerTarget,
    protocol: HandlerProtocolId,
}

impl HandlerRoute {
    /// Construct a route for the unit payload/response protocol.
    pub const fn new(category: HandlerCategory, target: HandlerTarget) -> Self {
        Self::for_protocol(category, target, HandlerProtocolId::UNIT)
    }

    /// Construct a route for an explicit typed handler protocol.
    pub const fn for_protocol(
        category: HandlerCategory,
        target: HandlerTarget,
        protocol: HandlerProtocolId,
    ) -> Self {
        Self {
            category,
            target,
            protocol,
        }
    }

    /// Replace the route's protocol while preserving its category and target.
    pub const fn with_protocol(mut self, protocol: HandlerProtocolId) -> Self {
        self.protocol = protocol;
        self
    }

    pub const fn category(self) -> HandlerCategory {
        self.category
    }

    pub const fn target(self) -> HandlerTarget {
        self.target
    }

    pub const fn protocol(self) -> HandlerProtocolId {
        self.protocol
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HandlerId {
    pub(crate) origin: CodeOrigin,
    pub(crate) slot: CodeSlotId,
}

impl HandlerId {
    pub(crate) fn new(origin: CodeOrigin, slot: CodeSlotId) -> Self {
        Self { origin, slot }
    }

    pub(crate) fn origin(self) -> CodeOrigin {
        self.origin
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum HandlerError {
    #[error(transparent)]
    Runtime(#[from] RuntimeEntryError),
    #[error("handler {handler:?} is stale")]
    Stale { handler: HandlerId },
    #[error("handler is already executing")]
    Busy,
    #[error("handler category does not match the dispatch route")]
    CategoryMismatch,
    #[error("handler target does not match the dispatch route")]
    TargetMismatch,
    #[error("handler protocol mismatch: expected {expected}, got {actual}")]
    ProtocolMismatch {
        expected: HandlerProtocolId,
        actual: HandlerProtocolId,
    },
    #[error("handler target is stale")]
    TargetStale,
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error("handler payload is missing for protocol {protocol}")]
    MissingPayload { protocol: HandlerProtocolId },
    #[error("handler payload type does not match protocol {protocol}")]
    PayloadTypeMismatch { protocol: HandlerProtocolId },
    #[error("handler response is missing for protocol {protocol}")]
    MissingResponse { protocol: HandlerProtocolId },
    #[error("handler response was written more than once for protocol {protocol}")]
    DuplicateResponse { protocol: HandlerProtocolId },
    #[error("handler response type does not match protocol {protocol}")]
    ResponseTypeMismatch { protocol: HandlerProtocolId },
    #[error("Extension {extension} Handler {local_key} failed: {code}: {message}")]
    ExtensionCallbackFailed {
        extension: ExtensionId,
        local_key: LocalContributionKey,
        code: Arc<str>,
        message: Arc<str>,
    },
    #[error("Extension-owned handlers are controlled by their Extension activation capability")]
    ExtensionCapabilityRequired,
    #[error("Window publication handlers require current-publication dispatch authority")]
    WindowPublicationCapabilityRequired,
    #[error(transparent)]
    Owner(#[from] OwnerError),
}

pub struct HandlerCx<'a> {
    pub(crate) app: &'a mut Application,
    origin: CodeOrigin,
    route: HandlerRoute,
    scope: ScopeId,
    recovery: Option<HandlerRuntimeFailureReporter>,
}

impl<'a> HandlerCx<'a> {
    pub(crate) fn new(
        app: &'a mut Application,
        origin: CodeOrigin,
        route: HandlerRoute,
        scope: ScopeId,
        recovery: Option<HandlerRuntimeFailureReporter>,
    ) -> Self {
        Self {
            app,
            origin,
            route,
            scope,
            recovery,
        }
    }

    pub(crate) fn invocation_scope(&self) -> ScopeId {
        self.scope
    }

    pub(crate) fn invocation_origin(&self) -> CodeOrigin {
        self.origin
    }

    pub(crate) fn invocation_recovery_reporter(&self) -> Option<HandlerRuntimeFailureReporter> {
        self.recovery.clone()
    }

    fn report_entity_error(&self, error: &EntityError) {
        if let Some(recovery) = &self.recovery {
            recovery.report_entity_error(error);
        }
    }

    fn report_resource_error(&self, error: &ResourceError) {
        if let Some(recovery) = &self.recovery {
            recovery.report_resource_error(error);
        }
    }

    pub fn read<T: 'static, R>(
        &self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        let result = self
            .app
            .read_entity_by_id(entity.id(), "handler entity read", read);
        if let Err(error) = &result {
            self.report_entity_error(error);
        }
        result
    }

    pub fn update<T: 'static, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        let result = self.app.update_entity_by_id_from_origin_with_recovery(
            entity.id(),
            self.origin,
            self.scope,
            self.recovery.clone(),
            "handler entity update",
            update,
        );
        if let Err(error) = &result {
            self.report_entity_error(error);
        }
        result
    }

    pub fn read_target<T: 'static, R>(
        &self,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, HandlerError> {
        let HandlerTarget::Entity(entity) = self.route.target() else {
            return Err(HandlerError::TargetMismatch);
        };
        let result = self
            .app
            .read_entity_by_id(entity, "handler target read", read)
            .map_err(HandlerError::from);
        if let Err(HandlerError::Entity(error)) = &result {
            self.report_entity_error(error);
        }
        result
    }

    pub fn update_target<T: 'static, R>(
        &mut self,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, HandlerError> {
        let HandlerTarget::Entity(entity) = self.route.target() else {
            return Err(HandlerError::TargetMismatch);
        };
        let result = self
            .app
            .update_entity_by_id_from_origin_with_recovery(
                entity,
                self.origin,
                self.scope,
                self.recovery.clone(),
                "handler target update",
                update,
            )
            .map_err(HandlerError::from);
        if let Err(HandlerError::Entity(error)) = &result {
            self.report_entity_error(error);
        }
        result
    }

    pub fn read_resource<T: 'static, R>(
        &self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        let result = self.app.read_resource(self.scope, resource, read);
        if let Err(error) = &result {
            self.report_resource_error(error);
        }
        result
    }

    pub fn read_optional_resource<T: 'static, R>(
        &self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ResourceError> {
        let result = self.app.read_optional_resource(self.scope, resource, read);
        if let Err(error) = &result {
            self.report_resource_error(error);
        }
        result
    }

    /// Reserve a timer token without publishing a timer request.
    pub fn reserve_timer_token(&mut self) -> TimerToken {
        self.app.next_timer_token()
    }

    /// Reserve a clipboard token without publishing a clipboard request.
    pub fn reserve_clipboard_token(&mut self) -> ClipboardToken {
        self.app.next_clipboard_token()
    }

    /// Reserve a share-sheet token without publishing a share request.
    pub fn reserve_share_sheet_token(&mut self) -> ShareSheetToken {
        self.app.next_share_sheet_token()
    }
}

pub(crate) struct HandlerInvocation {
    protocol: HandlerProtocolId,
    payload_type: TypeId,
    response_type: TypeId,
    payload: Option<Box<dyn Any>>,
    response: Option<Box<dyn Any>>,
}

impl HandlerInvocation {
    pub(crate) fn new<P: 'static, R: 'static>(protocol: HandlerProtocolId, payload: P) -> Self {
        Self {
            protocol,
            payload_type: TypeId::of::<P>(),
            response_type: TypeId::of::<R>(),
            payload: Some(Box::new(payload)),
            response: None,
        }
    }

    fn validate_signature<P: 'static, R: 'static>(&self) -> Result<(), HandlerError> {
        if self.payload_type != TypeId::of::<P>() {
            return Err(HandlerError::PayloadTypeMismatch {
                protocol: self.protocol,
            });
        }
        if self.response_type != TypeId::of::<R>() {
            return Err(HandlerError::ResponseTypeMismatch {
                protocol: self.protocol,
            });
        }
        Ok(())
    }

    fn take_payload<P: 'static>(&mut self) -> Result<P, HandlerError> {
        if self.payload_type != TypeId::of::<P>() {
            return Err(HandlerError::PayloadTypeMismatch {
                protocol: self.protocol,
            });
        }
        let payload = self.payload.take().ok_or(HandlerError::MissingPayload {
            protocol: self.protocol,
        })?;
        payload
            .downcast::<P>()
            .map(|payload| *payload)
            .map_err(|_| HandlerError::PayloadTypeMismatch {
                protocol: self.protocol,
            })
    }

    fn set_response<R: 'static>(&mut self, response: R) -> Result<(), HandlerError> {
        if self.response.is_some() {
            return Err(HandlerError::DuplicateResponse {
                protocol: self.protocol,
            });
        }
        if self.response_type != TypeId::of::<R>() {
            return Err(HandlerError::ResponseTypeMismatch {
                protocol: self.protocol,
            });
        }
        self.response = Some(Box::new(response));
        Ok(())
    }

    pub(crate) fn take_response<R: 'static>(&mut self) -> Result<R, HandlerError> {
        if self.response_type != TypeId::of::<R>() {
            return Err(HandlerError::ResponseTypeMismatch {
                protocol: self.protocol,
            });
        }
        let response = self.response.take().ok_or(HandlerError::MissingResponse {
            protocol: self.protocol,
        })?;
        response
            .downcast::<R>()
            .map(|response| *response)
            .map_err(|_| HandlerError::ResponseTypeMismatch {
                protocol: self.protocol,
            })
    }
}

pub(crate) fn typed_handler_fn<P: 'static, R: 'static>(
    mut handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> R + 'static,
) -> HandlerFn {
    Box::new(move |cx, invocation| {
        invocation.validate_signature::<P, R>()?;
        let payload = invocation.take_payload::<P>()?;
        let response = handler(cx, payload);
        invocation.set_response(response)
    })
}

pub(crate) fn fallible_typed_handler_fn<P: 'static, R: 'static>(
    mut handler: impl for<'a> FnMut(&mut HandlerCx<'a>, P) -> Result<R, HandlerError> + 'static,
) -> HandlerFn {
    Box::new(move |cx, invocation| {
        invocation.validate_signature::<P, R>()?;
        let payload = invocation.take_payload::<P>()?;
        let response = handler(cx, payload)?;
        invocation.set_response(response)
    })
}

#[derive(Clone, Copy)]
pub(crate) struct HandlerMetadata {
    route: HandlerRoute,
    payload_type: TypeId,
    response_type: TypeId,
    reachability: HandlerReachability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HandlerReachability {
    Direct,
    WindowPublication {
        publication: WindowPublicationId,
        slot: u32,
    },
}

impl HandlerMetadata {
    pub(crate) fn new<P: 'static, R: 'static>(route: HandlerRoute) -> Self {
        Self {
            route,
            payload_type: TypeId::of::<P>(),
            response_type: TypeId::of::<R>(),
            reachability: HandlerReachability::Direct,
        }
    }

    pub(crate) fn new_window_erased(
        route: HandlerRoute,
        publication: WindowPublicationId,
        slot: u32,
        payload_type: TypeId,
        response_type: TypeId,
    ) -> Self {
        Self {
            route,
            payload_type,
            response_type,
            reachability: HandlerReachability::WindowPublication { publication, slot },
        }
    }

    pub(crate) fn route(self) -> HandlerRoute {
        self.route
    }

    pub(crate) fn require_direct(self) -> Result<(), HandlerError> {
        match self.reachability {
            HandlerReachability::Direct => Ok(()),
            HandlerReachability::WindowPublication { .. } => {
                Err(HandlerError::WindowPublicationCapabilityRequired)
            }
        }
    }

    pub(crate) fn require_window_binding(
        self,
        binding: WindowHandlerBinding,
    ) -> Result<(), HandlerError> {
        match self.reachability {
            HandlerReachability::WindowPublication { publication, slot }
                if publication == binding.publication_id() && slot == binding.slot() =>
            {
                Ok(())
            }
            HandlerReachability::Direct | HandlerReachability::WindowPublication { .. } => {
                Err(HandlerError::WindowPublicationCapabilityRequired)
            }
        }
    }

    pub(crate) fn validate_signature<P: 'static, R: 'static>(self) -> Result<(), HandlerError> {
        if self.payload_type != TypeId::of::<P>() {
            return Err(HandlerError::PayloadTypeMismatch {
                protocol: self.route.protocol(),
            });
        }
        if self.response_type != TypeId::of::<R>() {
            return Err(HandlerError::ResponseTypeMismatch {
                protocol: self.route.protocol(),
            });
        }
        Ok(())
    }
}

pub(crate) type HandlerFn =
    Box<dyn for<'a> FnMut(&mut HandlerCx<'a>, &mut HandlerInvocation) -> Result<(), HandlerError>>;
pub(crate) type HandlerEntry = CodeEntry<HandlerFn, HandlerMetadata>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_cardinality_errors_are_explicit() {
        let mut invocation = HandlerInvocation::new::<(), u32>(HandlerProtocolId::from_u128(1), ());

        assert!(matches!(
            invocation.take_response::<u32>(),
            Err(HandlerError::MissingResponse { .. })
        ));
        invocation.set_response(1_u32).unwrap();
        assert!(matches!(
            invocation.set_response(2_u32),
            Err(HandlerError::DuplicateResponse { .. })
        ));
        assert_eq!(invocation.take_response::<u32>().unwrap(), 1);
    }
}
