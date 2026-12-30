//! Structured classification of why a save file could not be loaded.
//!
//! Each variant maps to a distinct user-facing i18n key, so the UI can tell the
//! player *why* a load failed — corruption, an incompatible (newer) version,
//! missing data, an invalid embedded world, or an unexpected error — instead of
//! a single generic failure.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveLoadError {
    /// The file is missing, unreadable, or not a valid game database.
    Corrupted,
    /// The save was written by a newer build than this one understands.
    IncompatibleVersion { save_version: i64, supported: i64 },
    /// The file's tables and columns are not what its schema version says they
    /// should be (a hand-edited or cross-branch save). `first_difference` names
    /// the first table or column that disagrees, for the log; the player sees
    /// only the generic message.
    IncompatibleLayout { first_difference: String },
    /// The disk is too full to bring the save up to this build's format. The file is as it was.
    DiskFull,
    /// [`Self::DiskFull`], once a copy of the save as it was had been kept.
    DiskFullCopyKept,
    /// The save could not be brought up to this build's format. The file is as it was, and a copy of
    /// it was kept first (#1704).
    UpgradeFailedCopyKept,
    /// The save opened and then could not be read or saved again on its way to this build's format:
    /// it is damaged, or the disk filled up. Its tables can be upgraded by then, or nothing written
    /// yet. A copy of it as it was had been kept.
    NotLoadedAfterUpgrade,
    /// There is no room to keep a copy of the save, so it was not upgraded (#1704).
    NoRoomForCopy { megabytes: u64 },
    /// No copy of the save could be kept, so it was not upgraded.
    CopyNotKept,
    /// Another window or program is writing the save, so it was neither copied nor upgraded.
    InUse,
    /// The database opens, but required game data is missing or unreadable.
    MissingData,
    /// The save's embedded world / mod definition is invalid.
    InvalidWorld,
    /// An unexpected failure not covered by the cases above.
    Unknown,
}

impl SaveLoadError {
    /// The user-facing i18n key, with `?param=value` encoding where the message
    /// needs the offending version numbers.
    pub fn i18n_key(&self) -> String {
        match self {
            SaveLoadError::Corrupted => "be.error.saveLoad.corrupted".to_string(),
            SaveLoadError::IncompatibleVersion {
                save_version,
                supported,
            } => format!(
                "be.error.saveLoad.incompatibleVersion?saveVersion={save_version}&supported={supported}"
            ),
            SaveLoadError::IncompatibleLayout { .. } => {
                "be.error.saveLoad.incompatibleLayout".to_string()
            }
            SaveLoadError::DiskFull => "be.error.saveLoad.diskFull".to_string(),
            SaveLoadError::DiskFullCopyKept => "be.error.saveLoad.diskFullCopyKept".to_string(),
            SaveLoadError::UpgradeFailedCopyKept => {
                "be.error.saveLoad.upgradeFailedCopyKept".to_string()
            }
            SaveLoadError::NotLoadedAfterUpgrade => {
                "be.error.saveLoad.notLoadedAfterUpgrade".to_string()
            }
            SaveLoadError::NoRoomForCopy { megabytes } => {
                format!("be.error.saveLoad.noRoomForCopy?megabytes={megabytes}")
            }
            SaveLoadError::CopyNotKept => "be.error.saveLoad.copyNotKept".to_string(),
            SaveLoadError::InUse => "be.error.saveLoad.inUse".to_string(),
            SaveLoadError::MissingData => "be.error.saveLoad.missingData".to_string(),
            SaveLoadError::InvalidWorld => "be.error.saveLoad.invalidWorld".to_string(),
            SaveLoadError::Unknown => "be.error.saveLoad.unknown".to_string(),
        }
    }
}

impl fmt::Display for SaveLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.i18n_key())
    }
}

impl std::error::Error for SaveLoadError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn base_key(key: &str) -> String {
        key.split('?').next().unwrap_or(key).to_string()
    }

    #[test]
    fn every_category_maps_to_a_distinct_key() {
        let keys = [
            SaveLoadError::Corrupted.i18n_key(),
            SaveLoadError::IncompatibleVersion {
                save_version: 30,
                supported: 29,
            }
            .i18n_key(),
            SaveLoadError::IncompatibleLayout {
                first_difference: "teams.reputation".to_string(),
            }
            .i18n_key(),
            SaveLoadError::DiskFull.i18n_key(),
            SaveLoadError::DiskFullCopyKept.i18n_key(),
            SaveLoadError::UpgradeFailedCopyKept.i18n_key(),
            SaveLoadError::NotLoadedAfterUpgrade.i18n_key(),
            SaveLoadError::NoRoomForCopy { megabytes: 566 }.i18n_key(),
            SaveLoadError::CopyNotKept.i18n_key(),
            SaveLoadError::InUse.i18n_key(),
            SaveLoadError::MissingData.i18n_key(),
            SaveLoadError::InvalidWorld.i18n_key(),
            SaveLoadError::Unknown.i18n_key(),
        ];
        let unique: HashSet<String> = keys.iter().map(|k| base_key(k)).collect();
        assert_eq!(
            unique.len(),
            keys.len(),
            "each category must be distinguishable by key"
        );
        assert!(keys.iter().all(|k| k.starts_with("be.error.saveLoad.")));
    }

    #[test]
    fn incompatible_version_encodes_both_versions() {
        let key = SaveLoadError::IncompatibleVersion {
            save_version: 31,
            supported: 29,
        }
        .i18n_key();
        assert!(key.starts_with("be.error.saveLoad.incompatibleVersion?"));
        assert!(key.contains("saveVersion=31"));
        assert!(key.contains("supported=29"));
    }
}
