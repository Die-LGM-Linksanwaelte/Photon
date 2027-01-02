use std::path::PathBuf;
use std::sync::OnceLock;

pub(crate) mod android_keyboard;
mod android_main;

pub(crate) static ANDROID_CONFIG_DIR: OnceLock<PathBuf> = OnceLock::new();
pub use android_main::parse_args;
