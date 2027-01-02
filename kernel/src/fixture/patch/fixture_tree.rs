use common::feature_catalog::FixturePart;
use common::fixture::FixtureError;
use crate::fixture::fixture_type::FixtureType;
use crate::fixture::patch::{Fixture, FixtureId, Patch};

impl Patch {
    /// Attaches a fixture to another one, or detaches it. Everything that is attached to the fixture stays attached.
    ///
    /// # Arguments
    ///
    /// * `name`   - The name of the fixture
    /// * `parent` - The name of the fixture it should be attached to, or `None` to detach it
    ///
    /// # Errors
    ///
    /// * [`UnknownFixture`](FixtureError::UnknownFixture) – if one of the fixtures doesn't exist
    /// * [`CannotHaveChildren`](FixtureError::CannotHaveChildren) – if the GDTF of the parent doesn't allow it
    /// * [`CircularParent`](FixtureError::CircularParent) – if the fixture would contain itself
    pub fn set_parent(&mut self, name: &str, parent: Option<&str>) -> Result<(), FixtureError> {
        let (id, _) = self.find(name)?;
        let parent = parent.map(|parent| self.check_parent(id, parent)).transpose()?;

        if let Some(fixture) = self.fixtures.get_mut(&id) {
            fixture.parent = parent;
        }
        Ok(())
    }

    fn check_parent(&self, id: FixtureId, name: &str) -> Result<FixtureId, FixtureError> {
        let (parent_id, parent) = self.find(name)?;

        if !parent.fixture_type.can_have_children {
            return Err(FixtureError::CannotHaveChildren(name.to_string()));
        }
        if self.with_parents(parent_id).any(|(other, _)| other == id) {
            return Err(FixtureError::CircularParent {
                fixture: self.fixtures[&id].name.clone(), parent: name.to_string()
            });
        }
        Ok(parent_id)
    }

    /// Moves everything that is attached to a fixture one level up, so it can be removed.
    pub(super) fn release_children(&mut self, id: FixtureId) {
        let parent = self.fixtures.get(&id).and_then(|fixture| fixture.parent);

        for child in self.fixtures.values_mut().filter(|fixture| fixture.parent == Some(id)) {
            child.parent = parent;
        }
    }

    /// Finds the fixtures that are meant if the user chooses something like an attribute: the fixture itself if it has
    /// it, or else the closest ones that are attached to it, over any number of levels. It never leads to the parents,
    /// because these are other devices.
    ///
    /// Returns all possible fixtures if none of them has it, so the caller can find out what is available instead.
    ///
    /// # Arguments
    ///
    /// * `id`        - The fixture that was chosen by the user
    /// * `part`      - The chosen part of it. Nothing can be attached to a subfixture.
    /// * `is_usable` - Whether a part of a fixture has what the user has chosen
    pub fn find_targets(
        &self, id: FixtureId, part: FixturePart, is_usable: impl Fn(&FixtureType, FixturePart) -> bool
    ) -> Vec<(FixtureId, FixturePart)> {
        if part != FixturePart::Whole {
            return vec![(id, part)];
        }

        let closest = self.closest_usable(id, &|fixture| is_usable(&fixture.fixture_type, FixturePart::Whole));
        let targets = if closest.is_empty() { self.with_children(id) } else { closest };
        targets.into_iter().map(|target| (target, FixturePart::Whole)).collect()
    }

    fn closest_usable(&self, id: FixtureId, is_usable: &dyn Fn(&Fixture) -> bool) -> Vec<FixtureId> {
        if self.get(id).is_some_and(is_usable) {
            return vec![id];
        }
        self.children_of(id).into_iter().flat_map(|child| self.closest_usable(child, is_usable)).collect()
    }

    /// Returns a fixture and everything that is attached to it, over any number of levels.
    pub fn with_children(&self, id: FixtureId) -> Vec<FixtureId> {
        let children = self.children_of(id).into_iter().flat_map(|child| self.with_children(child));
        std::iter::once(id).chain(children).collect()
    }

    fn children_of(&self, id: FixtureId) -> Vec<FixtureId> {
        self.fixtures.iter().filter(|(_, fixture)| fixture.parent == Some(id)).map(|(child, _)| *child).collect()
    }

    /// Returns a fixture and everything that contains it, from the inside to the outside.
    fn with_parents(&self, id: FixtureId) -> impl Iterator<Item = (FixtureId, &Fixture)> {
        let with_id = |id| self.get(id).map(|fixture| (id, fixture));
        std::iter::successors(with_id(id), move |(_, fixture)| fixture.parent.and_then(with_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::fixture::ChannelDefinition;
    use std::sync::Arc;

    /// The fixture "house" contains "truss" and "floor", "truss" contains "spot", which contains "clamp". All of them
    /// except for "spot" are groupings.
    fn patch() -> Patch {
        let mut patch = Patch::default();
        let definition = common::fixture::FixtureType {
            name: "Spot".into(), channels: vec![ChannelDefinition { attribute: "Pan".into(), offsets: vec![0] }]
        };
        let spot = Arc::new(FixtureType::try_from(&definition).unwrap());
        patch.add(Fixture::new("spot".into(), spot, &[(0, 0)]).unwrap()).unwrap();

        for name in ["house", "truss", "floor", "clamp"] {
            patch.add(Fixture::new(name.into(), Arc::new(FixtureType::new_grouping()), &[]).unwrap()).unwrap();
        }
        for (name, parent) in [("truss", "house"), ("floor", "house"), ("spot", "truss"), ("clamp", "spot")] {
            patch.set_parent(name, Some(parent)).unwrap();
        }
        patch
    }

    fn names(patch: &Patch, ids: Vec<FixtureId>) -> Vec<&str> {
        ids.into_iter().map(|id| patch.get(id).unwrap().name.as_str()).collect()
    }

    fn targets(patch: &Patch, name: &str, attribute: &str) -> Vec<String> {
        let (id, _) = patch.find(name).unwrap();
        let targets = patch.find_targets(id, FixturePart::Whole, |fixture_type, part| {
            fixture_type.find_attribute(part, attribute).is_ok()
        });
        names(patch, targets.into_iter().map(|(id, _)| id).collect()).into_iter().map(String::from).collect()
    }

    #[test]
    fn groupings_can_contain_groupings() {
        let patch = patch();
        let (house, _) = patch.find("house").unwrap();

        assert_eq!(names(&patch, patch.with_children(house)), ["house", "truss", "spot", "clamp", "floor"]);
        assert_eq!(targets(&patch, "house", "Pan"), ["spot"]);
    }

    #[test]
    fn targets_are_never_parents() {
        let patch = patch();
        assert_eq!(targets(&patch, "clamp", "Pan"), ["clamp"]);
        assert_eq!(targets(&patch, "floor", "Pan"), ["floor"]);
    }

    #[test]
    fn circles_are_rejected() {
        let mut patch = patch();
        for parent in ["house", "truss", "clamp"] {
            let error = patch.set_parent("house", Some(parent)).unwrap_err();
            assert_eq!(error, FixtureError::CircularParent { fixture: "house".into(), parent: parent.into() });
        }

        patch.set_parent("truss", None).unwrap();
        patch.set_parent("house", Some("truss")).unwrap();
    }

    #[test]
    fn some_devices_cannot_have_children() {
        let mut patch = patch();
        let fixture_type = FixtureType { can_have_children: false, ..FixtureType::new_grouping() };
        patch.add(Fixture::new("blinder".into(), Arc::new(fixture_type), &[]).unwrap()).unwrap();

        assert_eq!(patch.set_parent("spot", Some("blinder")), Err(FixtureError::CannotHaveChildren("blinder".into())));
        // It didn't lose its parent
        assert_eq!(targets(&patch, "truss", "Pan"), ["spot"]);
    }

    #[test]
    fn children_move_up_if_their_parent_is_removed() {
        let mut patch = patch();
        patch.remove("truss").unwrap();
        assert_eq!(targets(&patch, "house", "Pan"), ["spot"]);

        patch.remove("house").unwrap();
        assert_eq!(patch.find("spot").unwrap().1.parent, None);
        assert_eq!(patch.find("clamp").unwrap().1.parent, Some(patch.find("spot").unwrap().0));
    }
}
