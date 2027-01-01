//! # Fixture Module
//!
//! Everything about fixtures and the values users set on them. A dedicated thread, the [`FixtureEngine`], owns all of it
//! and handles one command after another. It tells the interface what to output.
//!
//! ## Key Components
//! - [`fixture_type`]: The model of a device in one of its DMX modes.
//! - [`patch`]: All fixtures with their addresses.
//! - [`programmer`]: The values of each user, and who is allowed to change which channel.
//! - [`value_selection`]: Finds the channels and functions for a value the user entered.
//! - [`linked_values`]: Adds the modes and activation groups that belong to these values.
//! - [`dmx_values`] and [`dmx_plan`]: Convert the values to DMX for the interface.
mod channel_scope;
mod custom_type;
mod dmx_plan;
mod dmx_values;
#[allow(dead_code)] //TODO Remove as soon as clients can request it
mod feature_catalog;
mod fixture_command;
mod fixture_engine;
pub(crate) mod fixture_type;
mod linked_values;
mod patch;
mod programmer;
mod value_selection;

pub use fixture_command::{FixtureSummary, ProgrammerEntry, TakenNotice, ValueState};
pub use fixture_engine::{
    add_fixture, adopt_programmers, clear_programmer, clear_values, define_type, end_programmer, get_fixture_type, go_blind,
    go_live, list_fixtures, list_programmer, move_fixture, remove_fixture, set_value, take_values, FixtureEngine
};
