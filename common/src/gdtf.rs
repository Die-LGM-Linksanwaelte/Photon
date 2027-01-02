//! # GDTF Module
//!
//! The data about GDTF files that is exchanged between the kernel and its clients. Only the kernel knows the files
//! themselves.

use std::fmt;
use std::fmt::{Display, Formatter};
use serde::{Deserialize, Serialize};

/// The SHA-256 of a GDTF file in lowercase hex. Two versions of the same device have different hashes, the same file
/// always has the same.
///
/// It is used as file name, so invalid hashes are also rejected when they are received from a client.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct GdtfHash(String);

impl TryFrom<String> for GdtfHash {
    type Error = String;

    fn try_from(hash: String) -> Result<Self, Self::Error> {
        if hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
            Ok(Self(hash))
        } else {
            Err(format!("\"{hash}\" is no SHA-256 in lowercase hex"))
        }
    }
}

impl Display for GdtfHash {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The basic data of a GDTF file, which is available without reading the file itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GdtfInfo {
    pub name: String,
    pub manufacturer: String,
    /// The newest revision. Not every GDTF has one.
    pub revision: Option<GdtfRevision>,
    /// The ID of the revision on GDTF-Share. Only known if the file was downloaded from there.
    pub rid: Option<u64>,
}

/// A revision of a GDTF file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GdtfRevision {
    pub text: String,
    /// In the format of the GDTF, for example `2026-12-31T18:00:00`
    pub date: String,
}

/// Everything a client needs to know about a GDTF to use it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GdtfDetails {
    pub hash: GdtfHash,
    pub info: GdtfInfo,
    /// The names of all DMX modes
    pub modes: Vec<String>,
    /// Everything that is wrong in the file, but could be corrected or ignored
    pub warnings: Vec<GdtfWarning>,
}

/// A problem in a GDTF file that could be corrected or ignored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GdtfWarning {
    pub kind: GdtfWarningKind,
    pub text: String,
}

/// Defines what the kernel did because of a problem in a GDTF file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GdtfWarningKind {
    /// Information without any use was ignored. This is harmless and can occur hundreds of times in a single file.
    IgnoredExcessInformation,
    /// An invalid value was replaced by a valid one.
    ValueCorrected,
    /// A missing or invalid value was replaced by its default.
    FallbackUsed,
    /// Invalid information was removed.
    InvalidInformationDiscarded,
    /// Something couldn't be checked or processed.
    ProcessingSkipped,
    /// The file breaks a rule of the GDTF standard, but was used unchanged.
    ConstraintIgnored,
}

impl Display for GdtfWarningKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            GdtfWarningKind::IgnoredExcessInformation => "Ignored excess information",
            GdtfWarningKind::ValueCorrected => "Value corrected",
            GdtfWarningKind::FallbackUsed => "Fallback used",
            GdtfWarningKind::InvalidInformationDiscarded => "Invalid information discarded",
            GdtfWarningKind::ProcessingSkipped => "Processing skipped",
            GdtfWarningKind::ConstraintIgnored => "Constraint ignored",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_hashes_are_rejected() {
        let receive = |hash: &str| bincode::deserialize::<GdtfHash>(&bincode::serialize(hash).unwrap());
        let valid = "0123456789abcdef".repeat(4);

        assert_eq!(receive(&valid).unwrap().to_string(), valid);
        for invalid in ["", "../../secret", &valid[1..], &valid.to_uppercase(), &"g".repeat(64)] {
            assert!(receive(invalid).is_err());
        }
    }
}
