use std::{fmt, fs, io, thread};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::fmt::Formatter;
use std::io::Write;
use std::sync::{mpsc, Mutex, OnceLock, RwLock};
use std::sync::mpsc::SyncSender;
use chrono::{DateTime, Local, NaiveDateTime};
use serde::{Deserialize, Serialize};

/// Defines the severity or category of a log message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogLevel {
    /// A background success event or system confirmation.
    SuccessEvent,
    /// General informational message.
    Info,
    /// Warning about a non-fatal issue or unexpected behavior.
    Warning,
    /// Critical or fatal system error.
    Error,
    /// An error triggered by invalid user input or actions.
    UserError,
    /// A success message resulting directly from a user action.
    UserSuccess,
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let text = match self {
            LogLevel::SuccessEvent =>   "Success",
            LogLevel::Info =>           "INFO",
            LogLevel::Warning =>        "WARN",
            LogLevel::Error =>          "ERROR",
            LogLevel::UserError =>      "USER ERROR",
            LogLevel::UserSuccess =>    "USER success"
        };

        write!(f, "{text}")
    }
}

/// Internal representation of a single log event.
#[derive (Debug,Clone)]
pub struct LogMessage {
    /// The severity level of the message.
    level: LogLevel,
    /// The actual log text.
    text: String,
    /// The local time when the message was dispatched.
    timestamp: DateTime<Local>,
    /// Flag indicating whether this message is only relevant in debug mode.
    is_debug: bool,
    
}

/// Trait for destinations that can process and output log messages.
///
/// Sinks must be thread-safe (`Send + Sync`) to be utilized by the background logger.
pub trait LogSink: Send + Sync {
    /// Processes a single incoming log message.
    ///
    /// # Arguments
    ///
    /// * `msg` - Reference to the structured [`LogMessage`]
    fn receive(&self, msg: &LogMessage);
}

/// The central logging dispatcher that routes messages to all registered sinks.
///
/// Unlike a single shared background thread, each registered [`LogSink`] runs on its
/// own dedicated thread with its own bounded queue. This ensures that a slow or
/// blocking sink (e.g. a [`TerminalSink`] waiting on a locked `stdout`) can never
/// delay or starve any other sink.
pub struct Logger {
    /// One bounded sender queue per registered sink. Each queue feeds a dedicated
    /// background thread that owns and drives its corresponding [`LogSink`].
    sink_txs: RwLock<Vec<SyncSender<LogMessage>>>,
}

impl Logger {
    /// Retrieves or initializes the global singleton instance of the [`Logger`].
    pub fn global() -> &'static Logger {
        static LOGGER: OnceLock<Logger> = OnceLock::new();
        LOGGER.get_or_init(|| Logger {
            sink_txs: RwLock::new(Vec::new()),
        })
    }

    /// Registers a new log sink and spawns a dedicated background thread for it.
    ///
    /// Each sink receives its own bounded [`SyncSender`]/[`Receiver`](std::sync::mpsc::Receiver) pair and runs
    /// entirely independently of every other registered sink. This means a slow sink
    /// (e.g. one that waits on I/O) cannot block or delay message delivery to any
    /// other sink.
    ///
    /// # Arguments
    ///
    /// * `sink` - A boxed instance implementing the [`LogSink`] trait
    pub fn add_sink(&self, sink: Box<dyn LogSink>) {
        let (tx, rx) = mpsc::sync_channel::<LogMessage>(4_096);

        thread::spawn(move || {
            while let Ok(msg) = rx.recv() {
                sink.receive(&msg)
            }
        });

        self.sink_txs.write().unwrap().push(tx);
    }

    /// Creates a new log message and dispatches it to every registered sink's queue.
    ///
    /// Delivery to each sink is non-blocking: if a sink's queue is full (e.g. because
    /// its thread is stuck or too slow to keep up), the message is silently dropped
    /// for that sink only. This guarantees that `dispatch` itself never blocks the
    /// calling thread and that one saturated sink cannot affect delivery to others.
    ///
    /// # Arguments
    ///
    /// * `level`    - The severity level of the message
    /// * `text`     - The formatted log text
    /// * `is_debug` - Whether this message should only be visible in debug builds
    pub fn dispatch(&self, level: LogLevel, text: String, is_debug: bool) {
        let msg = LogMessage {
            level,
            text,
            timestamp: Local::now(),
            is_debug,
        };

        if let Ok(txs) = self.sink_txs.read() {
            for tx in txs.iter() {
                let _ = tx.try_send(msg.clone());
            }
        }
    }
}

/// Dispatches a formatted log message to the global logger.
///
/// This macro is the primary interface for logging throughout the application. It behaves
/// exactly like standard Rust formatting macros (e.g., `println!` or `format!`), allowing
/// you to easily interpolate variables into your log messages. Messages sent via `r_log!`
/// are always processed and distributed to all registered sinks (like terminal and files),
/// regardless of whether the application is compiled in debug or release mode.
///
/// # Arguments
///
/// * `$level` - The severity of the log, provided as a [`LogLevel`] variant (e.g., `LogLevel::Info`,
///   `LogLevel::Warning`).
/// * `$arg`   - A format string and an arbitrary number of formatting arguments, following standard `std::fmt` syntax.
///
/// # Examples
///
/// ```rust
/// use crate::common::{r_log, logging::LogLevel};
/// // Basic usage with a simple string
/// r_log!(LogLevel::Info, "System initialized successfully");
///
/// // Formatting with variables
/// let port = 8080;
/// r_log!(LogLevel::SuccessEvent, "Server listening on port {}", port);
///
/// // Logging complex errors
/// let path = "/home/user/Documents/config.cfg";
/// let err = "No File found";
/// r_log!(LogLevel::Error, "Failed to load configuration file at {}: {}", path, err);
/// ```
#[macro_export]
macro_rules! r_log {
    ($level:expr, $($arg:tt)*) => {
        $crate::logging::Logger::global().dispatch($level, format!($($arg)*), false)
    }
}

/// Dispatches a formatted debug log message to the global logger.
///
/// This macro functions identically to [`r_log!`], but messages logged with this macro
/// are strictly flagged as debug messages. The visibility of these messages depends
/// on the configured [`LogSink`]s.
///
/// Specifically, the default [`TerminalSink`] will ignore and hide these messages when
/// the application is compiled in release mode (i.e., `not(debug_assertions)`).
/// However, the default [`FileSink`] will always record them, regardless of the build
/// profile, ensuring debug trails are kept in the logs without cluttering the user's terminal.
///
/// # Arguments
///
/// * `$level` - The severity of the log, provided as a [`LogLevel`] variant.
/// * `$arg`   - A format string and its arguments, following standard `std::fmt` syntax.
#[macro_export]
macro_rules! r_debug_log {
    ($level:expr, $($arg:tt)*) => {
        $crate::logging::Logger::global().dispatch($level, format!($($arg)*), true)
    };
}

/// A log sink that formats and prints messages to standard output, supporting terminal colors and interactive prompts.
pub struct TerminalSink {
    /// An optional command-line prompt string to restore after printing a log line.
    pub cli_prompt: Option<String>,
}

impl LogSink for TerminalSink {
    fn receive(&self, message: &LogMessage) {
        if message.is_debug && !cfg!(all(debug_assertions, not(test))) {
            return;
        }
        
        let color = match message.level {
            LogLevel::SuccessEvent =>   "\x1B[42m\x1B[30m",
            LogLevel::Info =>           "\x1B[44m\x1B[30m",
            LogLevel::Warning =>        "\x1B[43m\x1B[30m",
            LogLevel::Error =>          "\x1B[41m\x1B[30m",
            LogLevel::UserError =>      "\x1B[35m",
            LogLevel::UserSuccess =>    "\x1B[32m",
        };

        let width = crossterm::terminal::size()
            .map(|(width, _height)| (width as usize).saturating_sub(2).min(500) )
            .unwrap_or(80);
        let time = message.timestamp.format("%H:%M:%S");
        let raw_line = format!("({}) [{:-^12}] {}", time, message.level.to_string(), message.text);

        let is_system_message = color.contains("\x1B[4");
        let log_line = match is_system_message {
            true =>     format!("{} {:<width$} \x1B[0m", color, raw_line),
            false =>    format!("{} {} \x1B[0m", color, raw_line)
        };


        let stdout = io::stdout();
        let mut handle = stdout.lock();

        if let Some(prompt) = &self.cli_prompt {
            write!(handle,"\r\x1b[2K").unwrap();
            writeln!(handle, "{}", log_line).unwrap();
            write!(handle, "{}", prompt).unwrap();
            handle.flush().unwrap();
        } else {
            writeln!(handle, "{}", log_line).unwrap();
            handle.flush().unwrap();
        }

    }
}

/// How many archived logs are kept per program, unless configured otherwise.
pub const DEFAULT_MAX_ARCHIVED_LOGS: usize = 10;

/// Time format in the name of an archived log.
const ARCHIVE_TIME_FORMAT: &str = "%Y-%m-%d_%H-%M-%S";

/// Prefix of an archived log if its creation time is unknown.
const UNKNOWN_TIME_PREFIX: &str = "old_file_backuped_";

/// Returns the path of a log file in the global data folder of the operating system, for example
/// `~/.local/share/photon/logs` on Linux. Creates the folder if necessary.
///
/// Falls back to the temp folder if the data folder is unavailable.
pub fn log_path(file_name: &str) -> PathBuf {
    if let Some(data_folder) = dirs::data_dir() {
        let folder = data_folder.join("photon").join("logs");
        match fs::create_dir_all(&folder) {
            Ok(()) => return folder.join(file_name),
            Err(e) => println!("Warning: Couldnt create log folder {}: {}", folder.display(), e),
        }
    }

    std::env::temp_dir().join(file_name)
}

/// A log sink that writes messages sequentially to a specified file.
pub struct FileSink {
    /// Thread-safe handle to the open log file.
    file: Mutex<File>,
}

impl FileSink {
    /// Initializes a new [`FileSink`]. If a file already exists at the given path, it is archived and renamed.
    /// Only the newest archives of this log are kept, older ones are deleted.
    ///
    /// # Arguments
    ///
    /// * `path` - The file path where logs should be written
    /// * `max_archived_logs` - How many archives to keep, not counting the current log
    pub fn new(path: impl AsRef<Path>, max_archived_logs: usize) -> FileSink {
        let path = path.as_ref();
        if let Err(e) = archive_old_log(path) {
            println!("Warning: Couldnt archive old Log-File: {}", e);
        }
        if let Err(e) = delete_oldest_archives(path, max_archived_logs) {
            println!("Warning: Couldnt delete old Log-Archives: {}", e);
        }

        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)
            .expect("Failed to open log file");

        Self {
            file: Mutex::new(file)
        }
    }
}

/// Adds the creation time to the name of a log file. Does nothing if there is no such file.
fn archive_old_log(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Ok(());
    }

    let metadata = path.metadata()?;
    let (time, prefix) = match metadata.created().or_else(|_| metadata.modified()) {
        Ok(time) => (DateTime::<Local>::from(time), ""),
        Err(_) => (Local::now(), UNKNOWN_TIME_PREFIX),
    };
    let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("backup");
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or("log");

    let archive_name = format!("{prefix}{}_{stem}.{extension}", time.format(ARCHIVE_TIME_FORMAT));
    fs::rename(path, path.with_file_name(archive_name))
}

/// Deletes the oldest archives of the given log file, until only `max_archived_logs` are left.
/// Files that are not named like an archive of this log are never touched.
fn delete_oldest_archives(path: &Path, max_archived_logs: usize) -> io::Result<()> {
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(());
    };
    let folder = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let suffix = format!("_{file_name}");

    let mut archives = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(time) = name.to_str().and_then(|name| name.strip_suffix(&suffix)) else {
            continue;
        };
        let time = time.strip_prefix(UNKNOWN_TIME_PREFIX).unwrap_or(time);
        if let Ok(time) = NaiveDateTime::parse_from_str(time, ARCHIVE_TIME_FORMAT) {
            archives.push((time, entry.path()));
        }
    }

    archives.sort();
    let surplus = archives.len().saturating_sub(max_archived_logs);
    for (_, archive) in archives.iter().take(surplus) {
        fs::remove_file(archive)?;
    }
    Ok(())
}

impl LogSink for FileSink {
    fn receive(&self, message: &LogMessage) {
        let time = message.timestamp.format("%H:%M:%S");

        let log_line = format!("({}) [{:-^12}] {}\n", time, message.level.to_string(), message.text);

        if let Ok(mut file) = self.file.lock() {
            let _ = file.write_all(log_line.as_bytes());

            let _ = file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_archives_of_the_same_log_are_kept() {
        let folder = std::env::temp_dir().join(format!("photon-{}-logs", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for day in 1..=12 {
            fs::write(folder.join(format!("2026-01-{day:02}_12-00-00_photon_gui.log")), "").unwrap();
        }
        let foreign_files = ["2025-01-01_12-00-00_photon_kernel.log", "my_photon_gui.log"];
        for name in foreign_files {
            fs::write(folder.join(name), "").unwrap();
        }
        fs::write(folder.join("photon_gui.log"), "previous run").unwrap();

        FileSink::new(folder.join("photon_gui.log"), 3);

        let names: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        fs::remove_dir_all(&folder).unwrap();

        // 3 archives (2 old ones and the previous run), the new log and the foreign files
        assert_eq!(names.len(), 3 + 1 + foreign_files.len());
        assert!(!names.contains(&"2026-01-10_12-00-00_photon_gui.log".to_string()));
        assert!(names.contains(&"2026-01-11_12-00-00_photon_gui.log".to_string()));
        assert!(foreign_files.iter().all(|name| names.contains(&name.to_string())));
    }
}
