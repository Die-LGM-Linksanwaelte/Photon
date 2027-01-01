use std::fmt;
use std::fmt::Formatter;
use serde::{Deserialize, Serialize};
use crate::fixture::{FixtureSummary, PropertyType};
use crate::gdtf::{GdtfHash, GdtfInfo};
use crate::programmer_state::ProgrammerState;

/// Represents the full DMX patch configuration mapped out for the client,
/// structured as a 2D array (universes containing individual channels).
pub type DMXConfigForClientState = Vec<Vec<DMXConfigurationForClient>>;

/// All GDTFs stored in the kernel, ordered by manufacturer and name.
pub type GdtfList = Vec<(GdtfHash, GdtfInfo)>;

/// Defines the available data streams or engine states that a client can subscribe to.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub enum SubscribeTopic {
    /// The current DMX channel allocation and patch state.
    DMXConfiguration,
    /// All GDTFs stored in the kernel.
    Gdtfs,
    /// The basic data of all fixtures.
    Fixtures,
    /// All current values, from the view of the user who has subscribed.
    Programmer,
}

/// Container for the actual data payload dispatched during a topic update.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum TopicPayload {
    /// Payload carrying the synchronized DMX configuration state.
    DMXConfiguration(DMXConfigForClientState),
    /// Payload carrying all stored GDTFs.
    Gdtfs(GdtfList),
    /// Payload carrying all fixtures, in the order in which they were added.
    Fixtures(Vec<FixtureSummary>),
    /// Payload carrying the values of the user and the live values of all others.
    Programmer(ProgrammerState),
}

/// Specifies the frequency and condition under which the server transmits topic updates.
///
/// **Note:** Currently ignored. The kernel always sends changes, but limits how often.
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub enum UpdateMode {
    /// Updates are only transmitted when the underlying data actually changes.
    OnChange,
    /// Updates are transmitted continuously at a set interval, regardless of state changes.
    Continuous,
}

/// Implements the `Display` trait for the [`UpdateMode`] enum, providing a human-readable string representation.
impl fmt::Display for UpdateMode {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            UpdateMode::OnChange => f.write_str("OnChange"),
            UpdateMode::Continuous => f.write_str("Continuous"),
        }
    }
}

/// Represents the state of a single DMX channel tailored specifically for clear visual representation
/// in the client's GUI DMX overview.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum DMXConfigurationForClient {
    /// The DMX channel is currently unassigned.
    Empty,
    /// The DMX channel is allocated to a fixture property, providing necessary details for the UI.
    Reserved{
        /// The unique name of the fixture occupying this channel.
        fixture_name: String,
        /// The specific property type (e.g., Dimmer, Pan) mapped to this channel to display its function.
        property_type: PropertyType,
        /// The resolution layer of this channel (e.g., 0 for coarse, 1 for fine, 2 for ultra, ...).
        fine_degree: usize,
        /// A lightweight hash used by the GUI to assign consistent color coding to fixtures of the same type,
        /// keeping the DMX overview visually organized without cluttering it with full type names.
        fixture_type_hash: u8,
    },
}

impl TopicPayload {
    /// Retrieves the corresponding [`SubscribeTopic`] associated with this data payload.
    pub fn get_topic(&self) -> SubscribeTopic {
        match self {
            TopicPayload::DMXConfiguration(..) => SubscribeTopic::DMXConfiguration,
            TopicPayload::Gdtfs(..) => SubscribeTopic::Gdtfs,
            TopicPayload::Fixtures(..) => SubscribeTopic::Fixtures,
            TopicPayload::Programmer(..) => SubscribeTopic::Programmer,
        }
    }
}

/// Implements the `Display` trait for the [`SubscribeTopic`] enum, providing a human-readable string representation.
impl fmt::Display for SubscribeTopic {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Implements the `Display` trait for the [`UpdateMode`] enum, providing a human-readable string representation.
impl fmt::Display for UpdateMode {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            UpdateMode::OnChange => f.write_str("OnChange"),
            UpdateMode::Continuous => f.write_str("Continuous"),
        }
    }
}
