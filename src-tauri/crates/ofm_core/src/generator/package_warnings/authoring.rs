use super::super::package::{RATING_MAX, RATING_MIN, TEAM_COLOR_DIGITS, TEAM_COLOR_HEX};
use super::{PackageError, WorldPackage};
use domain::player::AttributeKey;

fn standard_color(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|digits| {
        digits.len() == TEAM_COLOR_DIGITS
            && digits.chars().all(|digit| TEAM_COLOR_HEX.contains(digit))
    })
}

// Keep individual names for repairs, but bound the diagnostic list for bulk imports.
pub(super) const INDIVIDUAL_LIMIT: usize = 10;
type RatingGroups = std::collections::BTreeMap<(String, String), (usize, Vec<String>)>;

fn record_rating(
    groups: &mut RatingGroups,
    package: &WorldPackage,
    kind: &str,
    index: usize,
    id: &str,
    rating: u8,
    field: impl FnOnce() -> String,
) {
    if (RATING_MIN..=RATING_MAX).contains(&rating) {
        return;
    }
    let key = (package.source_at(kind, index), field());
    let (count, ids) = groups.entry(key).or_default();
    *count += 1;
    if *count <= INDIVIDUAL_LIMIT {
        ids.push(id.to_owned());
    }
}

pub(super) fn warnings(package: &WorldPackage) -> Vec<PackageError> {
    let mut warnings = Vec::new();
    for (index, team) in package.teams.iter().enumerate() {
        let mut warn = |code, field| {
            warnings.push(
                PackageError::new(code, &package.source_at("team", index))
                    .with("id", &team.id)
                    .with("field", field),
            );
        };
        for (field, value) in [("name", &team.name), ("city", &team.city)] {
            if value.trim().is_empty() {
                warn("be.warning.package.blankTeamField", field);
            }
        }
        // Nonempty country codes already go through the reference check.
        if team.country.is_empty() {
            warn("be.warning.package.blankTeamField", "country");
        }
        for (field, value) in [
            ("colors.primary", &team.colors.primary),
            ("colors.secondary", &team.colors.secondary),
        ] {
            if !standard_color(value) {
                warn("be.warning.package.nonStandardTeamColor", field);
            }
        }
    }
    let mut groups = RatingGroups::new();
    for (index, player) in package.players.iter().enumerate() {
        if let Some(overall) = player.overall {
            record_rating(
                &mut groups,
                package,
                "player",
                index,
                &player.id,
                overall,
                || "overall".into(),
            );
        }
        if let Some(attributes) = &player.attributes {
            for key in AttributeKey::ALL {
                record_rating(
                    &mut groups,
                    package,
                    "player",
                    index,
                    &player.id,
                    key.value_in(attributes),
                    || format!("attributes.{key:?}").to_ascii_lowercase(),
                );
            }
        }
    }
    for (index, staff) in package.staff.iter().enumerate() {
        if let Some(attributes) = &staff.attributes {
            for (field, value) in [
                ("attributes.coaching", attributes.coaching),
                ("attributes.judgingAbility", attributes.judging_ability),
                ("attributes.judgingPotential", attributes.judging_potential),
                ("attributes.physiotherapy", attributes.physiotherapy),
            ] {
                record_rating(
                    &mut groups,
                    package,
                    "staff",
                    index,
                    &staff.id,
                    value,
                    || field.into(),
                );
            }
        }
    }
    for ((file, field), (count, ids)) in groups {
        let warning = |code| {
            PackageError::new(code, &file)
                .with("field", &field)
                .with("min", RATING_MIN.to_string())
                .with("max", RATING_MAX.to_string())
        };
        if count > INDIVIDUAL_LIMIT {
            let group = warning("be.warning.package.ratingGroupOutsideRange");
            warnings.push(group.with("entities", count.to_string()));
        } else {
            for id in ids {
                warnings.push(warning("be.warning.package.ratingOutsideRange").with("id", id));
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rating warnings of a package made of this one file, each as "id field file".
    fn rating_warnings(file: &str, content: &str) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("ofm-authoring-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(file), content).unwrap();
        let (package, errors) = crate::generator::load_world_package(&dir);
        std::fs::remove_dir_all(&dir).expect("clean up temporary package");
        assert!(errors.is_empty(), "{errors:?}");
        let param = |warning: &PackageError, name: &str| -> String {
            let found = warning.params.iter().find(|(key, _)| key == name);
            found.map(|(_, value)| value.clone()).unwrap_or_default()
        };
        warnings(&package)
            .iter()
            .filter(|warning| warning.code == "be.warning.package.ratingOutsideRange")
            .map(|warning| {
                let (id, field) = (param(warning, "id"), param(warning, "field"));
                format!("{id} {field} {}", warning.file)
            })
            .collect()
    }

    /// Given a player with one attribute at 0 and the others inside 1 to 99, both ends included,
    /// when the package's warnings are listed, then only that attribute is named.
    #[test]
    fn a_player_attribute_outside_the_range_is_named() {
        let found = rating_warnings(
            "players.json",
            r#"{"schema":"player","id":"p","attributes":{"pace":0,"stamina":1,"strength":99,"passing":50,"shooting":50,"tackling":50,"dribbling":50,"defending":50,"positioning":50,"vision":50,"decisions":50}}"#,
        );
        assert_eq!(found, ["p attributes.pace players.json"]);
    }

    /// Given a coach with one attribute at 255 and the others inside 1 to 99, both ends included,
    /// when the package's warnings are listed, then only that attribute is named.
    #[test]
    fn a_staff_attribute_outside_the_range_is_named() {
        let found = rating_warnings(
            "staff.json",
            r#"{"schema":"staff","id":"s","attributes":{"coaching":1,"judgingAbility":255,"judgingPotential":99,"physiotherapy":50}}"#,
        );
        assert_eq!(found, ["s attributes.judgingAbility staff.json"]);
    }
}
