//! A field a competition's selector carries and its kind does not read (#595).

use super::{PackageError, WorldPackage};

const SELECTOR_FIELD_IGNORED: &str = "be.warning.package.selectorFieldIgnored";

pub(super) fn warnings(package: &WorldPackage) -> Vec<PackageError> {
    let mut warnings = Vec::new();
    for (index, competition) in package.competitions.iter().enumerate() {
        let Some(selector) = &competition.participants.selector else {
            continue;
        };
        for field in selector.ignored_fields() {
            warnings.push(
                PackageError::new(
                    SELECTOR_FIELD_IGNORED,
                    &package.source_at("competition", index),
                )
                .with("id", competition.id.as_str())
                .with("field", field.name())
                .with("kind", selector.kind.name()),
            );
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ignored-field warnings of a package with one cup that has this selector, as file and
    /// parameters.
    fn found_for(selector: &str) -> Vec<String> {
        let dir =
            std::env::temp_dir().join(format!("ofm-selector-fields-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temporary package");
        let cup = format!(
            r#"{{"schema":"competition","id":"cup-a","name":"Cup A","type":"Cup","scope":"Domestic","format":{{"kind":"Knockout"}},"participants":{{"selector":{selector}}}}}"#
        );
        std::fs::write(dir.join("cup.json"), cup).expect("package file");
        let (package, _) = crate::generator::load_world_package(&dir);
        std::fs::remove_dir_all(&dir).expect("clean up temporary package");
        assert_eq!(package.competitions.len(), 1, "{selector}");
        crate::generator::package_warnings(&package)
            .iter()
            .filter(|warning| warning.code == SELECTOR_FIELD_IGNORED)
            .map(|warning| {
                let params: Vec<String> = warning
                    .params
                    .iter()
                    .map(|(key, value)| format!("{key}={value}"))
                    .collect();
                format!("{} {}", warning.file, params.join("; "))
            })
            .collect()
    }

    /// Given a cup for every club of a country that also gives a count
    /// When the package is checked
    /// Then the warning names the file, the cup, the field and the kind that does not read it.
    #[test]
    fn a_count_on_a_kind_that_takes_every_club_is_named() {
        let found = found_for(r#"{"kind":"allInCountry","country":"ENG","count":4}"#);

        assert_eq!(found, ["cup.json id=cup-a; field=count; kind=allInCountry"]);
    }

    /// Given a cup for the best of another competition that also gives a country, a region and
    ///       exclusions
    /// When the package is checked
    /// Then each of the three is warned about, and the count and source it reads are not.
    #[test]
    fn each_ignored_field_gets_its_own_warning() {
        let found = found_for(
            r#"{"kind":"championsOf","sourceCompetition":"cup-b","count":2,"country":"ENG","region":"europe","excludeCompetitions":["cup-c"]}"#,
        );

        assert_eq!(
            found,
            ["country", "region", "excludeCompetitions"]
                .map(|field| format!("cup.json id=cup-a; field={field}; kind=championsOf"))
        );
    }

    /// Given selectors with only the fields their kind reads, and the empty list and text an editor
    ///       leaves behind
    /// When each package is checked
    /// Then nothing is said.
    #[test]
    fn a_selector_without_ignored_fields_is_silent() {
        for selector in [
            r#"{"kind":"topByReputation","country":"ENG","count":4,"excludeCompetitions":["cup-b"]}"#,
            r#"{"kind":"allInCountry","country":"ENG","excludeCompetitions":["cup-b"]}"#,
            r#"{"kind":"allInRegion","region":"europe","excludeCompetitions":["cup-b"]}"#,
            r#"{"kind":"championsOf","sourceCompetition":"cup-b","count":4,"country":"","excludeCompetitions":[]}"#,
        ] {
            assert_eq!(found_for(selector), [""; 0], "{selector}");
        }
    }
}
