use std::sync::Arc;
use std::sync::mpsc::Sender;
use common::attribute_value::ValueInput;
use common::fixture::{ChannelInUniverse, FixtureError, FixtureSummary, FixtureTypeId};
use common::programmer_state::ProgrammerState;
use crate::fixture::fixture_type::FixtureType;
use crate::user::User;

/// The answer to a command that only succeeds or fails
pub(super) type Reply = Sender<Result<(), FixtureError>>;

/// Commands sent to the thread of the fixture engine. All of them get an answer.
pub(super) enum FixtureCommand {
    /// Makes a type that was defined by a command available for new fixtures.
    DefineType { definition: common::fixture::FixtureType, reply_to: Reply },
    AddFixture { name: String, fixture_type: RequestedType, addresses: Vec<ChannelInUniverse>, reply_to: Reply },
    MoveFixture { name: String, addresses: Vec<ChannelInUniverse>, reply_to: Reply },
    RemoveFixture { name: String, reply_to: Reply },
    /// Attaches a fixture to another one, or detaches it if there is no parent.
    SetParent { name: String, parent: Option<String>, reply_to: Reply },
    /// Sets an attribute of a fixture in the programmer of the owner.
    SetValue {
        owner: User,
        fixture: String,
        attribute: String,
        value: ValueInput,
        reply_to: Sender<Result<ValueState, FixtureError>>,
    },
    /// Makes channels live, even if somebody else has them live. The name can be an attribute or an activation group, or
    /// `None` for the whole fixture.
    TakeValues { owner: User, fixture: String, name: Option<String>, reply_to: Reply },
    /// Removes the values of a fixture. The name has the same meaning as for [`TakeValues`](Self::TakeValues).
    ClearValues { owner: User, fixture: String, name: Option<String>, reply_to: Reply },
    ClearProgrammer { owner: User, reply_to: Reply },
    /// Removes the programmer of a session that has ended.
    EndProgrammer { owner: User, reply_to: Reply },
    /// The answer is the number of values that were live before.
    GoBlind { owner: User, reply_to: Sender<Result<usize, FixtureError>> },
    GoLive { owner: User, reply_to: Sender<Result<ValueState, FixtureError>> },
    /// Moves the values of disconnected users to the programmer of the owner. Without a name, it adopts all of them.
    AdoptProgrammers { owner: User, name: Option<String>, reply_to: Reply },
    ListProgrammer { owner: User, reply_to: Sender<Vec<ProgrammerEntry>> },
    /// Everything the client of the owner has to know about the current values.
    GetProgrammerState { owner: User, reply_to: Sender<ProgrammerState> },
    GetType { fixture: String, reply_to: Sender<Result<Arc<FixtureType>, FixtureError>> },
    /// The answer is `None` if there is no type with this ID.
    GetTypeById { id: FixtureTypeId, reply_to: Sender<Option<Arc<FixtureType>>> },
    ListFixtures { reply_to: Sender<Vec<FixtureSummary>> },
}

/// The type of a new fixture
pub(super) enum RequestedType {
    /// The name of a type that was defined by a command
    Custom(String),
    /// Loaded from a GDTF
    Loaded(Box<FixtureType>),
}

/// Whether changed values have an effect on the output
#[derive(Debug, Clone, PartialEq)]
pub enum ValueState {
    Live,
    /// The whole programmer of the user is blind.
    Blind,
    /// At least some of the values have no effect, because these users have the channels live. Empty if the channel is free
    /// again, but the value wasn't made live yet.
    SuppressedBy(Vec<User>),
}

/// A single value in a programmer
#[derive(Debug, PartialEq)]
pub struct ProgrammerEntry {
    /// The fixture or subfixture that has the attribute, for example `LedBar1.Pixel 7`
    pub fixture: String,
    /// The name that is also used to set the value, for example `Gobo1`
    pub attribute: String,
    pub value: String,
    pub state: ValueState,
}

/// Tells a user that somebody else has taken channels from them. Their own values are suppressed now.
#[derive(Debug, PartialEq)]
pub struct TakenNotice {
    pub to: User,
    pub by: User,
    /// A fixture or subfixture
    pub fixture: String,
    /// The activation group or attribute, or `None` for everything
    pub name: Option<String>,
}
