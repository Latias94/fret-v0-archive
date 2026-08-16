use std::collections::HashSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{ExtensionId, LocalContributionKey};

/// The portable Extension graph contract understood by this runtime generation.
pub const EXTENSION_RUNTIME_CONTRACT_VERSION: u32 = 3;

/// Semantic version for one Extension manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ExtensionVersion {
    major: u16,
    minor: u16,
    patch: u16,
}

impl ExtensionVersion {
    pub const fn new(major: u16, minor: u16, patch: u16) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    pub const fn major(self) -> u16 {
        self.major
    }

    pub const fn minor(self) -> u16 {
        self.minor
    }

    pub const fn patch(self) -> u16 {
        self.patch
    }
}

/// Version requirement for one required or optional Extension dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExtensionVersionReq {
    /// Accept any installed version.
    Any,
    /// Accept only this exact version.
    Exact(ExtensionVersion),
    /// Accept this version or a later version.
    AtLeast(ExtensionVersion),
    /// Apply caret-compatible semantics.
    ///
    /// Versions at `1.2.3` stay within major version `1`; versions at `0.2.3` stay within minor
    /// version `0.2`; and versions at `0.0.3` match only `0.0.3`.
    Compatible(ExtensionVersion),
}

impl ExtensionVersionReq {
    pub fn matches(self, version: ExtensionVersion) -> bool {
        match self {
            Self::Any => true,
            Self::Exact(expected) => version == expected,
            Self::AtLeast(minimum) => version >= minimum,
            Self::Compatible(minimum) => {
                if version < minimum {
                    return false;
                }
                if minimum.major() != 0 {
                    version.major() == minimum.major()
                } else if minimum.minor() != 0 {
                    version.major() == 0 && version.minor() == minimum.minor()
                } else {
                    version == minimum
                }
            }
        }
    }
}

/// One dependency edge declared by an Extension manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExtensionDependency {
    extension: ExtensionId,
    requirement: ExtensionVersionReq,
    optional: bool,
}

impl ExtensionDependency {
    pub const fn required(extension: ExtensionId, requirement: ExtensionVersionReq) -> Self {
        Self {
            extension,
            requirement,
            optional: false,
        }
    }

    pub const fn optional(extension: ExtensionId, requirement: ExtensionVersionReq) -> Self {
        Self {
            extension,
            requirement,
            optional: true,
        }
    }

    pub const fn extension(self) -> ExtensionId {
        self.extension
    }

    pub const fn requirement(self) -> ExtensionVersionReq {
        self.requirement
    }

    pub const fn is_optional(self) -> bool {
        self.optional
    }
}

/// Code-free category recorded for every contribution owned by an Extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExtensionContributionKind {
    Resource,
    Command,
    Keymap,
    Menu,
    ExtensionPoint,
    ExtensionPointEntry,
    Handler,
    Task,
    Subscription,
    Registry,
}

/// Required disposition when this manifest replaces an installed Extension generation.
///
/// The low-level manifest constructor defaults to [`Self::Reject`]. Reset and migration must be
/// selected deliberately so an upgrade cannot cross owner teardown while silently discarding or
/// replaying state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExtensionReplacementPolicy {
    /// Reject in-process replacement before the installed owner starts closing.
    Reject,
    /// Fully destroy the installed generation and start the replacement with fresh staged state.
    Reset,
    /// Move only declared, versioned, code-free state through one runtime-owned migration batch.
    Migrate,
}

/// Stable ownership declaration synthesized by the inert registrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ExtensionContributionDeclaration {
    local_key: LocalContributionKey,
    kind: ExtensionContributionKind,
}

impl ExtensionContributionDeclaration {
    pub const fn new(local_key: LocalContributionKey, kind: ExtensionContributionKind) -> Self {
        Self { local_key, kind }
    }

    pub const fn local_key(self) -> LocalContributionKey {
        self.local_key
    }

    pub const fn kind(self) -> ExtensionContributionKind {
        self.kind
    }
}

/// Stable, code-free metadata for one Extension generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionManifest {
    id: ExtensionId,
    name: Arc<str>,
    version: ExtensionVersion,
    runtime_contract_min: u32,
    runtime_contract_max: u32,
    priority: i32,
    replacement_policy: ExtensionReplacementPolicy,
    dependencies: Vec<ExtensionDependency>,
    contributions: Vec<ExtensionContributionDeclaration>,
}

impl ExtensionManifest {
    pub fn new(id: ExtensionId, name: impl Into<Arc<str>>, version: ExtensionVersion) -> Self {
        Self {
            id,
            name: name.into(),
            version,
            runtime_contract_min: EXTENSION_RUNTIME_CONTRACT_VERSION,
            runtime_contract_max: EXTENSION_RUNTIME_CONTRACT_VERSION,
            priority: 0,
            replacement_policy: ExtensionReplacementPolicy::Reject,
            dependencies: Vec::new(),
            contributions: Vec::new(),
        }
    }

    pub fn runtime_contract(mut self, minimum: u32, maximum: u32) -> Self {
        self.runtime_contract_min = minimum;
        self.runtime_contract_max = maximum;
        self
    }

    pub fn priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }

    pub fn replacement_policy(mut self, policy: ExtensionReplacementPolicy) -> Self {
        self.replacement_policy = policy;
        self
    }

    pub fn required_dependency(self, extension: ExtensionId) -> Self {
        self.required_dependency_version(extension, ExtensionVersionReq::Any)
    }

    pub fn required_dependency_version(
        mut self,
        extension: ExtensionId,
        requirement: ExtensionVersionReq,
    ) -> Self {
        self.dependencies
            .push(ExtensionDependency::required(extension, requirement));
        self
    }

    pub fn optional_dependency(self, extension: ExtensionId) -> Self {
        self.optional_dependency_version(extension, ExtensionVersionReq::Any)
    }

    pub fn optional_dependency_version(
        mut self,
        extension: ExtensionId,
        requirement: ExtensionVersionReq,
    ) -> Self {
        self.dependencies
            .push(ExtensionDependency::optional(extension, requirement));
        self
    }

    pub const fn id(&self) -> ExtensionId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn version(&self) -> ExtensionVersion {
        self.version
    }

    pub const fn priority_value(&self) -> i32 {
        self.priority
    }

    pub const fn replacement_policy_value(&self) -> ExtensionReplacementPolicy {
        self.replacement_policy
    }

    pub fn dependencies(&self) -> &[ExtensionDependency] {
        &self.dependencies
    }

    pub fn contributions(&self) -> &[ExtensionContributionDeclaration] {
        &self.contributions
    }

    pub(crate) fn supports_current_runtime(&self) -> bool {
        self.runtime_contract_min <= EXTENSION_RUNTIME_CONTRACT_VERSION
            && EXTENSION_RUNTIME_CONTRACT_VERSION <= self.runtime_contract_max
    }

    pub(crate) fn freeze_contributions(
        &mut self,
        mut contributions: Vec<ExtensionContributionDeclaration>,
    ) {
        contributions.sort_by_key(|contribution| contribution.local_key());
        self.contributions = contributions;
    }

    pub(crate) fn declare_dependency(
        &mut self,
        dependency: ExtensionDependency,
    ) -> Result<(), ExtensionManifestError> {
        let mut candidate = self.clone();
        candidate.dependencies.push(dependency);
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub(crate) fn validate(&mut self) -> Result<(), ExtensionManifestError> {
        if self.id.is_nil() {
            return Err(ExtensionManifestError::NilId);
        }
        if self.name.trim().is_empty() {
            return Err(ExtensionManifestError::EmptyName);
        }
        if self.runtime_contract_min == 0
            || self.runtime_contract_max == 0
            || self.runtime_contract_min > self.runtime_contract_max
        {
            return Err(ExtensionManifestError::InvalidRuntimeContract {
                minimum: self.runtime_contract_min,
                maximum: self.runtime_contract_max,
            });
        }
        let mut dependency_ids = HashSet::new();
        for dependency in &self.dependencies {
            if dependency.extension().is_nil() || dependency.extension() == self.id {
                return Err(ExtensionManifestError::InvalidDependency {
                    dependency: dependency.extension(),
                });
            }
            if !dependency_ids.insert(dependency.extension()) {
                return Err(ExtensionManifestError::DuplicateDependency {
                    dependency: dependency.extension(),
                });
            }
        }
        self.dependencies
            .sort_by_key(|dependency| dependency.extension());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatible_requirement_uses_caret_semver_boundaries() {
        assert!(
            ExtensionVersionReq::Compatible(ExtensionVersion::new(1, 2, 3))
                .matches(ExtensionVersion::new(1, 9, 0))
        );
        assert!(
            !ExtensionVersionReq::Compatible(ExtensionVersion::new(1, 2, 3))
                .matches(ExtensionVersion::new(2, 0, 0))
        );
        assert!(
            ExtensionVersionReq::Compatible(ExtensionVersion::new(0, 2, 3))
                .matches(ExtensionVersion::new(0, 2, 9))
        );
        assert!(
            !ExtensionVersionReq::Compatible(ExtensionVersion::new(0, 2, 3))
                .matches(ExtensionVersion::new(0, 3, 0))
        );
        assert!(
            ExtensionVersionReq::Compatible(ExtensionVersion::new(0, 0, 3))
                .matches(ExtensionVersion::new(0, 0, 3))
        );
        assert!(
            !ExtensionVersionReq::Compatible(ExtensionVersion::new(0, 0, 3))
                .matches(ExtensionVersion::new(0, 0, 4))
        );
        assert!(
            !ExtensionVersionReq::Compatible(ExtensionVersion::new(0, u16::MAX, 1))
                .matches(ExtensionVersion::new(1, 0, 0))
        );
        assert!(
            !ExtensionVersionReq::Compatible(ExtensionVersion::new(0, 0, u16::MAX))
                .matches(ExtensionVersion::new(0, 1, 0))
        );
        assert!(
            ExtensionVersionReq::Compatible(ExtensionVersion::new(u16::MAX, 1, 0))
                .matches(ExtensionVersion::new(u16::MAX, u16::MAX, u16::MAX))
        );
    }

    #[test]
    fn contribution_declaration_wire_uses_a_provider_local_key() {
        let declaration = ExtensionContributionDeclaration::new(
            LocalContributionKey::from_u128(0x12ab),
            ExtensionContributionKind::Task,
        );
        assert_eq!(
            serde_json::to_value(declaration).unwrap(),
            serde_json::json!({
                "local_key": "000000000000000000000000000012ab",
                "kind": "Task",
            })
        );
        assert!(
            serde_json::from_value::<ExtensionContributionDeclaration>(serde_json::json!({
                "id": "000000000000000000000000000012ab",
                "kind": "Task",
            }))
            .is_err()
        );
    }
}

/// Local manifest construction failure. No Application state is involved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionManifestError {
    #[error("ExtensionId must not be nil")]
    NilId,
    #[error("Extension name must not be empty")]
    EmptyName,
    #[error("invalid Extension runtime contract range {minimum}..={maximum}")]
    InvalidRuntimeContract { minimum: u32, maximum: u32 },
    #[error("invalid Extension dependency {dependency}")]
    InvalidDependency { dependency: ExtensionId },
    #[error("duplicate Extension dependency {dependency}")]
    DuplicateDependency { dependency: ExtensionId },
}
