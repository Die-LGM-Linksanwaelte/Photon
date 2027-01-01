//! # Common Crate
//!
//! This crate serves as the shared foundation for the Photon lighting control system,
//! providing the core data structures, protocols, and utilities utilized by both the
//! server engine and connected clients. By centralizing these definitions, it ensures
//! strict synchronization and compatibility across the entire application ecosystem.
//!
//! Additionally, this crate compiles into a lightweight Test-Client binary (`main.rs`)
//! used for debugging network connections, protocol validations, and raw server interactions.
//!
//! **Core Modules:**
//!
//! * **`cli_actions`**: Defines the structured representations of user commands and their expected responses, bridging
//!   raw input to actionable engine logic.
//! * **`attribute_value`**: The values a user can choose for a fixture, for example 45° or a gobo.
//! * **`dmx_plan`**: Tells the interface which channels exist, and which values they have.
//! * **`feature_catalog`**: Describes for clients what a fixture type can do, grouped by features like position or
//!   color.
//! * **`fixture`**: Contains DMX addresses, simple fixture types that are defined by commands, and the errors of
//!   fixtures.
//! * **`gdtf`**: Describes the GDTF files stored in the kernel, for example their name, manufacturer and DMX modes.
//! * **`helpers`**: Small functions that don't belong to a single module.
//! * **`logging`**: Provides a robust, thread-safe, and asynchronous logging infrastructure with customizable sinks
//!   (e.g., terminal and file output) and distinct severity levels.
//! * **`physical_unit`**: The units of attribute values, for example degrees for Pan.
//! * **`programmer_state`**: Tells clients which values are set, and which channels are locked by other users.
//! * **`networking`**: Outlines the comprehensive TCP communication protocol. This includes session management,
//!   client/server message definitions, and the real-time data subscription system.
#[macro_use]
pub mod logging;

pub mod attribute_value;
pub mod dmx_plan;
pub mod feature_catalog;
pub mod fixture;
pub mod gdtf;
pub mod helpers;
pub mod networking;
pub mod physical_unit;
pub mod programmer_state;
pub mod cli_actions;