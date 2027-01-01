//! Finds the channels and functions that belong to the input of a user.
//!
//! - [`value_selection`]: The channels and functions for a value.
//! - [`linked_values`]: Adds the modes and activation groups that belong to these values.
//! - [`channel_routing`]: The channels that are meant by an attribute of a fixture or subfixture.
//! - [`channel_scope`]: The channels of an attribute, an activation group or a whole fixture.
mod channel_routing;
mod channel_scope;
mod linked_values;
mod value_selection;

pub use channel_scope::ChannelScope;
