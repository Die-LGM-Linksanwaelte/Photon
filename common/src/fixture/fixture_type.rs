use std::fmt;
use std::fmt::{Display, Formatter};
use serde::{Deserialize, Serialize};
use crate::fixture::ChannelIndex;

/// A simple fixture type that was defined by a command, for devices without a GDTF.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FixtureType {
    pub name: String,
    pub channels: Vec<ChannelDefinition>,
}

/// A single channel of a [`FixtureType`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelDefinition {
    /// What the channel controls. Every name is allowed, for example `Pan` or `Gobo1`.
    pub attribute: String,
    /// Distances to the start address from coarse to fine.
    pub offsets: Vec<ChannelIndex>,
}

/// Tells the kernel which type a new fixture should have.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FixtureTypeSource {
    /// The name of a type that was defined by a command.
    Custom(String),
    /// A mode of an imported GDTF.
    Gdtf {
        /// The name, the manufacturer and the name, or the start of the hash.
        gdtf: String,
        mode: String,
    },
    /// A fixture without channels that only contains other fixtures, for example a truss.
    Grouping,
}

impl Display for FixtureTypeSource {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            FixtureTypeSource::Custom(name) => write!(f, "\"{name}\""),
            FixtureTypeSource::Gdtf { gdtf, mode } => write!(f, "\"{gdtf}\" \"{mode}\""),
            FixtureTypeSource::Grouping => f.write_str("grouping"),
        }
    }
}
