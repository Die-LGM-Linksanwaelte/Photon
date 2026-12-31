use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, OnceLock};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use common::attribute_value::ValueInput;
use common::dmx_plan::{DmxPlan, OutputUpdate};
use common::fixture::{ChannelInUniverse, FixtureError, FixtureTypeSource};
use common::logging::LogLevel::Info;
use common::networking::messages::SessionID;
use common::r_debug_log;
use crate::fixture::fixture_command::{FixtureCommand, FixtureSummary, RequestedType};
use crate::fixture::fixture_type::FixtureType;
use crate::fixture::patch::{Fixture, Patch};
use crate::fixture::programmer::{FixtureValues, ProgrammerOwner, Programmers};
use crate::gdtf::load_fixture_type;
use crate::networking::{on_dmx_config_update, single_session};

/// Owns all fixtures and programmers. It runs in its own thread, so all changes happen one after another.
#[derive(Default)]
pub struct FixtureEngine {
    /// The types that were defined by commands
    custom_types: HashMap<String, Arc<FixtureType>>,
    patch: Patch,
    programmers: Programmers,
    /// The plan that the interface already has
    sent_plan: DmxPlan,
}

/// What has to be updated after a command
#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Values,
    /// Includes the values
    Patch,
}

/// Global static sender channel used to dispatch commands to the running [`FixtureEngine`].
static FIXTURE_ACTION_SENDER: OnceLock<Sender<FixtureCommand>> = OnceLock::new();

impl FixtureEngine {
    /// Starts the thread of the engine and returns the receiver for the interface.
    ///
    /// # Errors
    ///
    /// Returns an error if the engine has already been started (preventing multiple instances).
    pub fn spawn() -> Result<Receiver<OutputUpdate>, &'static str> {
        let (command_sender, command_receiver) = mpsc::channel();
        FIXTURE_ACTION_SENDER.set(command_sender).map_err(|_| "The fixture engine has already been started!")?;

        let (interface_sender, interface_receiver) = mpsc::channel();
        thread::spawn(move || Self::default().run(command_receiver, interface_sender));
        r_debug_log!(Info, "Fixture Engine Actor thread started successfully.");

        Ok(interface_receiver)
    }

    /// Handles all commands and informs the clients and the interface about changes.
    fn run(mut self, commands: Receiver<FixtureCommand>, interface: Sender<OutputUpdate>) {
        while let Ok(command) = commands.recv() {
            let change = self.handle(command, single_session());

            if change == Change::Patch {
                on_dmx_config_update(self.patch.dmx_config());
            }
            if change != Change::Nothing {
                interface.send(self.output_update()).expect("The interface has stopped");
            }
        }
    }

    /// # Arguments
    ///
    /// * `command`        - The command to execute, which also gets its answer
    /// * `single_session` - The session of the client if exactly one is connected, see [`Programmers::resolve_owner`]
    fn handle(&mut self, command: FixtureCommand, single_session: Option<SessionID>) -> Change {
        // Nobody is interested in the answer anymore if it can't be sent
        match command {
            FixtureCommand::DefineType { definition, reply_to } => {
                let _ = reply_to.send(self.define_type(&definition));
                Change::Nothing
            }
            FixtureCommand::AddFixture { name, fixture_type, addresses, reply_to } => {
                answer(reply_to, self.add_fixture(name, fixture_type, &addresses), Change::Patch)
            }
            FixtureCommand::MoveFixture { name, addresses, reply_to } => {
                answer(reply_to, self.patch.move_fixture(&name, &addresses), Change::Patch)
            }
            FixtureCommand::RemoveFixture { name, reply_to } => {
                answer(reply_to, self.remove_fixture(&name), Change::Patch)
            }
            FixtureCommand::SetValue { owner, fixture, attribute, value, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, single_session);
                answer(reply_to, self.set_value(owner, &fixture, &attribute, &value), Change::Values)
            }
            FixtureCommand::ClearProgrammer { owner, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, single_session);
                self.programmers.clear(&owner);
                answer(reply_to, Ok(()), Change::Values)
            }
            FixtureCommand::GetTypeName { fixture, reply_to } => {
                let _ = reply_to.send(self.patch.find(&fixture).map(|(_, fixture)| fixture.fixture_type.to_string()));
                Change::Nothing
            }
            FixtureCommand::ListFixtures { reply_to } => {
                let _ = reply_to.send(self.patch.fixtures().map(FixtureSummary::from).collect());
                Change::Nothing
            }
        }
    }

    fn define_type(&mut self, definition: &common::fixture::FixtureType) -> Result<(), FixtureError> {
        match self.custom_types.entry(definition.name.clone()) {
            Entry::Occupied(entry) => Err(FixtureError::FixtureTypeNameAlreadyInUse(entry.key().clone())),
            Entry::Vacant(entry) => {
                entry.insert(Arc::new(definition.try_into()?));
                Ok(())
            }
        }
    }

    fn add_fixture(
        &mut self, name: String, fixture_type: RequestedType, addresses: &[ChannelInUniverse]
    ) -> Result<(), FixtureError> {
        let fixture_type = match fixture_type {
            RequestedType::Custom(name) => {
                self.custom_types.get(&name).cloned().ok_or(FixtureError::UnknownFixtureType(name))?
            }
            RequestedType::Loaded(fixture_type) => self.share_type(*fixture_type),
        };

        self.patch.add(Fixture::new(name, fixture_type, addresses)?)
    }

    /// Uses the type of an existing fixture if it is the same, so it is only stored once.
    fn share_type(&self, fixture_type: FixtureType) -> Arc<FixtureType> {
        self.patch.fixtures()
            .map(|fixture| &fixture.fixture_type)
            .find(|existing| ***existing == fixture_type)
            .cloned()
            .unwrap_or_else(|| Arc::new(fixture_type))
    }

    fn remove_fixture(&mut self, name: &str) -> Result<(), FixtureError> {
        let id = self.patch.remove(name)?;
        self.programmers.remove_fixture(id);
        Ok(())
    }

    fn set_value(
        &mut self, owner: ProgrammerOwner, fixture: &str, attribute: &str, value: &ValueInput
    ) -> Result<(), FixtureError> {
        let (id, fixture) = self.patch.find(fixture)?;
        let programmer = self.programmers.change(owner);
        let no_values = HashMap::new();
        let values = fixture.fixture_type
            .select_values(attribute, value, programmer.get(&id).unwrap_or(&no_values))?;

        programmer.entry(id).or_default().extend(values);
        Ok(())
    }

    /// Collects everything the interface needs. The plan is only included if it has changed.
    fn output_update(&mut self) -> OutputUpdate {
        let plan = self.patch.plan(&self.merged_values());
        let plan = (plan != self.sent_plan).then(|| {
            self.sent_plan = plan.clone();
            plan
        });

        OutputUpdate { plan, layers: self.programmers.iter().map(|values| self.patch.plan_values(values)).collect() }
    }

    /// The values that are used if multiple programmers contain the same channel
    fn merged_values(&self) -> FixtureValues {
        let mut merged = FixtureValues::new();

        for (fixture, values) in self.programmers.iter().flatten() {
            let values = values.iter().map(|(channel, value)| (channel.clone(), value.clone()));
            merged.entry(*fixture).or_default().extend(values);
        }

        merged
    }
}

impl From<&Fixture> for FixtureSummary {
    fn from(fixture: &Fixture) -> Self {
        Self {
            name: fixture.name.clone(),
            fixture_type: fixture.fixture_type.to_string(),
            addresses: fixture.start_addresses.values().copied().collect(),
        }
    }
}

/// Sends the result and returns the given change if the command was successful.
fn answer(reply_to: Sender<Result<(), FixtureError>>, result: Result<(), FixtureError>, change: Change) -> Change {
    let change = if result.is_ok() { change } else { Change::Nothing };
    let _ = reply_to.send(result);
    change
}

/// Sends a command to the engine and waits for its answer.
fn request<T>(command: impl FnOnce(Sender<T>) -> FixtureCommand) -> T {
    let (reply_to, reply) = mpsc::channel();
    let engine = FIXTURE_ACTION_SENDER.get().expect("CRITICAL: Engine not running!");

    engine.send(command(reply_to)).expect("CRITICAL: Engine has stopped!");
    reply.recv().expect("CRITICAL: Engine has stopped!")
}

/// Makes a simple type without a GDTF available for new fixtures.
///
/// # Errors
///
/// * [`FixtureTypeNameAlreadyInUse`](FixtureError::FixtureTypeNameAlreadyInUse) – if there is a type with the same name
/// * [`InvalidChannelDefinition`](FixtureError::InvalidChannelDefinition) – if the channels contradict each other
pub fn define_type(definition: common::fixture::FixtureType) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::DefineType { definition, reply_to })
}

/// Creates a fixture.
///
/// # Arguments
///
/// * `name`         - The unique name of the fixture
/// * `fixture_type` - Where its type comes from
/// * `addresses`    - One start address for each DMX break
///
/// # Errors
///
/// Returns an error if the type doesn't exist, the name or an address is invalid, or an address is already used.
pub fn add_fixture(
    name: String, fixture_type: FixtureTypeSource, addresses: Vec<ChannelInUniverse>
) -> Result<(), FixtureError> {
    // Reads the file in the thread of the caller, so the engine isn't blocked
    let fixture_type = match fixture_type {
        FixtureTypeSource::Custom(name) => RequestedType::Custom(name),
        FixtureTypeSource::Gdtf { gdtf, mode } => {
            RequestedType::Loaded(Box::new(load_fixture_type(&gdtf, &mode).map_err(FixtureError::UnusableGdtf)?))
        }
    };

    request(|reply_to| FixtureCommand::AddFixture { name, fixture_type, addresses, reply_to })
}

/// Moves a fixture to other start addresses, one for each DMX break.
///
/// # Errors
///
/// Returns an error if the fixture doesn't exist, or an address is invalid or already used.
pub fn move_fixture(name: String, addresses: Vec<ChannelInUniverse>) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::MoveFixture { name, addresses, reply_to })
}

/// Removes a fixture, also from all programmers.
///
/// # Errors
///
/// * [`UnknownFixture`](FixtureError::UnknownFixture) – if the fixture doesn't exist
pub fn remove_fixture(name: String) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::RemoveFixture { name, reply_to })
}

/// Sets an attribute of a fixture in the programmer of the owner.
///
/// # Errors
///
/// Returns an error if the fixture, the attribute or the value doesn't exist.
pub fn set_value(
    owner: ProgrammerOwner, fixture: String, attribute: String, value: ValueInput
) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::SetValue { owner, fixture, attribute, value, reply_to })
}

/// Removes all values from the programmer of the owner.
pub fn clear_programmer(owner: ProgrammerOwner) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::ClearProgrammer { owner, reply_to })
}

/// Returns the name of the type of a fixture, including its mode.
///
/// # Errors
///
/// * [`UnknownFixture`](FixtureError::UnknownFixture) – if the fixture doesn't exist
pub fn get_fixture_type(fixture: String) -> Result<String, FixtureError> {
    request(|reply_to| FixtureCommand::GetTypeName { fixture, reply_to })
}

/// Returns the basic data of all fixtures.
pub fn list_fixtures() -> Vec<FixtureSummary> {
    request(|reply_to| FixtureCommand::ListFixtures { reply_to })
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::fixture::ChannelDefinition;
    use ValueInput::Percent;

    const ANNA: ProgrammerOwner = ProgrammerOwner::Session(1);
    const BEN: ProgrammerOwner = ProgrammerOwner::Session(2);

    /// Two fixtures with Pan and Dimmer at 0.0 and 0.2
    fn engine() -> FixtureEngine {
        let channel = |attribute: &str, offset| ChannelDefinition { attribute: attribute.into(), offsets: vec![offset] };
        let definition = common::fixture::FixtureType {
            name: "Head".into(), channels: vec![channel("Pan", 0), channel("Dimmer", 1)]
        };

        let mut engine = FixtureEngine::default();
        engine.define_type(&definition).unwrap();
        engine.add_fixture("A".into(), RequestedType::Custom("Head".into()), &[(0, 0)]).unwrap();
        engine.add_fixture("B".into(), RequestedType::Custom("Head".into()), &[(2, 0)]).unwrap();
        engine
    }

    /// The values of each layer by channel index
    fn layers(update: &OutputUpdate) -> Vec<Vec<(usize, u32)>> {
        update.layers.iter().map(|layer| {
            let mut values: Vec<_> = layer.iter().map(|(channel, value)| (*channel, value.value)).collect();
            values.sort();
            values
        }).collect()
    }

    #[test]
    fn values_become_layers_and_the_plan_is_only_sent_once() {
        let mut engine = engine();
        assert_eq!(engine.output_update().plan.unwrap().channels.len(), 4);

        engine.set_value(ANNA, "B", "dimmer", &Percent(100.0)).unwrap();
        engine.set_value(BEN, "A", "Pan", &Percent(0.0)).unwrap();
        let update = engine.output_update();

        assert_eq!(update.plan, None);
        assert_eq!(layers(&update), [vec![(3, 255)], vec![(0, 0)]]);
    }

    #[test]
    fn removed_fixtures_move_the_values_of_the_others() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0)).unwrap();
        engine.set_value(ANNA, "B", "Dimmer", &Percent(100.0)).unwrap();
        engine.remove_fixture("A").unwrap();
        let update = engine.output_update();

        assert_eq!(layers(&update), [vec![(1, 255)]]);
        assert_eq!(update.plan.unwrap().channels.len(), 2);
    }

    #[test]
    fn sessions_only_clear_their_own_programmer() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0)).unwrap();
        engine.set_value(BEN, "B", "Dimmer", &Percent(100.0)).unwrap();

        let (reply_to, reply) = mpsc::channel();
        let change = engine.handle(FixtureCommand::ClearProgrammer { owner: ANNA, reply_to }, None);

        assert_eq!((change, reply.recv().unwrap()), (Change::Values, Ok(())));
        assert_eq!(layers(&engine.output_update()), [vec![(3, 255)]]);
    }

    #[test]
    fn failed_commands_change_nothing() {
        let (reply_to, reply) = mpsc::channel();
        let command = FixtureCommand::SetValue {
            owner: ANNA, fixture: "C".into(), attribute: "Pan".into(), value: Percent(1.0), reply_to
        };

        assert_eq!(engine().handle(command, None), Change::Nothing);
        assert_eq!(reply.recv().unwrap(), Err(FixtureError::UnknownFixture("C".into())));
    }

    #[test]
    fn equal_types_are_shared() {
        let mut engine = engine();
        let loaded = |engine: &FixtureEngine| {
            RequestedType::Loaded(Box::new((*engine.custom_types["Head"]).clone()))
        };

        let fixture_type = loaded(&engine);
        engine.add_fixture("C".into(), fixture_type, &[(9, 0)]).unwrap();
        let types: Vec<_> = engine.patch.fixtures().map(|fixture| &fixture.fixture_type).collect();
        assert!(Arc::ptr_eq(types[0], types[2]));
    }
}
