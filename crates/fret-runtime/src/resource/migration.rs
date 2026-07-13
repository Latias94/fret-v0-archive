use std::collections::HashSet;

use super::{Resource, ResourceId, ResourceRetention, ResourceSchema, ResourceSnapshot};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MigrationRoute {
    resource: ResourceId,
    source_name: String,
    source_version: u32,
    target_name: String,
    target_version: u32,
}

/// Code-free schema routes accepted by new-epoch Resource reconstruction code.
#[derive(Debug, Default, Clone)]
pub struct ResourceMigrationRegistry {
    routes: HashSet<MigrationRoute>,
}

impl ResourceMigrationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<To: 'static>(
        &mut self,
        source: ResourceSchema,
        target: Resource<To>,
    ) -> Result<(), ResourceMigrationError> {
        target
            .validate()
            .map_err(|_| ResourceMigrationError::InvalidDeclaration {
                resource: target.id(),
            })?;
        if source.name().trim().is_empty() || source.version() == 0 {
            return Err(ResourceMigrationError::InvalidDeclaration {
                resource: target.id(),
            });
        }
        if target.retention() != ResourceRetention::SnapshotBytes {
            return Err(ResourceMigrationError::SnapshotNotAllowed {
                resource: target.id(),
            });
        }
        self.routes.insert(MigrationRoute {
            resource: target.id(),
            source_name: source.name().to_owned(),
            source_version: source.version(),
            target_name: target.schema().name().to_owned(),
            target_version: target.schema().version(),
        });
        Ok(())
    }

    pub(crate) fn validate<T: 'static>(
        &self,
        snapshot: &ResourceSnapshot,
        target: Resource<T>,
    ) -> Result<(), ResourceMigrationError> {
        if snapshot.resource_id() != target.id() {
            return Err(ResourceMigrationError::ResourceMismatch {
                source_resource: snapshot.resource_id(),
                target_resource: target.id(),
            });
        }
        let identity = snapshot.source_schema().name() == target.schema().name()
            && snapshot.source_schema().version() == target.schema().version();
        if identity {
            return Ok(());
        }
        let route = MigrationRoute {
            resource: target.id(),
            source_name: snapshot.source_schema().name().to_owned(),
            source_version: snapshot.source_schema().version(),
            target_name: target.schema().name().to_owned(),
            target_version: target.schema().version(),
        };
        if self.routes.contains(&route) {
            Ok(())
        } else {
            Err(ResourceMigrationError::RouteMissing {
                resource: target.id(),
                source_schema: snapshot.source_schema().name().to_owned(),
                source_version: snapshot.source_schema().version(),
                target_schema: target.schema().name().to_owned(),
                target_version: target.schema().version(),
            })
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ResourceMigrationError {
    #[error("Resource {resource:?} has an invalid migration declaration")]
    InvalidDeclaration { resource: ResourceId },
    #[error(
        "Resource migration source {source_resource:?} does not match target {target_resource:?}"
    )]
    ResourceMismatch {
        source_resource: ResourceId,
        target_resource: ResourceId,
    },
    #[error("Resource {resource:?} is transient and cannot register a migration")]
    SnapshotNotAllowed { resource: ResourceId },
    #[error(
        "Resource {resource:?} has no migration route from {source_schema}@{source_version} to {target_schema}@{target_version}"
    )]
    RouteMissing {
        resource: ResourceId,
        source_schema: String,
        source_version: u32,
        target_schema: String,
        target_version: u32,
    },
}
