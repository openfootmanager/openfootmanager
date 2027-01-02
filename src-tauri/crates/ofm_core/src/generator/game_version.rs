//! The game version a package asks for, read the same way by the installer and by validation (#595).

/// A package this game does not meet, or whose `gameMinVersion` cannot be read.
pub const VERSION_TOO_OLD: &str = "be.error.package.versionTooOld";

/// The version a `gameMinVersion` asks for, or `None` when it is empty and any version will do.
pub fn required_game_version(
    game_min_version: &str,
) -> Result<Option<semver::Version>, semver::Error> {
    if game_min_version.is_empty() {
        return Ok(None);
    }
    semver::Version::parse(game_min_version).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{
        PackageError, WorldMetaDef, WorldPackage, is_manifest_metadata_error, merge_world_packages,
        validate_package,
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
    /// Then it gets the installer's refusal, with the field and what was written.
    #[test]
    fn a_game_version_that_cannot_be_read_is_an_error() {
        for written in ["three", "0.3", " "] {
            let errors = validate_package(&package_asking_for(written));

            assert_eq!(codes(&errors), [VERSION_TOO_OLD], "{written:?}");
            let params = [("field", "gameMinVersion"), ("value", written)];
            assert_eq!(
                errors[0].params,
                params.map(|(key, value)| (key.to_string(), value.to_string()))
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
}
