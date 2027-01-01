//! Converts the values of the users to DMX for the interface.
//!
//! - [`dmx_values`]: The DMX value of each channel, depending on the current modes.
//! - [`dmx_plan`]: What the interface has to output, including relations between channels.
mod dmx_plan;
mod dmx_values;

pub use dmx_plan::PlanInput;
pub use dmx_values::{middle_of, ResolvedValue, ValueResolver};
