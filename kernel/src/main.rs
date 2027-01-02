//! # Photon Lighting Control Kernel
//!
//! This is the main entry point for the Photon lighting control kernel executable.
//! It initializes the core logging infrastructure, parses command-line arguments,
//! boots the fixture engine and DMX output interfaces, activates the TCP networking layer
//! for client communication, and runs the primary interactive REPL shell.
mod cli;
mod networking;
mod fixture;
mod gdtf;
mod names;
mod user;

use std::io::{self, Write};
use std::{env, thread};
use std::time::Duration;
use common::{r_debug_log, r_log};
use common::logging::{log_path, FileSink, Logger, TerminalSink, DEFAULT_MAX_ARCHIVED_LOGS};
use common::logging::LogLevel::*;
use interface::interfaces::dmx_output_loop;
use crate::cli::run_command;
use crate::user::User;

/// The TCP port that is used without `--port [port]`.
const DEFAULT_PORT: u16 = 6767;

/// Spawns the background fixture and DMX output worker threads, activates the TCP network socket,
/// and enters the main REPL (Read-Eval-Print Loop) to process interactive user commands.
///
/// # Errors
///
/// Returns an `io::Error` if terminal input reading or output flushing fails.
fn main() -> io::Result<()> {
    let port = parse_port(env::args().skip(1)).unwrap_or_else(|e| {
        println!("{e}");
        thread::sleep(Duration::from_millis(50));
        std::process::exit(1);
    });

    if cfg!(all(debug_assertions, not(test))) {
        thread::sleep(Duration::from_millis(1000));
    }

    Logger::global().add_sink(Box::new(TerminalSink {cli_prompt: Some("> ".into())}));
    Logger::global().add_sink(Box::new(FileSink::new(log_path("kernel.log"), DEFAULT_MAX_ARCHIVED_LOGS)));

    #[cfg(all(not(debug_assertions), not(test)))]
    disable_ctrl_c();

    gdtf::init_storage(gdtf::GdtfStorage::open_global());
    let interface_receiver = fixture::FixtureEngine::spawn().expect("Failed to spawn FixtureEngine");
    thread::spawn(|| dmx_output_loop(interface_receiver).expect("\x1b[31martnet loop failed\x1b[0m"));
    networking::activate_socket(port);

    run_console()
}

#[cfg(all(not(debug_assertions), not(test)))]
fn disable_ctrl_c() {
    ctrlc::set_handler(|| r_log!(
        Warning, "Ctrl+C is disabled to prevent data loss. Please type 'exit' to shutdown safely."
    )).expect("Error setting Ctrl-C handler");
}

/// Executes the commands that are entered in the terminal. The kernel keeps running if it has no terminal.
fn run_console() -> io::Result<()> {
    loop {
        io::stdout().flush()?;

        let mut input = String::new();
        match io::stdin().read_line(&mut input) {
            // EOF: stdin is closed (e.g. when launched detached by the launcher).
            // Stop polling stdin but keep serving network clients from the worker threads.
            Ok(0) => {
                r_log!(Warning, "Stdin closed. Kernel keeps running in the background. \
                    Attach a terminal to use the CLI; shutdown via 'exit' requires an attached stdin.");
                loop { thread::park(); }
            }
            Ok(_) => run_console_command(input.trim()),
            Err(e) => r_log!(UserError, "Terminal input stream contained invalid UTF-8 \
                (e.g. from deleting special characters). Discarding input. Error: {}", e),
        }
    }
}

fn run_console_command(command: &str) {
    r_debug_log!(Info, "[Kernel Cli] User input: {}", command);
    let (level, text) = run_command(User::Console, command);
    r_log!(level, "[Kernel Cli] {}", text);
}

/// Parses the command-line arguments of the kernel executable. Only `--port [port]` is supported.
///
/// # Errors
///
/// Returns a message for the user if the port is no valid number, or an argument is unknown.
fn parse_port(mut arguments: impl Iterator<Item = String>) -> Result<u16, String> {
    let mut port = DEFAULT_PORT;

    while let Some(argument) = arguments.next() {
        if argument != "--port" {
            return Err(format!("Invalid argument: {argument}"));
        }
        if let Some(value) = arguments.next() {
            port = value.parse().map_err(|_| format!("Invalid port number: {value}"))?;
        }
    }

    Ok(port)
}
