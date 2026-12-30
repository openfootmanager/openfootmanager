use super::super::package::{RATING_MAX, RATING_MIN, TEAM_COLOR_DIGITS, TEAM_COLOR_HEX};
use super::{PackageError, WorldPackage};
use domain::player::AttributeKey;

fn standard_color(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|digits| {
        digits.len() == TEAM_COLOR_DIGITS
            && digits.chars().all(|digit| TEAM_COLOR_HEX.contains(digit))
    })
}

fn rating_warning(
    package: &WorldPackage,
    kind: &str,
    index: usize,
    id: &str,
    rating: u8,
    field: impl FnOnce() -> String,
) -> Option<PackageError> {
    if (RATING_MIN..=RATING_MAX).contains(&rating) {
        return None;
    }
    Some(
        PackageError::new(
            "be.warning.package.ratingOutsideRange",
            &package.source_at(kind, index),
        )
        .with("id", id)
        .with("field", field())
        .with("min", RATING_MIN.to_string())
        .with("max", RATING_MAX.to_string()),
    )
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
    for (index, player) in package.players.iter().enumerate() {
        if let Some(overall) = player.overall {
            warnings.extend(rating_warning(
                package,
                "player",
                index,
                &player.id,
                overall,
                || "overall".into(),
            ));
        }
        if let Some(attributes) = &player.attributes {
            for key in AttributeKey::ALL {
                warnings.extend(rating_warning(
                    package,
                    "player",
                    index,
                    &player.id,
                    key.value_in(attributes),
                    || format!("attributes.{key:?}").to_ascii_lowercase(),
                ));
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
                warnings.extend(rating_warning(
                    package,
                    "staff",
                    index,
                    &staff.id,
                    value,
                    || field.into(),
                ));
            }
        }
    }
    warnings
}
