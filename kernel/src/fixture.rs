//! # Fixture Module
//!
//! Everything about fixtures and the values users set on them. A dedicated thread, the [`FixtureEngine`], owns all of it
//! and handles one command after another. It tells the interface what to output.
//!
//! ## Key Components
//! - [`fixture_type`]: The model of a device in one of its DMX modes.
//! - [`patch`]: All fixtures with their addresses.
//! - [`programmer`]: The values of each user.
//! - [`value_selection`]: Finds the channels and functions for a value the user entered.
//! - [`dmx_values`] and [`dmx_plan`]: Convert the values to DMX for the interface.
mod custom_type;
mod dmx_plan;
mod dmx_values;
#[allow(dead_code)] //TODO Remove as soon as clients can request it
mod feature_catalog;
mod fixture_command;
mod fixture_engine;
pub(crate) mod fixture_type;
mod patch;
mod programmer;
mod value_selection;

pub use fixture_command::FixtureSummary;
pub use fixture_engine::{
    add_fixture, clear_programmer, define_type, get_fixture_type, list_fixtures, move_fixture, remove_fixture, set_value,
    FixtureEngine
};
pub use programmer::ProgrammerOwner;
