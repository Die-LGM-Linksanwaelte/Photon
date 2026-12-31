use std::error::Error;
use std::fmt;
use std::fmt::{Display, Formatter};
use serde::{Deserialize, Serialize};
use crate::fixture::{ChannelIndex, MAX_CHANNEL, MAX_UNIVERSE};

/// Errors that can occur when managing fixtures and fixture types. Can be displayed to the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FixtureError {
    /// A fixture type with this name already exists.
    FixtureTypeNameAlreadyInUse(String),
    /// The definition of a fixture type contains an attribute or a channel multiple times, or a channel has no address or
    /// too many of them.
    InvalidChannelDefinition(String),
    /// There is no fixture type with this name.
    UnknownFixtureType(String),
    /// The GDTF or its mode can't be used. Contains the reason.
    UnusableGdtf(String),
    /// A fixture with this name already exists.
    FixtureNameAlreadyInUse(String),
    /// Fixture names can't be empty, and can't contain a dot, because it separates a fixture from its parts.
    InvalidFixtureName(String),
    /// There is no fixture with this name.
    UnknownFixture(String),
    /// The fixture needs one start address for each of its DMX breaks.
    WrongAddressCount { expected: usize, given: usize },
    /// The channel number is not below [`MAX_CHANNEL`].
    ChannelOutOfRange(ChannelIndex),
    /// The fixture doesn't fit into the [`MAX_UNIVERSE`] universes.
    UniverseOutOfRange,
    /// Another channel already has the same address. Contains its fixture and name.
    ChannelAlreadyInUse(String),
    /// The fixture doesn't have the attribute.
    UnknownAttribute { attribute: String, available: Vec<String> },
    /// The attribute has no channel set with this name.
    UnknownChannelSet { name: String, available: Vec<String> },
    /// The value is infinite or not a number.
    InvalidNumber,
}

impl Display for FixtureError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        use FixtureError::*;

        match self {
            FixtureTypeNameAlreadyInUse(name) => write!(f, "The fixture type name \"{name}\" is already used"),
            InvalidChannelDefinition(reason) => f.write_str(reason),
            UnknownFixtureType(name) => write!(f, "There is no fixture type named \"{name}\""),
            UnusableGdtf(reason) => f.write_str(reason),
            FixtureNameAlreadyInUse(name) => write!(f, "The fixture name \"{name}\" is already used"),
            InvalidFixtureName(name) => {
                write!(f, "\"{name}\" can't be used as fixture name, it must not be empty or contain a dot")
            }
            UnknownFixture(name) => write!(f, "There is no fixture named \"{name}\""),
            WrongAddressCount { expected, given } => {
                write!(f, "The fixture needs {expected} start addresses, one for each DMX break, but got {given}")
            }
            ChannelOutOfRange(channel) => {
                write!(f, "Channel {channel} doesn't exist, the last one of a universe is {}", MAX_CHANNEL - 1)
            }
            UniverseOutOfRange => write!(f, "The fixture exceeds the last universe {}", MAX_UNIVERSE - 1),
            ChannelAlreadyInUse(channel) => write!(f, "At least one channel overlaps with {channel}"),
            UnknownAttribute { attribute, available } => {
                write!(f, "There is no attribute \"{attribute}\". Available: {}", available.join(", "))
            }
            UnknownChannelSet { name, available } if available.is_empty() => {
                write!(f, "\"{name}\" is no number, and the attribute has no named values")
            }
            UnknownChannelSet { name, available } => {
                write!(f, "There is no value named \"{name}\". Available: {}", available.join(", "))
            }
            InvalidNumber => f.write_str("The value is not a valid number"),
        }
    }
}

impl Error for FixtureError {}
