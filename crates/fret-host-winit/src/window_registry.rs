//! Generation-checked mapping between native winit windows and runtime Window identities.
//!
//! The registry is intentionally independent of `ApplicationLifecycle`. It is the event-loop
//! thread's first admission fence: duplicate bindings, stale generations, and reverse-map drift
//! are rejected before a native event can reach runtime or UI code.

use std::collections::HashMap;

use fret_core::AppWindowId;
use winit::window::WindowId;

/// Monotonic generation for one native window binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NativeWindowGeneration(u64);

impl NativeWindowGeneration {
    pub const INITIAL: Self = Self(0);

    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(next) => Some(Self(next)),
            None => None,
        }
    }
}

/// One exact native/runtime Window binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeWindowBinding {
    native: WindowId,
    application: AppWindowId,
    generation: NativeWindowGeneration,
}

impl NativeWindowBinding {
    pub const fn native(self) -> WindowId {
        self.native
    }

    pub const fn application(self) -> AppWindowId {
        self.application
    }

    pub const fn generation(self) -> NativeWindowGeneration {
        self.generation
    }
}

/// Failure to mutate the native/runtime Window bijection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowRegistryError {
    DuplicateNative {
        native: WindowId,
    },
    DuplicateApplication {
        application: AppWindowId,
    },
    MissingNative {
        native: WindowId,
    },
    GenerationMismatch {
        native: WindowId,
        expected: NativeWindowGeneration,
        actual: NativeWindowGeneration,
    },
    GenerationExhausted {
        native: WindowId,
    },
    BindingMismatch {
        native: WindowId,
        application: AppWindowId,
    },
}

/// Event-loop-owned, bidirectional native/runtime Window registry.
#[derive(Debug, Default)]
pub struct NativeWindowRegistry {
    native_to_binding: HashMap<WindowId, NativeWindowBinding>,
    application_to_native: HashMap<AppWindowId, WindowId>,
    last_generation_by_native: HashMap<WindowId, NativeWindowGeneration>,
}

impl NativeWindowRegistry {
    /// Insert one fresh binding. Both directions and the next native generation are checked before
    /// mutation.
    ///
    /// Native IDs may be reused by a platform after a Window is destroyed. The registry retains
    /// the last issued generation after unbind, so a later Window with the same raw ID cannot
    /// authenticate an event captured for the prior Window.
    pub fn bind(
        &mut self,
        native: WindowId,
        application: AppWindowId,
    ) -> Result<NativeWindowBinding, NativeWindowRegistryError> {
        if self.native_to_binding.contains_key(&native) {
            return Err(NativeWindowRegistryError::DuplicateNative { native });
        }
        if self.application_to_native.contains_key(&application) {
            return Err(NativeWindowRegistryError::DuplicateApplication { application });
        }

        let generation = match self.last_generation_by_native.get(&native).copied() {
            Some(generation) => generation
                .next()
                .ok_or(NativeWindowRegistryError::GenerationExhausted { native })?,
            None => NativeWindowGeneration::INITIAL,
        };

        let binding = NativeWindowBinding {
            native,
            application,
            generation,
        };
        self.native_to_binding.insert(native, binding);
        self.application_to_native.insert(application, native);
        self.last_generation_by_native.insert(native, generation);
        Ok(binding)
    }

    /// Replace one binding atomically after checking the current generation and both new keys.
    ///
    /// The registry, not the caller, advances the generation so an old generation cannot be
    /// reused or moved backwards accidentally.
    pub fn replace(
        &mut self,
        native: WindowId,
        expected_generation: NativeWindowGeneration,
        application: AppWindowId,
    ) -> Result<NativeWindowBinding, NativeWindowRegistryError> {
        let current = self
            .native_to_binding
            .get(&native)
            .copied()
            .ok_or(NativeWindowRegistryError::MissingNative { native })?;
        if current.generation != expected_generation {
            return Err(NativeWindowRegistryError::GenerationMismatch {
                native,
                expected: expected_generation,
                actual: current.generation,
            });
        }
        if let Some(bound_native) = self.application_to_native.get(&application)
            && *bound_native != native
        {
            return Err(NativeWindowRegistryError::DuplicateApplication { application });
        }
        let generation = current
            .generation
            .next()
            .ok_or(NativeWindowRegistryError::GenerationExhausted { native })?;

        let next = NativeWindowBinding {
            native,
            application,
            generation,
        };
        self.native_to_binding.insert(native, next);
        self.application_to_native.remove(&current.application);
        self.application_to_native.insert(application, native);
        self.last_generation_by_native.insert(native, generation);
        Ok(next)
    }

    /// Remove a binding only when the caller still owns its exact generation.
    pub fn unbind(
        &mut self,
        native: WindowId,
        expected_generation: NativeWindowGeneration,
    ) -> Result<NativeWindowBinding, NativeWindowRegistryError> {
        let current = self
            .native_to_binding
            .get(&native)
            .copied()
            .ok_or(NativeWindowRegistryError::MissingNative { native })?;
        if current.generation != expected_generation {
            return Err(NativeWindowRegistryError::GenerationMismatch {
                native,
                expected: expected_generation,
                actual: current.generation,
            });
        }
        if self.application_to_native.get(&current.application) != Some(&native) {
            return Err(NativeWindowRegistryError::BindingMismatch {
                native,
                application: current.application,
            });
        }

        self.native_to_binding.remove(&native);
        self.application_to_native.remove(&current.application);
        Ok(current)
    }

    pub fn resolve_native(&self, native: WindowId) -> Option<NativeWindowBinding> {
        self.native_to_binding.get(&native).copied()
    }

    pub fn resolve_application(&self, application: AppWindowId) -> Option<NativeWindowBinding> {
        let native = self.application_to_native.get(&application).copied()?;
        self.resolve_native(native)
    }

    /// Validate a previously captured event binding against the current registry state.
    pub fn validate(&self, binding: NativeWindowBinding) -> bool {
        self.resolve_native(binding.native) == Some(binding)
            && self.application_to_native.get(&binding.application) == Some(&binding.native)
    }

    pub fn len(&self) -> usize {
        self.native_to_binding.len()
    }

    pub fn is_empty(&self) -> bool {
        self.native_to_binding.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn native(raw: usize) -> WindowId {
        WindowId::from_raw(raw)
    }

    fn application(raw: u64) -> AppWindowId {
        AppWindowId::from(slotmap::KeyData::from_ffi(raw))
    }

    #[test]
    fn bind_and_resolve_keep_both_directions_exact() {
        let mut registry = NativeWindowRegistry::default();
        let binding = registry
            .bind(native(1), application(11))
            .expect("fresh binding");

        assert_eq!(binding.generation(), NativeWindowGeneration::INITIAL);
        assert_eq!(registry.resolve_native(native(1)), Some(binding));
        assert_eq!(registry.resolve_application(application(11)), Some(binding));
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn stale_unbind_preserves_the_live_binding() {
        let mut registry = NativeWindowRegistry::default();
        let generation = registry
            .bind(native(1), application(11))
            .expect("fresh binding")
            .generation();

        assert_eq!(
            registry.unbind(native(1), NativeWindowGeneration::new(1)),
            Err(NativeWindowRegistryError::GenerationMismatch {
                native: native(1),
                expected: NativeWindowGeneration::new(1),
                actual: generation,
            })
        );
        assert!(!registry.is_empty());
        assert!(registry.resolve_application(application(11)).is_some());
    }

    #[test]
    fn duplicate_keys_are_rejected_before_either_map_changes() {
        let mut registry = NativeWindowRegistry::default();
        registry
            .bind(native(1), application(11))
            .expect("fresh binding");

        assert_eq!(
            registry.bind(native(1), application(12)),
            Err(NativeWindowRegistryError::DuplicateNative { native: native(1) })
        );
        assert_eq!(
            registry.bind(native(2), application(11)),
            Err(NativeWindowRegistryError::DuplicateApplication {
                application: application(11)
            })
        );
        assert_eq!(registry.len(), 1);
        assert!(registry.resolve_native(native(2)).is_none());
        assert!(registry.resolve_application(application(12)).is_none());
    }

    #[test]
    fn replace_changes_generation_and_invalidates_the_old_application_key() {
        let mut registry = NativeWindowRegistry::default();
        registry
            .bind(native(1), application(11))
            .expect("fresh binding");

        let replaced = registry
            .replace(native(1), NativeWindowGeneration::INITIAL, application(12))
            .expect("exact replacement");
        assert_eq!(registry.resolve_native(native(1)), Some(replaced));
        assert!(registry.resolve_application(application(11)).is_none());
        assert_eq!(
            registry.resolve_application(application(12)),
            Some(replaced)
        );
        assert_eq!(
            registry.unbind(native(1), NativeWindowGeneration::INITIAL),
            Err(NativeWindowRegistryError::GenerationMismatch {
                native: native(1),
                expected: NativeWindowGeneration::INITIAL,
                actual: NativeWindowGeneration::new(1),
            })
        );
        assert!(!registry.validate(NativeWindowBinding {
            native: native(1),
            application: application(11),
            generation: NativeWindowGeneration::INITIAL,
        }));
        assert!(registry.validate(replaced));
    }

    #[test]
    fn exhausted_generation_rejects_without_changing_either_index() {
        let mut registry = NativeWindowRegistry::default();
        registry
            .last_generation_by_native
            .insert(native(1), NativeWindowGeneration::new(u64::MAX - 1));
        let original = registry
            .bind(native(1), application(11))
            .expect("last available generation");

        assert_eq!(
            registry.replace(
                native(1),
                NativeWindowGeneration::new(u64::MAX),
                application(12),
            ),
            Err(NativeWindowRegistryError::GenerationExhausted { native: native(1) })
        );
        assert_eq!(registry.resolve_native(native(1)), Some(original));
        assert_eq!(
            registry.resolve_application(application(11)),
            Some(original)
        );
        assert!(registry.resolve_application(application(12)).is_none());
    }

    #[test]
    fn rebind_after_unbind_advances_the_retained_native_generation() {
        let mut registry = NativeWindowRegistry::default();
        let first = registry
            .bind(native(1), application(11))
            .expect("first binding");
        registry
            .unbind(native(1), first.generation())
            .expect("exact unbind");

        let second = registry
            .bind(native(1), application(12))
            .expect("reused native ID");

        assert_eq!(
            second.generation(),
            first.generation().next().expect("next generation")
        );
        assert!(!registry.validate(first));
        assert!(registry.validate(second));
    }
}
