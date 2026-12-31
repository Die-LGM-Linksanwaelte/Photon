//! # Fixture Engine
//!
//! This module provides the core actor-based [`FixtureEngine`] responsible for
//! managing fixture instances, tracking DMX channel reservations across universes,
//! and processing asynchronous commands (such as spawning, moving, or updating properties).
#[allow(dead_code)] //TODO Remove as soon as the DMX output uses it
mod dmx_plan;
#[allow(dead_code)] //TODO Remove as soon as the DMX output uses it
mod dmx_values;
mod fixture_engine;
mod fixture_command;
#[allow(dead_code)] //TODO Remove as soon as clients can request it
mod feature_catalog;
#[allow(dead_code)] //TODO Remove as soon as fixtures use this type instead of the one from common
pub(crate) mod fixture_type;

pub use fixture_engine::{get_fixture_type, move_fixture, new_fixture, remove_fixture, set_property, list_fixtures, FixtureEngine};