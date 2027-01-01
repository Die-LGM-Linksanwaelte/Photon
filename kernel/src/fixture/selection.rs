//! Finds the channels and functions that belong to the input of a user.
//!
//! - [`value_selection`]: The channels and functions for a value.
//! - [`linked_values`]: Adds the modes and activation groups that belong to these values.
//! - [`channel_scope`]: The channels of an attribute, an activation group or the whole fixture.
mod channel_scope;
mod linked_values;
mod value_selection;
