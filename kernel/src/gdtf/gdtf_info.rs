use common::gdtf::{GdtfHash, GdtfInfo, GdtfRevision};
use gdtf_parser::gdtf_xml_scheme::FixtureType;
use sha2::{Digest, Sha256};

/// Calculates the hash of the content of a GDTF file.
pub(super) fn hash_of(bytes: &[u8]) -> GdtfHash {
    let hash: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    hash.try_into().expect("A SHA-256 in hex is always a valid hash")
}

/// Collects the basic data of a fixture type.
///
/// # Arguments
///
/// * `fixture_type` - The fixture type of the GDTF file
/// * `rid`          - The ID on GDTF-Share, if known. The file itself doesn't contain it
pub(super) fn info_of(fixture_type: &FixtureType, rid: Option<u64>) -> GdtfInfo {
    GdtfInfo {
        name: fixture_type.name.clone(),
        manufacturer: fixture_type.manufacturer.clone(),
        revision: newest_revision(fixture_type),
        rid,
    }
}

fn newest_revision(fixture_type: &FixtureType) -> Option<GdtfRevision> {
    let newest = fixture_type.revisions.as_ref()?.revisions.iter().max_by_key(|revision| revision.date.0)?;

    Some(GdtfRevision {
        text: newest.text.clone(),
        date: newest.date.0.format("%Y-%m-%dT%H:%M:%S").to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_the_sha_256_in_hex() {
        assert_eq!(
            hash_of(b"abc").to_string(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
