//! # Fixture Module
//!
//! Everything about fixtures and the values users set on them. A dedicated thread, the [`FixtureEngine`], owns all of
//! it and handles one command after another. It tells the interface what to output.
//!
//! ## Key Components
//! - [`fixture_api`]: The functions that control the engine from other threads.
//! - [`fixture_type`]: The model of a device in one of its DMX modes.
//! - [`patch`]: All fixtures with their addresses.
//! - [`programmer`]: The values of each user, and who is allowed to change which channel.
//! - [`selection`]: Finds the channels and functions for a value the user entered, with everything that belongs to it.
//! - [`dmx`]: Converts the values to DMX for the interface.
mod dmx;
mod fixture_api;
mod fixture_command;
mod fixture_engine;
pub(crate) mod fixture_type;
mod patch;
mod programmer;
mod selection;

pub use fixture_api::{
    add_fixture, adopt_programmers, clear_programmer, clear_values, define_type, end_programmer, get_feature_catalog,
    get_fixture_type, get_programmer_state, go_blind, go_live, list_fixtures, list_programmer, move_fixture,
    remove_fixture, set_parent, set_value, take_values
};
pub use fixture_command::{ProgrammerEntry, TakenNotice, ValueState};
pub use fixture_engine::FixtureEngine;
