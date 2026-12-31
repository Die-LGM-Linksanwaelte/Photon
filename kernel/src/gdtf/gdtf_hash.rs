use std::fmt;
use std::fmt::{Display, Formatter};
use sha2::{Digest, Sha256};

/// The SHA-256 of a GDTF file. Two versions of the same device have different hashes, the same file always has the same.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GdtfHash(String);

impl GdtfHash {
    /// Calculates the hash of the content of a GDTF file.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// Reads the hash from the file name (without extension) of a stored GDTF. Returns `None` if it is no hash.
    pub fn from_file_name(name: &str) -> Option<Self> {
        let is_hash = name.len() == 64 && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        is_hash.then(|| Self(name.to_string()))
    }
}

impl Display for GdtfHash {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_the_sha_256_in_hex() {
        assert_eq!(
            GdtfHash::of(b"abc").to_string(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn only_hashes_are_accepted_as_file_name() {
        let hash = GdtfHash::of(b"abc");

        assert_eq!(GdtfHash::from_file_name(&hash.to_string()), Some(hash));
        assert_eq!(GdtfHash::from_file_name("Robe@Pointe"), None);
        assert_eq!(GdtfHash::from_file_name(&"g".repeat(64)), None);
    }
}
