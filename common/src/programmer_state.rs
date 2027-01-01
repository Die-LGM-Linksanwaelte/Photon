//! # Programmer State Module
//!
//! Tells clients which values are set at the moment. Every user gets their own view, because it depends on them which
//! values are their own and which channels are locked.

use serde::{Deserialize, Serialize};
use crate::attribute_value::FunctionValue;
use crate::feature_catalog::ChannelKey;

/// The values from the view of a single user. The lists have no particular order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgrammerState {
    pub mode: ProgrammerMode,
    /// The values in the programmer of the user.
    pub own_values: Vec<OwnValue>,
    /// The values of all other users that have an effect on the output.
    pub live_values_of_others: Vec<ForeignValue>,
}

/// Whether the programmer of a user is connected to the output
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgrammerMode {
    Live,
    /// The user has disconnected the whole programmer.
    Blind,
    /// The role of the user forbids to go live.
    AlwaysBlind,
}

/// A value in the programmer of the user
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnValue {
    /// The name of the whole fixture, also for channels of subfixtures.
    pub fixture: String,
    pub channel: ChannelKey,
    pub value: FunctionValue,
    pub state: OwnValueState,
}

/// Whether a value has an effect on the output
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OwnValueState {
    Live,
    /// The whole programmer is blind.
    Blind,
    /// Somebody else got the channel.
    Suppressed {
        /// The name of the user who has the channel live. `None` if it is free again.
        by: Option<String>,
    },
}

/// A live value of another user
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForeignValue {
    /// The name of the whole fixture, also for channels of subfixtures.
    pub fixture: String,
    pub channel: ChannelKey,
    pub value: FunctionValue,
    /// The name of the other user.
    pub user: String,
    /// Whether the channel has to be taken before it can be changed. Values of disconnected users stay live, but everybody
    /// can replace them.
    pub is_locked: bool,
}
