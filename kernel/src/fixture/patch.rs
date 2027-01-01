mod fixture_tree;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock};
use common::dmx_plan::{DmxPlan, PlannedChannel, ValueLayer};
use common::feature_catalog::FixturePart;
use common::fixture::{ChannelInUniverse, FixtureError, PropertyType, SimplePropertyType, MAX_CHANNEL, MAX_UNIVERSE};
use common::networking::subscription_objects::{DMXConfigForClientState, DMXConfigurationForClient};
use crate::fixture::dmx::PlanInput;
use crate::fixture::fixture_type::{Channel, FixtureType};
use crate::fixture::programmer::{ChannelValues, FixtureValues};

/// Used for all fixtures without values
static NO_VALUES: LazyLock<ChannelValues> = LazyLock::new(HashMap::new);

/// Identifies a fixture inside of the kernel. It never changes, even if the fixture gets another name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FixtureId(pub u64);

/// A single device. Its values are not part of it, because multiple programmers can have values for the same fixture.
#[derive(Debug, Clone)]
pub struct Fixture {
    pub name: String,
    /// Shared by all fixtures of the same type.
    pub fixture_type: Arc<FixtureType>,
    /// The start address of each DMX break.
    pub start_addresses: BTreeMap<u32, ChannelInUniverse>,
    /// The fixture it is attached to, for example a truss. See [`Patch::set_parent`].
    pub parent: Option<FixtureId>,
}

/// All fixtures and their addresses.
#[derive(Default)]
pub struct Patch {
    fixtures: BTreeMap<FixtureId, Fixture>,
    next_id: u64,
    /// Universes stay visible for clients after their last fixture was removed.
    universe_count: usize,
}

impl Fixture {
    /// # Errors
    ///
    /// * [`InvalidFixtureName`](FixtureError::InvalidFixtureName) – if the name is empty or contains a dot
    /// * see [`Fixture::set_addresses`]
    pub fn new(
        name: String, fixture_type: Arc<FixtureType>, addresses: &[ChannelInUniverse]
    ) -> Result<Self, FixtureError> {
        if name.is_empty() || name.contains('.') {
            return Err(FixtureError::InvalidFixtureName(name));
        }

        let mut fixture = Self { name, fixture_type, start_addresses: BTreeMap::new(), parent: None };
        fixture.set_addresses(addresses)?;

        Ok(fixture)
    }

    /// # Arguments
    ///
    /// * `addresses` - One start address for each DMX break, in ascending order of the breaks
    ///
    /// # Errors
    ///
    /// * [`WrongAddressCount`](FixtureError::WrongAddressCount) – if the number of addresses and breaks is different
    /// * [`ChannelOutOfRange`](FixtureError::ChannelOutOfRange) – if a start channel doesn't exist
    /// * [`UniverseOutOfRange`](FixtureError::UniverseOutOfRange) – if the fixture exceeds the last universe
    fn set_addresses(&mut self, addresses: &[ChannelInUniverse]) -> Result<(), FixtureError> {
        let breaks: BTreeSet<u32> = self.fixture_type.channels.iter()
            .filter(|channel| !channel.is_virtual())
            .map(|channel| channel.dmx_break)
            .collect();

        if breaks.len() != addresses.len() {
            return Err(FixtureError::WrongAddressCount { expected: breaks.len(), given: addresses.len() });
        }
        if let Some((channel, _)) = addresses.iter().find(|(channel, _)| *channel >= MAX_CHANNEL) {
            return Err(FixtureError::ChannelOutOfRange(*channel));
        }
        // Checked before the addresses of the channels are calculated, because these could overflow otherwise
        if addresses.iter().any(|(_, universe)| *universe >= MAX_UNIVERSE) {
            return Err(FixtureError::UniverseOutOfRange);
        }

        self.start_addresses = breaks.into_iter().zip(addresses.iter().copied()).collect();

        if self.channel_addresses().any(|((_, universe), ..)| universe >= MAX_UNIVERSE) {
            return Err(FixtureError::UniverseOutOfRange);
        }
        Ok(())
    }

    /// All used addresses, with their channel and its fine degree (0 is coarse)
    fn channel_addresses(&self) -> impl Iterator<Item = (ChannelInUniverse, &Channel, usize)> {
        self.fixture_type.channels.iter().flat_map(|channel| {
            channel.addresses(&self.start_addresses).into_iter().enumerate()
                .map(move |(fine_degree, address)| (address, channel, fine_degree))
        })
    }

    fn find_subfixture(&self, name: &str) -> Result<FixturePart, FixtureError> {
        self.fixture_type.find_subfixture(name).ok_or_else(|| FixtureError::UnknownSubfixture {
            fixture: self.name.clone(),
            name: name.to_string(),
            available: self.fixture_type.subfixtures.iter().map(|subfixture| subfixture.name.clone()).collect(),
        })
    }

    /// Returns the name of the fixture or one of its subfixtures, in the form that is used by [`Patch::find_part`].
    pub fn name_of(&self, part: FixturePart) -> String {
        self.fixture_type.subfixture(part)
            .map_or(self.name.clone(), |subfixture| format!("{}.{}", self.name, subfixture.name))
    }

    /// What clients should display for a channel: the attribute of its initial function, or of the first one that has
    /// any
    fn attribute_name(&self, channel: &Channel) -> String {
        channel.initial_function.into_iter().chain(0..channel.functions.len())
            .find_map(|function| channel.functions[function].attribute)
            .map_or(channel.name.clone(), |attribute| self.fixture_type.attributes[attribute].name.clone())
    }

    /// Used by clients to give all fixtures of the same type the same color
    fn type_hash(&self) -> u8 {
        let mut hasher = DefaultHasher::new();
        self.fixture_type.to_string().hash(&mut hasher);
        (hasher.finish() % 256) as u8
    }
}

impl Patch {
    pub fn fixtures(&self) -> impl Iterator<Item = &Fixture> {
        self.fixtures.values()
    }

    pub fn get(&self, id: FixtureId) -> Option<&Fixture> {
        self.fixtures.get(&id)
    }

    /// Returns the type of an existing fixture.
    pub fn type_of(&self, id: FixtureId) -> &FixtureType {
        &self.fixtures[&id].fixture_type
    }

    /// Finds a fixture or one of its subfixtures, for example `LedBar1` or `LedBar1.Pixel 5`.
    ///
    /// # Errors
    ///
    /// * [`UnknownFixture`](FixtureError::UnknownFixture) – if there is no fixture with this name
    /// * [`UnknownSubfixture`](FixtureError::UnknownSubfixture) – if the fixture has no such subfixture
    pub fn find_part(&self, name: &str) -> Result<(FixtureId, &Fixture, FixturePart), FixtureError> {
        let Some((name, part)) = name.split_once('.') else {
            return self.find(name).map(|(id, fixture)| (id, fixture, FixturePart::Whole));
        };

        let (id, fixture) = self.find(name)?;
        Ok((id, fixture, fixture.find_subfixture(part)?))
    }

    /// # Errors
    ///
    /// * [`UnknownFixture`](FixtureError::UnknownFixture) – if there is no fixture with this name
    pub fn find(&self, name: &str) -> Result<(FixtureId, &Fixture), FixtureError> {
        self.fixtures.iter()
            .find(|(_, fixture)| fixture.name == name)
            .map(|(id, fixture)| (*id, fixture))
            .ok_or_else(|| FixtureError::UnknownFixture(name.to_string()))
    }

    /// # Errors
    ///
    /// * [`FixtureNameAlreadyInUse`](FixtureError::FixtureNameAlreadyInUse) – if there is a fixture with the same name
    /// * [`ChannelAlreadyInUse`](FixtureError::ChannelAlreadyInUse) – if the fixture overlaps with another one
    pub fn add(&mut self, fixture: Fixture) -> Result<(), FixtureError> {
        if self.find(&fixture.name).is_ok() {
            return Err(FixtureError::FixtureNameAlreadyInUse(fixture.name));
        }

        let id = FixtureId(self.next_id);
        self.insert(id, fixture)?;
        self.next_id += 1;
        Ok(())
    }

    /// Moves a fixture to other start addresses, see [`Fixture::new`] for the possible errors. It stays where it is if
    /// an error occurs.
    pub fn move_fixture(&mut self, name: &str, addresses: &[ChannelInUniverse]) -> Result<(), FixtureError> {
        let (id, fixture) = self.find(name)?;
        let mut fixture = fixture.clone();
        fixture.set_addresses(addresses)?;

        self.insert(id, fixture)
    }

    /// Everything that is attached to the fixture stays, and is attached to its parent instead.
    ///
    /// # Errors
    ///
    /// * [`UnknownFixture`](FixtureError::UnknownFixture) – if there is no fixture with this name
    pub fn remove(&mut self, name: &str) -> Result<FixtureId, FixtureError> {
        let (id, _) = self.find(name)?;
        self.release_children(id);
        self.fixtures.remove(&id);

        Ok(id)
    }

    /// Adds or replaces a fixture if all of its addresses are free.
    fn insert(&mut self, id: FixtureId, fixture: Fixture) -> Result<(), FixtureError> {
        self.check_addresses(id, &fixture)?;

        let last_universe = fixture.channel_addresses().map(|((_, universe), ..)| universe).max();
        self.universe_count = self.universe_count.max(last_universe.map_or(0, |universe| universe + 1));
        self.fixtures.insert(id, fixture);
        Ok(())
    }

    fn check_addresses(&self, id: FixtureId, fixture: &Fixture) -> Result<(), FixtureError> {
        let others = self.fixtures.iter().filter(|(other, _)| **other != id).map(|(_, other)| other);
        let mut used: HashMap<ChannelInUniverse, (&Fixture, &Channel)> = others
            .flat_map(|other| other.channel_addresses().map(move |(address, channel, _)| (address, (other, channel))))
            .collect();

        // The breaks of a fixture can also overlap with each other
        for (address, channel, _) in fixture.channel_addresses() {
            if let Some((other, channel)) = used.insert(address, (fixture, channel)) {
                let name = format!("{}, {}", other.name, other.attribute_name(channel));
                return Err(FixtureError::ChannelAlreadyInUse(name));
            }
        }
        Ok(())
    }

    /// Plans the channels of all fixtures.
    ///
    /// # Arguments
    ///
    /// * `chosen_values` - The values that decide which modes are active, and therefore which defaults are used
    pub fn plan(&self, chosen_values: &FixtureValues) -> DmxPlan {
        self.plan_inputs(chosen_values).flat_map(Vec::<PlannedChannel>::from).collect()
    }

    /// Plans the values of a single source. They belong to the current [`Patch::plan`].
    pub fn plan_values(&self, values: &FixtureValues) -> ValueLayer {
        self.plan_inputs(values).flat_map(ValueLayer::from).collect()
    }

    /// All fixtures with their position in the plan and their values
    fn plan_inputs<'a>(&'a self, values: &'a FixtureValues) -> impl Iterator<Item = PlanInput<'a>> {
        self.fixtures.iter().scan(0, |next_index, (id, fixture)| {
            let first_index = *next_index;
            *next_index += fixture.fixture_type.channels.len();

            Some(PlanInput {
                fixture_type: &fixture.fixture_type,
                first_index,
                start_addresses: &fixture.start_addresses,
                chosen_values: values.get(id).unwrap_or(&NO_VALUES),
            })
        })
    }

    /// The usage of all channels for the DMX overview of clients
    pub fn dmx_config(&self) -> DMXConfigForClientState {
        let empty_universe = vec![DMXConfigurationForClient::Empty; MAX_CHANNEL as usize];
        let mut config = vec![empty_universe; self.universe_count];

        for fixture in self.fixtures.values() {
            let fixture_type_hash = fixture.type_hash();
            for ((channel_index, universe), channel, fine_degree) in fixture.channel_addresses() {
                config[universe][channel_index as usize] = DMXConfigurationForClient::Reserved {
                    fixture_name: fixture.name.clone(),
                    //TODO Send the name itself as soon as the GUI supports it
                    property_type: PropertyType::Simple(SimplePropertyType::Other(fixture.attribute_name(channel))),
                    fine_degree,
                    fixture_type_hash,
                };
            }
        }

        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::fixture::ChannelDefinition;

    fn head() -> Arc<FixtureType> {
        let channel = |attribute: &str, offsets: &[u16]| {
            ChannelDefinition { attribute: attribute.into(), offsets: offsets.to_vec() }
        };
        let definition = common::fixture::FixtureType {
            name: "Head".into(), channels: vec![channel("Pan", &[0, 1]), channel("Dimmer", &[2])]
        };

        Arc::new(FixtureType::try_from(&definition).unwrap())
    }

    fn add(patch: &mut Patch, name: &str, address: ChannelInUniverse) -> Result<(), FixtureError> {
        patch.add(Fixture::new(name.into(), head(), &[address])?)
    }

    /// All used channels as "universe.channel fixture attribute fine-degree"
    fn used(patch: &Patch) -> Vec<String> {
        let describe = |channel: &DMXConfigurationForClient| match channel {
            DMXConfigurationForClient::Reserved { fixture_name, property_type, fine_degree, .. } => {
                Some(format!("{fixture_name} {property_type} {fine_degree}"))
            }
            DMXConfigurationForClient::Empty => None,
        };

        let mut used = Vec::new();
        for (universe, channels) in patch.dmx_config().iter().enumerate() {
            for (index, channel) in channels.iter().enumerate() {
                used.extend(describe(channel).map(|text| format!("{universe}.{index} {text}")));
            }
        }
        used
    }

    #[test]
    fn fixtures_can_be_added_moved_and_removed() {
        let mut patch = Patch::default();
        add(&mut patch, "A", (511, 0)).unwrap();
        assert_eq!(used(&patch), ["0.511 A Pan 0", "1.0 A Pan 1", "1.1 A Dimmer 0"]);

        patch.move_fixture("A", &[(1, 0)]).unwrap();
        assert_eq!(used(&patch), ["0.1 A Pan 0", "0.2 A Pan 1", "0.3 A Dimmer 0"]);

        patch.remove("A").unwrap();
        assert!(used(&patch).is_empty());
        assert_eq!(patch.dmx_config().len(), 2);
    }

    #[test]
    fn overlapping_fixtures_are_rejected() {
        let mut patch = Patch::default();
        add(&mut patch, "A", (0, 0)).unwrap();
        assert_eq!(add(&mut patch, "B", (2, 0)), Err(FixtureError::ChannelAlreadyInUse("A, Dimmer".into())));

        add(&mut patch, "B", (3, 0)).unwrap();
        assert!(patch.move_fixture("B", &[(1, 0)]).is_err());
        assert_eq!(patch.find("B").unwrap().1.start_addresses[&1], (3, 0));
        // Its own old addresses don't count
        patch.move_fixture("B", &[(4, 0)]).unwrap();
    }

    #[test]
    fn breaks_of_a_fixture_need_separate_addresses() {
        let mut fixture_type = (*head()).clone();
        fixture_type.channels[1].dmx_break = 2;
        fixture_type.channels[1].offsets = vec![0];
        let fixture_type = Arc::new(fixture_type);
        let new = |addresses: &[ChannelInUniverse]| Fixture::new("A".into(), fixture_type.clone(), addresses);

        assert_eq!(new(&[(0, 0)]).unwrap_err(), FixtureError::WrongAddressCount { expected: 2, given: 1 });
        assert!(Patch::default().add(new(&[(0, 0), (1, 0)]).unwrap()).is_err());

        let mut patch = Patch::default();
        patch.add(new(&[(0, 0), (7, 1)]).unwrap()).unwrap();
        assert_eq!(used(&patch), ["0.0 A Pan 0", "0.1 A Pan 1", "1.7 A Dimmer 0"]);
    }

    #[test]
    fn invalid_names_and_addresses_are_rejected() {
        let mut patch = Patch::default();
        add(&mut patch, "A", (0, 0)).unwrap();

        assert_eq!(add(&mut patch, "A", (9, 0)), Err(FixtureError::FixtureNameAlreadyInUse("A".into())));
        assert_eq!(add(&mut patch, "A.1", (9, 0)), Err(FixtureError::InvalidFixtureName("A.1".into())));
        assert_eq!(add(&mut patch, "B", (512, 0)), Err(FixtureError::ChannelOutOfRange(512)));
        assert_eq!(add(&mut patch, "B", (0, usize::MAX)), Err(FixtureError::UniverseOutOfRange));
        assert_eq!(add(&mut patch, "B", (511, MAX_UNIVERSE - 1)), Err(FixtureError::UniverseOutOfRange));
        assert_eq!(patch.remove("B"), Err(FixtureError::UnknownFixture("B".into())));
    }
}
