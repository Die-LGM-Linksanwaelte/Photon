mod programmer_state;

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, OnceLock};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use common::attribute_value::ValueInput;
use common::dmx_plan::{DmxPlan, OutputUpdate};
use common::feature_catalog::{ChannelKey, FeatureCatalog, FixturePart};
use common::fixture::{ChannelInUniverse, FixtureError, FixtureSummary, FixtureTypeId, FixtureTypeSource};
use common::logging::LogLevel::Info;
use common::networking::subscription_objects::SubscribeTopic;
use common::programmer_state::ProgrammerState;
use common::r_debug_log;
use crate::fixture::fixture_command::{
    FixtureCommand, ProgrammerEntry, RequestedType, TakenNotice, ValueState
};
use crate::fixture::fixture_type::{FixtureType, KnownTypes};
use crate::fixture::patch::{Fixture, FixtureId, Patch};
use crate::fixture::programmer::{without_duplicates, ChannelValues, FixtureValues, Programmer, Programmers};
use crate::fixture::selection::ChannelScope;
use crate::gdtf::load_fixture_type;
use crate::networking::{notify_changed, notify_taken, on_dmx_config_update, on_fixtures_update, sessions, Sessions};
use crate::user::User;

/// Owns all fixtures and programmers. It runs in its own thread, so all changes happen one after another.
#[derive(Default)]
pub struct FixtureEngine {
    known_types: KnownTypes,
    /// The types that were defined by commands
    custom_types: HashMap<String, Arc<FixtureType>>,
    patch: Patch,
    programmers: Programmers,
    /// The plan that the interface already has
    sent_plan: DmxPlan,
    /// Not sent yet
    notices: Vec<TakenNotice>,
}

/// What has to be updated after a command
#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Values,
    /// The fixtures themselves, for example their addresses or parents. Includes the values.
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
            let change = self.handle(command, &sessions());
            if change != Change::Nothing {
                self.suppress_unavailable_values();
            }

            for notice in self.notices.drain(..) {
                notify_taken(notice);
            }

            if change == Change::Patch {
                on_dmx_config_update(self.patch.dmx_config());
                on_fixtures_update(self.summaries());
            }
            if change != Change::Nothing {
                notify_changed(SubscribeTopic::Programmer);
                interface.send(self.output_update()).expect("The interface has stopped");
            }
        }
    }

    /// # Arguments
    ///
    /// * `command`  - The command to execute, which also gets its answer
    /// * `sessions` - All sessions, also those without a connection
    fn handle(&mut self, command: FixtureCommand, sessions: &Sessions) -> Change {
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
            FixtureCommand::SetParent { name, parent, reply_to } => {
                answer(reply_to, self.patch.set_parent(&name, parent.as_deref()), Change::Patch)
            }
            FixtureCommand::SetValue { owner, fixture, attribute, value, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                answer(reply_to, self.set_value(owner, &fixture, &attribute, &value, sessions), Change::Values)
            }
            FixtureCommand::TakeValues { owner, fixture, name, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                answer(reply_to, self.take_values(owner, &fixture, name.as_deref(), sessions), Change::Values)
            }
            FixtureCommand::ClearValues { owner, fixture, name, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                answer(reply_to, self.clear_values(owner, &fixture, name.as_deref()), Change::Values)
            }
            FixtureCommand::ClearProgrammer { owner, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                self.programmers.clear(owner);
                answer(reply_to, Ok(()), Change::Values)
            }
            FixtureCommand::EndProgrammer { owner, reply_to } => {
                self.programmers.remove(owner);
                answer(reply_to, Ok(()), Change::Values)
            }
            FixtureCommand::GoBlind { owner, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                answer(reply_to, Ok(self.programmers.go_blind(owner)), Change::Values)
            }
            FixtureCommand::GoLive { owner, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                answer(reply_to, self.go_live(owner, sessions), Change::Values)
            }
            FixtureCommand::AdoptProgrammers { owner, name, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                answer(reply_to, self.adopt_programmers(owner, name, sessions), Change::Values)
            }
            FixtureCommand::ListProgrammer { owner, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                let _ = reply_to.send(self.list_programmer(owner));
                Change::Nothing
            }
            FixtureCommand::GetProgrammerState { owner, reply_to } => {
                let owner = self.programmers.resolve_owner(owner, sessions);
                let _ = reply_to.send(self.programmer_state(owner, sessions));
                Change::Nothing
            }
            FixtureCommand::GetType { fixture, reply_to } => {
                let _ = reply_to.send(self.patch.find(&fixture).map(|(_, fixture)| fixture.fixture_type.clone()));
                Change::Nothing
            }
            FixtureCommand::GetTypeById { id, reply_to } => {
                let _ = reply_to.send(self.known_types.get(id).cloned());
                Change::Nothing
            }
            FixtureCommand::ListFixtures { reply_to } => {
                let _ = reply_to.send(self.summaries());
                Change::Nothing
            }
        }
    }

    fn define_type(&mut self, definition: &common::fixture::FixtureType) -> Result<(), FixtureError> {
        match self.custom_types.entry(definition.name.clone()) {
            Entry::Occupied(entry) => Err(FixtureError::FixtureTypeNameAlreadyInUse(entry.key().clone())),
            Entry::Vacant(entry) => {
                entry.insert(self.known_types.share(definition.try_into()?));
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
            RequestedType::Loaded(fixture_type) => self.known_types.share(*fixture_type),
        };

        self.patch.add(Fixture::new(name, fixture_type, addresses)?)
    }

    fn remove_fixture(&mut self, name: &str) -> Result<(), FixtureError> {
        let id = self.patch.remove(name)?;
        self.programmers.remove_fixture(id);
        Ok(())
    }

    /// Sets an attribute of a fixture, or of everything attached to it if it doesn't have the attribute itself.
    fn set_value(
        &mut self, owner: User, fixture: &str, attribute: &str, value: &ValueInput, sessions: &Sessions
    ) -> Result<ValueState, FixtureError> {
        let (id, _, part) = self.patch.find_part(fixture)?;
        let targets = self.patch.find_targets(id, part, |fixture_type, part| {
            fixture_type.find_attribute(part, attribute).is_ok()
        });

        let results = targets.into_iter().map(|target| self.set_value_of(owner, target, attribute, value, sessions));
        let suppressed_by = any_successful(results.collect())?.concat();
        Ok(if self.programmers.is_blind(owner, sessions) {
            ValueState::Blind
        } else {
            without_duplicates(suppressed_by).into()
        })
    }

    /// Returns the users who suppress the value.
    fn set_value_of(
        &mut self, owner: User, (id, part): (FixtureId, FixturePart), attribute: &str, value: &ValueInput, sessions: &Sessions
    ) -> Result<Vec<User>, FixtureError> {
        let mut current = self.programmers.live_values_of(id);
        current.extend(self.own_values(owner, id));
        let values = self.patch.type_of(id).select_linked_values(part, attribute, value, &current)?;
        let channels: Vec<ChannelKey> = values.iter().map(|(channel, _)| channel.clone()).collect();

        let suppressed_by = self.programmers.set(owner, id, values, sessions);
        self.remove_unavailable_values(owner, id, &channels);
        Ok(suppressed_by)
    }

    fn own_values(&self, owner: User, fixture: FixtureId) -> ChannelValues {
        self.programmers.get(owner).map(|programmer| programmer.values_of(fixture)).unwrap_or_default()
    }

    /// Removes the values of a user that don't fit to the modes in their programmer anymore.
    ///
    /// # Arguments
    ///
    /// * `owner`   - Whose values should be checked
    /// * `id`      - The fixture that was changed
    /// * `changed` - Channels that the user has just set, so they have to keep their value
    fn remove_unavailable_values(&mut self, owner: User, id: FixtureId, changed: &[ChannelKey]) {
        let Some(fixture) = self.patch.get(id) else { return };
        let mut unavailable = fixture.fixture_type.unavailable_channels(&self.own_values(owner, id));
        unavailable.retain(|channel| !changed.contains(channel));

        self.programmers.clear_channels(owner, id, &unavailable);
    }

    /// Suppresses live values that don't fit to the modes on stage, because somebody else has changed the mode. Values of a
    /// single user always fit to each other, so nothing has to be done as long as nobody shares a fixture.
    fn suppress_unavailable_values(&mut self) {
        for id in self.programmers.shared_fixtures() {
            let Some(fixture) = self.patch.get(id) else { continue };

            for channel in fixture.fixture_type.unavailable_channels(&self.programmers.live_values_of(id)) {
                if let Some(owner) = self.programmers.live_owner(id, &channel) {
                    self.programmers.suppress(owner, id, &channel);
                }
            }
        }
    }

    fn take_values(
        &mut self, owner: User, fixture: &str, name: Option<&str>, sessions: &Sessions
    ) -> Result<(), FixtureError> {
        let (_, found, part) = self.patch.find_part(fixture)?;
        let fixture_name = found.name_of(part);
        let scopes = self.find_scopes(fixture, name)?;
        self.check_not_blind(owner, sessions)?;

        let scope_name = scopes.first().and_then(|(_, scope)| scope.name.clone());
        let results: Vec<_> = scopes.into_iter().filter_map(|(id, scope)| self.take_scope(owner, id, scope)).collect();
        if results.is_empty() {
            return Err(FixtureError::NothingToTake);
        }

        // A single message for everybody, even if they have lost channels of multiple fixtures
        self.notices.extend(without_duplicates(results.concat()).into_iter().map(|to| TakenNotice {
            to, by: owner, fixture: fixture_name.clone(), name: scope_name.clone()
        }));
        Ok(())
    }

    /// Returns the users who lost a channel, or `None` if there was nothing to take.
    fn take_scope(&mut self, owner: User, id: FixtureId, scope: ChannelScope) -> Option<Vec<User>> {
        let lost_by = self.programmers.take(owner, id, &[scope.channels, scope.mode_masters].concat())?;
        self.remove_unavailable_values(owner, id, &[]);
        Some(lost_by)
    }

    /// Finds the channels that are meant by an attribute or activation group. Without a name, these are all channels of the
    /// fixture and everything attached to it.
    fn find_scopes(&self, fixture: &str, name: Option<&str>) -> Result<Vec<(FixtureId, ChannelScope)>, FixtureError> {
        let (id, _, part) = self.patch.find_part(fixture)?;
        let targets = match name {
            // Nothing can be attached to a subfixture
            None if part == FixturePart::Whole => {
                self.patch.with_children(id).into_iter().map(|id| (id, FixturePart::Whole)).collect()
            }
            _ => self.patch.find_targets(id, part, |fixture_type, part| fixture_type.channel_scope(part, name).is_ok()),
        };

        any_successful(targets.into_iter()
            .map(|(id, part)| self.patch.type_of(id).channel_scope(part, name).map(|scope| (id, scope)))
            .collect())
    }

    fn go_live(&mut self, owner: User, sessions: &Sessions) -> Result<ValueState, FixtureError> {
        if owner.is_always_blind(sessions) {
            return Err(FixtureError::RoleIsBlind);
        }
        Ok(self.programmers.go_live(owner, sessions).into())
    }

    fn clear_values(&mut self, owner: User, fixture: &str, name: Option<&str>) -> Result<(), FixtureError> {
        for (id, scope) in self.find_scopes(fixture, name)? {
            self.clear_scope(owner, id, scope);
        }
        Ok(())
    }

    fn clear_scope(&mut self, owner: User, id: FixtureId, scope: ChannelScope) {
        // Other values can still need the modes
        let mut remaining = self.own_values(owner, id);
        remaining.retain(|channel, _| !scope.channels.contains(channel) && !scope.mode_masters.contains(channel));
        let required = self.patch.type_of(id).required_mode_masters(&remaining);
        let unused = scope.mode_masters.into_iter().filter(|master| !required.contains(master));

        self.programmers.clear_channels(owner, id, &scope.channels.into_iter().chain(unused).collect::<Vec<_>>());
        self.remove_unavailable_values(owner, id, &[]);
    }

    fn adopt_programmers(&mut self, owner: User, name: Option<String>, sessions: &Sessions) -> Result<(), FixtureError> {
        self.check_not_blind(owner, sessions)?;
        let has_values = self.programmers.adopt(owner, name.as_deref(), sessions);
        if has_values { Ok(()) } else { Err(FixtureError::NothingToAdopt(name)) }
    }

    fn check_not_blind(&self, owner: User, sessions: &Sessions) -> Result<(), FixtureError> {
        if owner.is_always_blind(sessions) {
            Err(FixtureError::RoleIsBlind)
        } else if self.programmers.is_blind(owner, sessions) {
            Err(FixtureError::ProgrammerIsBlind)
        } else {
            Ok(())
        }
    }

    fn list_programmer(&self, owner: User) -> Vec<ProgrammerEntry> {
        let Some(programmer) = self.programmers.get(owner) else { return Vec::new() };

        programmer.iter()
            .filter_map(|(id, channel, value, is_suppressed)| {
                let fixture = self.patch.get(id)?;
                let part = fixture.fixture_type.channels[fixture.fixture_type.find_channel(channel)?].part;
                Some(ProgrammerEntry {
                    fixture: fixture.name_of(part),
                    attribute: fixture.fixture_type.attribute_name(channel, &value.function)?.to_string(),
                    value: value.value.to_string(),
                    state: self.state_of(programmer, id, channel, is_suppressed),
                })
            })
            .collect()
    }

    /// The state of a single value in a programmer
    fn state_of(&self, programmer: &Programmer, id: FixtureId, channel: &ChannelKey, is_suppressed: bool) -> ValueState {
        if programmer.live().is_none() {
            ValueState::Blind
        } else if is_suppressed {
            ValueState::SuppressedBy(self.programmers.live_owner(id, channel).into_iter().collect())
        } else {
            ValueState::Live
        }
    }

    fn summaries(&self) -> Vec<FixtureSummary> {
        self.patch.fixtures().map(|fixture| self.summary_of(fixture)).collect()
    }

    fn summary_of(&self, fixture: &Fixture) -> FixtureSummary {
        FixtureSummary {
            name: fixture.name.clone(),
            fixture_type: fixture.fixture_type.to_string(),
            type_id: self.known_types.id_of(&fixture.fixture_type).expect("Every fixture has a known type"),
            addresses: fixture.start_addresses.values().copied().collect(),
            parent: fixture.parent.and_then(|parent| self.patch.get(parent)).map(|parent| parent.name.clone()),
        }
    }

    /// Collects everything the interface needs. The plan is only included if it has changed.
    fn output_update(&mut self) -> OutputUpdate {
        let plan = self.patch.plan(&self.merged_values());
        let plan = (plan != self.sent_plan).then(|| {
            self.sent_plan = plan.clone();
            plan
        });

        OutputUpdate { plan, layers: self.programmers.live_values().map(|values| self.patch.plan_values(values)).collect() }
    }

    /// The live values of all programmers. Every channel is only live in one of them.
    fn merged_values(&self) -> FixtureValues {
        let mut merged = FixtureValues::new();

        for (fixture, values) in self.programmers.live_values().flatten() {
            let values = values.iter().map(|(channel, value)| (channel.clone(), value.clone()));
            merged.entry(*fixture).or_default().extend(values);
        }

        merged
    }
}

/// The state of new values, depending on the users who have their channels live
impl From<Vec<User>> for ValueState {
    fn from(suppressed_by: Vec<User>) -> Self {
        if suppressed_by.is_empty() { Self::Live } else { Self::SuppressedBy(suppressed_by) }
    }
}

/// Returns the successful results, or an error if there are none. Errors that list what is available are combined, so the
/// user sees what is possible on any of the fixtures.
fn any_successful<T>(results: Vec<Result<T, FixtureError>>) -> Result<Vec<T>, FixtureError> {
    let mut successful = Vec::new();
    let mut error: Option<FixtureError> = None;
    for result in results {
        match result {
            Ok(result) => successful.push(result),
            Err(other) => error = Some(error.map_or(other.clone(), |error| error.combine(other))),
        }
    }

    match error {
        Some(error) if successful.is_empty() => Err(error),
        _ => Ok(successful),
    }
}

/// Sends the result and returns the given change if the command was successful.
fn answer<T>(reply_to: Sender<Result<T, FixtureError>>, result: Result<T, FixtureError>, change: Change) -> Change {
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
        FixtureTypeSource::Grouping => RequestedType::Loaded(Box::new(FixtureType::new_grouping())),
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

/// Attaches a fixture to another one, or detaches it. Groupings can contain any number of other groupings.
///
/// # Arguments
///
/// * `name`   - The name of the fixture
/// * `parent` - The name of the fixture it should be attached to, or `None` to detach it
///
/// # Errors
///
/// Returns an error if a fixture doesn't exist, the parent can't have children, or the fixture would contain itself.
pub fn set_parent(name: String, parent: Option<String>) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::SetParent { name, parent, reply_to })
}

/// Removes a fixture, also from all programmers. Everything that is attached to it stays, one level higher.
///
/// # Errors
///
/// * [`UnknownFixture`](FixtureError::UnknownFixture) – if the fixture doesn't exist
pub fn remove_fixture(name: String) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::RemoveFixture { name, reply_to })
}

/// Sets an attribute of a fixture in the programmer of the owner. The value is suppressed if another user has the channel
/// live.
///
/// # Errors
///
/// Returns an error if the fixture, the attribute or the value doesn't exist.
pub fn set_value(
    owner: User, fixture: String, attribute: String, value: ValueInput
) -> Result<ValueState, FixtureError> {
    request(|reply_to| FixtureCommand::SetValue { owner, fixture, attribute, value, reply_to })
}

/// Makes channels live, even if another user has them live. That user gets a message, and their values are
/// suppressed.
///
/// # Arguments
///
/// * `owner`   - Who wants to have the channels
/// * `fixture` - The name of the fixture or subfixture, see [`Patch::find_part`]
/// * `name`    - An attribute or activation group, or `None` for everything
///
/// # Errors
///
/// Returns an error if the fixture or attribute doesn't exist, the owner works blind, or there is nothing to take.
pub fn take_values(owner: User, fixture: String, name: Option<String>) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::TakeValues { owner, fixture, name, reply_to })
}

/// Disconnects the programmer of the owner from the output, including new values.
///
/// Returns the number of values that were live before.
pub fn go_blind(owner: User) -> Result<usize, FixtureError> {
    request(|reply_to| FixtureCommand::GoBlind { owner, reply_to })
}

/// Connects the programmer of the owner to the output. Values are suppressed if another user has the channel live.
///
/// # Errors
///
/// * [`RoleIsBlind`](FixtureError::RoleIsBlind) – if the owner must not change the output
pub fn go_live(owner: User) -> Result<ValueState, FixtureError> {
    request(|reply_to| FixtureCommand::GoLive { owner, reply_to })
}

/// Moves the values of disconnected users to the programmer of the owner. Without a name, it adopts the values of all of them.
///
/// # Errors
///
/// Returns an error if the owner works blind, or there are no such values.
pub fn adopt_programmers(owner: User, name: Option<String>) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::AdoptProgrammers { owner, name, reply_to })
}

/// Removes the programmer of a session that has ended. Must not be called while the session list is locked.
pub fn end_programmer(owner: User) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::EndProgrammer { owner, reply_to })
}

/// Returns all values in the programmer of the owner.
pub fn list_programmer(owner: User) -> Vec<ProgrammerEntry> {
    request(|reply_to| FixtureCommand::ListProgrammer { owner, reply_to })
}

/// Describes all current values for the client of the owner. Must not be called while the session list is locked.
pub fn get_programmer_state(owner: User) -> ProgrammerState {
    request(|reply_to| FixtureCommand::GetProgrammerState { owner, reply_to })
}

/// Removes the values of a fixture from the programmer of the owner.
///
/// # Arguments
///
/// * `owner`   - Whose values should be removed
/// * `fixture` - The name of the fixture or subfixture, see [`Patch::find_part`]
/// * `name`    - An attribute or activation group, or `None` for everything
///
/// # Errors
///
/// Returns an error if the fixture or attribute doesn't exist.
pub fn clear_values(owner: User, fixture: String, name: Option<String>) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::ClearValues { owner, fixture, name, reply_to })
}

/// Removes all values from the programmer of the owner.
pub fn clear_programmer(owner: User) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::ClearProgrammer { owner, reply_to })
}

/// Returns the type of a fixture.
///
/// # Errors
///
/// * [`UnknownFixture`](FixtureError::UnknownFixture) – if the fixture doesn't exist
pub fn get_fixture_type(fixture: String) -> Result<Arc<FixtureType>, FixtureError> {
    request(|reply_to| FixtureCommand::GetType { fixture, reply_to })
}

/// Describes what the user can control on all fixtures of a type. Returns `None` if there is no type with this ID.
pub fn get_feature_catalog(id: FixtureTypeId) -> Option<FeatureCatalog> {
    let fixture_type = request(|reply_to| FixtureCommand::GetTypeById { id, reply_to })?;
    Some(fixture_type.as_ref().into())
}

/// Returns the basic data of all fixtures.
pub fn list_fixtures() -> Vec<FixtureSummary> {
    request(|reply_to| FixtureCommand::ListFixtures { reply_to })
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::fixture::ChannelDefinition;
    use common::networking::messages::UserRole;
    use common::physical_unit::PhysicalUnit;
    use common::programmer_state::{ForeignValue, OwnValueState, ProgrammerMode};
    use crate::fixture::fixture_type::{assign_subfixtures, Attribute, Channel, Function, ModeCondition};
    use crate::networking::ClientSession;
    use ValueInput::Percent;

    const ANNA: User = User::Session(1);
    const BEN: User = User::Session(2);

    fn both() -> Sessions {
        [1, 2].map(|token| (token, ClientSession::new_test("Name", UserRole::Programmer, true))).into()
    }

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

    /// The values of each layer by channel index, without empty layers
    fn layers(update: &OutputUpdate) -> Vec<Vec<(usize, u32)>> {
        let mut layers: Vec<Vec<_>> = update.layers.iter().map(|layer| {
            let mut values: Vec<_> = layer.iter().map(|(channel, value)| (*channel, value.value)).collect();
            values.sort();
            values
        }).filter(|layer: &Vec<_>| !layer.is_empty()).collect();
        layers.sort();
        layers
    }

    #[test]
    fn values_become_layers_and_the_plan_is_only_sent_once() {
        let mut engine = engine();
        assert_eq!(engine.output_update().plan.unwrap().channels.len(), 4);

        engine.set_value(ANNA, "B", "dimmer", &Percent(100.0), &both()).unwrap();
        engine.set_value(BEN, "A", "Pan", &Percent(0.0), &both()).unwrap();
        let update = engine.output_update();

        assert_eq!(update.plan, None);
        assert_eq!(layers(&update), [vec![(0, 0)], vec![(3, 255)]]);
    }

    #[test]
    fn removed_fixtures_move_the_values_of_the_others() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0), &both()).unwrap();
        engine.set_value(ANNA, "B", "Dimmer", &Percent(100.0), &both()).unwrap();
        engine.remove_fixture("A").unwrap();
        let update = engine.output_update();

        assert_eq!(layers(&update), [vec![(1, 255)]]);
        assert_eq!(update.plan.unwrap().channels.len(), 2);
    }

    #[test]
    fn sessions_only_clear_their_own_programmer() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0), &both()).unwrap();
        engine.set_value(BEN, "B", "Dimmer", &Percent(100.0), &both()).unwrap();

        let (reply_to, reply) = mpsc::channel();
        let change = engine.handle(FixtureCommand::ClearProgrammer { owner: ANNA, reply_to }, &both());

        assert_eq!((change, reply.recv().unwrap()), (Change::Values, Ok(())));
        assert_eq!(layers(&engine.output_update()), [vec![(3, 255)]]);
    }

    #[test]
    fn failed_commands_change_nothing() {
        let (reply_to, reply) = mpsc::channel();
        let command = FixtureCommand::SetValue {
            owner: ANNA, fixture: "C".into(), attribute: "Pan".into(), value: Percent(1.0), reply_to
        };

        assert_eq!(engine().handle(command, &both()), Change::Nothing);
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

    #[test]
    fn summaries_contain_parents_and_ids_of_the_types() {
        let mut engine = engine();
        let grouping = RequestedType::Loaded(Box::new(FixtureType::new_grouping()));
        engine.add_fixture("truss".into(), grouping, &[]).unwrap();
        let (reply_to, _reply) = mpsc::channel();
        let command = FixtureCommand::SetParent { name: "A".into(), parent: Some("truss".into()), reply_to };
        assert_eq!(engine.handle(command, &both()), Change::Patch);

        let summaries = engine.summaries();
        assert_eq!(summaries[0].parent.as_deref(), Some("truss"));
        assert_eq!(summaries[0].type_id, summaries[1].type_id);
        assert_ne!(summaries[0].type_id, summaries[2].type_id);
        assert_eq!(engine.known_types.get(summaries[1].type_id).unwrap().name, "Head");
    }

    #[test]
    fn ids_of_types_stay_valid_without_fixtures() {
        let mut engine = engine();
        let id = engine.summaries()[0].type_id;
        engine.remove_fixture("A").unwrap();
        engine.remove_fixture("B").unwrap();
        assert!(engine.known_types.get(id).is_some());

        engine.add_fixture("C".into(), RequestedType::Custom("Head".into()), &[(0, 0)]).unwrap();
        assert_eq!(engine.summaries()[0].type_id, id);
    }

    fn sessions_of(ben_role: UserRole, is_anna_connected: bool) -> Sessions {
        [
            (1, ClientSession::new_test("Anna", UserRole::Programmer, is_anna_connected)),
            (2, ClientSession::new_test("Ben", ben_role, true)),
        ].into()
    }

    #[test]
    fn clients_see_who_locks_their_channels() {
        let sessions = sessions_of(UserRole::Programmer, true);
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0), &sessions).unwrap();
        engine.set_value(BEN, "A", "Dimmer", &Percent(0.0), &sessions).unwrap();

        let anna = engine.programmer_state(ANNA, &sessions);
        assert_eq!((anna.mode, &anna.own_values[0].state), (ProgrammerMode::Live, &OwnValueState::Live));
        // Suppressed values are nobody else's business
        assert!(anna.live_values_of_others.is_empty());

        let ben = engine.programmer_state(BEN, &sessions);
        assert_eq!(ben.own_values[0].state, OwnValueState::Suppressed { by: Some("\"Anna\"".into()) });
        assert_eq!(ben.live_values_of_others, [ForeignValue {
            fixture: "A".into(),
            channel: anna.own_values[0].channel.clone(),
            value: anna.own_values[0].value.clone(),
            user: "\"Anna\"".into(),
            is_locked: true,
        }]);

        engine.programmers.clear(ANNA);
        let ben = engine.programmer_state(BEN, &sessions);
        assert_eq!(ben.own_values[0].state, OwnValueState::Suppressed { by: None });
    }

    #[test]
    fn values_of_disconnected_users_are_not_locked() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0), &both()).unwrap();

        let state = engine.programmer_state(BEN, &sessions_of(UserRole::Programmer, false));
        assert!(!state.live_values_of_others[0].is_locked);
    }

    #[test]
    fn clients_see_why_they_are_blind() {
        let mut engine = engine();
        engine.programmers.go_blind(BEN);
        engine.set_value(BEN, "A", "Dimmer", &Percent(100.0), &both()).unwrap();

        let state = engine.programmer_state(BEN, &both());
        assert_eq!((state.mode, &state.own_values[0].state), (ProgrammerMode::Blind, &OwnValueState::Blind));
        assert!(engine.programmer_state(ANNA, &both()).live_values_of_others.is_empty());
        let mode = engine.programmer_state(BEN, &sessions_of(UserRole::BlindProgrammer, true)).mode;
        assert_eq!(mode, ProgrammerMode::AlwaysBlind);
    }

    #[test]
    fn locked_channels_can_be_taken() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0), &both()).unwrap();
        let state = engine.set_value(BEN, "A", "Dimmer", &Percent(0.0), &both()).unwrap();
        assert_eq!(state, ValueState::SuppressedBy(vec![ANNA]));
        assert_eq!(engine.list_programmer(BEN)[0].state, state);
        assert_eq!(layers(&engine.output_update()), [vec![(1, 255)]]);

        engine.take_values(BEN, "A", Some("dimmer"), &both()).unwrap();
        assert_eq!(layers(&engine.output_update()), [vec![(1, 0)]]);
        assert_eq!(engine.notices, [
            TakenNotice { to: ANNA, by: BEN, fixture: "A".into(), name: Some("Dimmer".into()) }
        ]);
        assert_eq!(engine.take_values(BEN, "A", None, &both()), Err(FixtureError::NothingToTake));
    }

    #[test]
    fn blind_users_cannot_change_the_output() {
        let mut engine = engine();
        engine.programmers.go_blind(ANNA);
        assert_eq!(engine.set_value(ANNA, "A", "Pan", &Percent(100.0), &both()), Ok(ValueState::Blind));
        assert_eq!(engine.take_values(ANNA, "A", None, &both()), Err(FixtureError::ProgrammerIsBlind));
        assert!(layers(&engine.output_update()).is_empty());
        assert_eq!(engine.go_live(ANNA, &both()), Ok(ValueState::Live));

        let blind_role = Sessions::from([(1, ClientSession::new_test("Anna", UserRole::BlindProgrammer, true))]);
        assert_eq!(engine.go_live(ANNA, &blind_role), Err(FixtureError::RoleIsBlind));
        assert_eq!(engine.adopt_programmers(ANNA, None, &blind_role), Err(FixtureError::RoleIsBlind));
    }

    #[test]
    fn programmers_can_be_listed() {
        let mut engine = engine();
        engine.set_value(ANNA, "B", "Pan", &Percent(50.0), &both()).unwrap();

        assert_eq!(engine.list_programmer(BEN), []);
        assert_eq!(engine.list_programmer(ANNA), [ProgrammerEntry {
            fixture: "B".into(), attribute: "Pan".into(), value: "50%".into(), state: ValueState::Live
        }]);
    }

    #[test]
    fn single_attributes_can_be_cleared() {
        let mut engine = engine();
        engine.set_value(ANNA, "A", "Pan", &Percent(100.0), &both()).unwrap();
        engine.set_value(ANNA, "A", "Dimmer", &Percent(100.0), &both()).unwrap();

        engine.clear_values(ANNA, "A", Some("pan")).unwrap();
        assert_eq!(layers(&engine.output_update()), [vec![(1, 255)]]);
        engine.clear_values(ANNA, "A", None).unwrap();
        assert!(layers(&engine.output_update()).is_empty());
        assert!(matches!(engine.clear_values(ANNA, "A", Some("Zoom")), Err(FixtureError::UnknownAttribute { .. })));
    }

    /// A fixture G with a gobo position that is an index or a rotation, and a prism that needs the rotation mode too
    fn engine_with_modes() -> FixtureEngine {
        let function = |name: &str, attribute, dmx_range, master: Option<usize>| Function {
            name: name.into(),
            logical_channel: "L".into(),
            attribute: Some(attribute),
            dmx_range,
            default: 0,
            physical_from: 0.0,
            physical_to: 1.0,
            mode_condition: master.map(|function| ModeCondition {
                channel: 2, function: Some(function), dmx_range: if function == 0 { 0..=127 } else { 128..=255 }
            }),
            channel_sets: vec![],
        };
        let channel = |name: &str, offset, functions| Channel {
            name: name.into(),
            geometry_path: vec!["Base".into()],
            part: FixturePart::Whole,
            dmx_break: 1,
            offsets: vec![offset],
            functions,
            initial_function: Some(0),
        };
        let attribute = |name: &str| Attribute {
            name: name.into(),
            pretty_name: name.into(),
            feature_group: None,
            activation_group: None,
            unit: PhysicalUnit::None,
        };
        let fixture_type = FixtureType {
            name: "Spot".into(),
            manufacturer: "M".into(),
            mode: "Mode".into(),
            attributes: ["Index", "Rotate", "Prism", "Mode"].map(attribute).into(),
            channels: vec![
                channel("Gobo", 0, vec![function("Index", 0, 0..=255, Some(0)), function("Rotate", 1, 0..=255, Some(1))]),
                channel("Prism", 1, vec![function("Prism", 2, 0..=255, Some(1))]),
                channel("Mode", 2, vec![function("IndexMode", 3, 0..=127, None), function("RotateMode", 3, 128..=255, None)]),
            ],
            relations: vec![],
            can_have_children: true,
            subfixtures: vec![],
        };

        let mut engine = FixtureEngine::default();
        engine.add_fixture("G".into(), RequestedType::Loaded(Box::new(fixture_type)), &[(0, 0)]).unwrap();
        engine
    }

    /// Sets a value and returns all live values by channel index
    fn set_and_merge(engine: &mut FixtureEngine, user: User, attribute: &str, percent: f64) -> Vec<(usize, u32)> {
        engine.set_value(user, "G", attribute, &Percent(percent), &both()).unwrap();
        merge(engine)
    }

    fn merge(engine: &mut FixtureEngine) -> Vec<(usize, u32)> {
        engine.suppress_unavailable_values();
        let mut values = layers(&engine.output_update()).concat();
        values.sort();
        values
    }

    #[test]
    fn modes_are_set_and_replace_values_that_need_another_mode() {
        let mut engine = engine_with_modes();
        assert_eq!(set_and_merge(&mut engine, ANNA, "Rotate", 100.0), [(0, 255), (2, 191)]);
        assert_eq!(set_and_merge(&mut engine, ANNA, "Prism", 100.0), [(0, 255), (1, 255), (2, 191)]);
        // The prism doesn't exist in this mode
        assert_eq!(set_and_merge(&mut engine, ANNA, "Index", 0.0), [(0, 0), (2, 63)]);

        set_and_merge(&mut engine, ANNA, "Rotate", 100.0);
        // The mode keeps its function, so the rotation still fits
        assert_eq!(set_and_merge(&mut engine, ANNA, "Mode", 0.0), [(0, 255), (2, 128)]);
    }

    #[test]
    fn programmers_list_attributes_instead_of_functions() {
        let mut engine = engine_with_modes();
        set_and_merge(&mut engine, ANNA, "Index", 100.0);

        let mut attributes: Vec<_> = engine.list_programmer(ANNA).into_iter().map(|entry| entry.attribute).collect();
        attributes.sort();
        // The function of the mode is called "IndexMode"
        assert_eq!(attributes, ["Index", "Mode"]);
    }

    #[test]
    fn modes_stay_as_long_as_they_are_needed() {
        let mut engine = engine_with_modes();
        set_and_merge(&mut engine, ANNA, "Rotate", 100.0);
        set_and_merge(&mut engine, ANNA, "Prism", 100.0);

        engine.clear_values(ANNA, "G", Some("Prism")).unwrap();
        assert_eq!(merge(&mut engine), [(0, 255), (2, 191)]);
        engine.clear_values(ANNA, "G", Some("Rotate")).unwrap();
        assert_eq!(merge(&mut engine), []);

        set_and_merge(&mut engine, ANNA, "Rotate", 100.0);
        engine.clear_values(ANNA, "G", Some("Mode")).unwrap();
        assert_eq!(merge(&mut engine), []);
    }

    #[test]
    fn taken_modes_suppress_values_that_need_another_mode() {
        let mut engine = engine_with_modes();
        set_and_merge(&mut engine, ANNA, "Rotate", 100.0);
        set_and_merge(&mut engine, ANNA, "Prism", 100.0);
        // Nothing of it works without the mode
        assert_eq!(set_and_merge(&mut engine, BEN, "Index", 100.0), [(0, 255), (1, 255), (2, 191)]);

        engine.take_values(BEN, "G", Some("Index"), &both()).unwrap();
        assert_eq!(merge(&mut engine), [(0, 255), (2, 63)]);
        assert_eq!(engine.list_programmer(ANNA).len(), 3);
    }

    /// A fixture P with a mode channel, and two pixels with a dimmer that needs the upper half of the mode
    fn engine_with_pixels() -> FixtureEngine {
        let mut engine = engine_with_modes();
        let mut fixture_type = FixtureType::clone(&engine.patch.find("G").unwrap().1.fixture_type);
        for (index, pixel) in ["Pixel 1", "Pixel 2"].into_iter().enumerate() {
            let channel = &mut fixture_type.channels[index];
            channel.name = "Dimmer".into();
            channel.geometry_path.push(pixel.into());
            channel.functions.retain(|function| function.name != "Index");
            channel.functions[0].attribute = Some(2);
        }
        fixture_type.subfixtures = assign_subfixtures(&mut fixture_type.channels);

        engine.add_fixture("P".into(), RequestedType::Loaded(Box::new(fixture_type)), &[(10, 0)]).unwrap();
        engine
    }

    /// The entries of a programmer, for example `P.Pixel 1 Prism 50%`
    fn entries(engine: &FixtureEngine, user: User) -> Vec<String> {
        let mut entries: Vec<_> = engine.list_programmer(user).into_iter()
            .map(|entry| format!("{} {} {}", entry.fixture, entry.attribute, entry.value))
            .collect();
        entries.sort();
        entries
    }

    #[test]
    fn subfixtures_have_their_own_values() {
        let mut engine = engine_with_pixels();
        engine.set_value(ANNA, "P", "Prism", &Percent(50.0), &both()).unwrap();
        engine.set_value(ANNA, "P.pixel 1", "Prism", &Percent(70.0), &both()).unwrap();
        let mode = entries(&engine, ANNA).remove(0);
        assert!(mode.starts_with("P Mode "));
        assert_eq!(entries(&engine, ANNA), [mode.as_str(), "P.Pixel 1 Prism 70%", "P.Pixel 2 Prism 50%"]);

        // The other pixel still needs the mode
        engine.clear_values(ANNA, "P.Pixel 1", None).unwrap();
        assert_eq!(entries(&engine, ANNA), [mode.as_str(), "P.Pixel 2 Prism 50%"]);
        engine.clear_values(ANNA, "P.Pixel 2", None).unwrap();
        assert!(entries(&engine, ANNA).is_empty());
    }

    #[test]
    fn subfixtures_can_be_taken() {
        let mut engine = engine_with_pixels();
        engine.set_value(ANNA, "P", "Prism", &Percent(50.0), &both()).unwrap();
        engine.take_values(BEN, "P.pixel 2", None, &both()).unwrap();

        let live = engine.list_programmer(ANNA).into_iter().filter(|entry| entry.state == ValueState::Live);
        assert_eq!(live.map(|entry| entry.fixture).collect::<Vec<_>>(), ["P.Pixel 1"]);
        assert_eq!(engine.notices, [TakenNotice { to: ANNA, by: BEN, fixture: "P.Pixel 2".into(), name: None }]);
    }

    #[test]
    fn unknown_subfixtures_cause_an_error() {
        let engine = engine_with_pixels();
        let error = |name| engine.patch.find_part(name).unwrap_err().to_string();

        assert_eq!(error("P.Pixel 3"), "\"P\" has no subfixture \"Pixel 3\". Available: Pixel 1, Pixel 2");
        assert_eq!(error("G.Pixel 1"), "\"G\" has no subfixtures");
        assert_eq!(error("X.Pixel 1"), "There is no fixture named \"X\"");
    }

    /// The pixels P and the spot G on "truss", which is a part of "house"
    fn engine_with_groupings() -> FixtureEngine {
        let mut engine = engine_with_pixels();
        for name in ["truss", "house"] {
            let fixture_type = RequestedType::Loaded(Box::new(FixtureType::new_grouping()));
            engine.add_fixture(name.into(), fixture_type, &[]).unwrap();
        }
        for (name, parent) in [("P", "truss"), ("G", "truss"), ("truss", "house")] {
            engine.patch.set_parent(name, Some(parent)).unwrap();
        }
        engine
    }

    #[test]
    fn groupings_change_everything_inside() {
        let mut engine = engine_with_groupings();
        engine.set_value(ANNA, "house", "Prism", &Percent(50.0), &both()).unwrap();
        let mut fixtures: Vec<_> = engine.list_programmer(ANNA).into_iter().map(|entry| entry.fixture).collect();
        fixtures.sort();
        // Including the mode of both fixtures
        assert_eq!(fixtures, ["G", "G", "P", "P.Pixel 1", "P.Pixel 2"]);

        engine.clear_values(ANNA, "truss", Some("Prism")).unwrap();
        assert!(engine.list_programmer(ANNA).is_empty());
        // Only one of them has it
        engine.set_value(ANNA, "house", "Index", &Percent(50.0), &both()).unwrap();
        assert!(engine.list_programmer(ANNA).iter().all(|entry| entry.fixture == "G"));
        engine.clear_values(ANNA, "house", None).unwrap();
        assert!(engine.list_programmer(ANNA).is_empty());
    }

    #[test]
    fn taken_groupings_cause_a_single_message() {
        let mut engine = engine_with_groupings();
        engine.set_value(ANNA, "house", "Prism", &Percent(50.0), &both()).unwrap();
        let state = engine.set_value(BEN, "house", "Prism", &Percent(70.0), &both()).unwrap();
        assert_eq!(state, ValueState::SuppressedBy(vec![ANNA]));

        engine.take_values(BEN, "house", None, &both()).unwrap();
        assert_eq!(engine.notices, [TakenNotice { to: ANNA, by: BEN, fixture: "house".into(), name: None }]);
        assert!(engine.list_programmer(BEN).iter().all(|entry| entry.state == ValueState::Live));
        assert_eq!(engine.take_values(BEN, "house", None, &both()), Err(FixtureError::NothingToTake));
    }

    #[test]
    fn errors_of_groupings_contain_everything_that_is_available() {
        let mut engine = engine_with_groupings();
        let mut error = |fixture, attribute| {
            engine.set_value(ANNA, fixture, attribute, &Percent(50.0), &both()).unwrap_err().to_string()
        };

        assert_eq!(error("house", "Zoom"), "There is no attribute \"Zoom\". Available: Index, Rotate, Prism, Mode");
        // Only the spot next to the pixels has an index
        assert_eq!(error("P", "Index"), "There is no attribute \"Index\". Available: Prism, Mode");
    }
}
