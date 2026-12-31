use std::{fmt, fs, io};
use std::collections::HashMap;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::path::{Path, PathBuf};
use common::logging::LogLevel::Warning;
use common::r_log;
use gdtf_parser::{GdtfError, GdtfFile};
use common::gdtf::{GdtfHash, GdtfInfo};
use crate::gdtf::gdtf_info::{hash_of, info_of};

/// The folder with all GDTF files, which are named after their [`GdtfHash`].
///
/// Next to each `<hash>.gdtf` is a `<hash>.json` with its [`GdtfInfo`], so the GDTFs themselves don't have to be read at
/// startup.
pub struct GdtfStorage {
    folder: PathBuf,
    infos: HashMap<GdtfHash, GdtfInfo>,
}

impl GdtfStorage {
    /// Opens the global folder of the operating system, for example `~/.local/share/photon/gdtf` on Linux.
    ///
    /// # Errors
    ///
    /// * [`io::Error`] - if the operating system has no such folder, or it can't be created
    pub fn open_global() -> io::Result<Self> {
        let data_folder = dirs::data_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "The system has no folder for application data"))?;

        Self::open(data_folder.join("photon").join("gdtf"))
    }

    /// Opens the given folder and creates it if necessary. Unusable files in it are skipped with a warning.
    pub fn open(folder: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&folder)?;
        let mut storage = Self { folder, infos: HashMap::new() };

        for entry in fs::read_dir(&storage.folder)? {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "gdtf") {
                storage.register(&path);
            }
        }

        Ok(storage)
    }

    /// Adds the info of a GDTF that is already in the folder.
    fn register(&mut self, path: &Path) {
        let Some(hash) = path.file_stem().and_then(|name| name.to_str())
            .and_then(|name| GdtfHash::try_from(name.to_string()).ok())
        else {
            r_log!(Warning, "Skipped {}: Only imported GDTFs can be used", path.display());
            return;
        };

        match self.read_info(&hash).or_else(|_| self.restore_info(&hash)) {
            Ok(info) => { self.infos.insert(hash, info); }
            Err(e) => r_log!(Warning, "Skipped {}: {}", path.display(), e),
        }
    }

    /// The basic data of all stored GDTFs, in no particular order.
    pub fn infos(&self) -> impl Iterator<Item = (&GdtfHash, &GdtfInfo)> {
        self.infos.iter()
    }

    /// The basic data of a single GDTF, or `None` if it isn't stored.
    pub fn info(&self, hash: &GdtfHash) -> Option<&GdtfInfo> {
        self.infos.get(hash)
    }

    /// Checks a GDTF file and stores it. Storing the same file again only adds its `rid`, if it was unknown before.
    ///
    /// # Arguments
    ///
    /// * `bytes` - The content of the .gdtf file
    /// * `rid`   - The ID on GDTF-Share, if the file was downloaded from there
    ///
    /// # Errors
    ///
    /// * [`GdtfStorageError::InvalidGdtf`] - if the file is no valid GDTF. It doesn't get stored
    /// * [`GdtfStorageError::Io`] - if the file can't be written
    pub fn add(&mut self, bytes: &[u8], rid: Option<u64>) -> Result<(GdtfHash, GdtfFile), GdtfStorageError> {
        let gdtf = GdtfFile::from_bytes(bytes.to_vec())?;
        let hash = hash_of(bytes);

        if !self.path_of(&hash, "gdtf").exists() {
            self.write(&hash, "gdtf", bytes)?;
        }

        let known_rid = self.infos.get(&hash).and_then(|info| info.rid);
        let info = info_of(gdtf.fixture_type(), rid.or(known_rid));
        self.write_info(&hash, &info)?;
        self.infos.insert(hash.clone(), info);

        Ok((hash, gdtf))
    }

    /// Reads and checks a stored GDTF file.
    ///
    /// # Arguments
    ///
    /// * `hash` - The hash returned by [`GdtfStorage::add`]
    ///
    /// # Errors
    ///
    /// * [`GdtfStorageError::InvalidGdtf`] - if the file is no valid GDTF (anymore)
    /// * [`GdtfStorageError::Io`] - if the file doesn't exist or can't be read
    pub fn load(&self, hash: &GdtfHash) -> Result<GdtfFile, GdtfStorageError> {
        Ok(GdtfFile::from_bytes(fs::read(self.path_of(hash, "gdtf"))?)?)
    }

    fn read_info(&self, hash: &GdtfHash) -> io::Result<GdtfInfo> {
        Ok(serde_json::from_slice(&fs::read(self.path_of(hash, "json"))?)?)
    }

    fn write_info(&self, hash: &GdtfHash, info: &GdtfInfo) -> io::Result<()> {
        self.write(hash, "json", &serde_json::to_vec_pretty(info)?)
    }

    /// Creates a missing or damaged info from the GDTF. Its `rid` is lost, because the GDTF doesn't contain it.
    fn restore_info(&self, hash: &GdtfHash) -> Result<GdtfInfo, GdtfStorageError> {
        let info = info_of(self.load(hash)?.fixture_type(), None);
        self.write_info(hash, &info)?;
        Ok(info)
    }

    fn path_of(&self, hash: &GdtfHash, extension: &str) -> PathBuf {
        self.folder.join(format!("{hash}.{extension}"))
    }

    /// Renames the file only after it is complete, so a crash never leaves half a file behind.
    fn write(&self, hash: &GdtfHash, extension: &str, bytes: &[u8]) -> io::Result<()> {
        let temporary_path = self.path_of(hash, "tmp");
        fs::write(&temporary_path, bytes)?;
        fs::rename(temporary_path, self.path_of(hash, extension))
    }
}

/// Errors that can occur when storing or loading a GDTF file.
#[derive(Debug)]
pub enum GdtfStorageError {
    /// The file is no valid GDTF.
    InvalidGdtf(GdtfError),
    /// The file can't be read or written.
    Io(io::Error),
}

impl Display for GdtfStorageError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            GdtfStorageError::InvalidGdtf(e) => write!(f, "Invalid GDTF: {e}"),
            GdtfStorageError::Io(e) => write!(f, "Can't access the GDTF folder: {e}"),
        }
    }
}

impl Error for GdtfStorageError {}

impl From<GdtfError> for GdtfStorageError {
    fn from(e: GdtfError) -> Self {
        GdtfStorageError::InvalidGdtf(e)
    }
}

impl From<io::Error> for GdtfStorageError {
    fn from(e: io::Error) -> Self {
        GdtfStorageError::Io(e)
    }
}

/// Creates a small valid GDTF file with the given name.
#[cfg(test)]
pub(crate) fn test_gdtf(name: &str) -> Vec<u8> {
    test_gdtf_from(&format!(r#"<GDTF DataVersion="1.2">
        <FixtureType Name="{name}" Manufacturer="M" FixtureTypeID="id"><AttributeDefinitions><FeatureGroups/>
        <Attributes/></AttributeDefinitions><Geometries/><DMXModes/><Revisions>
        <Revision Text="new" Date="2026-02-01T10:00:00"/><Revision Text="old" Date="2025-01-01T10:00:00"/>
        </Revisions></FixtureType></GDTF>"#))
}

/// Packs a description.xml into a GDTF file.
#[cfg(test)]
pub(crate) fn test_gdtf_from(description: &str) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
    // Without a fixed time, the same description would result in different files
    let options = zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    writer.start_file("description.xml", options).unwrap();
    io::Write::write_all(&mut writer, description.as_bytes()).unwrap();
    writer.finish().unwrap().into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::gdtf::GdtfRevision;

    /// A storage in its own temporary folder, which gets deleted after the test
    struct TestStorage(GdtfStorage);

    impl TestStorage {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("photon-{}-{name}", std::process::id()));
            Self(GdtfStorage::open(folder).unwrap())
        }

        /// Opens the folder again, like after a restart of the kernel
        fn reopen(&mut self) {
            self.0 = GdtfStorage::open(self.0.folder.clone()).unwrap();
        }

        fn file_names(&self) -> Vec<String> {
            fs::read_dir(&self.0.folder).unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect()
        }

        fn info(&self, hash: &GdtfHash) -> &GdtfInfo {
            &self.0.infos[hash]
        }
    }

    impl Drop for TestStorage {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.folder);
        }
    }

    #[test]
    fn stored_files_can_be_loaded_again() {
        let mut storage = TestStorage::new("load");
        let (first, _) = storage.0.add(&test_gdtf("First"), None).unwrap();
        let (second, _) = storage.0.add(&test_gdtf("Second"), None).unwrap();

        assert_eq!(storage.0.load(&first).unwrap().fixture_type().name, "First");
        assert_eq!(storage.0.load(&second).unwrap().fixture_type().name, "Second");
    }

    #[test]
    fn infos_survive_a_restart() {
        let mut storage = TestStorage::new("restart");
        let (hash, _) = storage.0.add(&test_gdtf("Spot"), Some(7)).unwrap();
        // Proves that the info is not read from the GDTF
        fs::write(storage.0.path_of(&hash, "gdtf"), "damaged").unwrap();
        storage.reopen();

        assert_eq!(storage.0.infos().count(), 1);
        assert_eq!(*storage.info(&hash), GdtfInfo {
            name: "Spot".into(),
            manufacturer: "M".into(),
            revision: Some(GdtfRevision { text: "new".into(), date: "2026-02-01T10:00:00".into() }),
            rid: Some(7),
        });
    }

    #[test]
    fn missing_and_damaged_infos_are_restored() {
        let mut storage = TestStorage::new("restore");
        let (missing, _) = storage.0.add(&test_gdtf("Missing"), Some(1)).unwrap();
        let (damaged, _) = storage.0.add(&test_gdtf("Damaged"), Some(2)).unwrap();
        fs::remove_file(storage.0.path_of(&missing, "json")).unwrap();
        fs::write(storage.0.path_of(&damaged, "json"), "{").unwrap();
        storage.reopen();

        for (hash, name) in [(missing, "Missing"), (damaged, "Damaged")] {
            assert_eq!((storage.info(&hash).name.as_str(), storage.info(&hash).rid), (name, None));
            assert_eq!(storage.0.read_info(&hash).unwrap(), *storage.info(&hash));
        }
    }

    #[test]
    fn unusable_files_are_skipped() {
        let mut storage = TestStorage::new("skip");
        fs::write(storage.0.folder.join("Robe@Pointe.gdtf"), test_gdtf("Pointe")).unwrap();
        fs::write(storage.0.path_of(&hash_of(b"x"), "gdtf"), "damaged").unwrap();
        storage.reopen();

        assert_eq!(storage.0.infos().count(), 0);
    }

    #[test]
    fn same_file_is_stored_once_and_keeps_its_rid() {
        let mut storage = TestStorage::new("twice");

        for (rid, expected) in [(None, None), (Some(7), Some(7)), (None, Some(7))] {
            let (hash, _) = storage.0.add(&test_gdtf("Same"), rid).unwrap();
            assert_eq!(storage.info(&hash).rid, expected);
        }

        assert_eq!(storage.file_names().len(), 2);
    }

    #[test]
    fn invalid_files_are_not_stored() {
        let mut storage = TestStorage::new("invalid");

        assert!(matches!(storage.0.add(b"no gdtf", None), Err(GdtfStorageError::InvalidGdtf(_))));
        assert!(storage.file_names().is_empty());
    }

    #[test]
    fn missing_files_cause_an_error() {
        let storage = TestStorage::new("missing");

        assert!(matches!(storage.0.load(&hash_of(b"unknown")), Err(GdtfStorageError::Io(_))));
    }
}
