use std::any::{Any, TypeId};
use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;

use crate::CommandId;
use crate::application::RuntimeInner;
use crate::census::{CarrierId, TransferableCodeCarrier, TransferableCodeCarrierRelease};
use crate::commands::CommandMeta;
use crate::keymap::Binding;
use crate::menu::Menu;
use crate::owner::CodeOrigin;
use crate::resource::{
    ErasedResourceMigrationCodec, OwnedResourceDescriptor, OwnedResourceMigrationCodecDescriptor,
    Resource, ResourceError, ResourceProviderAuthority, TypedResourceMigrationCodec,
};

use super::{
    ContributionId, ContributionMode, ExtensionContributionDeclaration, ExtensionContributionKind,
    ExtensionManifest, ExtensionManifestError, ExtensionPoint, ExtensionPointCardinality,
    ExtensionPointDescriptor, ExtensionPointError, ExtensionScopeTarget,
};

/// A frozen Extension is an inert manifest plus staged data. It has no live Application handle.
pub struct Extension {
    pub(crate) manifest: ExtensionManifest,
    pub(crate) contributions: Vec<StagedContribution>,
}

impl Extension {
    pub fn manifest(&self) -> &ExtensionManifest {
        &self.manifest
    }
}

impl std::fmt::Debug for Extension {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Extension")
            .field("manifest", &self.manifest)
            .field("contribution_count", &self.contributions.len())
            .finish()
    }
}

/// Capability-limited builder for one inert Extension generation.
///
/// The registrar deliberately grants no Application, host, renderer, task, subscription, or live
/// registry capability. It cannot sandbox trusted Rust code from using ambient process APIs, so
/// Extension staging code is still required to avoid filesystem, network, environment, and other
/// externally visible work. Resource values remain caller-owned inside the returned [`Extension`]
/// until a complete transaction validates and commits.
///
/// ```compile_fail
/// use fret_runtime::{ExtensionId, ExtensionManifest, ExtensionRegistrar, ExtensionVersion};
///
/// let manifest = ExtensionManifest::new(
///     ExtensionId::from_u128(1),
///     "invalid",
///     ExtensionVersion::new(1, 0, 0),
/// );
/// let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
/// registrar.app_mut();
/// ```
///
/// ```compile_fail
/// # use fret_runtime::{ExtensionId, ExtensionManifest, ExtensionRegistrar, ExtensionVersion};
/// # let manifest = ExtensionManifest::new(
/// #     ExtensionId::from_u128(1),
/// #     "invalid",
/// #     ExtensionVersion::new(1, 0, 0),
/// # );
/// let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
/// registrar.spawn(async {});
/// ```
///
/// ```compile_fail
/// # use fret_runtime::{ExtensionId, ExtensionManifest, ExtensionRegistrar, ExtensionVersion};
/// # let manifest = ExtensionManifest::new(
/// #     ExtensionId::from_u128(1),
/// #     "invalid",
/// #     ExtensionVersion::new(1, 0, 0),
/// # );
/// let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
/// registrar.subscribe("events");
/// ```
///
/// ```compile_fail
/// # use fret_runtime::{ExtensionId, ExtensionManifest, ExtensionRegistrar, ExtensionVersion};
/// # let manifest = ExtensionManifest::new(
/// #     ExtensionId::from_u128(1),
/// #     "invalid",
/// #     ExtensionVersion::new(1, 0, 0),
/// # );
/// let mut registrar = ExtensionRegistrar::new(manifest).unwrap();
/// registrar.registry_mut();
/// ```
pub struct ExtensionRegistrar {
    manifest: ExtensionManifest,
    contributions: Vec<StagedContribution>,
    contribution_ids: HashSet<ContributionId>,
}

impl ExtensionRegistrar {
    /// Validate the immutable manifest before any caller-owned contribution can be staged.
    ///
    /// Keeping manifest validation at construction time means [`Self::finish`] cannot consume
    /// staged typed values on a local validation error. A caller either receives a registrar it
    /// can continue to use or retains the original manifest ownership on failure.
    pub fn new(mut manifest: ExtensionManifest) -> Result<Self, ExtensionManifestError> {
        manifest.validate()?;
        Ok(Self {
            manifest,
            contributions: Vec::new(),
            contribution_ids: HashSet::new(),
        })
    }

    pub fn provide_resource<T: 'static>(
        &mut self,
        contribution: ContributionId,
        target: ExtensionScopeTarget,
        resource: Resource<T>,
        value: T,
    ) -> Result<(), Box<RejectedResourceContribution<T>>> {
        if let Err(reason) = self.validate_contribution_id(contribution) {
            return Err(Box::new(RejectedResourceContribution::new(
                contribution,
                reason,
                value,
            )));
        }
        if let Err(reason) = resource.validate() {
            return Err(Box::new(RejectedResourceContribution::new(
                contribution,
                ExtensionStageError::Resource(reason),
                value,
            )));
        }
        if let Err(reason) = resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.manifest.id()))
        {
            return Err(Box::new(RejectedResourceContribution::new(
                contribution,
                ExtensionStageError::Resource(reason),
                value,
            )));
        }
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Resource(StagedResource {
                contribution,
                target,
                descriptor: OwnedResourceDescriptor::from_resource(resource),
                type_id: TypeId::of::<T>(),
                value: Some(StagedResourceValue::Unadmitted(Box::new(value))),
                migration: None,
            }));
        Ok(())
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "U8a will expose the focused Resource authoring wrapper after U9a closes"
        )
    )]
    pub(crate) fn provide_migratable_resource<T: 'static>(
        &mut self,
        contribution: ContributionId,
        target: ExtensionScopeTarget,
        resource: Resource<T>,
        value: T,
        migration: TypedResourceMigrationCodec<T>,
    ) -> Result<(), Box<RejectedMigratableResourceContribution<T>>> {
        if let Err(reason) = self.validate_contribution_id(contribution) {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                contribution,
                reason,
                value,
                migration,
            )));
        }
        if let Err(reason) = resource.validate() {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                contribution,
                ExtensionStageError::Resource(reason),
                value,
                migration,
            )));
        }
        if let Err(reason) = resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.manifest.id()))
        {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                contribution,
                ExtensionStageError::Resource(reason),
                value,
                migration,
            )));
        }
        if let Err(reason) = migration.validate(resource) {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                contribution,
                ExtensionStageError::Migration(reason),
                value,
                migration,
            )));
        }
        let migration = migration
            .erase(resource)
            .expect("a validated Resource migration codec must erase infallibly");
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Resource(StagedResource {
                contribution,
                target,
                descriptor: OwnedResourceDescriptor::from_resource(resource),
                type_id: TypeId::of::<T>(),
                value: Some(StagedResourceValue::Unadmitted(Box::new(value))),
                migration: Some(StagedResourceMigrationCodec::Unadmitted(migration)),
            }));
        Ok(())
    }

    pub fn command(
        &mut self,
        contribution: ContributionId,
        command: CommandId,
        metadata: CommandMeta,
        mode: ContributionMode,
    ) -> Result<(), ExtensionStageError> {
        self.validate_contribution_id(contribution)?;
        if command.as_str().trim().is_empty() {
            return Err(ExtensionStageError::InvalidCommandId);
        }
        if mode == ContributionMode::Multiple {
            return Err(ExtensionStageError::InvalidContributionMode { contribution });
        }
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Command(CommandContribution {
                contribution,
                command,
                metadata,
                mode,
            }));
        Ok(())
    }

    pub fn keymap_binding(
        &mut self,
        contribution: ContributionId,
        priority: i32,
        binding: Binding,
        mode: ContributionMode,
    ) -> Result<(), ExtensionStageError> {
        self.validate_contribution_id(contribution)?;
        if binding.sequence.is_empty()
            || binding
                .command
                .as_ref()
                .is_some_and(|command| command.as_str().trim().is_empty())
            || binding
                .when
                .as_ref()
                .is_some_and(|when| when.validate().is_err())
        {
            return Err(ExtensionStageError::InvalidKeymapBinding { contribution });
        }
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Keymap(KeymapContribution {
                contribution,
                priority,
                binding,
                mode,
            }));
        Ok(())
    }

    pub fn menu(
        &mut self,
        contribution: ContributionId,
        priority: i32,
        menu: Menu,
        mode: ContributionMode,
    ) -> Result<(), ExtensionStageError> {
        self.validate_contribution_id(contribution)?;
        validate_menu(&menu).map_err(|_| ExtensionStageError::InvalidMenu { contribution })?;
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Menu(MenuContribution {
                contribution,
                priority,
                menu,
                mode,
            }));
        Ok(())
    }

    pub fn extension_point<T>(
        &mut self,
        contribution: ContributionId,
        point: ExtensionPoint<T>,
    ) -> Result<(), ExtensionStageError> {
        self.validate_contribution_id(contribution)?;
        let descriptor = point.descriptor();
        descriptor.validate()?;
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::PointDeclaration(PointDeclaration {
                contribution,
                descriptor,
            }));
        Ok(())
    }

    pub fn contribute<T: Serialize>(
        &mut self,
        contribution: ContributionId,
        target: ExtensionScopeTarget,
        point: ExtensionPoint<T>,
        priority: i32,
        mode: ContributionMode,
        value: &T,
    ) -> Result<(), ExtensionStageError> {
        self.validate_contribution_id(contribution)?;
        let descriptor = point.descriptor();
        descriptor.validate()?;
        match (descriptor.cardinality, mode) {
            (ExtensionPointCardinality::Exclusive, ContributionMode::Multiple)
            | (ExtensionPointCardinality::Multiple, ContributionMode::Exclusive)
            | (ExtensionPointCardinality::Multiple, ContributionMode::Override { .. }) => {
                return Err(ExtensionStageError::InvalidContributionMode { contribution });
            }
            (ExtensionPointCardinality::Exclusive, _)
            | (ExtensionPointCardinality::Multiple, ContributionMode::Multiple) => {}
        }
        let payload = serde_json::to_vec(value).map_err(|error| ExtensionStageError::Codec {
            contribution,
            message: Arc::from(error.to_string()),
        })?;
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::PointEntry(PointContribution {
                contribution,
                target,
                point: descriptor,
                priority,
                mode,
                payload: Arc::from(payload),
            }));
        Ok(())
    }

    pub fn declare_owned_capability(
        &mut self,
        contribution: ContributionId,
        kind: ExtensionContributionKind,
    ) -> Result<(), ExtensionStageError> {
        if !matches!(
            kind,
            ExtensionContributionKind::Handler
                | ExtensionContributionKind::Task
                | ExtensionContributionKind::Subscription
        ) {
            return Err(ExtensionStageError::InvalidCapabilityKind { kind });
        }
        self.validate_contribution_id(contribution)?;
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Capability(CapabilityContribution {
                contribution,
                kind,
            }));
        Ok(())
    }

    pub fn finish(mut self) -> Extension {
        let declarations = self
            .contributions
            .iter()
            .map(|contribution| {
                ExtensionContributionDeclaration::new(contribution.id(), contribution.kind())
            })
            .collect();
        self.manifest.freeze_contributions(declarations);
        Extension {
            manifest: self.manifest,
            contributions: self.contributions,
        }
    }

    fn validate_contribution_id(
        &self,
        contribution: ContributionId,
    ) -> Result<(), ExtensionStageError> {
        if contribution.is_nil() {
            return Err(ExtensionStageError::InvalidContributionId { contribution });
        }
        if self.contribution_ids.contains(&contribution) {
            return Err(ExtensionStageError::DuplicateContribution { contribution });
        }
        Ok(())
    }
}

pub(crate) enum StagedContribution {
    Resource(StagedResource),
    Command(CommandContribution),
    Keymap(KeymapContribution),
    Menu(MenuContribution),
    PointDeclaration(PointDeclaration),
    PointEntry(PointContribution),
    Capability(CapabilityContribution),
}

impl StagedContribution {
    pub(crate) fn id(&self) -> ContributionId {
        match self {
            Self::Resource(value) => value.contribution,
            Self::Command(value) => value.contribution,
            Self::Keymap(value) => value.contribution,
            Self::Menu(value) => value.contribution,
            Self::PointDeclaration(value) => value.contribution,
            Self::PointEntry(value) => value.contribution,
            Self::Capability(value) => value.contribution,
        }
    }

    pub(crate) fn kind(&self) -> ExtensionContributionKind {
        match self {
            Self::Resource(_) => ExtensionContributionKind::Resource,
            Self::Command(_) => ExtensionContributionKind::Command,
            Self::Keymap(_) => ExtensionContributionKind::Keymap,
            Self::Menu(_) => ExtensionContributionKind::Menu,
            Self::PointDeclaration(_) => ExtensionContributionKind::ExtensionPoint,
            Self::PointEntry(_) => ExtensionContributionKind::ExtensionPointEntry,
            Self::Capability(value) => value.kind,
        }
    }
}

pub(crate) struct StagedResource {
    pub(crate) contribution: ContributionId,
    pub(crate) target: ExtensionScopeTarget,
    pub(crate) descriptor: OwnedResourceDescriptor,
    pub(crate) type_id: TypeId,
    value: Option<StagedResourceValue>,
    migration: Option<StagedResourceMigrationCodec>,
}

enum StagedResourceValue {
    Unadmitted(Box<dyn Any>),
    Admitted(TransferableCodeCarrier<Box<dyn Any>>),
}

enum StagedResourceMigrationCodec {
    Unadmitted(ErasedResourceMigrationCodec),
    Admitted(TransferableCodeCarrier<ErasedResourceMigrationCodec>),
}

impl StagedResource {
    pub(crate) fn take_unadmitted_value(&mut self) -> Box<dyn Any> {
        match self
            .value
            .take()
            .expect("a staged Resource retains one value until commit")
        {
            StagedResourceValue::Unadmitted(value) => value,
            StagedResourceValue::Admitted(carrier) => {
                self.value = Some(StagedResourceValue::Admitted(carrier));
                panic!("a staged Resource value can be admitted only once")
            }
        }
    }

    pub(crate) fn admit_value(&mut self, carrier: TransferableCodeCarrier<Box<dyn Any>>) {
        assert!(
            self.value.is_none(),
            "a staged Resource admission consumes its unadmitted value first"
        );
        self.value = Some(StagedResourceValue::Admitted(carrier));
    }

    pub(crate) fn release_value_admission(&mut self) -> bool {
        let state = self
            .value
            .take()
            .expect("a staged Resource retains one value until commit");
        let (value, released) = match state {
            StagedResourceValue::Unadmitted(value) => (value, true),
            StagedResourceValue::Admitted(carrier) => match carrier.release_value_without_reap() {
                TransferableCodeCarrierRelease::Released(value) => (value, true),
                TransferableCodeCarrierRelease::AccountingFault(value) => (value, false),
            },
        };
        self.value = Some(StagedResourceValue::Unadmitted(value));
        released
    }

    pub(crate) fn take_unadmitted_migration_codec(
        &mut self,
    ) -> Option<ErasedResourceMigrationCodec> {
        match self.migration.take() {
            None => None,
            Some(StagedResourceMigrationCodec::Unadmitted(codec)) => Some(codec),
            Some(StagedResourceMigrationCodec::Admitted(carrier)) => {
                self.migration = Some(StagedResourceMigrationCodec::Admitted(carrier));
                panic!("a staged Resource migration codec can be admitted only once")
            }
        }
    }

    pub(crate) fn admit_migration_codec(
        &mut self,
        carrier: TransferableCodeCarrier<ErasedResourceMigrationCodec>,
    ) {
        assert!(
            self.migration.is_none(),
            "a staged Resource codec admission consumes its unadmitted codec first"
        );
        self.migration = Some(StagedResourceMigrationCodec::Admitted(carrier));
    }

    pub(crate) fn release_migration_codec_admission(&mut self) -> bool {
        let Some(state) = self.migration.take() else {
            return true;
        };
        let (codec, released) = match state {
            StagedResourceMigrationCodec::Unadmitted(codec) => (codec, true),
            StagedResourceMigrationCodec::Admitted(carrier) => {
                match carrier.release_value_without_reap() {
                    TransferableCodeCarrierRelease::Released(codec) => (codec, true),
                    TransferableCodeCarrierRelease::AccountingFault(codec) => (codec, false),
                }
            }
        };
        self.migration = Some(StagedResourceMigrationCodec::Unadmitted(codec));
        released
    }

    pub(crate) fn take_registered_value(
        &mut self,
        runtime: &RuntimeInner,
        expected_origin: CodeOrigin,
    ) -> (CarrierId, Box<dyn Any>) {
        match self
            .value
            .take()
            .expect("a staged Resource retains one value until commit")
        {
            StagedResourceValue::Admitted(carrier) => {
                assert_eq!(
                    carrier.origin(),
                    expected_origin,
                    "a staged Resource carrier must belong to its opening Extension owner"
                );
                let (origin, carrier, value) = carrier.into_registered_parts(runtime);
                debug_assert_eq!(origin, expected_origin);
                (carrier, value)
            }
            StagedResourceValue::Unadmitted(value) => {
                self.value = Some(StagedResourceValue::Unadmitted(value));
                panic!("a staged Resource must be admitted before commit")
            }
        }
    }

    pub(crate) fn take_value_carrier_for_discard(
        &mut self,
    ) -> Option<TransferableCodeCarrier<Box<dyn Any>>> {
        let state = self.value.take()?;
        match state {
            StagedResourceValue::Admitted(carrier) => Some(carrier),
            StagedResourceValue::Unadmitted(value) => {
                self.value = Some(StagedResourceValue::Unadmitted(value));
                None
            }
        }
    }

    pub(crate) fn take_migration_codec_carrier_for_discard(
        &mut self,
    ) -> Option<TransferableCodeCarrier<ErasedResourceMigrationCodec>> {
        let state = self.migration.take()?;
        match state {
            StagedResourceMigrationCodec::Admitted(carrier) => Some(carrier),
            StagedResourceMigrationCodec::Unadmitted(codec) => {
                self.migration = Some(StagedResourceMigrationCodec::Unadmitted(codec));
                None
            }
        }
    }

    pub(crate) fn take_registered_migration_codec(
        &mut self,
        expected_origin: CodeOrigin,
    ) -> Option<TransferableCodeCarrier<ErasedResourceMigrationCodec>> {
        match self.migration.take() {
            None => None,
            Some(StagedResourceMigrationCodec::Admitted(carrier)) => {
                assert_eq!(
                    carrier.origin(),
                    expected_origin,
                    "a staged Resource migration codec must belong to its opening Extension owner"
                );
                Some(carrier)
            }
            Some(StagedResourceMigrationCodec::Unadmitted(codec)) => {
                self.migration = Some(StagedResourceMigrationCodec::Unadmitted(codec));
                panic!("a staged Resource migration codec must be admitted before commit")
            }
        }
    }

    pub(crate) fn admitted_migration_codec(
        &self,
        expected_origin: CodeOrigin,
    ) -> Option<&ErasedResourceMigrationCodec> {
        match self.migration.as_ref()? {
            StagedResourceMigrationCodec::Admitted(carrier) => {
                assert_eq!(
                    carrier.origin(),
                    expected_origin,
                    "a staged Resource migration codec must belong to its opening Extension owner"
                );
                Some(carrier.value_ref())
            }
            StagedResourceMigrationCodec::Unadmitted(_) => {
                panic!("a staged Resource migration codec must be admitted before invocation")
            }
        }
    }

    pub(crate) fn replace_admitted_value(
        &mut self,
        expected_origin: CodeOrigin,
        replacement: Box<dyn Any>,
    ) -> Box<dyn Any> {
        assert_eq!(
            replacement.as_ref().type_id(),
            self.type_id,
            "a decoded Resource value must match its staged declaration"
        );
        match self
            .value
            .as_mut()
            .expect("a staged Resource retains one value until commit")
        {
            StagedResourceValue::Admitted(carrier) => {
                assert_eq!(
                    carrier.origin(),
                    expected_origin,
                    "a staged Resource carrier must belong to its opening Extension owner"
                );
                carrier.replace_value(replacement)
            }
            StagedResourceValue::Unadmitted(_) => {
                panic!("a staged Resource must be admitted before migration decode")
            }
        }
    }

    pub(crate) fn migration_descriptor(&self) -> Option<&OwnedResourceMigrationCodecDescriptor> {
        match self.migration.as_ref()? {
            StagedResourceMigrationCodec::Unadmitted(codec) => Some(codec.descriptor()),
            StagedResourceMigrationCodec::Admitted(carrier) => {
                Some(carrier.value_ref().descriptor())
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn value_is_admitted(&self) -> bool {
        matches!(self.value, Some(StagedResourceValue::Admitted(_)))
    }

    #[cfg(test)]
    pub(crate) fn migration_is_admitted(&self) -> bool {
        matches!(
            self.migration,
            Some(StagedResourceMigrationCodec::Admitted(_))
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommandContribution {
    pub(crate) contribution: ContributionId,
    pub(crate) command: CommandId,
    pub(crate) metadata: CommandMeta,
    pub(crate) mode: ContributionMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeymapContribution {
    pub(crate) contribution: ContributionId,
    pub(crate) priority: i32,
    pub(crate) binding: Binding,
    pub(crate) mode: ContributionMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuContribution {
    pub(crate) contribution: ContributionId,
    pub(crate) priority: i32,
    pub(crate) menu: Menu,
    pub(crate) mode: ContributionMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PointDeclaration {
    pub(crate) contribution: ContributionId,
    pub(crate) descriptor: ExtensionPointDescriptor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PointContribution {
    pub(crate) contribution: ContributionId,
    pub(crate) target: ExtensionScopeTarget,
    pub(crate) point: ExtensionPointDescriptor,
    pub(crate) priority: i32,
    pub(crate) mode: ContributionMode,
    pub(crate) payload: Arc<[u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CapabilityContribution {
    pub(crate) contribution: ContributionId,
    pub(crate) kind: ExtensionContributionKind,
}

/// A Resource contribution rejected before the registrar takes ownership of its typed value.
pub struct RejectedResourceContribution<T> {
    contribution: ContributionId,
    reason: ExtensionStageError,
    value: T,
}

impl<T> RejectedResourceContribution<T> {
    fn new(contribution: ContributionId, reason: ExtensionStageError, value: T) -> Self {
        Self {
            contribution,
            reason,
            value,
        }
    }

    pub const fn contribution(&self) -> ContributionId {
        self.contribution
    }

    pub fn reason(&self) -> &ExtensionStageError {
        &self.reason
    }

    pub fn into_value(self) -> T {
        self.value
    }
}

impl<T> std::fmt::Debug for RejectedResourceContribution<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedResourceContribution")
            .field("contribution", &self.contribution)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U8a will expose the focused Resource authoring wrapper after U9a closes"
    )
)]
pub(crate) struct RejectedMigratableResourceContribution<T> {
    contribution: ContributionId,
    reason: ExtensionStageError,
    value: T,
    migration: TypedResourceMigrationCodec<T>,
}

#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "U8a will expose the focused Resource authoring wrapper after U9a closes"
    )
)]
impl<T> RejectedMigratableResourceContribution<T> {
    fn new(
        contribution: ContributionId,
        reason: ExtensionStageError,
        value: T,
        migration: TypedResourceMigrationCodec<T>,
    ) -> Self {
        Self {
            contribution,
            reason,
            value,
            migration,
        }
    }

    #[cfg(test)]
    pub(crate) fn into_parts(
        self,
    ) -> (
        ContributionId,
        ExtensionStageError,
        T,
        TypedResourceMigrationCodec<T>,
    ) {
        (self.contribution, self.reason, self.value, self.migration)
    }
}

impl<T> std::fmt::Debug for RejectedMigratableResourceContribution<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedMigratableResourceContribution")
            .field("contribution", &self.contribution)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionStageError {
    #[error(transparent)]
    Manifest(#[from] ExtensionManifestError),
    #[error(transparent)]
    Point(#[from] ExtensionPointError),
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(transparent)]
    Migration(#[from] crate::resource::ResourceMigrationError),
    #[error("invalid nil contribution ID {contribution}")]
    InvalidContributionId { contribution: ContributionId },
    #[error("duplicate contribution ID {contribution}")]
    DuplicateContribution { contribution: ContributionId },
    #[error("command ID must not be empty")]
    InvalidCommandId,
    #[error("contribution {contribution} uses a mode incompatible with its contribution family")]
    InvalidContributionMode { contribution: ContributionId },
    #[error("contribution {contribution} could not be encoded: {message}")]
    Codec {
        contribution: ContributionId,
        message: Arc<str>,
    },
    #[error("{kind:?} is not a deferred owner capability declaration")]
    InvalidCapabilityKind { kind: ExtensionContributionKind },
    #[error("contribution {contribution} contains an invalid keymap binding")]
    InvalidKeymapBinding { contribution: ContributionId },
    #[error("contribution {contribution} contains an invalid menu descriptor")]
    InvalidMenu { contribution: ContributionId },
}

fn validate_menu(menu: &Menu) -> Result<(), ()> {
    if menu.title.trim().is_empty() {
        return Err(());
    }
    fn validate_items(items: &[crate::menu::MenuItem]) -> Result<(), ()> {
        for item in items {
            match item {
                crate::menu::MenuItem::Command { command, when, .. } => {
                    if command.as_str().trim().is_empty()
                        || when.as_ref().is_some_and(|when| when.validate().is_err())
                    {
                        return Err(());
                    }
                }
                crate::menu::MenuItem::Label { title }
                | crate::menu::MenuItem::Submenu { title, .. }
                | crate::menu::MenuItem::SystemMenu { title, .. }
                    if title.trim().is_empty() =>
                {
                    return Err(());
                }
                crate::menu::MenuItem::Submenu { when, items, .. } => {
                    if when.as_ref().is_some_and(|when| when.validate().is_err()) {
                        return Err(());
                    }
                    validate_items(items)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
    validate_items(&menu.items)
}

#[cfg(test)]
mod tests {
    use super::{ExtensionStageError, validate_menu};
    use crate::ExtensionId;
    use crate::WhenExpr;
    use crate::extension::{
        ContributionId, ExtensionContributionKind, ExtensionManifest, ExtensionRegistrar,
        ExtensionScopeTarget, ExtensionVersion,
    };
    use crate::menu::{Menu, MenuItem};
    use crate::resource::{
        Resource, ResourceError, ResourceId, ResourceMigrationError, ResourceProviderAuthority,
        ResourceScopes, TypedResourceMigrationCodec,
    };
    use std::sync::Arc;

    #[test]
    fn rejects_invalid_submenu_when_expression() {
        let invalid_when = WhenExpr::parse("unknown.context")
            .expect("the parser accepts an expression before semantic validation");
        let menu = Menu {
            title: Arc::from("File"),
            role: None,
            mnemonic: None,
            items: vec![MenuItem::Submenu {
                title: Arc::from("Recent"),
                when: Some(invalid_when),
                items: Vec::new(),
            }],
        };

        assert!(validate_menu(&menu).is_err());
    }

    #[test]
    fn defers_only_runtime_owned_code_capabilities() {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            ExtensionId::from_u128(0x9f1),
            "capability-test",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();

        registrar
            .declare_owned_capability(
                ContributionId::from_u128(0x9f2),
                ExtensionContributionKind::Task,
            )
            .unwrap();
        registrar
            .declare_owned_capability(
                ContributionId::from_u128(0x9f3),
                ExtensionContributionKind::Subscription,
            )
            .unwrap();
        assert_eq!(
            registrar.declare_owned_capability(
                ContributionId::from_u128(0x9f4),
                ExtensionContributionKind::Registry,
            ),
            Err(ExtensionStageError::InvalidCapabilityKind {
                kind: ExtensionContributionKind::Registry,
            })
        );
    }

    #[test]
    fn rejected_migratable_resource_returns_the_original_value_and_codec() {
        let mut registrar = ExtensionRegistrar::new(ExtensionManifest::new(
            ExtensionId::from_u128(0x9f10),
            "migration-rejection-test",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let resource_id = ResourceId::from_u128(0x9f11);
        let transient =
            Resource::transient(resource_id, "migration-rejection", ResourceScopes::APP)
                .provided_by_extension(ExtensionId::from_u128(0x9f10));
        let retained =
            Resource::snapshot_bytes(resource_id, "migration-rejection", 1, ResourceScopes::APP)
                .provided_by_extension(ExtensionId::from_u128(0x9f10));
        let codec = TypedResourceMigrationCodec::new(
            [],
            |value: &u32| Ok(value.to_le_bytes().to_vec()),
            |_, _| Ok(0_u32),
        );

        let rejected = registrar
            .provide_migratable_resource(
                ContributionId::from_u128(0x9f12),
                ExtensionScopeTarget::App,
                transient,
                41_u32,
                codec,
            )
            .unwrap_err();
        let (contribution, reason, value, codec) = rejected.into_parts();

        assert_eq!(contribution, ContributionId::from_u128(0x9f12));
        assert!(matches!(
            reason,
            ExtensionStageError::Migration(ResourceMigrationError::SnapshotNotAllowed {
                resource
            }) if resource == resource_id
        ));
        assert_eq!(value, 41);
        codec.erase(retained).unwrap();
    }

    #[test]
    fn resource_staging_requires_the_exact_declaring_extension_and_returns_rejected_values() {
        const DECLARING_EXTENSION: ExtensionId = ExtensionId::from_u128(0x9f20);
        const UNRELATED_EXTENSION: ExtensionId = ExtensionId::from_u128(0x9f21);
        let resource = Resource::transient(
            ResourceId::from_u128(0x9f22),
            "provider-authority-test",
            ResourceScopes::APP,
        )
        .provided_by_extension(DECLARING_EXTENSION);

        let mut declaring = ExtensionRegistrar::new(ExtensionManifest::new(
            DECLARING_EXTENSION,
            "declaring-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        declaring
            .provide_resource(
                ContributionId::from_u128(0x9f23),
                ExtensionScopeTarget::App,
                resource,
                41_u32,
            )
            .unwrap();

        let mut unrelated = ExtensionRegistrar::new(ExtensionManifest::new(
            UNRELATED_EXTENSION,
            "unrelated-extension",
            ExtensionVersion::new(1, 0, 0),
        ))
        .unwrap();
        let rejected = unrelated
            .provide_resource(
                ContributionId::from_u128(0x9f24),
                ExtensionScopeTarget::App,
                resource,
                42_u32,
            )
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            ExtensionStageError::Resource(ResourceError::ProviderAuthorityMismatch {
                resource: rejected_resource,
                expected: ResourceProviderAuthority::Extension(DECLARING_EXTENSION),
                actual: ResourceProviderAuthority::Extension(UNRELATED_EXTENSION),
            }) if *rejected_resource == resource.id()
        ));
        assert_eq!(rejected.into_value(), 42);

        let runtime_resource = Resource::transient(
            ResourceId::from_u128(0x9f25),
            "runtime-provider-authority-test",
            ResourceScopes::APP,
        );
        let rejected = unrelated
            .provide_resource(
                ContributionId::from_u128(0x9f26),
                ExtensionScopeTarget::App,
                runtime_resource,
                43_u32,
            )
            .unwrap_err();
        assert!(matches!(
            rejected.reason(),
            ExtensionStageError::Resource(ResourceError::ProviderAuthorityMismatch {
                resource: rejected_resource,
                expected: ResourceProviderAuthority::Runtime,
                actual: ResourceProviderAuthority::Extension(UNRELATED_EXTENSION),
            }) if *rejected_resource == runtime_resource.id()
        ));
        assert_eq!(rejected.into_value(), 43);
    }
}
