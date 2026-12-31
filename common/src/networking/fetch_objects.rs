use serde::{Deserialize, Serialize};
use crate::gdtf::{GdtfDetails, GdtfHash};
use crate::networking::subscription_objects::{SubscribeTopic, TopicPayload};

/// Defines the data that a client can request once.
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub enum FetchTopic {
    /// The current state of a topic, without subscribing to it.
    Current(SubscribeTopic),
    /// The DMX modes and warnings of a stored GDTF.
    GdtfDetails {
        hash: GdtfHash
    },
}

/// Container for the data requested with a [`FetchTopic`].
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum FetchPayload {
    /// The current state of the requested topic.
    Current(TopicPayload),
    /// The details of the requested GDTF.
    GdtfDetails(GdtfDetails),
}
