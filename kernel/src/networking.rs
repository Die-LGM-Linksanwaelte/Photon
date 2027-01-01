//! # Kernel Networking Module
//!
//! This module acts as the central communication hub and TCP server management layer for the
//! Photon lighting control kernel. It is responsible for accepting incoming client connections,
//! enforcing protocol version compatibility, handling secure authentication handshakes, and
//! maintaining persistent user sessions.
//!
//! **Submodule Architecture:**
//!
//! * [`connection_engine`] - Manages global thread-safe server state, client session tracking,
//!   unique connection identifiers, and broadcast routines (such as graceful shutdown announcements).
//! * [`subscriptions`] - Implements the publish-subscribe pattern, maintaining continuous state
//!   buffers and dispatching targeted updates (such as DMX configurations) to active clients based
//!   on their subscriptions.
//! * [`update_schedule`] - Limits how often the same topic is sent.
//! * [`server_sockets`] - Binds the network socket, orchestrates individual client worker threads,
//!   and splits streams into independent, asynchronous read and write loops.
//! * [`handshake`] - Checks whether a new client uses the same version of the protocol.
//! * [`authentication`] - Starts, resumes and ends sessions.
//! * [`request_handling`] - Routes the messages of clients to the rest of the kernel and returns the answers.
mod authentication;
mod connection_engine;
mod handshake;
mod request_handling;
mod server_sockets;
mod subscriptions;
mod update_schedule;

pub(crate) use server_sockets::activate_socket;
pub(crate) use subscriptions::{notify_changed, on_dmx_config_update, on_fixtures_update};
pub(crate) use connection_engine::{announce_shutdown, notify_taken, sessions, ClientSession, Sessions};
