//! The game version a package asks for, read the same way by the installer and by validation (#595).

use super::package::PackageError;

pub(super) const UNREADABLE_GAME_VERSION: &str = "be.error.package.unreadableGameVersion";

/// The version a `gameMinVersion` asks for, or `None` when it is empty and any version will do. The
/// error names what was written and no file.
pub fn required_game_version(
    game_min_version: &str,
) -> Result<Option<semver::Version>, PackageError> {
    if game_min_version.is_empty() {
        return Ok(None);
    }
    semver::Version::parse(game_min_version)
        .map(Some)
        .map_err(|_| PackageError::new(UNREADABLE_GAME_VERSION, "").with("value", game_min_version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{
        WorldMetaDef, WorldPackage, is_manifest_metadata_error, load_world_package_as_world,
        merge_world_packages, validate_package,
    };

    fn package_asking_for(game_min_version: &str) -> WorldPackage {
        let mut package = WorldPackage::default();
        let meta = WorldMetaDef {
            id: "package-a".into(),
            name: "Package A".into(),
            version: "1.0.0".into(),
            license: "CC0-1.0".into(),
            package_type: "database".into(),
            game_min_version: game_min_version.into(),
            ..WorldMetaDef::default()
        };
        package.meta = Some(meta);
        package
    }

    fn codes(errors: &[PackageError]) -> Vec<&str> {
        errors.iter().map(|error| error.code.as_str()).collect()
    }

    /// Given manifests whose `gameMinVersion` is a word, two numbers only, or a space
    /// When each package is validated
    /// Then it is refused in the manifest's file, with what was written.
    #[test]
    fn a_game_version_that_cannot_be_read_is_an_error() {
        for written in ["three", "0.3", " "] {
            let errors = validate_package(&package_asking_for(written));

            assert_eq!(codes(&errors), [UNREADABLE_GAME_VERSION], "{written:?}");
            assert_eq!(errors[0].file, "package.json");
            assert_eq!(
                errors[0].params,
                [("value".to_string(), written.to_string())]
            );
        }
    }

    /// Given manifests with no `gameMinVersion`, a release and a nightly
    /// When each package is validated
    /// Then nothing is wrong.
    #[test]
    fn an_empty_or_readable_game_version_is_silent() {
        for written in ["", "0.3.0", "0.3.0-nightly.500"] {
            let errors = validate_package(&package_asking_for(written));
            assert!(errors.is_empty(), "{written:?}: {errors:?}");
        }
    }

    /// Given an installed package whose `gameMinVersion` cannot be read
    /// When it is stacked for a career
    /// Then the merge accepts it, since only the manifest's wording is wrong, and the editor opens
    ///      it for the same reason.
    #[test]
    fn an_installed_package_with_an_unreadable_game_version_still_plays() {
        let errors = validate_package(&package_asking_for("three"));
        assert!(errors.iter().all(is_manifest_metadata_error), "{errors:?}");

        let (_, errors) = merge_world_packages(vec![package_asking_for("three")]);
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// Given package directories whose `gameMinVersion` cannot be read, one with a license and one
    ///       without
    /// When each is read as the world of a career
    /// Then the version stops neither, and the missing license is the only problem reported.
    #[test]
    fn an_unreadable_game_version_does_not_stop_a_career_from_a_directory() {
        let found = |license: &str| {
            let dir =
                std::env::temp_dir().join(format!("ofm-game-version-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).expect("temporary package");
            let manifest = serde_json::json!({
                "schema": "world", "id": "package-a", "name": "Package A", "version": "1.0.0",
                "license": license, "gameMinVersion": "0.3"
            });
            std::fs::write(dir.join("package.json"), manifest.to_string()).expect("package file");
            let (_, errors) = load_world_package_as_world(&dir);
            std::fs::remove_dir_all(&dir).expect("clean up temporary package");
            errors
        };

        assert_eq!(codes(&found("CC0-1.0")), [""; 0]);
        assert_eq!(codes(&found("")), ["be.error.package.missingMetadata"]);
    }
}
