//! # Command Line Interface (CLI) Subcrate
//!
//! This subcrate provides the command-line parsing, action execution, and interactive
//! console logic for the application. It translates raw user input and network commands
//! into structured [`CliAction`](common::cli_actions::CliAction) representations and handles their execution,
//! logging, and error responses.
//!
//! ## Key Components
//! - [`command_parsing`]: Translates texts into actions.
//! - [`cli_executing`]: Executes actions and answers with a text or a structured response.
//! - [`fixture_actions`]: The part that is the same for both kinds of answers.
//! - [`text_output`]: Describes results, and formats lists and tables.
//! - [`debug_commands`]: Commands that only exist in debug builds.
//! - [`shutdown`]: Exits the kernel.
mod cli_executing;
mod command_parsing;
mod debug_commands;
mod fixture_actions;
mod shutdown;
mod text_output;

pub(crate) use cli_executing::execute_implicit_cli_action;
pub(crate) use command_parsing::run_command;
