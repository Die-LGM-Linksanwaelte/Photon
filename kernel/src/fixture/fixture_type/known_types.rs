use std::sync::Arc;
use common::fixture::FixtureTypeId;
use crate::fixture::fixture_type::FixtureType;

/// All types that were used since the kernel was started, each of them only once. They are never removed, so their IDs
/// stay valid.
#[derive(Default)]
pub struct KnownTypes {
    /// The ID of a type is its index.
    types: Vec<Arc<FixtureType>>,
}

impl KnownTypes {
    /// Returns the existing type if there is an equal one.
    pub fn share(&mut self, fixture_type: FixtureType) -> Arc<FixtureType> {
        if let Some(existing) = self.types.iter().find(|existing| ***existing == fixture_type) {
            return existing.clone();
        }

        let fixture_type = Arc::new(fixture_type);
        self.types.push(fixture_type.clone());
        fixture_type
    }

    pub fn get(&self, id: FixtureTypeId) -> Option<&Arc<FixtureType>> {
        self.types.get(id.0)
    }

    /// Returns `None` if the type doesn't come from [`KnownTypes::share`].
    pub fn id_of(&self, fixture_type: &Arc<FixtureType>) -> Option<FixtureTypeId> {
        self.types.iter().position(|existing| Arc::ptr_eq(existing, fixture_type)).map(FixtureTypeId)
    }
}
