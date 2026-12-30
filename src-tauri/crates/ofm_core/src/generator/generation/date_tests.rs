use super::{
    UNATTACHED_STAFF_REPUTATION, generate_player_from_def, generate_staff_from_authored_def,
};
use crate::generator::{WorldPackage, definitions::default_names_definition, validate_package};
use crate::seed::rng_from_u64;
use serde_json::json;

// Package text and the date a contract writes back. A signed year can still fit ten bytes.
const DATES: &[(&str, Option<&str>)] = &[
    ("2026-07-01", Some("2026-07-01")),
    ("2026-7-1", None),
    ("2026-7-01", None),
    ("2026-07-1", None),
    (" 2026-07-01 ", None),
    (" 2026-07-01", None),
    ("2026-07-01 ", None),
    ("2026- 7-01", Some("2026-07-01")),
    ("2024-02-29", Some("2024-02-29")),
    ("2026-02-29", None),
    ("2026-13-01", None),
    ("0000-07-01", Some("0000-07-01")),
    ("10000-07-01", None),
    ("+10000-07-01", None),
    ("-0001-07-01", None),
    ("-001-07-01", Some("-0001-07-01")),
    (" 2026-7-01", Some("2026-07-01")),
    ("2026-07-01T00:00:00Z", None),
    ("", None),
];

fn package() -> WorldPackage {
    let mut package = WorldPackage::default();
    package.players.push(
        serde_json::from_value(json!({
            "id":"player", "firstName":"Pat", "lastName":"Hill", "position":"Striker", "age":31
        }))
        .unwrap(),
    );
    package.staff.push(
        serde_json::from_value(json!({
            "id":"coach", "firstName":"Lee", "lastName":"Hill", "role":"Coach", "age":41
        }))
        .unwrap(),
    );
    package
}

fn check_validation(package: &WorldPackage, field: &str, text: &str, entities: &[&str]) {
    let errors = validate_package(package);
    assert_eq!(errors.len(), entities.len(), "{field} {text:?}: {errors:?}");
    for entity in entities {
        assert!(
            errors.iter().any(|error| {
                error.code == "be.error.package.invalidDate"
                    && [("entity", *entity), ("field", field), ("value", text)]
                        .iter()
                        .all(|&(key, value)| {
                            error.params.iter().any(|(k, v)| k == key && v == value)
                        })
            }),
            "{field} {text:?} for {entity}: {errors:?}"
        );
    }
}

/// Given the same birth text on a player and a coach, when validated and generated,
/// then staff keep every accepted spelling but players also need a readable year prefix.
#[test]
fn players_and_staff_keep_only_the_birth_dates_the_package_accepts() {
    let names = default_names_definition();
    for &(text, accepted) in DATES {
        let mut package = package();
        package.players[0].date_of_birth = Some(text.into());
        package.staff[0].date_of_birth = Some(text.into());
        check_validation(
            &package,
            "dateOfBirth",
            text,
            if accepted.is_some() {
                &[]
            } else {
                &["player", "coach"]
            },
        );
        let player = generate_player_from_def(
            &package.players[0],
            "club",
            2026,
            &names,
            &mut rng_from_u64(7),
        );
        let coach = generate_staff_from_authored_def(
            &package.staff[0],
            Some("club"),
            2026,
            &names,
            &mut rng_from_u64(7),
            UNATTACHED_STAFF_REPUTATION,
        );
        assert_eq!(
            player.date_of_birth,
            if accepted.is_some() && !matches!(text, "-001-07-01" | " 2026-7-01") {
                text
            } else {
                "1995-01-01"
            },
            "{text:?}"
        );
        assert_eq!(
            coach.date_of_birth,
            if accepted.is_some() {
                text
            } else {
                "1985-01-01"
            },
            "{text:?}"
        );
    }
}

fn generate(package: &WorldPackage) -> domain::player::Player {
    generate_player_from_def(
        &package.players[0],
        "club",
        2035,
        &default_names_definition(),
        &mut rng_from_u64(7),
    )
}

/// Given a start and a four-year term, when validated and generated, then the contract
/// starts on the parsed date and ends on 30 June four years later, or the whole roll stands.
#[test]
fn an_invalid_contract_start_discards_even_the_authored_length() {
    let rolled = generate(&package());
    for &(text, accepted) in DATES {
        let mut package = package();
        package.players[0].contract_start = Some(text.into());
        package.players[0].contract_length = Some(4);
        check_validation(
            &package,
            "contractStart",
            text,
            if accepted.is_some() { &[] } else { &["player"] },
        );
        let player = generate(&package);
        assert_eq!(player.contract_start(), accepted, "{text:?}");
        let end = match accepted {
            Some("2024-02-29") => Some("2028-06-30"),
            Some("0000-07-01") => Some("0004-06-30"),
            Some("-0001-07-01") => Some("0003-06-30"),
            Some(_) => Some("2030-06-30"),
            None => rolled.contract_end(),
        };
        assert_eq!(player.contract_end(), end, "{text:?}");
    }
}

/// Given an explicit end alone, when validated and generated, then even an accepted
/// end before the career opens wins over the end rolled for the same player.
#[test]
fn only_an_unreadable_contract_end_gives_way_to_the_generated_end() {
    let rolled = generate(&package());
    assert!(rolled.contract_end().is_some());
    for &(text, accepted) in DATES {
        let mut package = package();
        package.players[0].contract_end = Some(text.into());
        check_validation(
            &package,
            "contractEnd",
            text,
            if accepted.is_some() { &[] } else { &["player"] },
        );
        let player = generate(&package);
        assert_eq!(
            player.contract_end(),
            accepted.or(rolled.contract_end()),
            "{text:?}"
        );
    }
}
