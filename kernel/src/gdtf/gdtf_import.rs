use std::io;
use std::sync::{Mutex, MutexGuard, OnceLock};
use common::gdtf::{GdtfDetails, GdtfHash, GdtfInfo, GdtfWarning, GdtfWarningKind};
use common::logging::LogLevel::{Error, Info};
use common::networking::import_objects::{FileContent, GdtfSource};
use common::networking::subscription_objects::{GdtfList, SubscribeTopic};
use common::r_log;
use gdtf_parser::{GdtfFile, VerifyWarning};
use gdtf_parser::gdtf_share::{GdtfShare, ShareError};
use crate::fixture::fixture_type::FixtureType;
use crate::gdtf::GdtfStorage;
use crate::gdtf::mode_translation::translate_mode;
use crate::names::is_same_name;
use crate::networking::notify_changed;

/// The global folder with all GDTFs. Stays empty if the folder can't be opened, so the rest of the kernel still works.
static GDTF_STORAGE: OnceLock<Mutex<GdtfStorage>> = OnceLock::new();

const NO_STORAGE: &str = "The folder for GDTFs can't be used, see the log of the kernel";

/// Makes the storage available for [`import_gdtf`] and [`list_gdtfs`]. Has to be called once at startup.
///
/// # Arguments
///
/// * `storage` - The opened storage, or the reason why it can't be used, which gets logged
pub fn init_storage(storage: io::Result<GdtfStorage>) {
    match storage {
        Ok(storage) => {
            r_log!(Info, "Found {} imported GDTFs", storage.infos().count());
            let _ = GDTF_STORAGE.set(Mutex::new(storage));
        }
        Err(e) => r_log!(Error, "GDTFs can't be used, because their folder can't be opened: {}", e),
    }
}

/// Checks and stores a GDTF, and informs all subscribed clients. Blocks during the download.
///
/// # Arguments
///
/// * `source` - The file itself, or where to download it
///
/// # Errors
///
/// Returns a message for the user if the download failed, the file is no valid GDTF, or it can't be stored.
pub fn import_gdtf(source: GdtfSource) -> Result<GdtfDetails, String> {
    let (bytes, rid) = match source {
        GdtfSource::File(FileContent(bytes)) => (bytes, None),
        GdtfSource::GdtfShare { rid } => (download(rid).map_err(|e| format!("Download failed: {e}"))?, Some(rid)),
    };

    let details = store(&bytes, rid)?;
    notify_changed(SubscribeTopic::Gdtfs);

    Ok(details)
}

/// All stored GDTFs, ordered by manufacturer and name.
pub fn list_gdtfs() -> GdtfList {
    let Some(storage) = lock_storage() else { return Vec::new() };

    let mut gdtfs: GdtfList = storage.infos().map(|(hash, info)| (hash.clone(), info.clone())).collect();
    gdtfs.sort_by_cached_key(|(_, info)| (info.manufacturer.to_lowercase(), info.name.to_lowercase()));
    gdtfs
}

/// Reads the DMX modes and warnings of a stored GDTF.
///
/// # Arguments
///
/// * `hash` - The hash of the GDTF
///
/// # Errors
///
/// Returns a message for the user if the GDTF isn't stored or can't be read anymore.
pub fn gdtf_details(hash: &GdtfHash) -> Result<GdtfDetails, String> {
    let storage = lock_storage().ok_or(NO_STORAGE)?;
    let info = storage.info(hash).ok_or_else(|| format!("There is no GDTF with the hash {hash}"))?.clone();
    let gdtf = storage.load(hash).map_err(|e| e.to_string())?;

    Ok(details_of(hash.clone(), info, &gdtf))
}

/// Translates a DMX mode of a stored GDTF into the model for fixtures.
///
/// # Arguments
///
/// * `gdtf` - The name, the manufacturer and the name, or the start of the hash
/// * `mode` - The name of the DMX mode
///
/// # Errors
///
/// Returns a message for the user if there is not exactly one such GDTF, it can't be read, or it doesn't have the mode.
pub fn load_fixture_type(gdtf: &str, mode: &str) -> Result<FixtureType, String> {
    let hash = find_gdtf(&list_gdtfs(), gdtf)?;
    // The file is translated after the storage is unlocked again
    let file = lock_storage().ok_or(NO_STORAGE)?.load(&hash).map_err(|e| e.to_string())?;

    translate_mode(file.fixture_type(), mode)
}

/// Prefers names, so a name can't be hidden by the hash of another GDTF.
fn find_gdtf(gdtfs: &GdtfList, search: &str) -> Result<GdtfHash, String> {
    let has_name = |info: &GdtfInfo| {
        is_same_name(&info.name, search) || is_same_name(&format!("{} {}", info.manufacturer, info.name), search)
    };

    let mut found: Vec<_> = gdtfs.iter().filter(|(_, info)| has_name(info)).collect();
    if found.is_empty() && !search.is_empty() {
        let start = search.to_lowercase();
        found = gdtfs.iter().filter(|(hash, _)| hash.to_string().starts_with(&start)).collect();
    }

    match found.as_slice() {
        [] => Err(format!("There is no imported GDTF named \"{search}\"")),
        [(hash, _)] => Ok(hash.clone()),
        _ => {
            let gdtfs: Vec<_> = found.iter()
                .map(|(hash, info)| format!("{} {} ({:.8})", info.manufacturer, info.name, hash.to_string()))
                .collect();
            Err(format!("There are multiple GDTFs for \"{search}\", use the start of the hash: {}", gdtfs.join(", ")))
        }
    }
}

fn download(rid: u64) -> Result<Vec<u8>, ShareError> {
    Ok(GdtfShare::login_public()?.download(rid)?.to_vec())
}

fn store(bytes: &[u8], rid: Option<u64>) -> Result<GdtfDetails, String> {
    let mut storage = lock_storage().ok_or(NO_STORAGE)?;
    let (hash, gdtf) = storage.add(bytes, rid).map_err(|e| e.to_string())?;

    let info = storage.info(&hash).expect("The GDTF was just added").clone();

    Ok(details_of(hash, info, &gdtf))
}

fn details_of(hash: GdtfHash, info: GdtfInfo, gdtf: &GdtfFile) -> GdtfDetails {
    GdtfDetails {
        hash,
        info,
        modes: gdtf.fixture_type().dmx_modes.modes.iter().map(|mode| mode.name.to_string()).collect(),
        warnings: gdtf.warnings().iter().map(translate_warning).collect(),
    }
}

fn translate_warning(warning: &VerifyWarning) -> GdtfWarning {
    let (kind, text) = match warning {
        VerifyWarning::IgnoredExcessInformation(text) => (GdtfWarningKind::IgnoredExcessInformation, text),
        VerifyWarning::ValueCorrected(text) => (GdtfWarningKind::ValueCorrected, text),
        VerifyWarning::FallbackUsed(text) => (GdtfWarningKind::FallbackUsed, text),
        VerifyWarning::InvalidInformationDiscarded(text) => (GdtfWarningKind::InvalidInformationDiscarded, text),
        VerifyWarning::ProcessingSkipped(text) => (GdtfWarningKind::ProcessingSkipped, text),
        VerifyWarning::ConstraintIgnored(text) => (GdtfWarningKind::ConstraintIgnored, text),
    };

    GdtfWarning { kind, text: text.clone() }
}

/// Returns `None` if the folder couldn't be opened at startup.
fn lock_storage() -> Option<MutexGuard<'static, GdtfStorage>> {
    // A panic can't leave the storage in an invalid state, so it is still usable afterwards
    GDTF_STORAGE.get().map(|storage| storage.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gdtf(digit: &str, manufacturer: &str, name: &str) -> (GdtfHash, GdtfInfo) {
        let info = GdtfInfo { name: name.into(), manufacturer: manufacturer.into(), revision: None, rid: None };
        (digit.repeat(64).try_into().unwrap(), info)
    }

    #[test]
    fn gdtfs_are_found_by_name_and_hash() {
        let gdtfs = vec![gdtf("a", "Robe", "Spot"), gdtf("b", "Martin", "Spot"), gdtf("c", "Martin", "aa")];
        let find = |search| find_gdtf(&gdtfs, search).map(|hash| hash.to_string()[..1].to_string());

        assert_eq!(find("robe spot").unwrap(), "a");
        assert_eq!(find("BBBB").unwrap(), "b");
        assert_eq!(find("aa").unwrap(), "c");
        assert!(find("Spot").unwrap_err().contains("Robe Spot (aaaaaaaa), Martin Spot (bbbbbbbb)"));
        assert!(find("Wash").unwrap_err().contains("no imported GDTF"));
        assert!(find("").is_err());
    }
}
