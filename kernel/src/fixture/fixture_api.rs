//! The functions the rest of the kernel uses to control the [`FixtureEngine`](crate::fixture::FixtureEngine). Each of
//! them sends a command to its thread and waits for the answer.

use std::sync::{mpsc, Arc, OnceLock};
use std::sync::mpsc::Sender;
use common::attribute_value::ValueInput;
use common::feature_catalog::FeatureCatalog;
use common::fixture::{ChannelInUniverse, FixtureError, FixtureSummary, FixtureTypeId, FixtureTypeSource};
use common::programmer_state::ProgrammerState;
use crate::fixture::fixture_command::{
    FixtureCommand, ProgrammerCommand, ProgrammerEntry, RequestedType, ValueState
};
use crate::fixture::fixture_type::FixtureType;
use crate::gdtf::load_fixture_type;
use crate::user::User;

/// Sends commands to the thread of the engine.
static COMMAND_SENDER: OnceLock<Sender<FixtureCommand>> = OnceLock::new();

/// Connects this module to the engine.
///
/// # Errors
///
/// Returns an error if there already is an engine.
pub(super) fn set_command_sender(sender: Sender<FixtureCommand>) -> Result<(), &'static str> {
    COMMAND_SENDER.set(sender).map_err(|_| "The fixture engine has already been started!")
}

/// Sends a command to the engine and waits for its answer.
fn request<T>(command: impl FnOnce(Sender<T>) -> FixtureCommand) -> T {
    let (reply_to, reply) = mpsc::channel();
    let engine = COMMAND_SENDER.get().expect("CRITICAL: Engine not running!");

    engine.send(command(reply_to)).expect("CRITICAL: Engine has stopped!");
    reply.recv().expect("CRITICAL: Engine has stopped!")
}

/// Like [`request`], but for the values of a user.
fn request_programmer<T>(user: User, command: impl FnOnce(Sender<T>) -> ProgrammerCommand) -> T {
    request(|reply_to| FixtureCommand::Programmer { user, command: command(reply_to) })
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

/// Sets an attribute of a fixture in the programmer of the user. The value is suppressed if another user has the
/// channel live.
///
/// # Errors
///
/// Returns an error if the fixture, the attribute or the value doesn't exist.
pub fn set_value(
    user: User, fixture: String, attribute: String, value: ValueInput
) -> Result<ValueState, FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::SetValue { fixture, attribute, value, reply_to })
}

/// Makes channels live, even if another user has them live. That user gets a message, and their values are
/// suppressed.
///
/// # Arguments
///
/// * `user`    - Who wants to have the channels
/// * `fixture` - The name of the fixture or subfixture, see
///   [`Patch::find_part`](crate::fixture::patch::Patch::find_part)
/// * `scope`   - An attribute or activation group, or `None` for everything
///
/// # Errors
///
/// Returns an error if the fixture or attribute doesn't exist, the user works blind, or there is nothing to take.
pub fn take_values(user: User, fixture: String, scope: Option<String>) -> Result<(), FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::TakeValues { fixture, scope, reply_to })
}

/// Disconnects the programmer of the user from the output, including new values.
///
/// Returns the number of values that were live before.
pub fn go_blind(user: User) -> Result<usize, FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::GoBlind { reply_to })
}

/// Connects the programmer of the user to the output. Values are suppressed if another user has the channel live.
///
/// # Errors
///
/// * [`RoleIsBlind`](FixtureError::RoleIsBlind) – if the user must not change the output
pub fn go_live(user: User) -> Result<ValueState, FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::GoLive { reply_to })
}

/// Moves the values of disconnected users to the programmer of the user. Without a name, it adopts the values of all of
/// them.
///
/// # Errors
///
/// Returns an error if the user works blind, or there are no such values.
pub fn adopt_programmers(user: User, user_name: Option<String>) -> Result<(), FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::Adopt { user_name, reply_to })
}

/// Removes the programmer of a session that has ended. Must not be called while the session list is locked.
pub fn end_programmer(user: User) -> Result<(), FixtureError> {
    request(|reply_to| FixtureCommand::EndProgrammer { user, reply_to })
}

/// Returns all values in the programmer of the user.
pub fn list_programmer(user: User) -> Vec<ProgrammerEntry> {
    request_programmer(user, |reply_to| ProgrammerCommand::List { reply_to })
}

/// Describes all current values for the client of the user. Must not be called while the session list is locked.
pub fn get_programmer_state(user: User) -> ProgrammerState {
    request_programmer(user, |reply_to| ProgrammerCommand::GetState { reply_to })
}

/// Removes the values of a fixture from the programmer of the user.
///
/// # Arguments
///
/// * `user`    - Whose values should be removed
/// * `fixture` - The name of the fixture or subfixture, see
///   [`Patch::find_part`](crate::fixture::patch::Patch::find_part)
/// * `scope`   - An attribute or activation group, or `None` for everything
///
/// # Errors
///
/// Returns an error if the fixture or attribute doesn't exist.
pub fn clear_values(user: User, fixture: String, scope: Option<String>) -> Result<(), FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::ClearValues { fixture, scope, reply_to })
}

/// Removes all values from the programmer of the user.
pub fn clear_programmer(user: User) -> Result<(), FixtureError> {
    request_programmer(user, |reply_to| ProgrammerCommand::ClearAll { reply_to })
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
