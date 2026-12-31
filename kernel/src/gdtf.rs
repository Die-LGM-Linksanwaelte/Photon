//! # GDTF Module
//!
//! This module is the only part of Photon that knows GDTF files. It checks them with the `gdtf-parser` crate and stores
//! them in a global folder, which all projects share.
//!
//! ## Key Components
//! - [`import_gdtf`]: Checks and stores a GDTF, which was sent by a client or gets downloaded from GDTF-Share.
//! - [`list_gdtfs`]: The basic data of all stored GDTFs.
//! - [`gdtf_details`]: The DMX modes and warnings of a stored GDTF.
//! - [`load_fixture_type`]: Translates a DMX mode of a stored GDTF for new fixtures.
//! - [`GdtfStorage`]: The folder with all GDTF files.

mod gdtf_import;
mod gdtf_info;
mod gdtf_storage;
mod mode_translation;

pub use gdtf_import::{gdtf_details, import_gdtf, init_storage, list_gdtfs, load_fixture_type};
pub use gdtf_storage::GdtfStorage;
#[cfg(test)]
pub(crate) use gdtf_storage::{test_gdtf, test_gdtf_from};
