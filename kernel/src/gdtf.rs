//! # GDTF Module
//!
//! This module is the only part of Photon that knows GDTF files. It checks them with the `gdtf-parser` crate and stores
//! them in a global folder, which all projects share.
//!
//! ## Key Components
//! - [`GdtfStorage`]: The folder with all GDTF files.
//! - [`GdtfInfo`]: The basic data of a GDTF file, for example its name and manufacturer.
//! - [`GdtfHash`]: Identifies a GDTF file by its content.

mod gdtf_hash;
mod gdtf_info;
mod gdtf_storage;

pub use gdtf_hash::GdtfHash;
pub use gdtf_info::{GdtfInfo, GdtfRevision};
pub use gdtf_storage::{GdtfStorage, GdtfStorageError};
