use std::fmt;
use std::fmt::Formatter;
use serde::{Deserialize, Serialize};
use crate::gdtf::GdtfDetails;

/// Everything a client can import into the kernel.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum ImportRequest {
    /// A device type for new fixtures.
    Gdtf(GdtfSource),
}

/// Defines where the kernel gets a GDTF file from.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum GdtfSource {
    /// The client sends the .gdtf file itself.
    File(FileContent),
    /// The kernel downloads the file from GDTF-Share.
    GdtfShare {
        /// The ID of the revision on GDTF-Share.
        rid: u64
    },
}

/// The result of a successful [`ImportRequest`].
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum ImportResult {
    Gdtf(GdtfDetails),
}

/// The content of a file. Its debug output only contains the size, because received messages are logged.
#[derive(Serialize, Deserialize, Clone)]
pub struct FileContent(pub Vec<u8>);

impl fmt::Debug for FileContent {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "FileContent({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_contains_no_file_content() {
        let request = ImportRequest::Gdtf(GdtfSource::File(FileContent(vec![42; 1000])));

        assert_eq!(format!("{request:?}"), "Gdtf(File(FileContent(1000 bytes)))");
    }
}
