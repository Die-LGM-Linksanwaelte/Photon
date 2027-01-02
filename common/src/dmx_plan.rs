//! # DMX Plan Module
//!
//! The kernel tells the interface with these types what to output. They only consist of channels, so the interface
//! doesn't have to know anything about fixtures, attributes or mode masters.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use serde::{Deserialize, Serialize};
use crate::fixture::{ChannelInUniverse, ChannelValue};

/// All channels of all fixtures. It changes if fixtures are patched, or if a mode master changes the default of a
/// channel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DmxPlan {
    pub channels: Vec<PlannedChannel>,
}

impl FromIterator<PlannedChannel> for DmxPlan {
    fn from_iter<T: IntoIterator<Item = PlannedChannel>>(channels: T) -> Self {
        Self { channels: channels.into_iter().collect() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedChannel {
    /// From coarse to fine. Empty if the channel has no output, because it is virtual or not patched.
    pub addresses: Vec<ChannelInUniverse>,
    /// Used as long as no layer contains the channel.
    pub default: PlannedValue,
}

/// A value together with everything that is necessary to multiply it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedValue {
    /// In the resolution of the channel.
    pub value: ChannelValue,
    /// The range of the function. A multiplied value never leaves it, because the device would do something else then.
    pub range: RangeInclusive<ChannelValue>,
    /// Indices of the channels in the [`DmxPlan`] that the value is multiplied with, for example a virtual dimmer.
    pub masters: Vec<usize>,
}

/// The values of a single source, for example the programmer of one user. The keys are indices of channels in the
/// [`DmxPlan`].
pub type ValueLayer = HashMap<usize, PlannedValue>;

/// Sent to the interface whenever something changes. The layers always belong to the newest plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputUpdate {
    /// `None` if the plan is still the same.
    pub plan: Option<DmxPlan>,
    /// All layers. If multiple layers contain the same channel, the last one is used.
    pub layers: Vec<ValueLayer>,
}
