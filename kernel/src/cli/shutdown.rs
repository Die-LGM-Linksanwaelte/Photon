use std::io;
use std::io::Write;
use std::thread;
use std::time::Duration;
use common::logging::LogLevel::{Info, Warning};
use common::r_log;
use crate::networking::announce_shutdown;

/// Exits the kernel, or returns if the user cancels it.
///
/// # Arguments
///
/// * `save_changes` - Whether to save changes, or `None` to ask the user
pub(super) fn shutdown_kernel(save_changes: Option<bool>) {
    r_log!(Info, "Shutting down Kernel");
    let Some(save_changes) = save_changes.or_else(|| ask_to_save().expect("The terminal can't be used")) else {
        return;
    };

    if save_changes {
        r_log!(Warning, "Couldnt save changes ... not yet implemented");
    } else {
        r_log!(Warning, "Exiting without saving changes");
    }
    announce_shutdown();

    // Let in "lock-que" waiting logging-messages get to their turn, and the TCP have his last Fun.
    thread::sleep(Duration::from_millis(500));
    std::process::exit(0);
}

/// Returns whether the user wants to save, or `None` if they have canceled the shutdown.
fn ask_to_save() -> io::Result<Option<bool>> {
    // Stays locked, so no log message can interrupt the question
    let mut stdout = io::stdout().lock();

    write!(stdout, "\r\x1B[2K\x1b[33m[System] Do you want to save before exiting?\n\
        (1) Save and exit (Warning: Not yet implemented. Its impossible to save right now)\n\
        (2) Discard and exit\n\
        (0) Cancel\n>\
        \x1b[0m")?;
    stdout.flush()?;

    let mut choice = String::new();
    io::stdin().read_line(&mut choice)?;
    Ok(match choice.trim() {
        "1" => Some(true),
        "2" => Some(false),
        _ => {
            writeln!(stdout, "\x1b[32m[System] Exit canceled. Resuming kernel...\x1b[0m")?;
            None
        }
    })
}
