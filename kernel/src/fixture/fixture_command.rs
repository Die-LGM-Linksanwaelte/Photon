use std::sync::mpsc::Sender;
use common::attribute_value::ValueInput;
use common::fixture::{ChannelInUniverse, FixtureError};
use crate::fixture::fixture_type::FixtureType;
use crate::fixture::programmer::ProgrammerOwner;

/// The answer to a command that only succeeds or fails
pub(super) type Reply = Sender<Result<(), FixtureError>>;

/// Commands sent to the thread of the fixture engine. All of them get an answer.
pub(super) enum FixtureCommand {
    /// Makes a type that was defined by a command available for new fixtures.
    DefineType { definition: common::fixture::FixtureType, reply_to: Reply },
    AddFixture { name: String, fixture_type: RequestedType, addresses: Vec<ChannelInUniverse>, reply_to: Reply },
    MoveFixture { name: String, addresses: Vec<ChannelInUniverse>, reply_to: Reply },
    RemoveFixture { name: String, reply_to: Reply },
    /// Sets an attribute of a fixture in the programmer of the owner.
    SetValue { owner: ProgrammerOwner, fixture: String, attribute: String, value: ValueInput, reply_to: Reply },
    ClearProgrammer { owner: ProgrammerOwner, reply_to: Reply },
    GetTypeName { fixture: String, reply_to: Sender<Result<String, FixtureError>> },
    ListFixtures { reply_to: Sender<Vec<FixtureSummary>> },
}

/// The type of a new fixture
pub(super) enum RequestedType {
    /// The name of a type that was defined by a command
    Custom(String),
    /// Loaded from a GDTF
    Loaded(Box<FixtureType>),
}

/// The basic data of a fixture
pub struct FixtureSummary {
    pub name: String,
    pub fixture_type: String,
    /// The start addresses of all DMX breaks
    pub addresses: Vec<ChannelInUniverse>,
}
