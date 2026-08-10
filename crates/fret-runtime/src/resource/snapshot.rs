use std::sync::Arc;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::code_epoch::CodeEpoch;

use super::scope::ResourceSnapshotScope;
use super::{ResourceError, ResourceId, ResourceMigrationError, ResourceProviderAuthority};

const RESOURCE_SNAPSHOT_FORMAT_VERSION: u32 = 2;

/// Owned, code-free schema metadata carried by a Resource snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceSchemaSnapshot {
    name: String,
    version: u32,
}

impl ResourceSchemaSnapshot {
    pub(crate) fn new(name: impl Into<String>, version: u32) -> Self {
        Self {
            name: name.into(),
            version,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}

/// Versioned bytes that may survive after the old typed Resource has been dropped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResourceSnapshot {
    format_version: u32,
    resource_id: ResourceId,
    diagnostic_name: String,
    provider_authority: ResourceProviderAuthority,
    source_schema: ResourceSchemaSnapshot,
    source_epoch: u64,
    scope: ResourceSnapshotScope,
    payload: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResourceSnapshotWire {
    format_version: u32,
    resource_id: ResourceId,
    diagnostic_name: String,
    #[serde(default)]
    provider_authority: Option<ResourceProviderAuthority>,
    source_schema: ResourceSchemaSnapshot,
    source_epoch: u64,
    scope: ResourceSnapshotScope,
    payload: Vec<u8>,
}

impl ResourceSnapshot {
    pub(crate) fn new(
        resource_id: ResourceId,
        diagnostic_name: impl Into<String>,
        provider_authority: ResourceProviderAuthority,
        source_schema: ResourceSchemaSnapshot,
        source_epoch: u64,
        scope: ResourceSnapshotScope,
        payload: Vec<u8>,
    ) -> Self {
        Self {
            format_version: RESOURCE_SNAPSHOT_FORMAT_VERSION,
            resource_id,
            diagnostic_name: diagnostic_name.into(),
            provider_authority,
            source_schema,
            source_epoch,
            scope,
            payload,
        }
    }

    pub fn resource_id(&self) -> ResourceId {
        self.resource_id
    }

    pub fn diagnostic_name(&self) -> &str {
        &self.diagnostic_name
    }

    pub fn provider_authority(&self) -> ResourceProviderAuthority {
        self.provider_authority
    }

    pub fn source_schema(&self) -> &ResourceSchemaSnapshot {
        &self.source_schema
    }

    pub fn source_epoch(&self) -> u64 {
        self.source_epoch
    }

    pub fn scope(&self) -> ResourceSnapshotScope {
        self.scope
    }

    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, ResourceSnapshotWireError> {
        self.validate()?;
        serde_json::to_vec(self).map_err(ResourceSnapshotWireError::encode)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ResourceSnapshotWireError> {
        let wire: ResourceSnapshotWire =
            serde_json::from_slice(bytes).map_err(ResourceSnapshotWireError::decode)?;
        Self::from_wire(wire)
    }

    fn from_wire(wire: ResourceSnapshotWire) -> Result<Self, ResourceSnapshotWireError> {
        if wire.format_version != RESOURCE_SNAPSHOT_FORMAT_VERSION {
            return Err(ResourceSnapshotWireError::UnknownFormatVersion {
                found: wire.format_version,
            });
        }
        let provider_authority = wire
            .provider_authority
            .ok_or(ResourceSnapshotWireError::InvalidEnvelope)?;
        let snapshot = Self {
            format_version: wire.format_version,
            resource_id: wire.resource_id,
            diagnostic_name: wire.diagnostic_name,
            provider_authority,
            source_schema: wire.source_schema,
            source_epoch: wire.source_epoch,
            scope: wire.scope,
            payload: wire.payload,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    fn validate(&self) -> Result<(), ResourceSnapshotWireError> {
        if self.format_version != RESOURCE_SNAPSHOT_FORMAT_VERSION {
            return Err(ResourceSnapshotWireError::UnknownFormatVersion {
                found: self.format_version,
            });
        }
        if self.resource_id.is_nil()
            || self.diagnostic_name.trim().is_empty()
            || !self.provider_authority.is_valid()
            || self.source_schema.name.trim().is_empty()
            || self.source_schema.version == 0
            || self.source_epoch == 0
        {
            return Err(ResourceSnapshotWireError::InvalidEnvelope);
        }
        if self.scope.is_structurally_valid() {
            Ok(())
        } else {
            Err(ResourceSnapshotWireError::InvalidEnvelope)
        }
    }
}

impl<'de> Deserialize<'de> for ResourceSnapshot {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ResourceSnapshotWire::deserialize(deserializer)?;
        Self::from_wire(wire).map_err(D::Error::custom)
    }
}

/// A typed Resource codec failure with no retained callback or typed value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ResourceCodecError {
    message: Arc<str>,
}

impl ResourceCodecError {
    pub fn new(message: impl Into<Arc<str>>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceSnapshotWireError {
    #[error("failed to encode Resource snapshot: {message}")]
    Encode { message: Arc<str> },
    #[error("failed to decode Resource snapshot: {message}")]
    Decode { message: Arc<str> },
    #[error("unsupported Resource snapshot format version {found}")]
    UnknownFormatVersion { found: u32 },
    #[error("Resource snapshot envelope is invalid")]
    InvalidEnvelope,
}

impl ResourceSnapshotWireError {
    fn encode(error: serde_json::Error) -> Self {
        Self::Encode {
            message: Arc::from(error.to_string()),
        }
    }

    fn decode(error: serde_json::Error) -> Self {
        Self::Decode {
            message: Arc::from(error.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceSnapshotError {
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error("Resource snapshot codec failed: {0}")]
    Codec(#[from] ResourceCodecError),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceRestoreError {
    #[error(transparent)]
    Resource(#[from] ResourceError),
    #[error(transparent)]
    Migration(#[from] ResourceMigrationError),
    #[error(
        "Resource snapshot comes from future code epoch {source_epoch}; current epoch is {current_epoch:?}"
    )]
    SnapshotFromFutureEpoch {
        source_epoch: u64,
        current_epoch: CodeEpoch,
    },
    #[error("Resource restore codec failed: {0}")]
    Codec(#[from] ResourceCodecError),
}
