//! # Fixture Module
//!
//! The parts of fixtures that are exchanged between the kernel, its clients and the interface. The fixtures themselves
//! only exist in the kernel.
//!
//! ## Key Components
//! - [`FixtureType`]: A simple fixture type that was defined by a command.
//! - [`FixtureTypeSource`]: Tells the kernel which type a new fixture should have.
//! - [`FixtureSummary`]: The basic data of an existing fixture for clients.
//! - [`FixtureError`]: Everything that can go wrong when fixtures are changed.

mod fixture_error;
mod fixture_summary;
mod fixture_type;
mod property_type;

pub use fixture_error::FixtureError;
pub use fixture_summary::{FixtureSummary, FixtureTypeId};
pub use fixture_type::{ChannelDefinition, FixtureType, FixtureTypeSource};
pub use property_type::{ColorPropertyType, PropertyType, SimplePropertyType};

/// The fundamental numeric data type used to represent raw DMX-Channel values internally.
///
/// **Scaling note:** Must match the bit-width requirements of [`MAX_FINE_DEGREES`]
pub type ChannelValue = u32;

/// The maximum number of bytes per channel (e.g., Coarse + Fine + Ultra + Uber = 4 degrees). It is limited by the size of
/// [`ChannelValue`].
pub const MAX_FINE_DEGREES: usize = 4;

/// The index type used to address individual DMX-Channels within a universe.
pub type ChannelIndex = u16;

/// The maximum number of DMX-Channels per universe (DMX512 standard).
pub const MAX_CHANNEL: ChannelIndex = 512;

/// The index type used to uniquely identify and address distinct DMX universes.
pub type UniverseIndex = usize;

/// The maximum number of universes, because Art-Net can't address more.
pub const MAX_UNIVERSE: UniverseIndex = 1 << 15;

/// A composite identifier representing a specific channel within a designated universe.
///
/// Combines a [`ChannelIndex`] and a [`UniverseIndex`] to pinpoint a unique DMX endpoint.
pub type ChannelInUniverse = (ChannelIndex, UniverseIndex);
