use std::any::{Any, TypeId};
use std::collections::HashMap;

use super::{Application, LegacyGlobalId};

#[derive(Default)]
pub(super) struct LegacyElementStateTypeRegistry {
    ids_by_type: HashMap<TypeId, LegacyGlobalId>,
}

impl LegacyElementStateTypeRegistry {
    pub(super) fn advance_code_epoch(&mut self) {
        self.ids_by_type.clear();
    }

    fn id_for_type(&mut self, type_id: TypeId) -> LegacyGlobalId {
        *self
            .ids_by_type
            .entry(type_id)
            .or_insert_with(LegacyGlobalId::allocate)
    }

    fn id_for_type_if_registered(&self, type_id: TypeId) -> Option<LegacyGlobalId> {
        self.ids_by_type.get(&type_id).copied()
    }
}

impl Application {
    /// Allocates a code-free kind for temporary legacy element state without retaining its name.
    #[doc(hidden)]
    pub fn legacy_element_state_kind_id<T: Any>(&mut self) -> LegacyGlobalId {
        self.legacy_element_state_types
            .id_for_type(TypeId::of::<T>())
    }

    /// Resolves temporary legacy element-state identity without extending its type registry.
    #[doc(hidden)]
    pub fn legacy_element_state_kind_id_if_registered<T: Any>(&self) -> Option<LegacyGlobalId> {
        self.legacy_element_state_types
            .id_for_type_if_registered(TypeId::of::<T>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    struct Counter(u32);

    #[test]
    fn identity_is_epoch_scoped_and_keeps_no_type_name() {
        let mut app = Application::new();

        assert_eq!(
            app.legacy_element_state_kind_id_if_registered::<Counter>(),
            None
        );
        let first = app.legacy_element_state_kind_id::<Counter>();
        assert_eq!(
            app.legacy_element_state_kind_id_if_registered::<Counter>(),
            Some(first)
        );
        assert_eq!(app.legacy_global_type_name(first), None);

        let mut replacement = Application::new();
        let replacement_id = replacement.legacy_element_state_kind_id::<Counter>();
        assert_ne!(replacement_id, first);

        let previous_epoch = app.code_epoch();
        let next_epoch = app.advance_code_epoch_after_zero().unwrap();
        assert_ne!(next_epoch, previous_epoch);
        assert_eq!(
            app.legacy_element_state_kind_id_if_registered::<Counter>(),
            None
        );
        let next = app.legacy_element_state_kind_id::<Counter>();
        assert_ne!(next, first);
    }
}
