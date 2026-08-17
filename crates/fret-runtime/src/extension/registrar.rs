use std::any::{Any, TypeId};
use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;

use crate::CommandId;
use crate::application::RuntimeInner;
use crate::census::{CarrierId, TransferableCodeCarrier, TransferableCodeCarrierRelease};
use crate::commands::CommandMeta;
use crate::handler::HandlerCategory;
use crate::keymap::Binding;
use crate::menu::Menu;
use crate::owner::CodeOrigin;
use crate::resource::{
    ErasedResourceMigrationCodec, OwnedResourceDescriptor, OwnedResourceMigrationCodecDescriptor,
    Resource, ResourceError, ResourceProviderAuthority, TypedResourceMigrationCodec,
};

use super::{
    ContributionMode, ExtensionContributionDeclaration, ExtensionContributionKind,
    ExtensionDependency, ExtensionManifest, ExtensionManifestError, ExtensionPoint,
    ExtensionPointCardinality, ExtensionPointDescriptor, ExtensionPointError, ExtensionScopeTarget,
    LocalContributionKey, ManagedActivationProgram, ScopeFactoryDescriptor,
    ScopeResourceMutationDescriptor, StagedManagedActivationProgram,
};

/// A frozen Extension is an inert manifest plus staged data. It has no live Application handle.
pub struct Extension {
    pub(crate) manifest: ExtensionManifest,
    pub(crate) contributions: Vec<StagedContribution>,
    pub(crate) managed_activation: Option<StagedManagedActivationProgram>,
    authoring: ExtensionAuthoring,
}

/// Code-free capability for assigning one startup Window root to an Extension session.
///
/// The value has no public constructor. It identifies only the stable Extension declaration; the
/// lifecycle resolves and validates the exact active generation immediately before root
/// allocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "bind the startup owner to one Window or omit it intentionally"]
pub struct ExtensionStartupWindowOwner {
    extension: super::ExtensionId,
}

impl ExtensionStartupWindowOwner {
    pub(crate) const fn extension_id(self) -> super::ExtensionId {
        self.extension
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExtensionAuthoring {
    MaintainerRegistrar,
    ManagedBuilder,
}

impl Extension {
    pub fn builder(
        id: super::ExtensionId,
        name: impl Into<Arc<str>>,
        version: super::ExtensionVersion,
    ) -> Result<super::ExtensionBuilder, super::ExtensionBuildError> {
        super::ExtensionBuilder::new(id, name, version)
    }

    pub const fn id(&self) -> super::ExtensionId {
        self.manifest.id()
    }

    /// Bind startup Window roots to this Extension's exact active session.
    ///
    /// The returned code-free capability is consumed only by the bounded application startup
    /// context. It grants no runtime, controller, scope, or dynamic Entity allocation authority.
    pub const fn startup_window_owner(&self) -> ExtensionStartupWindowOwner {
        ExtensionStartupWindowOwner {
            extension: self.id(),
        }
    }

    pub(crate) const fn is_managed_builder_artifact(&self) -> bool {
        matches!(self.authoring, ExtensionAuthoring::ManagedBuilder)
    }

    pub(crate) fn mark_managed_builder_artifact(&mut self) {
        self.authoring = ExtensionAuthoring::ManagedBuilder;
    }

    pub(crate) fn set_managed_activation_program(&mut self, program: ManagedActivationProgram) {
        assert_eq!(
            self.id(),
            program.extension(),
            "a managed activation program belongs to its declaring Extension"
        );
        assert!(
            self.managed_activation.is_none(),
            "one Extension generation has at most one managed activation program"
        );
        self.managed_activation = Some(StagedManagedActivationProgram::Unadmitted(program));
    }

    pub(crate) fn scope_resource_factory_preflights(
        &self,
    ) -> Vec<super::authoring::ScopeResourceFactoryPreflight> {
        self.managed_activation
            .as_ref()
            .map(StagedManagedActivationProgram::scope_resource_preflights)
            .unwrap_or_default()
    }

    pub(crate) fn take_unadmitted_managed_activation(
        &mut self,
    ) -> Option<ManagedActivationProgram> {
        let state = self.managed_activation.take()?;
        match state {
            StagedManagedActivationProgram::Unadmitted(program) => Some(program),
            StagedManagedActivationProgram::Admitted(carrier) => {
                self.managed_activation = Some(StagedManagedActivationProgram::Admitted(carrier));
                panic!("a managed Extension activation program can be admitted only once")
            }
        }
    }

    pub(crate) fn has_unadmitted_managed_activation(&self) -> bool {
        matches!(
            self.managed_activation,
            Some(StagedManagedActivationProgram::Unadmitted(_))
        )
    }

    pub(crate) fn admit_managed_activation(
        &mut self,
        carrier: TransferableCodeCarrier<ManagedActivationProgram>,
    ) {
        assert!(
            self.managed_activation.is_none(),
            "managed activation admission consumes the unadmitted program first"
        );
        self.managed_activation = Some(StagedManagedActivationProgram::Admitted(carrier));
    }

    pub(crate) fn release_managed_activation_admission(&mut self) -> bool {
        let Some(state) = self.managed_activation.take() else {
            return true;
        };
        let (program, released) = match state {
            StagedManagedActivationProgram::Unadmitted(program) => (program, true),
            StagedManagedActivationProgram::Admitted(carrier) => {
                match carrier.release_value_without_reap() {
                    TransferableCodeCarrierRelease::Released(program) => (program, true),
                    TransferableCodeCarrierRelease::AccountingFault(program) => (program, false),
                }
            }
        };
        self.managed_activation = Some(StagedManagedActivationProgram::Unadmitted(program));
        released
    }

    pub(crate) fn take_admitted_managed_activation(
        &mut self,
    ) -> Option<TransferableCodeCarrier<ManagedActivationProgram>> {
        let state = self.managed_activation.take()?;
        match state {
            StagedManagedActivationProgram::Admitted(carrier) => Some(carrier),
            StagedManagedActivationProgram::Unadmitted(program) => {
                self.managed_activation = Some(StagedManagedActivationProgram::Unadmitted(program));
                panic!("a managed Extension activation program must be admitted before commit")
            }
        }
    }

    pub(crate) fn staged_code_slots_are_empty(&self) -> bool {
        self.managed_activation.is_none()
            && self
                .contributions
                .iter()
                .all(|contribution| match contribution {
                    StagedContribution::Resource(resource) => resource.code_slots_are_empty(),
                    StagedContribution::Command(_)
                    | StagedContribution::Keymap(_)
                    | StagedContribution::Menu(_)
                    | StagedContribution::PointDeclaration(_)
                    | StagedContribution::PointEntry(_)
                    | StagedContribution::Capability(_) => true,
                })
    }
}

impl std::fmt::Debug for Extension {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Extension")
            .field("manifest", &self.manifest)
            .field("contribution_count", &self.contributions.len())
            .field(
                "managed_activation_steps",
                &self
                    .managed_activation
                    .as_ref()
                    .map(StagedManagedActivationProgram::step_count),
            )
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
    local_keys: HashSet<LocalContributionKey>,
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
            local_keys: HashSet::new(),
        })
    }

    pub(crate) fn declare_dependency(
        &mut self,
        dependency: ExtensionDependency,
    ) -> Result<(), ExtensionManifestError> {
        self.manifest.declare_dependency(dependency)
    }

    pub fn provide_resource<T: 'static>(
        &mut self,
        local_key: LocalContributionKey,
        target: ExtensionScopeTarget,
        resource: Resource<T>,
        value: T,
    ) -> Result<(), Box<RejectedResourceContribution<T>>> {
        if let Err(reason) = self.validate_local_key(local_key) {
            return Err(Box::new(RejectedResourceContribution::new(
                local_key, reason, value,
            )));
        }
        if let Err(reason) = resource.validate() {
            return Err(Box::new(RejectedResourceContribution::new(
                local_key,
                ExtensionStageError::Resource(reason),
                value,
            )));
        }
        if let Err(reason) = resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.manifest.id()))
        {
            return Err(Box::new(RejectedResourceContribution::new(
                local_key,
                ExtensionStageError::Resource(reason),
                value,
            )));
        }
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::Resource(StagedResource {
                local_key,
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
        local_key: LocalContributionKey,
        target: ExtensionScopeTarget,
        resource: Resource<T>,
        value: T,
        migration: TypedResourceMigrationCodec<T>,
    ) -> Result<(), Box<RejectedMigratableResourceContribution<T>>> {
        if let Err(reason) = self.validate_local_key(local_key) {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                local_key, reason, value, migration,
            )));
        }
        if let Err(reason) = resource.validate() {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                local_key,
                ExtensionStageError::Resource(reason),
                value,
                migration,
            )));
        }
        if let Err(reason) = resource
            .validate_provider_authority(ResourceProviderAuthority::Extension(self.manifest.id()))
        {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                local_key,
                ExtensionStageError::Resource(reason),
                value,
                migration,
            )));
        }
        if let Err(reason) = migration.validate(resource) {
            return Err(Box::new(RejectedMigratableResourceContribution::new(
                local_key,
                ExtensionStageError::Migration(reason),
                value,
                migration,
            )));
        }
        let migration = migration
            .erase(resource)
            .expect("a validated Resource migration codec must erase infallibly");
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::Resource(StagedResource {
                local_key,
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
        local_key: LocalContributionKey,
        command: CommandId,
        metadata: CommandMeta,
        mode: ContributionMode,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        if command.as_str().trim().is_empty() {
            return Err(ExtensionStageError::InvalidCommandId);
        }
        if mode == ContributionMode::Multiple {
            return Err(ExtensionStageError::InvalidContributionMode { local_key });
        }
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::Command(CommandContribution {
                local_key,
                command,
                metadata,
                mode,
            }));
        Ok(())
    }

    pub fn keymap_binding(
        &mut self,
        local_key: LocalContributionKey,
        priority: i32,
        binding: Binding,
        mode: ContributionMode,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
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
            return Err(ExtensionStageError::InvalidKeymapBinding { local_key });
        }
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::Keymap(KeymapContribution {
                local_key,
                priority,
                binding,
                mode,
            }));
        Ok(())
    }

    pub fn menu(
        &mut self,
        local_key: LocalContributionKey,
        priority: i32,
        menu: Menu,
        mode: ContributionMode,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        validate_menu(&menu).map_err(|_| ExtensionStageError::InvalidMenu { local_key })?;
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::Menu(MenuContribution {
                local_key,
                priority,
                menu,
                mode,
            }));
        Ok(())
    }

    pub fn extension_point<T>(
        &mut self,
        local_key: LocalContributionKey,
        point: ExtensionPoint<T>,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        let descriptor = point.descriptor();
        descriptor.validate()?;
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::PointDeclaration(PointDeclaration {
                local_key,
                descriptor,
            }));
        Ok(())
    }

    pub fn contribute<T: Serialize>(
        &mut self,
        local_key: LocalContributionKey,
        target: ExtensionScopeTarget,
        point: ExtensionPoint<T>,
        priority: i32,
        mode: ContributionMode,
        value: &T,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        let descriptor = point.descriptor();
        descriptor.validate()?;
        match (descriptor.cardinality, mode) {
            (ExtensionPointCardinality::Exclusive, ContributionMode::Multiple)
            | (ExtensionPointCardinality::Multiple, ContributionMode::Exclusive)
            | (ExtensionPointCardinality::Multiple, ContributionMode::Override { .. }) => {
                return Err(ExtensionStageError::InvalidContributionMode { local_key });
            }
            (ExtensionPointCardinality::Exclusive, _)
            | (ExtensionPointCardinality::Multiple, ContributionMode::Multiple) => {}
        }
        let payload = serde_json::to_vec(value).map_err(|error| ExtensionStageError::Codec {
            local_key,
            message: Arc::from(error.to_string()),
        })?;
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::PointEntry(PointContribution {
                local_key,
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
        local_key: LocalContributionKey,
        kind: ExtensionContributionKind,
    ) -> Result<(), ExtensionStageError> {
        if !matches!(
            kind,
            ExtensionContributionKind::Task | ExtensionContributionKind::Subscription
        ) {
            return Err(ExtensionStageError::InvalidCapabilityKind { kind });
        }
        self.validate_local_key(local_key)?;
        self.local_keys.insert(local_key);
        self.contributions
            .push(StagedContribution::Capability(match kind {
                ExtensionContributionKind::Task => CapabilityContribution::Task { local_key },
                ExtensionContributionKind::Subscription => {
                    CapabilityContribution::Subscription { local_key }
                }
                _ => unreachable!("validated capability kind"),
            }));
        Ok(())
    }

    /// Declare one code-free, Application-targeted unit Handler capability.
    ///
    /// The category is committed with the Extension graph so activation cannot replace an Event
    /// declaration with an Action or Command route while preserving the same fingerprint.
    pub fn declare_owned_handler(
        &mut self,
        local_key: LocalContributionKey,
        category: HandlerCategory,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        self.local_keys.insert(local_key);
        self.contributions.push(StagedContribution::Capability(
            CapabilityContribution::Handler {
                local_key,
                category,
            },
        ));
        Ok(())
    }

    /// Declare one repeatable, owner-bound per-scope factory registry.
    ///
    /// The manifest records only the stable Registry ownership kind. The exact selector remains in
    /// the committed code-free Extension record so callback code never influences graph identity.
    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    pub(crate) fn declare_scope_factory(
        &mut self,
        local_key: LocalContributionKey,
        descriptor: ScopeFactoryDescriptor,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        self.local_keys.insert(local_key);
        self.contributions.push(StagedContribution::Capability(
            CapabilityContribution::ScopeFactory {
                local_key,
                descriptor,
            },
        ));
        Ok(())
    }

    /// Declare one provider-defined operation for an existing scoped Resource factory.
    pub(crate) fn declare_scope_resource_mutation(
        &mut self,
        local_key: LocalContributionKey,
        descriptor: ScopeResourceMutationDescriptor,
    ) -> Result<(), ExtensionStageError> {
        self.validate_local_key(local_key)?;
        self.local_keys.insert(local_key);
        self.contributions.push(StagedContribution::Capability(
            CapabilityContribution::ScopeResourceMutation {
                local_key,
                descriptor,
            },
        ));
        Ok(())
    }

    pub(crate) fn scope_factory_descriptor(
        &self,
        local_key: LocalContributionKey,
    ) -> Option<&ScopeFactoryDescriptor> {
        self.contributions.iter().find_map(|contribution| {
            let StagedContribution::Capability(capability) = contribution else {
                return None;
            };
            (capability.local_key() == local_key)
                .then(|| capability.scope_factory_descriptor())
                .flatten()
        })
    }

    pub fn finish(mut self) -> Extension {
        let declarations = self
            .contributions
            .iter()
            .map(|contribution| {
                ExtensionContributionDeclaration::new(contribution.local_key(), contribution.kind())
            })
            .collect();
        self.manifest.freeze_contributions(declarations);
        Extension {
            manifest: self.manifest,
            contributions: self.contributions,
            managed_activation: None,
            authoring: ExtensionAuthoring::MaintainerRegistrar,
        }
    }

    fn validate_local_key(
        &self,
        local_key: LocalContributionKey,
    ) -> Result<(), ExtensionStageError> {
        if local_key.is_nil() {
            return Err(ExtensionStageError::InvalidLocalContributionKey {
                extension: self.manifest.id(),
                local_key,
            });
        }
        if self.local_keys.contains(&local_key) {
            return Err(ExtensionStageError::DuplicateLocalContributionKey {
                extension: self.manifest.id(),
                local_key,
            });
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
    pub(crate) fn local_key(&self) -> LocalContributionKey {
        match self {
            Self::Resource(value) => value.local_key,
            Self::Command(value) => value.local_key,
            Self::Keymap(value) => value.local_key,
            Self::Menu(value) => value.local_key,
            Self::PointDeclaration(value) => value.local_key,
            Self::PointEntry(value) => value.local_key,
            Self::Capability(value) => value.local_key(),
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
            Self::Capability(value) => value.kind(),
        }
    }
}

pub(crate) struct StagedResource {
    pub(crate) local_key: LocalContributionKey,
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

    fn code_slots_are_empty(&self) -> bool {
        self.value.is_none() && self.migration.is_none()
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
    pub(crate) local_key: LocalContributionKey,
    pub(crate) command: CommandId,
    pub(crate) metadata: CommandMeta,
    pub(crate) mode: ContributionMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeymapContribution {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) priority: i32,
    pub(crate) binding: Binding,
    pub(crate) mode: ContributionMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuContribution {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) priority: i32,
    pub(crate) menu: Menu,
    pub(crate) mode: ContributionMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PointDeclaration {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) descriptor: ExtensionPointDescriptor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PointContribution {
    pub(crate) local_key: LocalContributionKey,
    pub(crate) target: ExtensionScopeTarget,
    pub(crate) point: ExtensionPointDescriptor,
    pub(crate) priority: i32,
    pub(crate) mode: ContributionMode,
    pub(crate) payload: Arc<[u8]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CapabilityContribution {
    Handler {
        local_key: LocalContributionKey,
        category: HandlerCategory,
    },
    Task {
        local_key: LocalContributionKey,
    },
    Subscription {
        local_key: LocalContributionKey,
    },
    #[allow(
        dead_code,
        reason = "U8a focused scope-factory authoring is wired after the private registry substrate"
    )]
    ScopeFactory {
        local_key: LocalContributionKey,
        descriptor: ScopeFactoryDescriptor,
    },
    ScopeResourceMutation {
        local_key: LocalContributionKey,
        descriptor: ScopeResourceMutationDescriptor,
    },
}

impl CapabilityContribution {
    pub(crate) const fn local_key(&self) -> LocalContributionKey {
        match self {
            Self::Handler { local_key, .. }
            | Self::Task { local_key }
            | Self::Subscription { local_key }
            | Self::ScopeFactory { local_key, .. }
            | Self::ScopeResourceMutation { local_key, .. } => *local_key,
        }
    }

    pub(crate) const fn kind(&self) -> ExtensionContributionKind {
        match self {
            Self::Handler { .. } => ExtensionContributionKind::Handler,
            Self::Task { .. } => ExtensionContributionKind::Task,
            Self::Subscription { .. } => ExtensionContributionKind::Subscription,
            Self::ScopeFactory { .. } | Self::ScopeResourceMutation { .. } => {
                ExtensionContributionKind::Registry
            }
        }
    }

    pub(crate) const fn handler_category(&self) -> Option<HandlerCategory> {
        match self {
            Self::Handler { category, .. } => Some(*category),
            Self::Task { .. }
            | Self::Subscription { .. }
            | Self::ScopeFactory { .. }
            | Self::ScopeResourceMutation { .. } => None,
        }
    }

    pub(crate) const fn scope_factory_descriptor(&self) -> Option<&ScopeFactoryDescriptor> {
        match self {
            Self::ScopeFactory { descriptor, .. } => Some(descriptor),
            Self::Handler { .. }
            | Self::Task { .. }
            | Self::Subscription { .. }
            | Self::ScopeResourceMutation { .. } => None,
        }
    }

    pub(crate) const fn scope_resource_mutation_descriptor(
        &self,
    ) -> Option<&ScopeResourceMutationDescriptor> {
        match self {
            Self::ScopeResourceMutation { descriptor, .. } => Some(descriptor),
            Self::Handler { .. }
            | Self::Task { .. }
            | Self::Subscription { .. }
            | Self::ScopeFactory { .. } => None,
        }
    }
}

/// A Resource contribution rejected before the registrar takes ownership of its typed value.
pub struct RejectedResourceContribution<T> {
    local_key: LocalContributionKey,
    reason: ExtensionStageError,
    value: T,
}

impl<T> RejectedResourceContribution<T> {
    fn new(local_key: LocalContributionKey, reason: ExtensionStageError, value: T) -> Self {
        Self {
            local_key,
            reason,
            value,
        }
    }

    pub const fn local_key(&self) -> LocalContributionKey {
        self.local_key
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
            .field("local_key", &self.local_key)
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
    local_key: LocalContributionKey,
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
        local_key: LocalContributionKey,
        reason: ExtensionStageError,
        value: T,
        migration: TypedResourceMigrationCodec<T>,
    ) -> Self {
        Self {
            local_key,
            reason,
            value,
            migration,
        }
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        LocalContributionKey,
        ExtensionStageError,
        T,
        TypedResourceMigrationCodec<T>,
    ) {
        (self.local_key, self.reason, self.value, self.migration)
    }
}

impl<T> std::fmt::Debug for RejectedMigratableResourceContribution<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedMigratableResourceContribution")
            .field("local_key", &self.local_key)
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
    #[error("Extension {extension} declared the nil local contribution key {local_key}")]
    InvalidLocalContributionKey {
        extension: super::ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("Extension {extension} declared duplicate local contribution key {local_key}")]
    DuplicateLocalContributionKey {
        extension: super::ExtensionId,
        local_key: LocalContributionKey,
    },
    #[error("command ID must not be empty")]
    InvalidCommandId,
    #[error("local contribution key {local_key} uses a mode incompatible with its family")]
    InvalidContributionMode { local_key: LocalContributionKey },
    #[error("local contribution key {local_key} could not be encoded: {message}")]
    Codec {
        local_key: LocalContributionKey,
        message: Arc<str>,
    },
    #[error("{kind:?} is not a deferred owner capability declaration")]
    InvalidCapabilityKind { kind: ExtensionContributionKind },
    #[error("local contribution key {local_key} contains an invalid keymap binding")]
    InvalidKeymapBinding { local_key: LocalContributionKey },
    #[error("local contribution key {local_key} contains an invalid menu descriptor")]
    InvalidMenu { local_key: LocalContributionKey },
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
        ExtensionContributionKind, ExtensionManifest, ExtensionRegistrar, ExtensionScopeTarget,
        ExtensionVersion, LocalContributionKey,
    };
    use crate::handler::HandlerCategory;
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
                LocalContributionKey::from_u128(0x9f2),
                ExtensionContributionKind::Task,
            )
            .unwrap();
        registrar
            .declare_owned_capability(
                LocalContributionKey::from_u128(0x9f3),
                ExtensionContributionKind::Subscription,
            )
            .unwrap();
        registrar
            .declare_owned_handler(
                LocalContributionKey::from_u128(0x9f4),
                HandlerCategory::Command,
            )
            .unwrap();
        assert_eq!(
            registrar.declare_owned_capability(
                LocalContributionKey::from_u128(0x9f5),
                ExtensionContributionKind::Handler,
            ),
            Err(ExtensionStageError::InvalidCapabilityKind {
                kind: ExtensionContributionKind::Handler,
            })
        );
        assert_eq!(
            registrar.declare_owned_capability(
                LocalContributionKey::from_u128(0x9f6),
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
                LocalContributionKey::from_u128(0x9f12),
                ExtensionScopeTarget::App,
                transient,
                41_u32,
                codec,
            )
            .unwrap_err();
        let (local_key, reason, value, codec) = rejected.into_parts();

        assert_eq!(local_key, LocalContributionKey::from_u128(0x9f12));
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
                LocalContributionKey::from_u128(0x9f23),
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
                LocalContributionKey::from_u128(0x9f24),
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
                LocalContributionKey::from_u128(0x9f26),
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
