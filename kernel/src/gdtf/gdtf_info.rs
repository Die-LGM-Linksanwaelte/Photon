use gdtf_parser::gdtf_xml_scheme::FixtureType;
use serde::{Deserialize, Serialize};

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

impl GdtfInfo {
    /// Collects the basic data of a fixture type.
    ///
    /// # Arguments
    ///
    /// * `fixture_type` - The fixture type of the GDTF file
    /// * `rid`          - The ID on GDTF-Share, if known. The file itself doesn't contain it
    pub fn new(fixture_type: &FixtureType, rid: Option<u64>) -> Self {
        Self {
            name: fixture_type.name.clone(),
            manufacturer: fixture_type.manufacturer.clone(),
            revision: newest_revision(fixture_type),
            rid,
        }
    }
}

fn newest_revision(fixture_type: &FixtureType) -> Option<GdtfRevision> {
    let newest = fixture_type.revisions.as_ref()?.revisions.iter().max_by_key(|revision| revision.date.0)?;

    Some(GdtfRevision {
        text: newest.text.clone(),
        date: newest.date.0.format("%Y-%m-%dT%H:%M:%S").to_string(),
    })
}
