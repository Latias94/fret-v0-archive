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
use crate::resource::{OwnedResourceDescriptor, Resource, ResourceError};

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
        self.contribution_ids.insert(contribution);
        self.contributions
            .push(StagedContribution::Resource(StagedResource {
                contribution,
                target,
                descriptor: OwnedResourceDescriptor::from_resource(resource),
                type_id: TypeId::of::<T>(),
                value: Some(StagedResourceValue::Unadmitted(Box::new(value))),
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
}

enum StagedResourceValue {
    Unadmitted(Box<dyn Any>),
    Admitted(TransferableCodeCarrier<Box<dyn Any>>),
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

    #[cfg(test)]
    pub(crate) fn value_is_admitted(&self) -> bool {
        matches!(self.value, Some(StagedResourceValue::Admitted(_)))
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

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionStageError {
    #[error(transparent)]
    Manifest(#[from] ExtensionManifestError),
    #[error(transparent)]
    Point(#[from] ExtensionPointError),
    #[error(transparent)]
    Resource(#[from] ResourceError),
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
        ExtensionVersion,
    };
    use crate::menu::{Menu, MenuItem};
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
}
