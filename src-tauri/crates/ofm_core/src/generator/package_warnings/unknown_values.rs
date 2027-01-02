//! Text outside the fixed list its field has: a misspelt play style, kit pattern, foot or package
//! type. The package loads with the default instead, so its author would not hear of it (#595).

use std::collections::BTreeMap;

use super::super::listed_values::{
    footedness_names, kit_pattern_names, play_style_names, read_footedness, read_kit_pattern,
    read_play_style,
};
use super::super::scaffold::PACKAGE_TYPES;
use super::authoring::INDIVIDUAL_LIMIT;
use super::{PackageError, WorldPackage};

const UNKNOWN_VALUE: &str = "be.warning.package.unknownValue";
const UNKNOWN_VALUE_GROUP: &str = "be.warning.package.unknownValueGroup";
/// Its own code: the game has no default for it, and the package has no entity to name.
const UNKNOWN_PACKAGE_TYPE: &str = "be.warning.package.unknownPackageType";

struct ListedField {
    schema: &'static str,
    name: &'static str,
    accepted: Vec<&'static str>,
    /// The value the generator uses for a text, asked of the generator's own reader.
    used_for: fn(&str) -> &'static str,
}

pub(super) fn warnings(package: &WorldPackage) -> Vec<PackageError> {
    let play_style = ListedField {
        schema: "team",
        name: "playStyle",
        accepted: play_style_names(),
        used_for: |text| read_play_style(text).name(),
    };
    let kit_pattern = ListedField {
        schema: "team",
        name: "kitPattern",
        accepted: kit_pattern_names(),
        used_for: |text| read_kit_pattern(text).name(),
    };
    let footedness = ListedField {
        schema: "player",
        name: "footedness",
        accepted: footedness_names(),
        used_for: |text| read_footedness(text).name(),
    };
    let teams = || package.teams.iter();
    let players = package.players.iter();

    let mut warnings = package_type_warning(package);
    warnings.extend(play_style.warnings(
        package,
        teams().map(|team| (team.id.as_str(), Some(team.play_style.as_str()))),
    ));
    warnings.extend(kit_pattern.warnings(
        package,
        teams().map(|team| (team.id.as_str(), team.kit_pattern.as_deref())),
    ));
    warnings.extend(footedness.warnings(
        package,
        players.map(|player| (player.id.as_str(), player.footedness.as_deref())),
    ));
    warnings
}

impl ListedField {
    /// One warning for each entity, or one for the whole file once an import repeats the mistake.
    fn warnings<'a>(
        &self,
        package: &WorldPackage,
        entities: impl Iterator<Item = (&'a str, Option<&'a str>)>,
    ) -> Vec<PackageError> {
        let mut ids_by_value: BTreeMap<(String, &str), Vec<&str>> = BTreeMap::new();
        for (index, (id, value)) in entities.enumerate() {
            let Some(value) = value.filter(|value| !self.accepted.contains(value)) else {
                continue;
            };
            let file = package.source_at(self.schema, index);
            ids_by_value.entry((file, value)).or_default().push(id);
        }

        let mut warnings = Vec::new();
        for ((file, value), ids) in ids_by_value {
            let warning = |code| {
                PackageError::new(code, &file)
                    .with("field", self.name)
                    .with("value", value)
                    .with("used", (self.used_for)(value))
                    .with("accepted", self.accepted.join(", "))
            };
            if ids.len() > INDIVIDUAL_LIMIT {
                let group = warning(UNKNOWN_VALUE_GROUP);
                warnings.push(group.with("entities", ids.len().to_string()));
            } else {
                warnings.extend(
                    ids.into_iter()
                        .map(|id| warning(UNKNOWN_VALUE).with("id", id)),
                );
            }
        }
        warnings
    }
}

/// A blank type is already an error, `missingMetadata`.
fn package_type_warning(package: &WorldPackage) -> Vec<PackageError> {
    let Some(meta) = &package.meta else {
        return Vec::new();
    };
    let written = meta.package_type.as_str();
    if written.trim().is_empty() || PACKAGE_TYPES.contains(&written) {
        return Vec::new();
    }
    vec![
        PackageError::new(UNKNOWN_PACKAGE_TYPE, package.manifest_source())
            .with("field", "packageType")
            .with("value", written)
            .with("accepted", PACKAGE_TYPES.join(", ")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: &str = "Balanced, Attacking, Defensive, Possession, Counter, HighPress";
    const PATTERNS: &str = "Solid, Stripes, Hoops, HalfAndHalf, Diagonal";
    const FEET: &str = "Left, Right, Both";

    /// The unknown-value warnings of a package made of this one file, which must load without an
    /// error: each as its code's last word, its file and its parameters.
    fn found_in(file: &str, content: &str) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("ofm-unknown-values-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temporary package");
        std::fs::write(dir.join(file), content).expect("package file");
        let (package, errors) = crate::generator::load_world_package(&dir);
        std::fs::remove_dir_all(&dir).expect("clean up temporary package");
        assert!(errors.is_empty(), "{errors:?}");
        crate::generator::package_warnings(&package)
            .iter()
            .filter(|warning| {
                let codes = [UNKNOWN_VALUE, UNKNOWN_VALUE_GROUP, UNKNOWN_PACKAGE_TYPE];
                codes.contains(&warning.code.as_str())
            })
            .map(|warning| {
                let code = warning.code.rsplit('.').next().unwrap_or_default();
                let params: Vec<String> = warning
                    .params
                    .iter()
                    .map(|(key, value)| format!("{key}={value}"))
                    .collect();
                format!("{code} {} {}", warning.file, params.join("; "))
            })
            .collect()
    }

    fn club(extra: &str) -> String {
        format!(
            r##"{{"schema":"team","id":"alpha-fc","name":"Alpha FC","city":"Alpha","country":"ENG","colors":{{"primary":"#000000","secondary":"#ffffff"}}{extra}}}"##
        )
    }

    fn player(extra: &str) -> String {
        format!(
            r#"{{"schema":"player","id":"player-a","name":"Player A","nationality":"ENG","position":"Striker","overall":60{extra}}}"#
        )
    }

    /// Given a club whose play style is not one of the game's
    /// When the package is checked
    /// Then it loads, and the warning names the club, file, field, value, what is used instead and
    ///      every accepted style.
    #[test]
    fn a_misspelt_play_style_is_named_with_the_styles_the_game_has() {
        let found = found_in("teams.json", &club(r#","playStyle":"Pressing""#));

        assert_eq!(
            found,
            [format!(
                "unknownValue teams.json field=playStyle; value=Pressing; used=Balanced; \
                 accepted={STYLES}; id=alpha-fc"
            )]
        );
    }

    /// Given a club whose kit pattern is not one of the game's
    /// When the package is checked
    /// Then it loads, and the warning names the written pattern and every accepted one.
    #[test]
    fn a_misspelt_kit_pattern_is_named_with_the_patterns_the_game_has() {
        let found = found_in("teams.json", &club(r#","kitPattern":"Checks""#));

        assert_eq!(
            found,
            [format!(
                "unknownValue teams.json field=kitPattern; value=Checks; used=Solid; \
                 accepted={PATTERNS}; id=alpha-fc"
            )]
        );
    }

    /// Given a player in a YAML file whose foot is not one of the game's
    /// When the package is checked
    /// Then it loads, and the warning names the written foot and every accepted one.
    #[test]
    fn a_misspelt_foot_in_a_yaml_file_is_named_with_the_feet_the_game_has() {
        let found = found_in(
            "players.yaml",
            "schema: player\nid: player-a\nname: Player A\nnationality: ENG\nposition: Striker\n\
             overall: 60\nfootedness: Ambidextrous\n",
        );

        assert_eq!(
            found,
            [format!(
                "unknownValue players.yaml field=footedness; value=Ambidextrous; used=Right; \
                 accepted={FEET}; id=player-a"
            )]
        );
    }

    /// Given values in another case, with a space beside them, and written as an empty text
    /// When the package is checked
    /// Then each is warned about: the loader takes only the exact spelling.
    #[test]
    fn a_value_the_loader_would_not_take_is_warned_about_however_close() {
        for written in ["balanced", "Balanced ", ""] {
            let found = found_in("teams.json", &club(&format!(r#","playStyle":"{written}""#)));
            assert_eq!(found.len(), 1, "{written:?}: {found:?}");
        }
        for written in ["left", " Left", ""] {
            let found = found_in(
                "players.json",
                &player(&format!(r#","footedness":"{written}""#)),
            );
            assert_eq!(found.len(), 1, "{written:?}: {found:?}");
        }
    }

    /// Given a club and a player who leave the listed fields out, and ones with null for them
    /// When the package is checked
    /// Then nothing is said: the author asked for no value.
    #[test]
    fn a_listed_field_left_out_or_null_is_silent() {
        for file in [
            club(""),
            club(r#","kitPattern":null"#),
            player(""),
            player(r#","footedness":null"#),
        ] {
            assert_eq!(found_in("entity.json", &file), [""; 0], "{file}");
        }
    }

    /// Given a club for each accepted style and pattern, and a player for each accepted foot
    /// When the package is checked
    /// Then nothing is said.
    #[test]
    fn every_accepted_value_is_silent() {
        for style in play_style_names() {
            let file = club(&format!(r#","playStyle":"{style}""#));
            assert_eq!(found_in("entity.json", &file), [""; 0], "{style}");
        }
        for pattern in kit_pattern_names() {
            let file = club(&format!(r#","kitPattern":"{pattern}""#));
            assert_eq!(found_in("entity.json", &file), [""; 0], "{pattern}");
        }
        for foot in footedness_names() {
            let file = player(&format!(r#","footedness":"{foot}""#));
            assert_eq!(found_in("entity.json", &file), [""; 0], "{foot}");
        }
    }

    fn players_with_foot(count: usize, foot: &str) -> String {
        let items: Vec<String> = (0..count)
            .map(|number| {
                format!(
                    r#"{{"id":"player-{number}","name":"Player {number}","nationality":"ENG","position":"Striker","overall":60,"footedness":"{foot}"}}"#
                )
            })
            .collect();
        format!(r#"{{"schema":"player","items":[{}]}}"#, items.join(","))
    }

    /// Given a file where ten players carry the same unknown foot
    /// When the package is checked
    /// Then each player is named.
    #[test]
    fn ten_players_with_one_mistake_are_each_named() {
        let found = found_in("players.json", &players_with_foot(10, "R"));

        assert_eq!(found.len(), 10, "{found:?}");
        assert!(found[9].ends_with("id=player-9"), "{found:?}");
    }

    /// Given an imported file where eleven players carry the same unknown foot
    /// When the package is checked
    /// Then one warning counts them instead of eleven.
    #[test]
    fn an_import_that_repeats_one_mistake_gets_one_warning() {
        let found = found_in("players.json", &players_with_foot(11, "R"));

        assert_eq!(
            found,
            [format!(
                "unknownValueGroup players.json field=footedness; value=R; used=Right; \
                 accepted={FEET}; entities=11"
            )]
        );
    }

    fn manifest(package_type: &str) -> String {
        format!(
            r#"{{"schema":"world","id":"package-a","name":"Package A","version":"1.0.0","license":"CC0-1.0"{package_type}}}"#
        )
    }

    /// Given a manifest whose package type is not one of the game's
    /// When the package is checked
    /// Then it loads, and the warning names the manifest, the type and every accepted one.
    #[test]
    fn a_misspelt_package_type_is_named_with_the_types_the_game_has() {
        let found = found_in("package.json", &manifest(r#","packageType":"Patch""#));

        assert_eq!(
            found,
            [
                "unknownPackageType package.json field=packageType; value=Patch; \
                 accepted=database, patch, assets"
            ]
        );
    }

    /// Given a manifest for each accepted package type, and one that leaves it out
    /// When the package is checked
    /// Then nothing is said.
    #[test]
    fn an_accepted_or_omitted_package_type_is_silent() {
        for package_type in PACKAGE_TYPES {
            let file = manifest(&format!(r#","packageType":"{package_type}""#));
            assert_eq!(found_in("package.json", &file), [""; 0], "{package_type}");
        }
        assert_eq!(found_in("package.json", &manifest("")), [""; 0]);
    }
}
